//! `Yes, and always allow in Brindle` and the rule editor it opens (OpenSpec
//! change `agents-permission-rules`, tasks 7.3 to 7.5): the row, the dialog,
//! and Save and Allow Once over a zone's fake session.

use super::*;

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::{RuleAllows, RuleSuggestion, RuleTried};

use crate::agent::transcript::{Asked, ByHand, EntryId};
use crate::rule_editor::{DOCS_URL, model};

/// Subagent `thread`'s request entry 3, as the main conversation draws it.
fn asked_by(thread: u32) -> Event {
    use crate::agent::transcript::{Ask, ThreadId};
    let [_, _, Event::Added { entry, .. }] = request(None) else { unreachable!("the third event adds the request") };
    Event::Asked(Box::new(Ask { thread: ThreadId(thread), entry: EntryId(3), request: entry, call: None }))
}

/// Brindle's option on request entry 3, as the focus line names it.
const ALWAYS: &str = "agent stop=permission:3:brindle:always-allow";

/// From the prompt to Brindle's option, last in the row (reject comes first),
/// as a press does.
fn press_always(f: &mut FakeAgents) {
    f.w.keys("tab tab tab");
    assert_eq!(f.w.focus(), ALWAYS);
    f.w.keys("enter");
}

fn request(by_hand: Option<ByHand>) -> [Event; 3] {
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind, cut: false };
    let permission = Entry::Permission {
        call: Some("call_1".into()),
        title: ASKED.into(),
        description: None,
        asks: Some(Asked { run: None, input: None, by_hand }),
        options: vec![option("allow-once", "Allow", PermissionKind::AllowOnce), option("reject-once", "Reject", PermissionKind::RejectOnce)],
        outcome: None,
    };
    [
        added(2, Entry::tool("call_1".into(), ASKED.into(), ToolKind::Execute, ToolStatus::Pending)),
        Event::Turn { state: TurnState::Blocked },
        added(3, permission),
    ]
}

/// A zone of the Fake profile, whose session's core takes rules (`takes`),
/// with request entry 3 pending.
fn pending(takes: bool, by_hand: Option<ByHand>) -> FakeAgents {
    let mut f = FakeAgents::linked(FAKE_PROFILE, PathBuf::from("/home/u/src"));
    f.w.launch_profile("Fake");
    f.zones.borrow()[0].rules.takes.set(Some(takes));
    f.feed(0, &[ready(), added(1, user("go"))]);
    f.feed(0, &request(by_hand));
    f.calls(0);
    f
}

/// The id of the try the zone of start 0 just sent, and its filter.
fn tried_with(f: &mut FakeAgents) -> (RequestId, Option<String>) {
    let request = f.zones.borrow()[0].last_request();
    let calls = f.calls(0);
    let [Call::TryRule(None, 3, when)] = calls.as_slice() else { panic!("one try: {calls:?}") };
    (request, when.clone())
}

/// The server answers try `request`.
fn answer(f: &mut FakeAgents, request: RequestId, would_allow: Option<bool>) {
    let suggestion = |allows, filter: &str| RuleSuggestion { allows, filter: filter.into() };
    let suggestions = vec![
        suggestion(RuleAllows::ThisCommand, ".command == \"cargo test\""),
        suggestion(RuleAllows::AnyArguments { words: "cargo test".into() }, "runs(\"cargo test\")"),
    ];
    f.zones.borrow_mut()[0].sink.rule_tried(request, RuleTried::Waits { suggestions, would_allow });
    f.w.settle_agents();
}

/// The dialog opened from the row, and its suggestions answered.
fn opened() -> FakeAgents {
    let mut f = pending(true, None);
    press_always(&mut f);
    let (request, when) = tried_with(&mut f);
    assert_eq!(when, None, "the suggestions");
    answer(&mut f, request, None);
    f
}

/// The dialog's lines of the dump.
fn editor(f: &mut FakeAgents) -> String {
    let dump = f.w.dump();
    dump.lines().filter(|line| line.starts_with("--- rule editor")).map(|line| format!("{line}\n")).collect()
}

