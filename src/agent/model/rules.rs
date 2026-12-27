//! The user's permission rules beside the session's options (OpenSpec change
//! `agents-permission-rules`, design decision 10): what the `Rules` button and
//! its menu show, what the command palette lists, what each does, and what a
//! call that a rule decided says.
//!
//! The state is the server's, never what the config has or what was pressed:
//! it says paused only once the server has paused them.

use crate::agent::transcript::{ByHand, RuleDecision, RuleList, RuleRef, RulesState};

use super::{ChatModel, Sent};

/// How the button reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesLook {
    /// They decide: with the dot.
    Active,
    /// Muted: every request is shown.
    Paused,
    /// Muted: nothing is allowed.
    Off,
}

impl RulesLook {
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Rules",
            Self::Paused => "Rules paused",
            Self::Off => "Rules off",
        }
    }

    /// What assistive technology calls the button.
    pub fn name(self) -> &'static str {
        match self {
            Self::Active => "Permission rules, active",
            Self::Paused => "Permission rules, paused",
            Self::Off => "Permission rules, off",
        }
    }
}

/// What a row of the menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesAct {
    Pause,
    Resume,
    OpenConfig,
}

impl RulesAct {
    pub const ALL: [Self; 3] = [Self::Pause, Self::Resume, Self::OpenConfig];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pause => "Pause Rules",
            Self::Resume => "Resume Rules",
            Self::OpenConfig => "Open Config",
        }
    }

    /// Its menu item's key.
    pub fn key(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::OpenConfig => "config",
        }
    }

    /// The act whose key is `key`.
    pub fn keyed(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|act| act.key() == key)
    }
}

/// The button and its menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesView {
    pub look: RulesLook,
    pub heading: String,
    pub rows: Vec<RulesAct>,
}

/// Decision 10's table: what is drawn for `state`, the server's. `takes` is
/// whether the session's core takes rules (`None` until it runs), and
/// `are_written` whether the config has any for the session, which an older
/// core says nothing of.
pub fn rules_view(takes: Option<bool>, are_written: bool, state: Option<&RulesState>) -> Option<RulesView> {
    let off = |heading: &str| RulesView { look: RulesLook::Off, heading: heading.to_owned(), rows: vec![RulesAct::OpenConfig] };
    let state = match (takes?, state) {
        (false, _) => return are_written.then(|| off("This server doesn't take permission rules")),
        (true, None) => return None,
        (true, Some(state)) => state,
    };
    Some(match &state.broken[..] {
        [RuleList::Global] => off("The global list has an error, so nothing is allowed"),
        [RuleList::Profile] => off("This profile's list has an error, so nothing is allowed"),
        [_, ..] => off("Both lists have an error, so nothing is allowed"),
        [] if state.paused => RulesView {
            look: RulesLook::Paused,
            heading: "Paused. Every request is shown".into(),
            rows: vec![RulesAct::Resume, RulesAct::OpenConfig],
        },
        [] => RulesView {
            look: RulesLook::Active,
            heading: format!("{} allow, {} ask, {} deny", state.allow, state.ask, state.deny),
            rows: vec![RulesAct::Pause, RulesAct::OpenConfig],
        },
    })
}

/// Which of the palette's commands apply: each while the menu has its row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RulesActions {
    pub pause: bool,
    pub resume: bool,
}

/// What a call that a rule decided says in an option's place: `Allowed by
/// rule "cargo test"`, or by its number and its list's name, which for the
/// profile's is `profile`. The words are Brindle's, and the rule's name the
/// user's, without what a line can't show.
pub fn ruled_words(rule: &RuleRef, profile: &str) -> String {
    let done = match rule.decision {
        RuleDecision::Allow => "Allowed",
        RuleDecision::Deny => "Denied",
    };
    let shown = |text: &str| text.chars().filter(|c| !c.is_control()).collect::<String>();
    match (&rule.name, rule.list) {
        (Some(name), _) => format!("{done} by rule \"{}\"", shown(name)),
        (None, RuleList::Global) => format!("{done} by rule {} (global)", rule.number),
        (None, RuleList::Profile) => format!("{done} by rule {} ({})", rule.number, shown(profile)),
    }
}

/// The dump's word for a rule's answer: `rule:allow:NAME`, by its number and
/// its list without one.
pub fn ruled_word(rule: &RuleRef) -> String {
    let decision = match rule.decision {
        RuleDecision::Allow => "allow",
        RuleDecision::Deny => "deny",
    };
    let list = match rule.list {
        RuleList::Global => "global",
        RuleList::Profile => "profile",
    };
    match &rule.name {
        Some(name) => format!("rule:{decision}:{name:?}"),
        None => format!("rule:{decision}:{list}-{}", rule.number),
    }
}

