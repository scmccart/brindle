//! The core's shell for permission rules (OpenSpec change
//! `agents-permission-rules`, design decision 8): `AGENT_RULES` and
//! `AGENT_RULES_PAUSE`, what a session's meta keeps of both, and
//! `AGENT_RULE_TRY`, at the pace of [`policy::rule_tries`] (decision 11).
//!
//! - **The meta is what lasts.** The core steps a session's rules into its
//!   reducer from there: as its agent starts, and once it is adopted, before
//!   its process's tail is fed.
//! - **Only a session's own client changes its rules.** Without a session,
//!   `AGENT_RULES` is for those of a profile that no client has.
//! - **What a holder keeps is bounded** ([`policy::keeps_rules`]), since its
//!   `WELCOME` carries every session's meta in one frame, and a core that
//!   can't read that adopts nothing. Rules past the bound still decide in this
//!   core. The next finds them lost, says so, and allows nothing.
//! - **Only a person ends a pause.** It is kept when the rules are lost, or
//!   gone, or replaced, and one that can't be read counts as one. A fork starts
//!   paused when its session was: the client says so with the start
//!   (`rules_paused`), and this core remembers it too, in memory, for a client
//!   that doesn't.

use std::collections::VecDeque;
use std::panic::{self, AssertUnwindSafe};
use std::time::Instant;

use brindle_remote_protocol::client::{self, AgentRuleTried, AgentRuleTry, AgentRules, AgentRulesPause, ToClient};
use brindle_remote_protocol::rules::{KeptRules, RuleListForm, RuleTried, RulesForm};
use brindle_remote_protocol::{SessionId, serde_json};
use brindle_transcript::{EntryId, Thread, ThreadId};

use super::clients::error;
use super::policy::{self, SessionKind};
use super::{Core, log};
use crate::acp::reduce::{GivenRules, Input, Paused, RulesInput};
use crate::server::event_loop::{EventLoop, Token};
use crate::server::{dir, fault};

/// The most conversations remembered as forked from a session whose rules were
/// paused, the oldest going first.
const PAUSED_FORKS: usize = 64;

/// Conversations that were forked from a session whose rules were paused, and
/// that nothing continued yet.
#[derive(Debug, Default)]
pub(super) struct PausedForks(VecDeque<String>);

impl PausedForks {
    fn note(&mut self, conversation: &str) {
        self.0.retain(|held| held != conversation);
        if self.0.len() == PAUSED_FORKS {
            self.0.pop_front();
        }
        self.0.push_back(conversation.to_owned());
    }

    fn take(&mut self, conversation: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|held| held != conversation);
        self.0.len() != before
    }
}

/// What a session keeps of `rules`: nothing for none, unless they are paused,
/// which then outlasts their going and coming back, or say where the session
/// is and which files are Brindle's. The user's first rule is made from such a
/// session, so a filter tried there has to see the same host, and a request
/// that names those files is still a person's.
fn kept(rules: RulesForm, paused: bool) -> Option<KeptRules> {
    let says_where = !rules.host.is_empty() || !rules.own.is_empty();
    (paused || !rules.is_none() || says_where).then_some(KeptRules::Whole { paused, rules })
}

/// Whether `kept` has something that a pause stops, or a pause to end.
fn can_pause(kept: &KeptRules) -> bool {
    match kept {
        KeptRules::Whole { paused, rules } => *paused || !rules.is_none(),
        KeptRules::Lost { .. } => true,
    }
}

fn is_paused(kept: Option<&KeptRules>) -> bool {
    kept.is_some_and(KeptRules::paused)
}

fn no_rules() -> RulesForm {
    RulesForm { host: String::new(), global: RuleListForm::none(), profile: RuleListForm::none(), own: Vec::new() }
}

/// How long `kept` is in a session's meta.
pub(super) fn length(kept: &KeptRules) -> usize {
    serde_json::to_vec(kept).map_or(usize::MAX, |text| text.len())
}

impl<L: EventLoop> Core<L> {
    /// `kept` as the reducer takes it, for a session of `profile`.
    fn given(&self, kept: &KeptRules, profile: Option<&str>) -> (GivenRules, Paused) {
        let own = [Some(self.dir.clone()), dir::state_directory()];
        let given = GivenRules {
            rules: match kept {
                KeptRules::Whole { rules, .. } => Some(rules.clone()),
                KeptRules::Lost { .. } => None,
            },
            profile: profile.unwrap_or_default().to_owned(),
            own: own.into_iter().flatten().map(|dir| dir.to_string_lossy().into_owned()).collect(),
        };
        (given, Paused::from(is_paused(Some(kept))))
    }

