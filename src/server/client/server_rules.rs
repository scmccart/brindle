//! The permission rules that one server's detached agent sessions should have,
//! and what it was told (OpenSpec change `agents-permission-rules`, design
//! decision 8): the one place that decides which to say, and when.
//!
//! A rule that the user takes away must go from the sessions that no window
//! has too, whatever becomes of a link, a connection, or a core meanwhile. So
//! a form isn't forgotten once it was sent, nor once the server took it. It
//! stands until a newer one replaces it, and is said once on every link:
//! - A lost link, or a connection that ended, costs nothing: the next link is
//!   another. A session that a window had when the form was said, which is
//!   detached now, gets it there as well.
//! - A server that refuses a form is told on that link that nothing is allowed,
//!   in its place. The next link says the form again.
//! - A core that doesn't take rules is told nothing, and the core after it is.
//! - What Brindle hadn't said as it quit, its next start says: it gives every
//!   server its rules, whether they changed or not.
//!
//! Every request says which form it was, so a late refusal of an older one
//! changes nothing.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`): the connection sends
//! what comes back.

use std::collections::BTreeMap;

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::{RuleListForm, RulesForm};

use crate::server::agent::ServerForms;

/// One link of one connection, which no other is equal to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkId {
    pub connection: u64,
    pub link: u64,
}

/// What a server was last told of a profile's rules.
#[derive(Debug)]
struct Said {
    on: LinkId,
    req: RequestId,
    form: RulesForm,
    answer: Answer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// None that matters.
    Fine,
    /// It refused the form, and wasn't told yet that nothing is allowed.
    Refused,
    /// It was told that.
    Closed,
}

/// One server's.
#[derive(Debug, Default)]
pub struct ServerRules {
    /// None until the config's are given ([`ServerRules::set`]).
    forms: Option<ServerForms>,
    /// By the exact name that a session has: those of the config, and those
    /// that the server listed.
    names: BTreeMap<String, Option<Said>>,
}

impl ServerRules {
    /// The config says `forms` from now on, in place of any older ones.
    pub fn set(&mut self, forms: ServerForms) {
        self.listed(forms.profiles.iter().map(|(name, _)| name.as_str()));
        self.forms = Some(forms);
    }

    /// The server has agent sessions of `profiles`, which the config may not
    /// know: one that was taken out of it while Brindle was closed.
    pub fn listed<'a>(&mut self, profiles: impl IntoIterator<Item = &'a str>) {
        for name in profiles {
            if !self.names.contains_key(name) {
                self.names.insert(name.to_owned(), None);
            }
        }
    }

    /// What to say on link `on` now, each with its profile and the request
    /// that `next` numbered it. It counts as said.
    pub fn due(&mut self, on: LinkId, mut next: impl FnMut() -> RequestId) -> Vec<(RequestId, String, RulesForm)> {
        let Some(forms) = &self.forms else { return Vec::new() };
        let mut due = Vec::new();
        for (name, said) in &mut self.names {
            let form = forms.of(name);
            let answer = match said {
                Some(said) if said.on == on && said.form == *form => match said.answer {
                    Answer::Refused => Answer::Closed,
                    Answer::Fine | Answer::Closed => continue,
                },
                Some(_) | None => Answer::Fine,
            };
            let req = next();
            let words = match answer {
                Answer::Closed => closed(form),
                Answer::Fine | Answer::Refused => form.clone(),
            };
            due.push((req, name.clone(), words));
            *said = Some(Said { on, req, form: form.clone(), answer });
        }
        due
    }

    /// Whether `req` on link `on` is still what the server is to be told: one
    /// that waited while its link went, or that a newer one replaced, isn't
    /// sent.
    pub fn stands(&self, on: LinkId, req: RequestId) -> bool {
        self.names.values().flatten().any(|said| (said.on, said.req) == (on, req))
    }

    /// The server refused `req`, which came on link `on`: the profile's name
    /// when it was the newest said, which [`ServerRules::due`] then says in
    /// another way, once.
    pub fn refused(&mut self, on: LinkId, req: RequestId) -> Option<&str> {
        let is_it = |said: &Said| (said.on, said.req) == (on, req);
        let (name, said) = self.names.iter_mut().find(|(_, said)| said.as_ref().is_some_and(is_it))?;
        if let Some(said) = said {
            said.answer = match said.answer {
                Answer::Fine | Answer::Refused => Answer::Refused,
                Answer::Closed => Answer::Closed,
            };
        }
        Some(name)
    }
}