/// The dump's ` by_hand=…` for a request that no rule may allow.
pub fn by_hand_word(by_hand: Option<&ByHand>) -> String {
    match by_hand {
        None => String::new(),
        Some(ByHand::UnknownField { name }) => format!(" by_hand=unknown_field:{name:?}"),
        Some(why) => format!(" by_hand={}", why.name()),
    }
}

/// The server's refusal of a pause or of rules, as the notice line says it.
pub fn rules_refused(why: &str) -> String {
    format!("the permission rules weren't changed: {}", super::queue::without_session(why))
}

impl ChatModel {
    /// Whether the session's core takes permission rules (its `WELCOME`'s
    /// `rules`), and whether the config has any for the session: true when
    /// either changed, so the zone draws again.
    pub fn set_takes_rules(&mut self, takes: Option<bool>, are_written: bool) -> bool {
        let now = (takes, are_written);
        let changed = self.takes_rules != now;
        self.takes_rules = now;
        changed
    }

    /// The `Rules` button and its menu, while it shows.
    pub fn rules_view(&self) -> Option<RulesView> {
        let (takes, are_written) = self.takes_rules;
        rules_view(takes, are_written, self.rules.as_ref())
    }

    /// Whether the session's rules are paused, which a session that goes on
    /// with its conversation starts with.
    pub fn rules_paused(&self) -> bool {
        self.rules.as_ref().is_some_and(|state| state.paused)
    }

    /// The palette's commands that apply now.
    pub fn rules_actions(&self) -> RulesActions {
        let rows = self.rules_view().map(|view| view.rows).unwrap_or_default();
        RulesActions { pause: rows.contains(&RulesAct::Pause), resume: rows.contains(&RulesAct::Resume) }
    }

    /// Whether the server is asked to pause the rules (`Some(true)`) or to
    /// have them decide again: nothing for a row that went while its menu was
    /// open, or while the request for one is out.
    pub fn rules_pause(&self, act: RulesAct) -> Option<bool> {
        let has_row = self.rules_view().is_some_and(|view| view.rows.contains(&act));
        let is_asked = self.ledger.holds(|sent| matches!(sent, Sent::RulesPause));
        if !has_row || is_asked {
            return None;
        }
        match act {
            RulesAct::Pause => Some(true),
            RulesAct::Resume => Some(false),
            RulesAct::OpenConfig => None,
        }
    }