fn config(f: &FakeAgents) -> String {
    std::fs::read_to_string(f.w.config_path()).unwrap()
}

/// Types `filter` into the dialog's text area, which has the focus, and
/// answers its try.
fn write(f: &mut FakeAgents, filter: &str) {
    f.w.send(filter);
    let (request, when) = tried_with(f);
    assert_eq!(when.as_deref(), Some(filter));
    answer(f, request, Some(true));
}

#[test]
fn the_option_shows_only_where_the_session_takes_rules_and_is_off_when_no_rule_could_allow() {
    let mut f = pending(false, None);
    f.w.keys("tab tab tab");
    assert_ne!(f.w.focus(), ALWAYS, "an older server");

    let mut f = pending(true, Some(ByHand::Unread));
    f.w.keys("tab tab tab");
    assert_ne!(f.w.focus(), ALWAYS, "off, it is no stop");
    assert_eq!((editor(&mut f), f.calls(0)), (String::new(), Vec::new()), "off, it does nothing");
}

#[test]
fn an_agents_option_opens_no_editor_and_brindles_answers_nothing() {
    let mut f = pending(true, None);
    f.w.keys("tab tab enter");
    assert_eq!(f.calls(0), [Call::Answer(3, Some("allow-once".into()))]);
    assert_eq!(editor(&mut f), "");

    let mut f = pending(true, None);
    press_always(&mut f);
    assert!(editor(&mut f).contains("save=off"), "{}", editor(&mut f));
    assert_eq!(f.w.focus(), "rule-editor stop=rule");
    tried_with(&mut f);
    // Cancelled, the request still waits and nothing was answered or written.
    f.w.keys("escape");
    assert_eq!((editor(&mut f), f.w.focus(), f.calls(0)), (String::new(), ALWAYS.into(), Vec::new()));
    assert_eq!(config(&f), FAKE_PROFILE);
}

#[test]
fn a_suggestion_fills_the_rule_and_the_status_says_whether_it_matches() {
    let mut f = opened();
    let shown = editor(&mut f);
    assert!(shown.contains("offer 0 \"This exact command, in this directory\""), "{shown}");
    assert!(shown.contains("offer 1 \"cargo test, with any arguments, in the session's directory\""), "{shown}");
    assert!(shown.contains(&format!("chosen=none save=off button=\"Save and Allow Once\" status={:?}", model::CHOOSE)), "{shown}");

    // Up from the rule: the link, then the suggestions.
    f.w.keys("shift-tab shift-tab");
    assert_eq!(f.w.focus(), "rule-editor stop=suggestions");
    f.w.keys("space");
    let (request, when) = tried_with(&mut f);
    assert_eq!(when.as_deref(), Some(".command == \"cargo test\""));
    answer(&mut f, request, Some(true));
    let shown = editor(&mut f);
    assert!(shown.contains(&format!("chosen=0 save=on button=\"Save and Allow Once\" status={:?}", model::MATCHES)), "{shown}");

    f.w.keys("tab tab tab");
    assert_eq!(f.w.focus(), "rule-editor stop=name");
    f.w.keys("tab");
    assert_eq!(f.w.focus(), "rule-editor stop=save-in");
    f.w.keys("tab");
    assert_eq!(f.w.focus(), "rule-editor stop=cancel");
    f.w.keys("tab");
    assert_eq!(f.w.focus(), "rule-editor stop=save");
    f.w.keys("tab");
    assert_eq!(f.w.focus(), "rule-editor stop=suggestions");
}

#[test]
fn an_invalid_rule_says_where_and_cant_be_saved() {
    let mut f = opened();
    f.w.send(".command | test(\"a\")");
    let shown = editor(&mut f);
    assert!(shown.contains("save=off") && shown.contains("error=\"`test` isn't something a rule can use (at 12).\""), "{shown}");
    assert!(f.calls(0).is_empty(), "not sent");
    f.w.keys("enter");
    assert_eq!(config(&f), FAKE_PROFILE);
    assert!(!editor(&mut f).is_empty());
}

