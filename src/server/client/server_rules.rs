//! The permission rules of the agent sessions that a server runs and no client
//! has (OpenSpec change `agents-permission-rules`, design decision 8): the one
//! place that decides what a server is told of them, and when.
//!
//! **What holds:** once a link that takes rules is up, every such session ends
//! with the form that the config gives its profile now, or, when the config has
//! no such profile or no such server, with one that allows nothing. A rule that
//! the user took away goes from them too, whatever became of a link, a
//! connection, a core, or Brindle meanwhile.
//!
//! It is kept by asking, and not by remembering what was said. Three things can
//! leave a session with another form: a link that comes up, a config that
//! changed, and a session that this client leaves, which is told nothing as its
//! profile's while it is attached. Each makes the server *owed*
//! ([`ServerRules::owe`]). A server that is owed is asked for its sessions, by a
//! `LIST` that goes after whatever made it owed, and the answer
//! ([`ServerRules::listed`]) says which profiles there are to tell. So a form
//! that was lost on its way, or said to a core that went, is said again on the
//! next link, and an older one never comes after a newer one.
//!
//! - A server that refuses a form is told that nothing is allowed, in its place.
//!   The next listing that is owed says the form again.
//! - A core that doesn't take rules is told nothing. The core after it is a new
//!   link.
//! - What Brindle hadn't said as it quit, its next link says.
//! - **A session of another Brindle, with another config, looks like any
//!   other.** Nothing tells them apart, so one whose profile this config
//!   doesn't have is left allowing nothing, and says so, until its own Brindle
//!   connects or has it again.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`): the connection asks and
//! sends.

use std::collections::{BTreeMap, BTreeSet};

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::{RuleListForm, RulesForm, SessionInfo};

use crate::server::agent::ServerForms;

/// One link of one connection, which no other is equal to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkId {
    pub connection: u64,
    pub link: u64,
}

/// The rules that a client gave a session, and the profile it gave them as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Given {
    pub profile: String,
    pub form: RulesForm,
}

/// What to tell a server: `form`, for the sessions of `profile`, as `req`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub req: RequestId,
    pub profile: String,
    pub form: RulesForm,
}

/// What a server was last told of a profile.
#[derive(Debug)]
struct Said {
    on: LinkId,
    req: RequestId,
    /// That nothing is allowed, in a refused form's place.
    is_closed: bool,
}

/// One server's.
#[derive(Debug, Default)]
pub struct ServerRules {
    /// What the config says; `None` until it was read, when nobody can say
    /// what a session should have.
    forms: Option<ServerForms>,
    /// Something changed since this request was numbered. A listing that was
    /// asked for later settles it.
    owed_since: Option<RequestId>,
    /// By profile.
    said: BTreeMap<String, Said>,
}

impl ServerRules {
    /// The config says `forms` from now on: whether that is a change, for which
    /// the server is owed.
    pub fn set(&mut self, forms: ServerForms) -> bool {
        let is_new = self.forms.as_ref() != Some(&forms);
        self.forms = Some(forms);
        is_new
    }

    /// The server's sessions may have other rules than they should, and
    /// requests after `now` see all that led to it: whether to ask for a
    /// listing.
    pub fn owe(&mut self, now: RequestId) -> bool {
        if self.forms.is_some() {
            self.owed_since = Some(now);
        }
        self.is_owed()
    }

    pub fn is_owed(&self) -> bool {
        self.owed_since.is_some()
    }

    /// Whether a session that this client leaves, and had `given` rules, needs
    /// others: not when they are those of its profile now. `None` is a session
    /// that was given none on this link, or that isn't an agent's.
    pub fn leaves_owed(&self, given: Option<&Given>) -> bool {
        match (&self.forms, given) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(forms), Some(given)) => *forms.of(&given.profile) != given.form,
        }
    }

    /// The answer to the listing `req` came on link `on`: what to tell the
    /// server, each numbered by `next`. Nothing when it wasn't owed, or when
    /// the listing is from before that ([`ServerRules::is_owed`] still says so).
    pub fn listed(&mut self, on: LinkId, req: RequestId, sessions: &[SessionInfo], mut next: impl FnMut() -> RequestId) -> Vec<Told> {
        let (Some(forms), Some(since)) = (&self.forms, self.owed_since) else { return Vec::new() };
        if req <= since {
            return Vec::new();
        }
        self.owed_since = None;
        let tell = |(profile, form): (&str, &RulesForm)| {
            let req = next();
            Told { req, profile: profile.to_owned(), form: form.clone() }
        };
        let told: Vec<Told> = owed(forms, sessions).into_iter().map(tell).collect();
        for Told { req, profile, .. } in &told {
            self.said.insert(profile.clone(), Said { on, req: *req, is_closed: false });
        }
        told
    }

    /// Whether `req` on link `on` is still what the server is to be told: one
    /// that waited while its link went, or that a newer one replaced, isn't
    /// sent.
    pub fn stands(&self, on: LinkId, req: RequestId) -> bool {
        self.said.values().any(|said| (said.on, said.req) == (on, req))
    }

    /// The server refused `req`, which came on link `on`: the profile it was
    /// about, when it was the newest said of it, and what to tell it instead,
    /// once, numbered by `next`.
    pub fn refused(&mut self, on: LinkId, req: RequestId, next: impl FnOnce() -> RequestId) -> Option<(String, Option<Told>)> {
        let forms = self.forms.as_ref()?;
        let (profile, said) = self.said.iter_mut().find(|(_, said)| (said.on, said.req) == (on, req))?;
        if said.is_closed {
            return Some((profile.clone(), None));
        }
        *said = Said { on, req: next(), is_closed: true };
        Some((profile.clone(), Some(Told { req: said.req, profile: profile.clone(), form: closed(forms.of(profile)) })))
    }
}

