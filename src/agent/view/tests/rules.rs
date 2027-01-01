//! The user's permission rules in the conversation (OpenSpec change
//! `agents-permission-rules`, tasks 6.1 and 6.2): what a call that one decided
//! says, and the `Rules` button with its menu.

use brindle_ui::{DropdownMenu, FooterItem, FooterMark};

use super::*;
use crate::agent::transcript::{RuleDecision, RuleList, RuleRef, RuledBy, RulesState};
use crate::agent::view::RULES_ITEM;

fn state(paused: bool, broken: &[RuleList]) -> Event {
    Event::Rules { state: Some(RulesState { allow: 4, ask: 1, deny: 2, paused, broken: broken.to_vec() }) }
}

impl Fixture {
    /// A ready zone with one option, whose core takes rules and has some.
    fn with_rules() -> Self {
        let mut f = Self::new();
        f.zone.rules.takes.set(Some(true));
        f.feed(&[ready(), model_options(), state(false, &[])]);
        // What it gave its session is the window's tests'.
        f.calls();
        f
    }

    /// The prompt input's last footer item, when it is the button.
    fn rules_item(&mut self) -> Option<(FooterMark, String, String)> {
        let footer = self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).footer().to_vec());
        match footer.last() {
            Some(FooterItem::Status { key, label, name, mark, .. }) => {
                assert_eq!(key.as_ref(), RULES_ITEM);
                Some((*mark, label.to_string(), name.to_string()))
            }
            Some(FooterItem::Select { .. } | FooterItem::OnOff { .. }) | None => None,
        }
    }

    /// Presses the button, giving its menu's heading and rows.
    fn open_rules(&mut self) -> (String, Vec<String>) {
        let button = self.cx.debug_bounds("prompt-footer-1").expect("the button, after the option");
        self.cx.simulate_click(button.center(), Modifiers::none());
        self.settle();
        let menu: Entity<DropdownMenu> =
            self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).footer_menu(RULES_ITEM).cloned()).expect("its menu");
        assert!(menu.read_with(self.cx, |menu, _| menu.is_open()));
        let entries = menu.read_with(self.cx, |menu, _| menu.entries().to_vec());
        let MenuEntry::Label(heading) = &entries[0] else { panic!("{entries:?}") };
        (heading.to_string(), entries.iter().filter_map(MenuEntry::item).map(|item| item.label.to_string()).collect())
    }
}

/// The button's mark, words, and menu in each state, and none with no rules.
#[test]
fn the_rules_button_shows_the_servers_state() {
    let mut f = Fixture::new();
    f.zone.rules.takes.set(Some(true));
    f.feed(&[ready(), model_options()]);
    assert_eq!(f.rules_item(), None, "no rules");

    let mut f = Fixture::with_rules();
    let entries = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().len());
    assert_eq!(f.rules_item(), Some((FooterMark::On, "Rules".into(), "Permission rules, active".into())));
    assert!(f.cx.debug_bounds("button-dot").is_some());
    assert_eq!(f.open_rules(), ("4 allow, 1 ask, 2 deny".into(), vec!["Pause Rules".into(), "Open Config".into()]));
    f.cx.simulate_keystrokes("escape");

    f.feed(&[state(true, &[])]);
    assert_eq!(f.rules_item(), Some((FooterMark::Off, "Rules paused".into(), "Permission rules, paused".into())));
    assert!(f.cx.debug_bounds("button-dot").is_none());
    assert_eq!(f.open_rules(), ("Paused. Every request is shown".into(), vec!["Resume Rules".into(), "Open Config".into()]));
    f.cx.simulate_keystrokes("escape");

    f.feed(&[state(false, &[RuleList::Global])]);
    assert_eq!(f.rules_item(), Some((FooterMark::Off, "Rules off".into(), "Permission rules, off".into())));
    assert_eq!(f.open_rules(), ("The global list has an error, so nothing is allowed".into(), vec!["Open Config".into()]));
    f.cx.simulate_keystrokes("escape");

    f.feed(&[Event::Rules { state: None }]);
    assert_eq!(f.rules_item(), None, "they went");
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().len()), entries, "no message");
    assert!(f.calls().is_empty());
}