    /// The dump's `--- rules` line: `active`, `paused`, or `broken`, with the
    /// counts, `none`, or `not-taken` by an older server that has some to take.
    pub(super) fn rules_line(&self) -> String {
        let Some(state) = &self.rules else {
            return match self.takes_rules {
                (Some(true), _) => "--- rules rules=none\n".to_owned(),
                (Some(false), true) => "--- rules rules=not-taken\n".to_owned(),
                (Some(false), false) | (None, _) => String::new(),
            };
        };
        let word = match (&state.broken[..], state.paused) {
            ([_, ..], _) => "broken",
            ([], true) => "paused",
            ([], false) => "active",
        };
        format!("--- rules rules={word} allow={} ask={} deny={} paused={}\n", state.allow, state.ask, state.deny, if state.paused { "yes" } else { "no" })
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::super::{ReplyError, Replied};
    use super::*;
    use crate::agent::transcript::Event;

    fn state(allow: u32, ask: u32, deny: u32) -> RulesState {
        RulesState { allow, ask, deny, paused: false, broken: Vec::new() }
    }

    /// Every row of decision 10's table.
    #[test]
    fn the_button_and_its_menu_follow_the_servers_state() {
        use RulesAct::{OpenConfig, Pause, Resume};
        let drawn = |takes, are_written, state: Option<RulesState>| {
            rules_view(takes, are_written, state.as_ref()).map(|view| (view.look.label(), view.heading, view.rows))
        };
        let off = |heading: &str| Some(("Rules off", heading.to_owned(), vec![OpenConfig]));
        assert_eq!(drawn(None, true, None), None, "not started yet");
        assert_eq!(drawn(Some(true), true, None), None, "none in either list");
        assert_eq!(drawn(Some(false), false, None), None, "an older server, and no rules");
        assert_eq!(drawn(Some(false), true, None), off("This server doesn't take permission rules"));
        assert_eq!(drawn(Some(true), true, Some(state(4, 1, 2))), Some(("Rules", "4 allow, 1 ask, 2 deny".to_owned(), vec![Pause, OpenConfig])));
        let paused = RulesState { paused: true, ..state(4, 1, 2) };
        assert_eq!(drawn(Some(true), true, Some(paused.clone())), Some(("Rules paused", "Paused. Every request is shown".to_owned(), vec![Resume, OpenConfig])));
        for (broken, heading) in [
            (vec![RuleList::Global], "The global list has an error, so nothing is allowed"),
            (vec![RuleList::Profile], "This profile's list has an error, so nothing is allowed"),
            (vec![RuleList::Global, RuleList::Profile], "Both lists have an error, so nothing is allowed"),
        ] {
            assert_eq!(drawn(Some(true), true, Some(RulesState { broken, ..paused.clone() })), off(heading));
        }
        for act in RulesAct::ALL {
            assert_eq!(RulesAct::keyed(act.key()), Some(act));
        }
        assert_eq!(RulesAct::keyed("later"), None);
    }

    fn rule(list: RuleList, name: Option<&str>, decision: RuleDecision) -> RuleRef {
        RuleRef { list, number: 3, name: name.map(str::to_owned), decision }
    }

    #[test]
    fn a_ruled_call_names_its_rule() {
        let words = |list, name, decision| ruled_words(&rule(list, name, decision), "Claude");
        assert_eq!(words(RuleList::Profile, Some("cargo test"), RuleDecision::Allow), "Allowed by rule \"cargo test\"");
        assert_eq!(words(RuleList::Profile, None, RuleDecision::Deny), "Denied by rule 3 (Claude)");
        assert_eq!(words(RuleList::Global, None, RuleDecision::Deny), "Denied by rule 3 (global)");
        assert_eq!(words(RuleList::Global, Some("a\u{1b}[2J\nb"), RuleDecision::Allow), "Allowed by rule \"a[2Jb\"");
        assert_eq!(ruled_word(&rule(RuleList::Global, Some("cargo test"), RuleDecision::Allow)), "rule:allow:\"cargo test\"");
        assert_eq!(ruled_word(&rule(RuleList::Profile, None, RuleDecision::Deny)), "rule:deny:profile-3");
        assert_eq!(by_hand_word(None), "");
        assert_eq!(by_hand_word(Some(&ByHand::OwnFiles)), " by_hand=own_files");
        assert_eq!(by_hand_word(Some(&ByHand::UnknownField { name: "cwd2".into() })), " by_hand=unknown_field:\"cwd2\"");
    }

    /// Pausing asks once, and only while its row is there; the state follows
    /// the server's word, and a refusal goes to the notice line.
    #[test]
    fn a_pause_is_asked_once_and_shown_when_the_server_says_so() {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.rules_pause(RulesAct::Pause), None, "no rules");
        assert!(zone.model.set_takes_rules(Some(true), true) && !zone.model.set_takes_rules(Some(true), true));
        zone.feed(&[Event::Rules { state: Some(state(1, 0, 0)) }]);
        assert_eq!(zone.model.rules_actions(), RulesActions { pause: true, resume: false });
        assert_eq!((zone.model.rules_pause(RulesAct::Pause), zone.model.rules_pause(RulesAct::Resume)), (Some(true), None));
        assert_eq!(zone.model.rules_pause(RulesAct::OpenConfig), None);
        zone.model.sent(7, Sent::RulesPause);
        assert_eq!(zone.model.rules_pause(RulesAct::Pause), None, "asked");
        assert!(!zone.model.rules_paused());
        zone.feed(&[Event::Rules { state: Some(RulesState { paused: true, ..state(1, 0, 0) }) }]);
        assert!(zone.model.rules_paused());
        assert!(matches!(zone.model.replied(7, Ok(())), Replied::Nothing));
        assert_eq!(zone.model.rules_actions(), RulesActions { pause: false, resume: true });
        assert_eq!(zone.model.rules_line(), "--- rules rules=paused allow=1 ask=0 deny=0 paused=yes\n");
        zone.model.sent(8, Sent::RulesPause);
        let refused = zone.model.replied(8, Err(ReplyError::Failed("session 7: the session has no permission rules".into())));
        assert!(matches!(&refused, Replied::RulesRefused(text) if text == "the permission rules weren't changed: the session has no permission rules"), "{refused:?}");
        zone.feed(&[Event::Rules { state: None }]);
        assert_eq!((zone.model.rules_view(), zone.model.rules_line().as_str()), (None, "--- rules rules=none\n"));
        zone.model.set_takes_rules(Some(false), true);
        assert_eq!(zone.model.rules_line(), "--- rules rules=not-taken\n");
    }
}