    /// The rules that a `SPAWN_AGENT` for session `id` came with are its own
    /// from now on. One that continues a fork is paused when its source was.
    pub(super) fn keep_spawned_rules(&mut self, id: SessionId, spawn: &client::SpawnAgent) {
        let was_paused = spawn.conversation.as_ref().is_some_and(|conversation| self.paused_forks.take(&conversation.id));
        if let Some(session) = self.sessions.get_mut(&id) {
            let rules = spawn.rules.as_deref().cloned().unwrap_or_else(no_rules);
            session.meta.rules = kept(rules, was_paused || spawn.rules_paused);
        }
    }

    /// Session `id` forked `conversation`.
    pub(super) fn note_fork(&mut self, id: SessionId, conversation: &str) {
        if self.sessions.get(&id).is_some_and(|session| is_paused(session.meta.rules.as_ref())) {
            self.paused_forks.note(conversation);
        }
    }

    /// Steps session `id`'s rules in as its agent starts, before anything the
    /// agent says.
    pub(super) fn start_rules(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get(&id) else { return };
        let Some(kept) = &session.meta.rules else { return };
        let (given, paused) = self.given(kept, session.meta.profile.as_deref());
        self.agent_step(id, Input::Rules(RulesInput::Started(&given, paused)));
        self.worktrees_may_change(id);
    }

    /// Steps the rules of session `id`, just adopted, in before its process's
    /// tail is fed: those the last core kept, then the ones that came while it
    /// was being adopted.
    pub(super) fn adopt_rules(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let came = session.rules_before.take();
        let (now, profile) = (session.meta.rules.clone(), session.meta.profile.clone());
        let given = |kept: &KeptRules| self.given(kept, profile.as_deref());
        let held = came.as_ref().map_or(now.as_ref(), Option::as_ref).map(given);
        let none = KeptRules::Whole { paused: false, rules: no_rules() };
        let replaced = came.is_some().then(|| given(now.as_ref().unwrap_or(&none)));
        self.agent_step(id, Input::Rules(RulesInput::Adopted(held.as_ref().map(|(given, paused)| (given, *paused)))));
        if let Some((given, paused)) = replaced {
            self.agent_step(id, Input::Rules(RulesInput::Replaced(&given)));
            // Whether a client paused them meanwhile, or resumed them.
            self.agent_step(id, Input::Rules(RulesInput::Paused(paused)));
        }
        self.keep_a_lost_pause(id);
        self.worktrees_may_change(id);
    }

    /// Session `id`'s meta lost its rules, and its log knows that it had some
    /// or that they were paused: the meta says so again.
    fn keep_a_lost_pause(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let shown = session.agent_ref().and_then(|agent| agent.acp()).and_then(|acp| acp.transcript().rules());
        let Some(was_paused) = shown.map(|state| state.paused) else { return };
        match &mut session.meta.rules {
            Some(KeptRules::Whole { paused, .. } | KeptRules::Lost { paused }) if was_paused && !*paused => *paused = true,
            Some(KeptRules::Whole { .. } | KeptRules::Lost { .. }) => return,
            None => session.meta.rules = Some(KeptRules::Lost { paused: was_paused }),
        }
        self.store_meta(id);
    }

    /// `AGENT_RULES`: the rules of the session that `client` has attached, or
    /// of every agent session of a profile that no client has, are these.
    pub(super) fn client_agent_rules(&mut self, client: Token, rules: AgentRules) {
        let AgentRules { req, session, profile, rules } = rules;
        let of = match session {
            Some(id) => {
                let Some(session) = self.attached_session(client, id, Some(req)) else {
                    return;
                };
                match session.kind() {
                    SessionKind::Agent => vec![id],
                    SessionKind::Terminal => {
                        let message = format!("session {id} isn't an agent session");
                        return self.send_client(client, error(Some(req), Some(id), message));
                    }
                }
            }
            None => self
                .sessions
                .iter()
                .filter(|(_, session)| {
                    session.kind() == SessionKind::Agent
                        && session.ownership.client().is_none()
                        && session.meta.profile.as_deref() == Some(profile.as_str())
                })
                .map(|(&id, _)| id)
                .collect(),
        };
        for id in of {
            self.replace_rules(id, &rules);
        }
        self.send_client(client, ToClient::Ok(client::Request { req }));
    }