/// What the agent sessions among `sessions` that no client has should be given:
/// for each profile there, whether the config knows it or not, its form. The
/// config and the listing alone decide it.
fn owed<'a>(forms: &'a ServerForms, sessions: &'a [SessionInfo]) -> Vec<(&'a str, &'a RulesForm)> {
    let detached = sessions.iter().filter(|session| session.agent.is_some() && !session.attached);
    let profiles: BTreeSet<&str> = detached.filter_map(|session| session.profile.as_deref()).collect();
    profiles.into_iter().map(|profile| (profile, forms.of(profile))).collect()
}

/// `form` with nothing in it that could be refused, and nothing allowed.
fn closed(form: &RulesForm) -> RulesForm {
    let broken = || RuleListForm::Broken { why: "the server refused these rules".into(), rules: Vec::new() };
    RulesForm { host: form.host.clone(), global: broken(), profile: broken(), own: form.own.clone() }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use brindle_remote_protocol::client::{AgentActivity, AgentInfo};
    use brindle_remote_protocol::SessionId;

    use super::*;

    const FIRST: LinkId = LinkId { connection: 1, link: 1 };
    const NEXT: LinkId = LinkId { connection: 1, link: 2 };

    /// A form that is told from others by `host`.
    fn form(host: &str) -> RulesForm {
        RulesForm { host: host.into(), global: RuleListForm::none(), profile: RuleListForm::none(), own: Vec::new() }
    }

    fn forms(profiles: &[(&str, &str)]) -> ServerForms {
        let profiles = profiles.iter().map(|(name, host)| ((*name).to_owned(), form(host))).collect();
        ServerForms { profiles, other: form("nothing") }
    }

    fn agent(session: SessionId, profile: &str, attached: bool) -> SessionInfo {
        let agent = AgentInfo { activity: AgentActivity::Idle, name: None, title: None, updated_at: None };
        SessionInfo { session, attached, profile: Some(profile.into()), agent: Some(agent), ..SessionInfo::default() }
    }

    fn told(rules: &mut ServerRules, on: LinkId, req: RequestId, sessions: &[SessionInfo]) -> Vec<String> {
        let mut number = req * 10;
        let told = rules.listed(on, req, sessions, || {
            number += 1;
            number
        });
        told.into_iter().map(|told| format!("{} {}={}", told.req, told.profile, told.form.host)).collect()
    }

    /// Only the profiles of detached agent sessions are told, one the config
    /// doesn't have that nothing is allowed; the case of a name doesn't count.
    #[test]
    fn a_listing_says_whom_to_tell() {
        let mut rules = ServerRules::default();
        let shell = SessionInfo { session: 9, profile: Some("Shell".into()), ..SessionInfo::default() };
        let sessions = [agent(1, "claude", false), agent(2, "Old", false), agent(3, "Old", false), agent(4, "Codex", true), shell];
        assert!(!rules.owe(1), "the config isn't read");
        assert!(rules.set(forms(&[("Claude", "a"), ("Codex", "a")])) && rules.owe(5));
        assert!(told(&mut rules, FIRST, 4, &sessions).is_empty(), "a listing from before");
        assert!(rules.is_owed());
        assert_eq!(told(&mut rules, FIRST, 6, &sessions), ["61 Old=nothing", "62 claude=a"]);
        assert!(!rules.is_owed() && told(&mut rules, FIRST, 7, &sessions).is_empty());
        assert!(!rules.set(forms(&[("Claude", "a"), ("Codex", "a")])), "no change");
        assert!(rules.set(forms(&[("Claude", "b")])) && rules.owe(8));
        assert_eq!(told(&mut rules, FIRST, 9, &sessions), ["91 Old=nothing", "92 claude=b"]);
        assert!(rules.stands(FIRST, 92) && !rules.stands(FIRST, 62) && !rules.stands(NEXT, 92));
    }

    /// A session that leaves with its profile's rules owes nothing.
    #[test]
    fn a_session_that_leaves_owes_unless_it_has_its_rules() {
        let mut rules = ServerRules::default();
        assert!(!rules.leaves_owed(None), "the config isn't read");
        rules.set(forms(&[("Claude", "a")]));
        let given = |profile: &str, host: &str| Given { profile: profile.into(), form: form(host) };
        assert!(!rules.leaves_owed(Some(&given("Claude", "a"))) && !rules.leaves_owed(Some(&given("Old", "nothing"))));
        assert!(rules.leaves_owed(Some(&given("Claude", "b"))) && rules.leaves_owed(Some(&given("Old", "a"))) && rules.leaves_owed(None));
    }

    /// A refused form is followed by one that allows nothing, once, and said
    /// again when the server is owed next.
    #[test]
    fn a_refused_form_leaves_nothing_allowed() {
        let mut rules = ServerRules::default();
        rules.set(forms(&[("Claude", "a")]));
        rules.owe(1);
        let sessions = [agent(1, "Claude", false)];
        assert_eq!(told(&mut rules, FIRST, 2, &sessions), ["21 Claude=a"]);
        assert_eq!(rules.refused(FIRST, 20, || 22), None, "an older one's");
        let (profile, instead) = rules.refused(FIRST, 21, || 22).expect("the newest");
        let instead = instead.expect("told instead");
        assert_eq!((profile.as_str(), instead.req), ("Claude", 22));
        assert!(matches!(&instead.form.global, RuleListForm::Broken { rules, .. } if rules.is_empty()));
        assert_eq!(rules.refused(FIRST, 22, || 23), Some(("Claude".into(), None)), "it isn't asked for ever");
        rules.owe(3);
        assert_eq!(told(&mut rules, NEXT, 4, &sessions), ["41 Claude=a"]);
    }

    /// xorshift, as the other fuzz tests use.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: u64) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 % n).expect("small")
        }
    }

    /// What goes to the server, in order.
    #[derive(Debug, Clone)]
    enum Wire {
        List(RequestId),
        Detach(SessionId),
        /// To the session that has it attached.
        Give(SessionId, RulesForm),
        Tell(LinkId, Told),
    }

    #[derive(Debug, Clone)]
    struct Session {
        profile: &'static str,
        attached: bool,
        form: RulesForm,
    }

    /// A server, this client, and the link between them, as `connection.rs`
    /// drives [`ServerRules`]: the queue outlasts a link, a returning client
    /// gets its sessions back, and one that it doesn't show any more is left at
    /// once.
    struct World {
        rules: ServerRules,
        config: ServerForms,
        core: BTreeMap<SessionId, Session>,
        /// The sessions that a window shows, and what this link gave them.
        shown: BTreeMap<SessionId, Option<Given>>,
        queue: VecDeque<Wire>,
        answers: VecDeque<(RequestId, Vec<SessionInfo>)>,
        link: LinkId,
        is_up: bool,
        list_asked: bool,
        next: RequestId,
    }

    const PROFILES: [&str; 4] = ["Claude", "Codex", "Copilot", "Gone"];

    impl World {
        fn number(&mut self) -> RequestId {
            self.next += 1;
            self.next
        }

        fn owe(&mut self) {
            let now = self.number();
            if self.is_up && self.rules.owe(now) {
                self.ask();
            }
        }

        fn ask(&mut self) {
            if !self.list_asked {
                self.list_asked = true;
                let req = self.number();
                self.queue.push_back(Wire::List(req));
            }
        }

        fn leave(&mut self, session: SessionId, given: Option<Given>) {
            self.queue.push_back(Wire::Detach(session));
            if self.rules.leaves_owed(given.as_ref()) {
                self.owe();
            }
        }

        /// The zones give their sessions the config's rules, when a link is up.
        fn follow(&mut self) {
            if !self.is_up {
                return;
            }
            for (&session, given) in &mut self.shown {
                let profile = self.core[&session].profile;
                let form = self.config.of(profile).clone();
                let wanted = Given { profile: profile.into(), form: form.clone() };
                if given.as_ref() != Some(&wanted) {
                    *given = Some(wanted);
                    self.queue.push_back(Wire::Give(session, form));
                }
            }
        }

        fn up(&mut self) {
            self.link.link += 1;
            self.is_up = true;
            self.list_asked = false;
            self.answers.clear();
            self.shown.values_mut().for_each(|given| *given = None);
            self.owe();
            // The server gives back what this client had. What no window shows
            // is left.
            let back: Vec<SessionId> = self.core.iter().filter(|(_, session)| session.attached).map(|(&id, _)| id).collect();
            for session in back {
                if !self.shown.contains_key(&session) {
                    self.leave(session, None);
                }
            }
        }

        /// The server reads the next message.
        fn deliver(&mut self) {
            if !self.is_up {
                return;
            }
            match self.queue.pop_front() {
                Some(Wire::List(req)) => {
                    let sessions = self.core.iter().map(|(&id, held)| agent(id, held.profile, held.attached)).collect();
                    self.answers.push_back((req, sessions));
                }
                Some(Wire::Detach(session)) => self.core.get_mut(&session).expect("held").attached = false,
                Some(Wire::Give(session, form)) => {
                    let held = self.core.get_mut(&session).expect("held");
                    if held.attached {
                        held.form = form;
                    }
                }
                Some(Wire::Tell(on, told)) if self.rules.stands(on, told.req) && on == self.link => {
                    let detached = self.core.values_mut().filter(|held| !held.attached && held.profile == told.profile);
                    detached.for_each(|held| held.form = told.form.clone());
                }
                Some(Wire::Tell(..)) | None => {}
            }
        }

        /// The client reads the next answer.
        fn read(&mut self) {
            let Some((req, sessions)) = self.answers.pop_front() else { return };
            self.list_asked = false;
            let (link, next) = (self.link, &mut self.next);
            let told = self.rules.listed(link, req, &sessions, || {
                *next += 1;
                *next
            });
            self.queue.extend(told.into_iter().map(|told| Wire::Tell(link, told)));
            if self.rules.is_owed() {
                self.ask();
            }
        }

        fn reload(&mut self, rng: &mut Rng) {
            // Now and then the server itself isn't in the config.
            let known = if rng.below(5) == 0 { 0 } else { 3 };
            let names = &PROFILES[..known];
            let keep = |name: &&'static str| (rng.below(4) > 0).then(|| (*name, format!("r{}", rng.below(1000))));
            let kept: Vec<(&str, String)> = names.iter().filter_map(keep).collect();
            let kept: Vec<(&str, &str)> = kept.iter().map(|(name, form)| (*name, form.as_str())).collect();
            self.config = forms(&kept);
            if self.rules.set(self.config.clone()) {
                self.owe();
            }
        }
    }

    /// The invariant, over random orders of link up, link lost, reload, attach,
    /// detach, and listing, with messages lost and answers late: once a link is
    /// up and nothing is on its way, every detached agent session has the form
    /// that the config gives its profile, or one that allows nothing.
    #[test]
    fn every_detached_session_ends_with_the_configs_rules() {
        for seed in 1..=4000_u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut world = World {
                rules: ServerRules::default(),
                config: forms(&[]),
                core: BTreeMap::new(),
                shown: BTreeMap::new(),
                queue: VecDeque::new(),
                answers: VecDeque::new(),
                link: FIRST,
                is_up: false,
                list_asked: false,
                next: 0,
            };
            world.reload(&mut rng);
            // From before this Brindle started, with rules of any age.
            for session in 1..=6 {
                let profile = PROFILES[rng.below(4)];
                world.core.insert(session, Session { profile, attached: false, form: form("ancient") });
            }
            for _ in 0..rng.below(60) {
                match rng.below(9) {
                    0 if !world.is_up => world.up(),
                    1 if world.is_up => {
                        world.is_up = false;
                        // What was on its way may be lost with the link: a
                        // message that was written, and every answer.
                        if rng.below(2) == 0 && !matches!(world.queue.front(), Some(Wire::Detach(_))) {
                            world.queue.pop_front();
                        }
                    }
                    2 => world.reload(&mut rng),
                    3 if world.is_up && world.queue.is_empty() => {
                        // An attach, answered at once.
                        let session = SessionId::try_from(rng.below(6) + 1).expect("small");
                        if !world.core[&session].attached {
                            world.core.get_mut(&session).expect("held").attached = true;
                            world.shown.insert(session, None);
                        }
                    }
                    4 => {
                        let session = SessionId::try_from(rng.below(6) + 1).expect("small");
                        if let Some(given) = world.shown.remove(&session) {
                            world.leave(session, given);
                        }
                    }
                    5 => world.follow(),
                    6 => world.read(),
                    _ => world.deliver(),
                }
            }
            if !world.is_up {
                world.up();
            }
            while !world.queue.is_empty() || !world.answers.is_empty() {
                world.deliver();
                world.read();
            }
            for (id, held) in world.core.iter().filter(|(_, held)| !held.attached) {
                assert_eq!(held.form, *world.config.of(held.profile), "seed {seed}: session {id} of {}", held.profile);
            }
        }
    }
}
