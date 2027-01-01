//! The user's permission rules beside the session's options (OpenSpec change
//! `agents-permission-rules`, design decision 10): what the `Rules` button and
//! its menu show, what the command palette lists, what each does, and what a
//! call that a rule decided says.
//!
//! The state is the server's, never what the config has or what was pressed:
//! it says paused only once the server has paused them.

use gpui::SharedString;

use crate::agent::transcript::{ByHand, EntryId, PermissionKind, RuleDecision, RuleList, RuleRef, RuledBy, RulesState, ThreadId};

use super::asks::AskRow;
use super::list::blocks::BlockBody;
use super::{ChatModel, Sent, Which};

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

/// What a call says of the `answers` that rules gave its requests, oldest
/// first: `Allowed by rule "cargo test"`, or with several rules for one
/// command `Allowed by rules "a", "b", and 3 (global)`. A rule without a name
/// goes by its number and its list's name, which for the profile's is
/// `profile`. Every rule is named, once, in the order of the command's parts
/// (OpenSpec change `agents-rules-joined-commands`, decision 10). `None` for
/// no answer.
///
/// The words are Brindle's, and a rule's name the user's, without what a line
/// can't show: nothing of the agent's is in them.
pub fn ruled_words(answers: &[&RuledBy], profile: &str) -> Option<String> {
    let mut said: Vec<(RuleDecision, String)> = Vec::new();
    let mut phrases: Vec<String> = Vec::new();
    for by in answers {
        let decision = by.decision();
        let before = said.len();
        for rule in by.rules() {
            let called = (decision, called(rule, profile));
            if !said.contains(&called) {
                said.push(called);
            }
        }
        let new: Vec<&str> = said[before..].iter().map(|(_, called)| called.as_str()).collect();
        let done = match decision {
            RuleDecision::Allow => "Allowed",
            RuleDecision::Deny => "Denied",
        };
        match new.as_slice() {
            [] => {}
            [one] => phrases.push(format!("{done} by rule {one}")),
            [one, two] => phrases.push(format!("{done} by rules {one} and {two}")),
            [first @ .., last] => phrases.push(format!("{done} by rules {}, and {last}", first.join(", "))),
        }
    }
    (!phrases.is_empty()).then(|| phrases.join(" \u{b7} "))
}

/// A rule by its name, or its number and its list.
fn called(rule: &RuleRef, profile: &str) -> String {
    let shown = |text: &str| text.chars().filter(|c| !c.is_control()).collect::<String>();
    match (&rule.name, rule.list) {
        (Some(name), _) => format!("\"{}\"", shown(name)),
        (None, RuleList::Global) => format!("{} (global)", rule.number),
        (None, RuleList::Profile) => format!("{} ({})", rule.number, shown(profile)),
    }
}

/// The dump's word for an answer of rules: `rule:allow:NAME`, by its number and
/// its list without one, and with a comma between those of several.
pub fn ruled_word(by: &RuledBy) -> String {
    let decision = match by.decision() {
        RuleDecision::Allow => "allow",
        RuleDecision::Deny => "deny",
    };
    let called = |rule: &RuleRef| match (&rule.name, rule.list) {
        (Some(name), _) => format!("{name:?}"),
        (None, RuleList::Global) => format!("global-{}", rule.number),
        (None, RuleList::Profile) => format!("profile-{}", rule.number),
    };
    format!("rule:{decision}:{}", by.rules().iter().map(called).collect::<Vec<_>>().join(","))
}

/// The dump's ` by_hand=…` for a request that no rule may allow.
pub fn by_hand_word(by_hand: Option<&ByHand>) -> String {
    match by_hand {
        None => String::new(),
        Some(ByHand::UnknownField { name }) => format!(" by_hand=unknown_field:{name:?}"),
        Some(why) => format!(" by_hand={}", why.name()),
    }
}

/// The label of a pending request's option that opens the rule editor
/// (decision 11). It is Brindle's own option, never the agent's.
pub const ALWAYS_ALLOW: &str = "Yes, and always allow in Brindle";

/// Brindle's own option on a pending request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlwaysAllow {
    /// Its action's key, which none of the agent's options has: what tells a
    /// press on it from one on an option.
    pub key: String,
    /// Why it is off, when no rule could allow the request.
    pub off: Option<String>,
}

/// Brindle's option for a pending request with the agent's options `ids`, on
/// a session whose server takes rules (`takes`); none for an older server.
pub fn always_allow<'a>(takes: Option<bool>, by_hand: Option<&ByHand>, ids: impl Iterator<Item = &'a str> + Clone) -> Option<AlwaysAllow> {
    if takes != Some(true) {
        return None;
    }
    let mut key = String::from("brindle:always-allow");
    while ids.clone().any(|id| id == key) {
        key.push('+');
    }
    Some(AlwaysAllow { key, off: by_hand.map(off_words) })
}