    pub(super) fn replace_rules(&mut self, id: SessionId, rules: &RulesForm) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let new = kept(rules.clone(), is_paused(session.meta.rules.as_ref()));
        if session.meta.rules == new {
            return;
        }
        let old = std::mem::replace(&mut session.meta.rules, new);
        let profile = session.meta.profile.clone();
        let is_running = session.agent().is_some_and(|agent| agent.running().is_some());
        if !is_running && session.rules_before.is_none() {
            session.rules_before = Some(old);
        }
        // Stored first: a core that is killed now must not bring back a rule
        // that was taken away.
        self.store_meta(id);
        if is_running {
            let (given, _) = self.given(&KeptRules::Whole { paused: false, rules: rules.clone() }, profile.as_deref());
            self.agent_step(id, Input::Rules(RulesInput::Replaced(&given)));
            self.worktrees_may_change(id);
        }
    }

    /// `AGENT_RULES_PAUSE`: the rules of the session that `client` has
    /// attached stop deciding, or decide again. One without rules has nothing
    /// to pause.
    pub(super) fn client_agent_rules_pause(&mut self, client: Token, pause: AgentRulesPause) {
        let AgentRulesPause { req, session: id, paused: wanted } = pause;
        if self.attached_session(client, id, Some(req)).is_none() {
            return;
        }
        let answer = match self.pause_rules(id, wanted) {
            Ok(()) => ToClient::Ok(client::Request { req }),
            Err(refusal) => error(Some(req), Some(id), format!("session {id}: {refusal}")),
        };
        self.send_client(client, answer);
    }

    fn pause_rules(&mut self, id: SessionId, wanted: bool) -> Result<(), &'static str> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Err("it isn't there");
        };
        match (session.kind(), &mut session.meta.rules) {
            (SessionKind::Terminal, _) => return Err("it isn't an agent session"),
            (SessionKind::Agent, Some(kept)) if can_pause(kept) => match kept {
                KeptRules::Whole { paused, .. } | KeptRules::Lost { paused } => *paused = wanted,
            },
            (SessionKind::Agent, Some(_) | None) => return Err("the session has no permission rules"),
        }
        self.store_meta(id);
        self.agent_step(id, Input::Rules(RulesInput::Paused(Paused::from(wanted))));
        Ok(())
    }

    /// Session `id`'s meta as `holder` is to keep it, with its rules only as
    /// far as there is room for them.
    pub(super) fn meta_to_store(&mut self, id: SessionId, holder: Token) -> Option<serde_json::Value> {
        let others = self
            .sessions
            .iter()
            .filter(|(other, session)| **other != id && session.holder == holder)
            .map(|(_, session)| session.rules_stored)
            .sum();
        let session = self.sessions.get_mut(&id)?;
        let mut meta = session.stored_meta();
        let wanted = meta.rules.as_ref().map_or(0, length);
        session.rules_stored = wanted;
        if !policy::keeps_rules(wanted, others) {
            // Where the session is, with no rule, is nothing to lose.
            meta.rules = meta.rules.filter(can_pause).map(|kept| KeptRules::Lost { paused: kept.paused() });
            if meta.rules.is_some() {
                log!("session {id}: its holder has no room for its {wanted} bytes of permission rules; a new core will find them lost");
            }
            session.rules_stored = 0;
        }
        Some(meta.to_value())
    }

    /// `AGENT_RULE_TRY`: held until its turn comes ([`Core::tend_rule_tries`]),
    /// in place of an older one of the client's. One for a session that the
    /// client doesn't have is refused at once, and takes no place.
    pub(super) fn client_agent_rule_try(&mut self, client: Token, ask: AgentRuleTry) {
        if self.attached_session(client, ask.session, Some(ask.req)).is_none() {
            return;
        }
        if let Some(older) = self.rule_tries.ask(client, ask) {
            self.send_client(client, error(Some(older.req), Some(older.session), client::RULE_TRY_REPLACED));
        }
    }

    /// Answers the tries that may begin at `now`.
    pub(super) fn tend_rule_tries(&mut self, now: Instant) {
        for (client, ask) in self.rule_tries.due(now) {
            self.try_rule(client, ask);
        }
    }

    fn try_rule(&mut self, client: Token, ask: AgentRuleTry) {
        let AgentRuleTry { req, session: id, entry, thread, when } = ask;
        // It may have left the client while the try was held.
        let Some(session) = self.attached_session(client, id, Some(req)) else {
            return;
        };
        let refused = |message: String| error(Some(req), Some(id), format!("session {id}{message}"));
        let answer = match (session.kind(), session.agent_ref().and_then(|agent| agent.acp())) {
            (SessionKind::Terminal, _) => refused(" isn't an agent session".to_owned()),
            // Still being adopted: what it asked before isn't kept.
            (SessionKind::Agent, None) => ToClient::AgentRuleTried(AgentRuleTried { req, session: id, tried: RuleTried::Lost }),
            (SessionKind::Agent, Some(acp)) => {
                let thread = thread.map_or(Thread::Main, |thread| Thread::Child(ThreadId(thread)));
                // It changes nothing, so a panic in it costs this answer alone.
                match panic::catch_unwind(AssertUnwindSafe(|| acp.try_rule(thread, EntryId(entry), when.as_deref()))) {
                    Ok(tried) => ToClient::AgentRuleTried(AgentRuleTried { req, session: id, tried }),
                    Err(payload) => {
                        let reason = fault::describe(&*payload);
                        log!("session {id}: trying a permission rule panicked ({reason})");
                        refused(format!(": the rule couldn't be tried ({reason})"))
                    }
                }
            }
        };
        self.send_client(client, answer);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Instant;

    use brindle_remote_protocol::holder::{HeldSession, SessionMeta, SpawnMode};
    use brindle_remote_protocol::rules::{RuleDecision, RuleForm};
    use brindle_transcript::Entry;

    use super::super::agents::Agent;
    use super::super::sessions::Session;
    use super::super::usage::Usage;
    use super::super::{Claim, Paths, claim};
    use super::*;
    use crate::acp::checkpoint;
    use crate::acp::reduce::{self, AgentSession};
    use crate::server::dir::tests::TempDir;
    use crate::server::event_loop::Loop;
    use crate::server::platform::{self, listen::Identity};

    pub(in crate::server::core) fn form(rules: Vec<RuleForm>) -> RulesForm {
        RulesForm { host: "local".into(), global: RuleListForm::Ready { rules }, profile: RuleListForm::none(), own: Vec::new() }
    }

    fn rule() -> RuleForm {
        RuleForm { decision: RuleDecision::Allow, name: None, number: 1, when: "true".into() }
    }

    const SESSION: SessionId = 3;

    /// A core in `temp` that adopts agent session [`SESSION`], of the profile
    /// `Claude`, whose log and whose meta have `rules`, paused: its tail hasn't
    /// come.
    fn adopting(temp: &TempDir, rules: RulesForm) -> Core<Loop> {
        let mut before = AgentSession::new("/w".into(), "test".into(), platform::DIRECTORY_STYLE);
        let given = GivenRules { rules: Some(rules.clone()), profile: "Claude".into(), own: Vec::new() };
        let _ = reduce::step(&mut before, Input::Rules(RulesInput::Started(&given, Paused::Yes)), Instant::now());
        let mut core = bare(temp);
        adopt(&mut core, SESSION, &before, KeptRules::Whole { paused: true, rules });
        core
    }

    /// A core in `temp` with no session.
    pub(in crate::server::core) fn bare(temp: &TempDir) -> Core<Loop> {
        let paths = Paths::new(&temp.0).expect("the paths");
        let Claim::Core(lock) = claim(&paths).expect("the lock") else {
            panic!("another core holds the lock");
        };
        let usage = Usage::open(&temp.0, None, 0);
        Core::new(Loop::new().expect("the loop"), temp.0.clone(), paths, lock, "test".into(), Identity::own(), usage).expect("the core")
    }

    /// `core` begins to adopt session `id`, which was `before` in the last one.
    pub(in crate::server::core) fn adopt(core: &mut Core<Loop>, id: SessionId, before: &AgentSession, rules: KeptRules) {
        let stored = checkpoint::encode(before).expect("it fits").bytes;
        let meta = SessionMeta {
            cwd: Some(before.cwd().to_owned()),
            profile: Some("Claude".into()),
            rules: Some(rules),
            ..SessionMeta::default()
        };
        let held = HeldSession {
            session: id,
            pid: 42,
            cols: 0,
            rows: 0,
            exit: None,
            meta: meta.to_value(),
            truncated: false,
            mode: SpawnMode::Pipes,
        };
        let (mut session, _) = Session::adopted(7, held, Instant::now()).expect("adopted");
        let agent = session.agent().expect("an agent session");
        *agent = Agent::adopting();
        agent.checkpoint_read(&stored);
        core.sessions.insert(id, session);
    }

    fn acp(core: &Core<Loop>) -> &AgentSession {
        core.sessions[&SESSION].agent_ref().and_then(|agent| agent.acp()).expect("it runs")
    }

    /// Rules and a pause that come while a session is being adopted are its
    /// own once it is, and the log says that they changed. A person who
    /// resumed them meanwhile did.
    #[test]
    fn rules_that_come_while_a_session_is_adopted_count() {
        for resumed in [false, true] {
            let temp = TempDir::new("rules-adopting");
            let mut core = adopting(&temp, form(vec![rule()]));
            let deny = RuleForm { decision: RuleDecision::Deny, ..rule() };
            core.replace_rules(SESSION, &form(vec![rule(), deny]));
            if resumed {
                core.pause_rules(SESSION, false).expect("it has some");
            }
            core.agent_adopted(SESSION, false, b"");
            let state = acp(&core).transcript().rules().cloned().expect("it has some");
            assert_eq!((state.allow, state.deny, state.paused), (1, 1, !resumed));
            let kept = core.sessions[&SESSION].meta.rules.clone();
            assert_eq!(is_paused(kept.as_ref()), !resumed);
            let said = acp(&core).transcript().entries().any(|(_, entry)| matches!(entry, Entry::Notice { text, .. } if text.starts_with("Permission rules changed: 1 new")));
            assert!(said);
        }
    }

    /// The server's own directories count as Brindle's, whatever the client
    /// said of its own.
    #[test]
    fn the_servers_own_directories_are_given_with_the_rules() {
        let temp = TempDir::new("rules-own");
        let core = adopting(&temp, form(vec![rule()]));
        let (given, _) = core.given(&KeptRules::Whole { paused: false, rules: form(vec![rule()]) }, Some("Claude"));
        let expected = [Some(temp.0.clone()), dir::state_directory()].into_iter().flatten().map(|dir| dir.to_string_lossy().into_owned());
        assert_eq!(given.own, expected.collect::<Vec<_>>());
    }

    #[test]
    fn a_pause_outlasts_rules_that_went() {
        assert_eq!(kept(no_rules(), false), None);
        let paused = kept(form(Vec::new()), true);
        assert!(is_paused(paused.as_ref()));
        let whole = kept(form(vec![rule()]), false);
        assert!(whole.is_some() && !is_paused(whole.as_ref()));
        assert!(is_paused(Some(&KeptRules::Lost { paused: true })));
        assert!(!is_paused(Some(&KeptRules::Lost { paused: false })) && !is_paused(None));
    }

    /// A session without a rule knows its host and Brindle's own files, for the
    /// first rule that is made from it, and nothing takes that for rules.
    #[test]
    fn a_session_without_rules_keeps_where_it_is() {
        let temp = TempDir::new("rules-none");
        let mut core = adopting(&temp, form(vec![rule()]));
        core.agent_adopted(SESSION, false, b"");
        core.pause_rules(SESSION, false).expect("it has some");
        let none = RulesForm { own: vec!["/home/u/.config/brindle".into()], ..form(Vec::new()) };
        core.replace_rules(SESSION, &none);
        let kept = core.sessions[&SESSION].meta.rules.clone();
        assert_eq!(kept, Some(KeptRules::Whole { paused: false, rules: none.clone() }));
        assert_eq!(acp(&core).transcript().rules(), None);
        assert_eq!(core.pause_rules(SESSION, true), Err("the session has no permission rules"));
        // With no room for it, a new core isn't told that rules were lost.
        let long = RulesForm { own: vec!["a".repeat(1024 * 1024)], ..none };
        core.replace_rules(SESSION, &long);
        let stored = core.meta_to_store(SESSION, 7).expect("a meta");
        assert_eq!(stored.get("rules"), None, "{stored}");
    }

    #[test]
    fn a_paused_fork_is_remembered_once_and_the_oldest_goes() {
        let mut forks = PausedForks::default();
        for n in 0..=PAUSED_FORKS {
            forks.note(&format!("f{n}"));
            forks.note(&format!("f{n}"));
        }
        assert_eq!(forks.0.len(), PAUSED_FORKS);
        assert!(!forks.take("f0") && forks.take("f1") && !forks.take("f1"));
    }
}
