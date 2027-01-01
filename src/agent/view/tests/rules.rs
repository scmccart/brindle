//! The user's permission rules in the conversation (OpenSpec change
//! `agents-permission-rules`, tasks 6.1 and 6.2): what a call that one decided
//! says, and the `Rules` button with its menu.

use brindle_ui::{DropdownMenu, FooterItem, FooterMark};

use super::*;
use crate::agent::transcript::{AllowedParts, RuleDecision, RuleList, RuleRef, RuledBy, RulesState};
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
            BlockBody::Tool { ruled, .. } => ruled.as_ref().map(ToString::to_string),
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

/// Rules of these names that allowed the parts of one command, or the one.
fn allowed_by(names: &[&str]) -> PermissionOutcome {
    let rule = |(at, name): (usize, &&str)| RuleRef {
        list: RuleList::Global,
        number: at as u32 + 1,
        name: Some((*name).to_owned()),
        decision: RuleDecision::Allow,
    };
    let mut rules: Vec<RuleRef> = names.iter().enumerate().map(rule).collect();
    let by = match rules.len() {
        1 => RuledBy::One(rules.remove(0)),
        _ => RuledBy::Parts(AllowedParts::new(rules).expect("rules that allow")),
    };
    PermissionOutcome::Ruled { option: "allow-once".into(), by }
}

/// A zone `width` pixels wide whose one call, titled `title`, ended with
/// `exit 0`. Rules of `names` allowed it, or nobody asked when there are none.
fn ended_call(width: f32, title: &str, names: &[&str]) -> Fixture {
    use crate::agent::transcript::{Exit, Output, ToolItem, ToolKind, ToolStatus};
    let mut call = Entry::tool("call_1".into(), title.into(), ToolKind::Execute, ToolStatus::Completed);
    let Entry::Tool { content, .. } = &mut call else { unreachable!() };
    let exit = Some(Exit::Code { code: 0 });
    content.push(ToolItem::Output(Output { command: Some(title.into()), text: "ok\n".into(), exit, ..Output::default() }));
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(width), px(900.)));
    f.feed(&[ready(), added(1, user("go")), working(), added(2, call)]);
    if !names.is_empty() {
        let Entry::Permission { call, title, description, asks, options, .. } = permission() else { unreachable!() };
        f.feed(&[added(3, Entry::Permission { call, title, description, asks, options, outcome: Some(allowed_by(names)) })]);
    }
    f.feed(&[ended(StopReason::EndTurn)]);
    f
}

/// Five names of 80 characters, one of them with nowhere to break.
fn long_names() -> Vec<String> {
    (0..5).map(|n| if n == 2 { "x".repeat(80) } else { format!("{n}{}", " cargo test".repeat(8)).chars().take(80).collect() }).collect()
}

/// `words` are whole in the lines drawn at `below`, which are as high as
/// `title`: enough of them, in the test window's font, whose every glyph is
/// 0.6 em wide, at 0.875 rem. The title stands a rem and a half in, after the
/// icon and its gap, and the words with it.
fn all_drawn(words: &str, below: gpui::Bounds<Pixels>, title: gpui::Bounds<Pixels>) -> bool {
    let inset = title.left() - below.left();
    let glyph = inset / 1.5 * 0.875 * 0.6;
    let needed = (glyph * words.chars().count() as f32 / (below.size.width - inset)).ceil();
    (below.size.height / title.size.height).round() >= needed
}