/// `form` with nothing in it that could be refused, and nothing allowed.
fn closed(form: &RulesForm) -> RulesForm {
    let broken = || RuleListForm::Broken { why: "the server refused these rules".into(), rules: Vec::new() };
    RulesForm { host: form.host.clone(), global: broken(), profile: broken(), own: form.own.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: LinkId = LinkId { connection: 1, link: 1 };
    const NEXT: LinkId = LinkId { connection: 1, link: 2 };
    const ANOTHER: LinkId = LinkId { connection: 2, link: 1 };

    /// A form that is told from others by `host`.
    fn form(host: &str) -> RulesForm {
        RulesForm { host: host.into(), global: RuleListForm::none(), profile: RuleListForm::none(), own: Vec::new() }
    }

    fn forms(profiles: &[(&str, &str)]) -> ServerForms {
        let profiles = profiles.iter().map(|(name, host)| ((*name).to_owned(), form(host))).collect();
        ServerForms { profiles, other: form("gone") }
    }

    struct Server {
        rules: ServerRules,
        next: RequestId,
    }

    impl Server {
        fn with(profiles: &[(&str, &str)]) -> Self {
            let mut rules = ServerRules::default();
            rules.set(forms(profiles));
            Self { rules, next: 0 }
        }

        /// What is due on `on`, as `profile=form`, `!` for one that allows
        /// nothing in a refused one's place.
        fn due(&mut self, on: LinkId) -> Vec<String> {
            let next = &mut self.next;
            let due = self.rules.due(on, || {
                *next += 1;
                *next
            });
            let words = |(_, name, form): (RequestId, String, RulesForm)| {
                let closed = if matches!(form.global, RuleListForm::Broken { .. }) { "!" } else { "" };
                format!("{name}={closed}{}", form.host)
            };
            due.into_iter().map(words).collect()
        }
    }

    /// The review's gaps: a form is said on each link, once, whether the
    /// server answered on the last one or not.
    #[test]
    fn a_form_stands_through_lost_links_and_ended_connections() {
        let mut server = Server::with(&[("Claude", "a"), ("Codex", "a")]);
        for on in [FIRST, NEXT, ANOTHER] {
            assert_eq!(server.due(on), ["Claude=a", "Codex=a"], "{on:?}");
            assert!(server.due(on).is_empty(), "said");
        }
    }

    /// A newer form replaces an older one, the older never comes back, and one
    /// that isn't another isn't said again.
    #[test]
    fn the_newest_form_is_the_one_said() {
        let mut server = Server::with(&[("Claude", "a"), ("Codex", "a")]);
        server.rules.set(forms(&[("Claude", "b"), ("Codex", "a")]));
        assert_eq!(server.due(FIRST), ["Claude=b", "Codex=a"], "the older was never said");
        server.rules.set(forms(&[("Claude", "b"), ("Codex", "c")]));
        assert_eq!(server.due(FIRST), ["Codex=c"]);
        assert!(!server.rules.stands(FIRST, 2) && server.rules.stands(FIRST, 1) && server.rules.stands(FIRST, 3));
        // The older one's refusal comes late.
        assert_eq!(server.rules.refused(FIRST, 2), None);
        assert!(server.due(FIRST).is_empty());
        assert_eq!(server.due(NEXT), ["Claude=b", "Codex=c"]);
        assert!(!server.rules.stands(FIRST, 1), "that of a link that went");
    }

    /// A profile that went, and one of a listed session that the config
    /// doesn't know, allow nothing; the case of a name doesn't count.
    #[test]
    fn a_profile_that_isnt_there_gets_the_other_form() {
        let mut server = Server::with(&[("Claude", "a"), ("Codex", "a")]);
        server.due(FIRST);
        server.rules.set(forms(&[("Claude", "a")]));
        assert_eq!(server.due(FIRST), ["Codex=gone"]);
        server.rules.listed(["Claude", "claude", "Old"]);
        assert_eq!(server.due(FIRST), ["Old=gone", "claude=a"]);
        // Before the config is known, nobody can say what a session has.
        let mut unknown = ServerRules::default();
        unknown.listed(["Claude"]);
        assert!(unknown.due(FIRST, || 1).is_empty());
    }

    /// A refused form is followed by one that allows nothing, once, and tried
    /// again on the next link or when it changes.
    #[test]
    fn a_refused_form_leaves_nothing_allowed() {
        let mut server = Server::with(&[("Claude", "a")]);
        server.due(FIRST);
        assert_eq!(server.rules.refused(FIRST, 1), Some("Claude"));
        assert_eq!(server.due(FIRST), ["Claude=!a"]);
        assert_eq!(server.rules.refused(FIRST, 2), Some("Claude"), "that one too");
        assert!(server.due(FIRST).is_empty(), "it isn't asked for ever");
        assert_eq!(server.due(NEXT), ["Claude=a"]);
        server.rules.refused(NEXT, 3);
        server.rules.set(forms(&[("Claude", "b")]));
        assert_eq!(server.due(NEXT), ["Claude=b"]);
    }
}
