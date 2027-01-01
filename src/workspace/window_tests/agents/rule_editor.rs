//! `Yes, and always allow in Brindle` and the rule editor it opens (OpenSpec
//! change `agents-permission-rules`, tasks 7.3 to 7.5): the row, the dialog,
//! and Save and Allow Once over a zone's fake session.

use super::*;

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::{RuleAllows, RuleSuggestion, RuleTried};

use crate::agent::model::Shown;
use crate::agent::transcript::{AskedCommand, AskedRun, Asked, ByHand, EntryId, ThreadId};
use crate::rule_editor::model;
use crate::server::agent::ReplyError;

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
    request_asking(Asked { run: None, input: None, by_hand })
}

/// [`request`], asking what `asks` says.
fn request_asking(asks: Asked) -> [Event; 3] {
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind, cut: false };
    let permission = Entry::Permission {
        call: Some("call_1".into()),
        title: ASKED.into(),
        description: None,
        asks: Some(asks),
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
    f.zones.borrow_mut()[0].sink.rule_tried(request, RuleTried::Waits { suggestions, would_allow, command: None });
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
    f.w.keys("tab enter");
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
    f.w.keys("tab enter");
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
    f.w.keys("tab enter");
    f.w.settle_agents();
    assert!(config(&f).contains("[[profiles.rules]]"));
    assert!(f.calls(0).iter().all(|call| !matches!(call, Call::Answer(..))), "nothing is answered");
}

#[cfg(unix)]
#[test]
fn the_link_asks_for_the_rule_docs_and_keeps_what_was_typed() {
    use crate::rule_editor::DOCS_URL;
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
    f.w.keys("tab enter");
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
    // Past the rule to its name, which the request's command filled.
    f.w.keys("tab tab tab enter");
    f.until("both allowed", |w| {
        let dump = w.dump();
        dump.contains("outcome=selected:allow-once") && dump.contains("outcome=rule:allow")
    });
    let written = std::fs::read_to_string(f.w.config_path()).unwrap();
    assert!(written.contains("[[profiles.rules]]") && written.contains("name = \"cargo test\""), "{written}");
    f.stop();
}

/// Past the half second in which a press on a request that just came does
/// nothing.
fn past_the_guard(f: &mut FakeAgents) {
    f.w.cx.executor().advance_clock(std::time::Duration::from_millis(700));
}

/// Whether the window's last frame drew `part` of brindle-ui's. The texts of
/// a field's description and error, and an alert's, are in no node of the
/// accessibility tree, so what says they are drawn is their part.
fn drawn(f: &mut FakeAgents, part: &'static str) -> bool {
    f.w.settle_agents();
    f.w.cx.debug_bounds(part).is_some()
}

/// Shows subagent 1, whose page the server sends, with its own request entry
/// 3.
fn show_subagent(f: &mut FakeAgents) {
    let agent = f.zones.borrow()[0].agent.clone();
    f.w.cx.update(|_, cx| agent.update(cx, |agent, cx| agent.show(Shown::Child(ThreadId(1)), cx)));
    f.w.settle_agents();
    let [a, _, c] = request(None);
    let page = [added(1, user("child")), a, c].iter().map(|event| event.to_value()).collect();
    let watch = f.zones.borrow()[0].last_request();
    f.zones.borrow_mut()[0].sink.thread_page(watch, ThreadId(1), page, Some(false)).unwrap();
    f.zones.borrow_mut()[0].sink.reply(watch, Ok(()));
    f.w.settle_agents();
    f.calls(0);
}

/// A zone with subagent 1's request, which the main conversation also has.
fn pending_of_a_subagent() -> FakeAgents {
    let mut f = FakeAgents::linked(FAKE_PROFILE, PathBuf::from("/home/u/src"));
    f.w.launch_profile("Fake");
    f.zones.borrow()[0].rules.takes.set(Some(true));
    f.feed(0, &[ready(), added(1, user("go")), super::subagent(1), asked_by(1)]);
    f.calls(0);
    f
}