#[test]
fn saving_writes_the_rule_and_gives_the_rules_to_the_session_before_the_answer() {
    let mut f = opened();
    write(&mut f, "runs(\"cargo test\")");
    f.w.keys("tab");
    f.w.send("tests");
    f.w.keys("enter");
    f.w.settle_agents();
    let written = config(&f);
    assert!(written.contains("[[profiles.rules]]") && written.contains("name = \"tests\""), "{written}");
    assert!(written.contains("decision = \"allow\"") && written.contains("runs(\"cargo test\")"), "{written}");
    let calls = f.calls(0);
    let [Call::Rules(_, form), Call::Answer(3, Some(option))] = calls.as_slice() else { panic!("rules, then the answer: {calls:?}") };
    assert_eq!((form.profile.rules().len(), option.as_str()), (1, "allow-once"));
    assert_eq!(editor(&mut f), "");
    // Once the agent says it was answered, its buttons and their stops go.
    let outcome = PermissionOutcome::Selected { option: "allow-once".into() };
    f.feed(0, &[Event::Answered { id: EntryId(3), outcome }, working()]);
    assert_eq!(f.w.focus(), "agent stop=prompt");
}

#[test]
fn a_write_that_fails_keeps_the_dialog_and_answers_nothing() {
    let mut f = opened();
    write(&mut f, "true");
    std::fs::write(f.w.config_path(), "[[profiles]\n").unwrap();
    f.w.keys("enter");
    let shown = editor(&mut f);
    assert!(shown.contains("--- rule editor failed \"the config file is not valid TOML"), "{shown}");
    assert!(f.calls(0).is_empty());
}

#[test]
fn a_request_answered_while_the_editor_is_open_is_saved_and_not_answered() {
    let mut f = opened();
    write(&mut f, "true");
    let outcome = PermissionOutcome::Selected { option: "reject-once".into() };
    f.feed(0, &[Event::Answered { id: EntryId(3), outcome }, working()]);
    let shown = editor(&mut f);
    assert!(shown.contains("button=\"Save\"") && shown.contains(model::NOT_WAITING), "{shown}");
    f.calls(0);
    f.w.keys("enter");
    f.w.settle_agents();
    assert!(config(&f).contains("[[profiles.rules]]"));
    assert!(f.calls(0).iter().all(|call| !matches!(call, Call::Answer(..))), "nothing is answered");
}

#[cfg(unix)]
#[test]
fn the_link_asks_for_the_rule_docs_and_keeps_what_was_typed() {
    let mut f = opened();
    let dir = crate::test_support::TempDir::new("rule-docs-link");
    let (opener, log) = super::super::recording_opener(&dir);
    super::super::use_opener(&mut f.w, opener);
    f.w.send("(");
    assert!(editor(&mut f).contains("error="));
    f.w.keys("shift-tab");
    assert_eq!(f.w.focus(), "rule-editor stop=link");
    f.w.keys("enter");
    assert_eq!(super::super::until_opened(&mut f.w, &log, 1), [DOCS_URL]);
    assert!(editor(&mut f).contains("filter=\"(\""), "{}", editor(&mut f));
    let file = DOCS_URL.rsplit_once("/blob/main/").expect("a file of the repository").1;
    assert!(Path::new(env!("CARGO_MANIFEST_DIR")).join(file).is_file(), "{file}");
}

#[test]
fn a_press_just_after_the_request_appeared_opens_nothing() {
    let mut f = pending(true, None);
    f.w.press("permission:3:brindle:always-allow");
    assert_eq!((editor(&mut f), f.calls(0)), (String::new(), Vec::new()), "the guard holds it");
}