/// Why [`ALWAYS_ALLOW`] is off, as the row says it on a line above the
/// buttons.
fn off_words(why: &ByHand) -> String {
    let why = match why {
        ByHand::Unread => "Brindle can't read all of this request".to_owned(),
        ByHand::AskedAgain => "the agent asked about this call before".to_owned(),
        ByHand::TooLarge => "this request is too large for a rule".to_owned(),
        ByHand::MoreThanOne => "this request asks for more than one thing".to_owned(),
        ByHand::UnknownField { name } => format!("this request has a field that Brindle doesn't know, `{name}`"),
        ByHand::Paths => "Brindle can't tell which files this request names".to_owned(),
        ByHand::Plan => "only a person approves a plan".to_owned(),
        ByHand::OwnFiles => "this request may reach Brindle's own files".to_owned(),
        ByHand::Options => "the agent offers no one way to allow this once".to_owned(),
        ByHand::NothingToSuggest => "Brindle has no rule to suggest for this".to_owned(),
        ByHand::Unknown => "the server says that no rule can allow this".to_owned(),
    };
    format!("Always allow is off: {why}.")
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

    /// Whether the session's core takes permission rules, so that a pending
    /// request offers Brindle's option.
    pub fn takes_rules(&self) -> Option<bool> {
        self.takes_rules.0
    }

    /// Brindle's own option on the permission request that `body` draws, while
    /// it waits.
    pub fn always_allow_of(&self, body: &BlockBody) -> Option<AlwaysAllow> {
        let BlockBody::Permission { outcome: None, options, by_hand, .. } = body else { return None };
        always_allow(self.takes_rules(), by_hand.as_deref(), options.iter().map(|option| option.id.as_ref()))
    }

    /// The buttons that are focus stops of the request that `body` draws and
    /// whose options are `ids`: the agent's, then Brindle's while it is on.
    fn with_always_allow(&self, body: Option<&BlockBody>, mut ids: Vec<SharedString>) -> Vec<SharedString> {
        let always = body.and_then(|body| self.always_allow_of(body)).filter(|always| always.off.is_none());
        ids.extend(always.map(|always| SharedString::from(always.key)));
        ids
    }

    /// The buttons of each pending request of the conversation shown, as
    /// [`ChatModel::shown_pending_permissions`] has them, with Brindle's.
    pub fn shown_permission_buttons(&self) -> Vec<(EntryId, Vec<SharedString>)> {
        let blocks = self.blocks_of(self.shown_which());
        let drawn = |entry| self.permission_block(entry).and_then(|ix| blocks.get(ix)).map(|block| &block.body);
        let pending = self.shown_pending_permissions().into_iter();
        pending.map(|(entry, ids)| (entry, self.with_always_allow(drawn(entry), ids))).collect()
    }

    /// The buttons of the subagents' requests that the main conversation
    /// draws, in the order they are drawn.
    pub fn ask_buttons(&self) -> Vec<(ThreadId, EntryId, SharedString)> {
        let of = |row: &AskRow| {
            let BlockBody::Permission { options, .. } = &row.block.body else { return Vec::new() };
            let ids = options.iter().map(|option| option.id.clone()).collect();
            self.with_always_allow(Some(&row.block.body), ids).into_iter().map(|id| (row.thread, row.entry, id)).collect::<Vec<_>>()
        };
        self.ask_rows().iter().flat_map(of).collect()
    }

    /// The `allow_once` option of pending request `entry`, of subagent
    /// `thread` or of the main conversation; `None` once it no longer waits.
    pub fn allow_once_of(&self, thread: Option<ThreadId>, entry: EntryId) -> Option<String> {
        let BlockBody::Permission { outcome: None, options, .. } = self.request_body(thread, entry)? else { return None };
        let once = options.iter().find(|option| option.kind == PermissionKind::AllowOnce)?;
        Some(once.id.to_string())
    }

    /// The command of that request, or its file's path, while it waits.
    pub fn request_subject(&self, thread: Option<ThreadId>, entry: EntryId) -> Option<std::sync::Arc<String>> {
        let BlockBody::Permission { outcome: None, subject, .. } = self.request_body(thread, entry)? else { return None };
        subject.clone()
    }

    fn request_body(&self, thread: Option<ThreadId>, entry: EntryId) -> Option<&BlockBody> {
        Some(match thread {
            None => &self.blocks_of(Which::Main).get(self.list.permission_block(entry)?)?.body,
            Some(thread) => &self.ask_rows().iter().find(|row| (row.thread, row.entry) == (thread, entry))?.block.body,
        })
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
    use crate::agent::transcript::{AllowedParts, Event};

    #[test]
    fn brindles_option_needs_a_server_that_takes_rules_and_a_key_of_its_own() {
        let ids = ["allow-once", "brindle:always-allow"];
        for takes in [None, Some(false)] {
            assert_eq!(always_allow(takes, None, ids.into_iter()), None);
        }
        let shown = always_allow(Some(true), None, ids.into_iter()).unwrap();
        assert_eq!((shown.key.as_str(), shown.off), ("brindle:always-allow+", None));
    }

    #[test]
    fn brindles_option_is_off_with_each_reason_beside_it() {
        let reasons = [
            (ByHand::Unread, "Brindle can't read all of this request"),
            (ByHand::AskedAgain, "the agent asked about this call before"),
            (ByHand::TooLarge, "this request is too large for a rule"),
            (ByHand::MoreThanOne, "this request asks for more than one thing"),
            (ByHand::UnknownField { name: "sudo".into() }, "this request has a field that Brindle doesn't know, `sudo`"),
            (ByHand::Paths, "Brindle can't tell which files this request names"),
            (ByHand::Plan, "only a person approves a plan"),
            (ByHand::OwnFiles, "this request may reach Brindle's own files"),
            (ByHand::Options, "the agent offers no one way to allow this once"),
            (ByHand::NothingToSuggest, "Brindle has no rule to suggest for this"),
            (ByHand::Unknown, "the server says that no rule can allow this"),
        ];
        for (by_hand, why) in reasons {
            let off = always_allow(Some(true), Some(&by_hand), std::iter::empty()).unwrap().off;
            assert_eq!(off, Some(format!("Always allow is off: {why}.")), "{by_hand:?}");
        }
    }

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
        let words = |list, name, decision| ruled_words(&[&RuledBy::One(rule(list, name, decision))], "Claude").expect("words");
        assert_eq!(words(RuleList::Profile, Some("cargo test"), RuleDecision::Allow), "Allowed by rule \"cargo test\"");
        assert_eq!(words(RuleList::Profile, None, RuleDecision::Deny), "Denied by rule 3 (Claude)");
        assert_eq!(words(RuleList::Global, None, RuleDecision::Deny), "Denied by rule 3 (global)");
        assert_eq!(words(RuleList::Global, Some("a\u{1b}[2J\nb"), RuleDecision::Allow), "Allowed by rule \"a[2Jb\"");
        let word = |list, name, decision| ruled_word(&RuledBy::One(rule(list, name, decision)));
        assert_eq!(word(RuleList::Global, Some("cargo test"), RuleDecision::Allow), "rule:allow:\"cargo test\"");
        assert_eq!(word(RuleList::Profile, None, RuleDecision::Deny), "rule:deny:profile-3");
        let rules = vec![rule(RuleList::Global, Some("tests"), RuleDecision::Allow), rule(RuleList::Profile, None, RuleDecision::Allow)];
        let parts = RuledBy::Parts(AllowedParts::new(rules).expect("rules that allow"));
        assert_eq!(ruled_word(&parts), "rule:allow:\"tests\",profile-3");
        assert_eq!(by_hand_word(None), "");
        assert_eq!(by_hand_word(Some(&ByHand::OwnFiles)), " by_hand=own_files");
        assert_eq!(by_hand_word(Some(&ByHand::UnknownField { name: "cwd2".into() })), " by_hand=unknown_field:\"cwd2\"");
    }

    /// `agents-rules-joined-commands` 6.1: every rule is named, once, however
    /// many there are and however often the call was asked about.
    #[test]
    fn a_call_names_every_rule_once() {
        use RuleDecision::{Allow, Deny};
        let numbered = |number, name: Option<&str>, decision| RuleRef { number, ..rule(RuleList::Global, name, decision) };
        let parts = |names: &[(u32, Option<&str>)]| {
            let rules = names.iter().map(|(number, name)| numbered(*number, *name, Allow)).collect();
            RuledBy::Parts(AllowedParts::new(rules).expect("rules that allow"))
        };
        let one = |number, name, decision| RuledBy::One(numbered(number, name, decision));
        let words = |answers: &[RuledBy]| ruled_words(&answers.iter().collect::<Vec<_>>(), "Claude");
        let (tests, reads) = ((1, Some("tests")), (2, Some("git reads")));
        for (answers, said) in [
            (vec![parts(&[tests, reads])], "Allowed by rules \"tests\" and \"git reads\""),
            (vec![parts(&[reads, tests])], "Allowed by rules \"git reads\" and \"tests\""),
            (vec![parts(&[tests, reads, (3, None)])], "Allowed by rules \"tests\", \"git reads\", and 3 (global)"),
            (
                vec![parts(&[(1, Some("a")), (2, Some("b")), (3, Some("c")), (4, Some("d")), (5, None)])],
                "Allowed by rules \"a\", \"b\", \"c\", \"d\", and 5 (global)",
            ),
            // The same rule for a second request of the call.
            (vec![one(1, Some("tests"), Allow), one(1, Some("tests"), Allow)], "Allowed by rule \"tests\""),
            (vec![one(1, Some("tests"), Allow), parts(&[tests, reads])], "Allowed by rule \"tests\" \u{b7} Allowed by rule \"git reads\""),
            (vec![parts(&[tests, reads]), one(3, None, Deny)], "Allowed by rules \"tests\" and \"git reads\" \u{b7} Denied by rule 3 (global)"),
            // Two rules of one name can't be told apart by it.
            (vec![parts(&[tests, (2, Some("tests"))])], "Allowed by rule \"tests\""),
        ] {
            assert_eq!(words(&answers).as_deref(), Some(said));
        }
        assert_eq!(words(&[]), None);
        // As many as there can be.
        let most = parts(&(1..=32).map(|number| (number, None)).collect::<Vec<_>>());
        let said = words(&[most]).expect("words");
        assert!((1..=32).all(|number| said.contains(&format!("{number} (global)"))), "{said}");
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