/// Pausing and resuming ask the server once each, and the button follows its
/// word; a second press before it asks nothing.
#[test]
fn pausing_and_resuming_ask_the_server_and_wait_for_its_word() {
    let mut f = Fixture::with_rules();
    for _ in 0..2 {
        f.open_rules();
        f.cx.simulate_keystrokes("down enter");
        f.settle();
    }
    assert_eq!(f.calls(), [Call::PauseRules(true)]);
    assert_eq!(f.rules_item().map(|(_, label, _)| label).as_deref(), Some("Rules"), "as the server last said");
    let request = f.zone.last_request();
    f.zone.sink.reply(request, Ok(()));
    f.feed(&[state(true, &[])]);
    assert_eq!(f.rules_item().map(|(_, label, _)| label).as_deref(), Some("Rules paused"));
    f.open_rules();
    f.cx.simulate_keystrokes("down enter");
    f.settle();
    assert_eq!(f.calls(), [Call::PauseRules(false)]);
}

/// Open Config is the window's to do, and asks the server nothing.
#[test]
fn open_config_asks_the_window() {
    let mut f = Fixture::with_rules();
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let (agent, heard) = (f.zone.agent.clone(), asked.clone());
    let _watch = f.cx.update(|_, cx| {
        cx.subscribe(&agent, move |_, ask: &AgentAsk, _| {
            if matches!(ask, AgentAsk::OpenConfig) {
                heard.set(heard.get() + 1);
            }
        })
    });
    f.open_rules();
    f.cx.simulate_keystrokes("down down enter");
    f.settle();
    assert_eq!((asked.get(), f.calls()), (1, Vec::new()));
}

/// "Allowed by a rule" and "Denied by a rule": the call's line names the rule
/// in place of an option, no request is drawn, and the zone isn't waiting; a
/// request whose call isn't held says it on a line of its own, without
/// buttons.
#[test]
fn a_call_a_rule_decided_names_the_rule_and_asks_nothing() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    use brindle_term_core::status::State;
    let ruled = |call: Option<&str>, name: Option<&str>, decision| {
        let Entry::Permission { title, description, asks, options, .. } = permission() else { unreachable!() };
        let rule = RuleRef { list: RuleList::Global, number: 2, name: name.map(str::to_owned), decision };
        let outcome = Some(PermissionOutcome::Ruled { option: "allow-once".into(), by: RuledBy::One(rule) });
        Entry::Permission { call: call.map(str::to_owned), title, description, asks, options, outcome }
    };
    let mut f = Fixture::new();
    let run = |call: &str, status| Entry::tool(call.into(), "cargo test".into(), ToolKind::Execute, status);
    f.feed(&[ready(), added(1, user("go")), working()]);
    f.feed(&[
        added(2, run("call_a", ToolStatus::InProgress)),
        added(3, ruled(Some("call_a"), Some("tests"), RuleDecision::Allow)),
        added(4, run("call_b", ToolStatus::Failed)),
        added(5, ruled(Some("call_b"), None, RuleDecision::Deny)),
        added(6, ruled(None, None, RuleDecision::Deny)),
    ]);
    let answers: Vec<String> = f.zone.agent.read_with(f.cx, |agent, _| {
        let answer = |block: &Block| match &block.body {
            BlockBody::Tool { answer, .. } => answer.as_ref().map(ToString::to_string),
            BlockBody::Permission { ruled, .. } => ruled.as_ref().map(|words| format!("own: {words}")),
            _ => None,
        };
        agent.model().blocks().iter().filter_map(answer).collect()
    });
    assert_eq!(answers, ["Allowed by rule \"tests\"", "Denied by rule 2 (global)", "own: Denied by rule 2 (global)"]);
    assert!(f.cx.debug_bounds("confirmation-button-0").is_none(), "no buttons");
    let (pending, status) =
        f.zone.agent.read_with(f.cx, |agent, _| (agent.model().pending_permissions(), agent.model().shown_status()));
    assert!(pending.is_empty(), "no request waits: {pending:?}");
    assert_eq!(status, Some(State::Working), "the zone isn't marked as waiting");
    // Drawn, once the turn's steps are open.
    f.feed(&[added(7, crate::agent::test_support::agent("done")), ended(StopReason::EndTurn)]);
    f.focus_prompt();
    f.cx.dispatch_action(crate::actions::ToggleAgentSteps);
    f.settle();
    assert!(f.cx.debug_bounds("step-inset").is_some());
}
