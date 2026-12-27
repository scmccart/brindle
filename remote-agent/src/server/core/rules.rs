//! The core's shell for permission rules (OpenSpec change
//! `agents-permission-rules`, design decision 8): `AGENT_RULES` and
//! `AGENT_RULES_PAUSE`, and what a session's meta keeps of both.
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

use brindle_remote_protocol::client::{self, AgentRules, AgentRulesPause, ToClient};
use brindle_remote_protocol::rules::{KeptRules, RuleListForm, RulesForm};
use brindle_remote_protocol::{SessionId, serde_json};

use super::clients::error;
use super::policy::{self, SessionKind};
use super::{Core, log};
use crate::acp::reduce::{GivenRules, Input, Paused, RulesInput};
use crate::server::dir;
use crate::server::event_loop::{EventLoop, Token};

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
/// which then outlasts their going and coming back.
fn kept(rules: RulesForm, paused: bool) -> Option<KeptRules> {
    (paused || !rules.is_none()).then_some(KeptRules::Whole { paused, rules })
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
            if paused == Paused::Yes {
                self.agent_step(id, Input::Rules(RulesInput::Paused(paused)));
            }
        }
        self.keep_a_lost_pause(id);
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

    fn replace_rules(&mut self, id: SessionId, rules: &RulesForm) {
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
        }
    }

    /// `AGENT_RULES_PAUSE`: the rules of the session that `client` has
    /// attached stop deciding, or decide again. One without rules has nothing
    /// to pause.
    pub(super) fn client_agent_rules_pause(&mut self, client: Token, pause: AgentRulesPause) {
        let AgentRulesPause { req, session: id, paused: wanted } = pause;
        let Some(session) = self.attached_session(client, id, Some(req)) else {
            return;
        };
        let refusal = match (session.kind(), &mut session.meta.rules) {
            (SessionKind::Terminal, _) => Some("it isn't an agent session"),
            (SessionKind::Agent, None) => Some("the session has no permission rules"),
            (SessionKind::Agent, Some(KeptRules::Whole { paused, .. } | KeptRules::Lost { paused })) => {
                *paused = wanted;
                None
            }
        };
        if let Some(refusal) = refusal {
            return self.send_client(client, error(Some(req), Some(id), format!("session {id}: {refusal}")));
        }
        self.store_meta(id);
        self.agent_step(id, Input::Rules(RulesInput::Paused(Paused::from(wanted))));
        self.send_client(client, ToClient::Ok(client::Request { req }));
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
            log!("session {id}: its holder has no room for its {wanted} bytes of permission rules; a new core will find them lost");
            meta.rules = Some(KeptRules::Lost { paused: is_paused(meta.rules.as_ref()) });
            session.rules_stored = 0;
        }
        Some(meta.to_value())
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::rules::{RuleDecision, RuleForm};

    use super::*;

    fn form(rules: Vec<RuleForm>) -> RulesForm {
        RulesForm { host: "local".into(), global: RuleListForm::Ready { rules }, profile: RuleListForm::none(), own: Vec::new() }
    }

    fn rule() -> RuleForm {
        RuleForm { decision: RuleDecision::Allow, name: None, number: 1, when: "true".into() }
    }

    #[test]
    fn a_pause_outlasts_rules_that_went() {
        assert_eq!(kept(form(Vec::new()), false), None);
        let paused = kept(form(Vec::new()), true);
        assert!(is_paused(paused.as_ref()));
        let whole = kept(form(vec![rule()]), false);
        assert!(whole.is_some() && !is_paused(whole.as_ref()));
        assert!(is_paused(Some(&KeptRules::Lost { paused: true })));
        assert!(!is_paused(Some(&KeptRules::Lost { paused: false })) && !is_paused(None));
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