/// A text area's Enter adds a line, so that a rule half written is never
/// saved, and allows nothing.
#[test]
fn enter_in_the_filter_adds_a_line_and_saves_nothing() {
    let mut f = opened();
    write(&mut f, ".kind == \"execute\"");
    f.w.keys("enter ctrl-enter");
    f.w.settle_agents();
    assert_eq!(config(&f), FAKE_PROFILE);
    let shown = editor(&mut f);
    assert!(shown.contains(r#"filter=".kind == \"execute\"\n""#), "{shown}");
    assert!(f.calls(0).iter().all(|call| matches!(call, Call::TryRule(..))), "nothing but a try");
}

#[test]
fn a_config_that_cant_be_read_as_the_editor_opens_keeps_the_profiles_list() {
    let mut f = pending(true, None);
    let good = config(&f);
    std::fs::write(f.w.config_path(), "[[profiles]\n").unwrap();
    press_always(&mut f);
    let (request, _) = tried_with(&mut f);
    answer(&mut f, request, None);
    std::fs::write(f.w.config_path(), &good).unwrap();
    write(&mut f, "true");
    f.w.keys("tab enter");
    f.w.settle_agents();
    let written = config(&f);
    assert!(written.contains("[[profiles.rules]]") && !written.contains("agent.rules"), "{written}");
}

#[test]
fn allow_once_answers_the_editors_request_whatever_conversation_is_shown() {
    let mut f = pending(true, None);
    f.feed(0, &[super::subagent(1)]);
    f.calls(0);
    show_subagent(&mut f);
    let agent = f.zones.borrow()[0].agent.clone();
    f.w.cx.update(|_, cx| agent.update(cx, |agent, cx| agent.allow_once(agent.session_number(), None, EntryId(3), cx)));
    assert_eq!(f.calls(0), [Call::Answer(3, Some("allow-once".into()))]);
}

/// Entry numbers start over in a new session: its request 3 isn't the one
/// the editor was opened from.
#[test]
fn a_request_of_a_session_since_replaced_is_not_answered() {
    let mut f = opened();
    write(&mut f, "true");
    let agent = f.zones.borrow()[0].agent.clone();
    f.w.cx.update(|_, cx| {
        agent.update(cx, |agent, cx| agent.continue_listed("c1", Some(PathBuf::from("/home/u/src")), cx));
    });
    f.w.settle_agents();
    let starts = f.zones.borrow()[0].take_starts();
    assert!(matches!(starts.as_slice(), [crate::agent::test_support::Start::Spawn(request)] if request.conversation.is_some()), "a new session");
    let [a, b, c] = request(None);
    f.zones.borrow_mut()[0].feed_new(&[ready(), added(1, user("go")), a, b, c]);
    f.w.settle_agents();
    let shown = editor(&mut f);
    assert!(shown.contains("button=\"Save\""), "{shown}");
    f.calls(0);
    f.w.keys("tab enter");
    f.w.settle_agents();
    assert!(config(&f).contains("[[profiles.rules]]"));
    assert!(f.calls(0).iter().all(|call| !matches!(call, Call::Answer(..))), "nothing is answered");
}

/// The session is replaced between the save and its answer: the request
/// that waits under that number now is another.
#[test]
fn allow_once_for_a_session_since_replaced_answers_nothing() {
    let mut f = opened();
    let agent = f.zones.borrow()[0].agent.clone();
    let opened_from = f.w.cx.update(|_, cx| agent.read(cx).session_number());
    f.w.cx.update(|_, cx| {
        agent.update(cx, |agent, cx| agent.continue_listed("c1", Some(PathBuf::from("/home/u/src")), cx));
    });
    f.w.settle_agents();
    let [a, b, c] = request(None);
    f.zones.borrow_mut()[0].feed_new(&[ready(), added(1, user("go")), a, b, c]);
    f.w.settle_agents();
    f.calls(0);
    f.w.cx.update(|_, cx| agent.update(cx, |agent, cx| agent.allow_once(opened_from, None, EntryId(3), cx)));
    assert_eq!(f.calls(0), []);
    // It does wait, and its own session's number answers it.
    f.w.cx.update(|_, cx| agent.update(cx, |agent, cx| agent.allow_once(agent.session_number(), None, EntryId(3), cx)));
    assert_eq!(f.calls(0), [Call::Answer(3, Some("allow-once".into()))]);
}

#[test]
fn a_link_down_as_the_rule_is_saved_says_that_the_request_wasnt_answered() {
    let mut f = opened();
    write(&mut f, "true");
    f.zones.borrow_mut()[0].sink.link_down();
    f.w.settle_agents();
    f.calls(0);
    f.w.keys("tab enter");
    f.w.settle_agents();
    assert!(config(&f).contains("[[profiles.rules]]"));
    assert!(f.calls(0).iter().all(|call| !matches!(call, Call::Answer(..))));
    let dump = f.w.dump();
    assert!(dump.contains("the request couldn't be answered"), "{dump}");
}

#[test]
fn every_agent_chosen_under_save_in_is_the_list_written() {
    let mut f = opened();
    write(&mut f, "true");
    f.w.keys("tab tab");
    assert_eq!(f.w.focus(), "rule-editor stop=save-in");
    f.w.keys("enter down enter");
    assert_eq!(f.w.focus(), "rule-editor stop=save-in");
    f.w.keys("tab tab enter");
    f.w.settle_agents();
    let written = config(&f);
    assert!(written.contains("[[agent.rules]]") && !written.contains("profiles.rules"), "{written}");
}

#[test]
fn a_request_in_a_subagents_own_conversation_is_tried_and_answered_there() {
    let mut f = pending_of_a_subagent();
    show_subagent(&mut f);
    past_the_guard(&mut f);
    f.w.press("permission:3:brindle:always-allow");
    let request = f.zones.borrow()[0].last_request();
    assert_eq!(f.calls(0), [Call::TryRule(Some(1), 3, None)]);
    answer(&mut f, request, None);
    f.w.send("true");
    f.calls(0);
    f.w.keys("tab enter");
    f.w.settle_agents();
    let calls = f.calls(0);
    assert!(matches!(calls.last(), Some(Call::AnswerIn(1, 3, Some(option))) if option == "allow-once"), "{calls:?}");
}

#[test]
fn a_closed_editors_late_answer_isnt_the_next_ones() {
    let mut f = pending(true, None);
    press_always(&mut f);
    let (old, _) = tried_with(&mut f);
    f.w.keys("escape enter");
    let (new, _) = tried_with(&mut f);
    assert_ne!(old, new);
    answer(&mut f, old, None);
    let shown = editor(&mut f);
    assert!(shown.contains("offers none \"Reading the request"), "{shown}");
    answer(&mut f, new, None);
    assert!(editor(&mut f).contains("offer 0 "));
}

#[test]
fn a_try_that_is_refused_says_why_and_the_next_filter_is_tried() {
    let mut f = opened();
    f.w.send("true");
    let request = f.zones.borrow()[0].last_request();
    f.calls(0);
    f.zones.borrow_mut()[0].sink.reply(request, Err(ReplyError::Failed("boom".into())));
    f.w.settle_agents();
    let shown = editor(&mut f);
    assert!(shown.contains("status=\"Couldn't check against this request: boom.\""), "{shown}");
    f.w.send(" ");
    assert!(matches!(f.calls(0).as_slice(), [Call::TryRule(..)]));
}

/// Off, the option is there, disabled, with the reason said, and a press
/// does nothing.
#[test]
fn the_option_that_no_rule_could_allow_is_drawn_disabled_with_its_reason() {
    use brindle_ui::a11y::Role;
    let mut f = pending(true, Some(ByHand::Unread));
    past_the_guard(&mut f);
    let tree = f.w.tree();
    let option = tree.find(Role::Button, "Yes, and always allow in Brindle");
    assert!(!option.offers("Click"), "{option:?}");
    assert!(drawn(&mut f, "field-description"), "the reason");
    let dump = f.w.dump();
    assert!(dump.contains("by_hand=unread"), "{dump}");
    f.w.press("permission:3:brindle:always-allow");
    assert_eq!((editor(&mut f), f.calls(0)), (String::new(), Vec::new()));

    let mut f = pending(true, None);
    assert!(!drawn(&mut f, "field-description"), "no reason while it is on");
}

#[test]
fn the_warning_the_invalid_reason_and_the_failed_save_are_drawn() {
    use brindle_ui::a11y::Role;
    let mut f = opened();
    assert!(f.w.tree().try_find(Role::Alert, "Check this rule").is_none());
    write(&mut f, ".command | startswith(\"cargo test\")");
    f.w.tree().find(Role::Alert, "Check this rule");

    let mut f = opened();
    assert!(!drawn(&mut f, "field-error"));
    f.w.send(".command | test(\"a\")");
    assert!(drawn(&mut f, "field-error"), "the reason it is invalid");

    let mut f = opened();
    write(&mut f, "true");
    std::fs::write(f.w.config_path(), "[[profiles]\n").unwrap();
    assert!(!drawn(&mut f, "field-error"));
    f.w.keys("tab enter");
    assert!(editor(&mut f).contains("--- rule editor failed "));
    assert!(drawn(&mut f, "field-error"), "why it wasn't saved");
}

/// "Two commands that are suggested" and "Codex on Windows"
/// (`agents-rules-joined-commands`, task 6.3): the whole command first, then
/// one rule for its parts, whose label names both, and the name is the command
/// as rules see it. An answer without the new field is every other test's.
#[test]
fn a_joined_command_offers_a_rule_for_its_parts_and_is_named_as_rules_see_it() {
    use brindle_remote_protocol::client::AllowedCommand;
    use brindle_ui::a11y::Role;
    const INNER: &str = "cargo build && cargo test";
    const PARTS: &str = r#"(runs("cargo build") or runs("cargo test")) and (.command | contains("--") | not)"#;
    const LABEL: &str = "cargo build and cargo test, with any arguments but long options and paths, in the session's directory";
    let mut f = pending(true, None);
    press_always(&mut f);
    let (request, _) = tried_with(&mut f);
    let part = |words: &str| AllowedCommand { words: words.into(), short: true };
    let suggestions = vec![
        RuleSuggestion { allows: RuleAllows::ThisCommand, filter: format!(".command == {INNER:?}") },
        RuleSuggestion { allows: RuleAllows::Parts { each: vec![part("cargo build"), part("cargo test")] }, filter: PARTS.into() },
    ];
    let tried = RuleTried::Waits { suggestions, would_allow: None, command: Some(INNER.into()) };
    f.zones.borrow_mut()[0].sink.rule_tried(request, tried);
    f.w.settle_agents();
    let shown = editor(&mut f);
    assert!(shown.contains("offer 0 \"This exact command, in this directory\""), "{shown}");
    assert!(shown.contains(&format!("offer 1 {LABEL:?}")), "{shown}");
    assert!(shown.contains(&format!(" name={INNER:?} chosen=none")), "{shown}");
    let tree = f.w.tree();
    tree.find(Role::RadioButton, LABEL);
    assert_eq!(tree.find(Role::TextInput, "Name").value.as_deref(), Some(INNER), "the field shows it too");

    // The one for the parts fills the rule and keeps the name.
    f.w.keys("shift-tab shift-tab down");
    let (request, when) = tried_with(&mut f);
    assert_eq!(when.as_deref(), Some(PARTS));
    answer(&mut f, request, Some(true));
    let shown = editor(&mut f);
    assert!(shown.contains(&format!(" name={INNER:?} chosen=1 save=on")), "an answer without the command keeps it: {shown}");
}

/// Name opens with the request's command, or its file, as the row shows it,
/// and a suggestion chosen doesn't change it.
#[test]
fn the_name_opens_as_the_requests_command_or_file() {
    let command = |text: &str| Asked {
        run: Some(AskedRun::Command(AskedCommand { text: text.into(), cwd: None, cut: false })),
        input: None,
        by_hand: None,
    };
    let file = Asked { run: None, input: Some(r#"{"file_path":"/home/u/src/a.rs"}"#.into()), by_hand: None };
    let long = "x".repeat(200);
    let cut = format!("{}\u{2026}", "x".repeat(79));
    for (asks, name) in [
        (command("cargo test"), "cargo test"),
        (command("echo a\techo\n\u{202e}b"), "echo a echo \u{21b5} \u{27e8}U+202E\u{27e9}b"),
        (command(&long), &cut),
        (file, "/home/u/src/a.rs"),
        (Asked { run: None, input: None, by_hand: None }, ""),
    ] {
        let mut f = FakeAgents::linked(FAKE_PROFILE, PathBuf::from("/home/u/src"));
        f.w.launch_profile("Fake");
        f.zones.borrow()[0].rules.takes.set(Some(true));
        f.feed(0, &[ready(), added(1, user("go"))]);
        f.feed(0, &request_asking(asks));
        f.calls(0);
        past_the_guard(&mut f);
        f.w.press("permission:3:brindle:always-allow");
        let (request, _) = tried_with(&mut f);
        answer(&mut f, request, None);
        let shown = editor(&mut f);
        assert!(shown.contains(&format!(" name={name:?} ")), "{name:?}: {shown}");
        if name == "cargo test" {
            f.w.keys("shift-tab shift-tab space");
            assert!(editor(&mut f).contains(" name=\"cargo test\" chosen=0"), "{}", editor(&mut f));
            // Changed by hand, the filter isn't about this request any more.
            f.w.keys("tab tab");
            f.w.send(" or true");
            assert!(editor(&mut f).contains(" name=\"\" chosen=none"), "{}", editor(&mut f));
            // Typed, a name stays.
            f.w.keys("tab");
            f.w.send("mine");
            f.w.keys("shift-tab");
            f.w.send(" or false");
            assert!(editor(&mut f).contains(" name=\"mine\" chosen=none"), "{}", editor(&mut f));
        }
    }
}