#[test]
fn a_subagents_request_in_the_main_conversation_has_the_option() {
    let mut f = FakeAgents::linked(FAKE_PROFILE, PathBuf::from("/home/u/src"));
    f.w.launch_profile("Fake");
    f.zones.borrow()[0].rules.takes.set(Some(true));
    f.feed(0, &[ready(), added(1, user("go")), super::subagent(1), asked_by(1)]);
    f.calls(0);
    f.w.keys("tab tab tab");
    assert_eq!(f.w.focus(), "agent stop=ask:1:3:brindle:always-allow");
    f.w.keys("enter");
    let request = f.zones.borrow()[0].last_request();
    assert_eq!(f.calls(0), [Call::TryRule(Some(1), 3, None)]);
    answer(&mut f, request, None);
    f.w.send("true");
    f.calls(0);
    f.w.keys("enter");
    f.w.settle_agents();
    let calls = f.calls(0);
    assert!(matches!(calls.last(), Some(Call::AnswerIn(1, 3, Some(option))) if option == "allow-once"), "{calls:?}");
}

#[test]
fn the_editor_reads_as_a_dialog_of_named_controls() {
    use brindle_ui::a11y::Role;
    let mut f = opened();
    let tree = f.w.tree();
    let dialog = tree.find(Role::Dialog, "Always allow in Brindle");
    let within = tree.descendants_of(dialog);
    let named = |role: Role| -> Vec<&str> { within.iter().filter(|node| node.is(role)).map(|node| node.name()).collect() };
    assert_eq!(named(Role::RadioGroup), ["Allow"]);
    assert_eq!(named(Role::RadioButton).len(), 2);
    assert_eq!(named(Role::MultilineTextInput), ["Rule"]);
    assert_eq!(named(Role::TextInput), ["Name"]);
    assert_eq!(named(Role::ComboBox), ["Save in"]);
    let buttons = named(Role::Button);
    for name in [crate::rule_editor::DOCS_LINK, "Cancel", "Save and Allow Once"] {
        assert!(buttons.contains(&name) || named(Role::Link).contains(&name), "{name}: {buttons:?}");
    }
}

/// An agent that asks to run `cargo test` twice in one turn.
fn asks_twice() -> Vec<String> {
    let asks = |id: &str| {
        format!(
            r#"send {{"jsonrpc":"2.0","id":"{id}","method":"session/request_permission","params":{{"sessionId":"s1","toolCall":{{"toolCallId":"call-{id}","title":"cargo test","kind":"execute","rawInput":{{"command":"cargo test"}}}},"options":[{{"optionId":"allow-once","name":"Allow","kind":"allow_once"}},{{"optionId":"reject-once","name":"Reject","kind":"reject_once"}}]}}}}"#
        )
    };
    let mut steps = super::ready_steps(None, "{}");
    steps.extend(["expect session/prompt".into(), asks("one"), r#"expect-response "one""#.into(), asks("two"), r#"expect-response "two""#.into()]);
    steps.push("expect session/cancel".into());
    steps
}

/// Task 7.5 over a real core: the rule is in the file, the request is
/// allowed, and the next one is decided by the rule.
#[test]
fn saving_a_rule_allows_the_request_and_decides_the_next_one() {
    let Some(mut f) = RealAgents::new("rule-editor", FAKE_PROFILE, &asks_twice()) else { return };
    f.w.launch_profile("Fake");
    f.until_ready();
    f.w.send("go");
    f.w.keys("enter");
    f.until("a pending request", |w| w.dump().contains("outcome=pending"));
    f.until("its row's option", |w| {
        w.keys("tab");
        w.focus().ends_with(":brindle:always-allow")
    });
    f.w.keys("enter");
    f.until("the suggestions", |w| w.dump().contains("--- rule editor offer 0 \"This exact command"));
    f.w.keys("shift-tab shift-tab space");
    f.until("the server's answer", |w| w.dump().contains(model::MATCHES));
    f.w.keys("tab tab enter");
    f.until("both allowed", |w| {
        let dump = w.dump();
        dump.contains("outcome=selected:allow-once") && dump.contains("outcome=rule:allow")
    });
    let written = std::fs::read_to_string(f.w.config_path()).unwrap();
    assert!(written.contains("[[profiles.rules]]") && written.contains("cargo test"), "{written}");
    f.stop();
}