/// "A wide zone" and "A narrow zone" (`agents-rules-joined-commands` 6.2,
/// G50): with one rule and with five, the words stand below the call's title
/// from its left edge, whole and within the zone, and the title's line is
/// what it is for a call that no rule decided.
#[test]
fn a_rules_words_stand_below_the_title_at_every_width() {
    let long = "cargo test --workspace --locked -- --include-ignored && git status --short && git log --oneline -20 && \
        cargo clippy --workspace --all-targets -- -D warnings && cargo doc --workspace --no-deps";
    let names = long_names();
    let five: Vec<&str> = names.iter().map(String::as_str).collect();
    for width in [1200., 300.] {
        for title in ["cargo test", long] {
            let parts = |f: &mut Fixture| {
                ["trace-title", "trace-description", "trace-sheet-chevron", "trace-line"]
                    .map(|part| f.cx.debug_bounds(part).unwrap_or_else(|| panic!("{part} at {width}")))
            };
            let mut plain = ended_call(width, title, &[]);
            let [plain_title, plain_exit, plain_chevron, plain_line] = parts(&mut plain);
            assert!(plain.cx.debug_bounds("trace-below").is_none(), "no rule, no words");
            assert!(plain_chevron.right() <= px(width));
            for (names, lines) in [(&["tests"][..], Some(1.)), (&five[..], None)] {
                let mut f = ended_call(width, title, names);
                let [name, exit, chevron, line] = parts(&mut f);
                let below = f.cx.debug_bounds("trace-below").expect("the rules");
                let at = format!("{} rules at {width} under {title:?}", names.len());
                // The first line is the one that it was.
                let offset = name.origin - plain_title.origin;
                assert_eq!((name.size, exit.size, chevron.size), (plain_title.size, plain_exit.size, plain_chevron.size), "{at}");
                assert_eq!((exit.origin - plain_exit.origin, chevron.origin - plain_chevron.origin), (offset, offset), "{at}");
                assert!(line.size.height > plain_line.size.height, "{at}");
                // The words are under it, from its left edge, in the zone.
                assert!(below.top() >= name.bottom() && below.top() >= exit.bottom(), "{at}: {below:?}");
                // The chevron is a rem wide, as the icon is.
                assert_eq!(below.left() + chevron.size.width * 1.5, name.left(), "{at}");
                assert!(below.right() <= px(width) && line.right() <= px(width), "{at}: {below:?}");
                let words = ruled_words_of(&mut f);
                assert!(names.iter().all(|name| words.contains(name)), "{words}");
                assert!(all_drawn(&words, below, name),"{at}: {below:?} for {} characters", words.len());
                if let Some(lines) = lines {
                    assert_eq!((below.size.height / name.size.height).round(), lines, "{at}");
                }
            }
        }
    }
}

/// The words of the rules in the conversation's one line that has some.
fn ruled_words_of(f: &mut Fixture) -> String {
    f.zone.agent.read_with(f.cx, |agent, _| {
        let words = |block: &Block| match &block.body {
            BlockBody::Tool { ruled, .. } | BlockBody::Permission { ruled, .. } => ruled.as_ref().map(ToString::to_string),
            _ => None,
        };
        agent.model().blocks().iter().find_map(words).expect("a line with rules")
    })
}

/// A request that rules allowed and whose call isn't held says so in the same
/// way: Confirmation's accepted label, below its title and within the zone.
#[test]
fn an_accepted_requests_rules_wrap_below_its_title() {
    let names = long_names();
    let five: Vec<&str> = names.iter().map(String::as_str).collect();
    for width in [1200., 300.] {
        for names in [&["tests"][..], &five[..]] {
            let Entry::Permission { title, description, asks, options, .. } = permission() else { unreachable!() };
            let request = Entry::Permission { call: None, title, description, asks, options, outcome: Some(allowed_by(names)) };
            let mut f = Fixture::new();
            f.cx.simulate_resize(gpui::size(px(width), px(900.)));
            f.feed(&[ready(), added(1, user("go")), working(), added(2, request), ended(StopReason::EndTurn)]);
            let title = f.cx.debug_bounds("trace-title").expect("the request's title");
            let below = f.cx.debug_bounds("trace-below").expect("its rules");
            assert!(f.cx.debug_bounds("trace-description").is_none(), "nothing beside the title");
            assert!(below.top() >= title.bottom() && below.right() <= px(width), "{width}: {below:?} under {title:?}");
            let words = ruled_words_of(&mut f);
            assert!(names.iter().all(|name| words.contains(name)), "{words}");
            assert!(all_drawn(&words, below, title),"{width}: {below:?}");
        }
    }
}

/// "Asked again": what a person, or nobody, answered later stands beside the
/// title as any answer does, and the rule stays below it.
#[test]
fn a_later_answer_stands_beside_the_title_and_the_rule_below_it() {
    let mut f = ended_call(1200., "cargo test", &["tests"]);
    let Entry::Permission { call, title, description, asks, options, .. } = permission() else { unreachable!() };
    let before = f.cx.debug_bounds("trace-description").expect("exit 0").size.width;
    let outcome = Some(PermissionOutcome::Cancelled);
    f.feed(&[added(4, Entry::Permission { call, title, description, asks, options, outcome })]);
    let beside = f.cx.debug_bounds("trace-description").expect("Cancelled, then exit 0");
    assert!(beside.size.width > before, "{beside:?}");
    let below = f.cx.debug_bounds("trace-below").expect("the rule");
    assert!(below.top() >= beside.bottom());
}
