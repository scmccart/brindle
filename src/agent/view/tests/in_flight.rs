//! What a person types or attaches between a prompt's enter and its answer
//! (issue #337): the answer takes the prompt that was sent out of the
//! input, and nothing else.

use super::*;
use crate::agent::model::Draft;
use crate::agent::test_support::agent;
use crate::server::agent::ReplyError;
use brindle_remote_protocol::client::{PromptAttachment, UploadKind};

/// `text` typed and sent, its turn started and its answer still to come.
fn sent(text: &str) -> Fixture {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input(text);
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Prompt(text.into())]);
    f.feed(&[working()]);
    f
}

fn taken(f: &mut Fixture, request: u64) {
    f.zone.sink.reply(request, Ok(()));
    f.settle();
}

fn attach(f: &mut Fixture, draft: Draft) {
    f.zone.agent.update(f.cx, |agent, cx| assert!(agent.attach_draft(draft, "it", cx)));
    f.settle();
}

fn attached(f: &mut Fixture) -> Vec<String> {
    f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).attachments().iter().map(|item| item.name.to_string()).collect())
}

#[test]
fn the_cursor_and_the_selection_stay_on_the_text_they_were_on() {
    let mut f = sent("two");
    f.cx.simulate_input("three");
    f.cx.simulate_keystrokes("left left left left left");
    taken(&mut f, 1);
    f.cx.simulate_input("X");
    assert_eq!(f.draft(), "Xthree");

    let mut f = sent("two");
    f.cx.simulate_input("three");
    f.cx.simulate_keystrokes("shift-left shift-left");
    taken(&mut f, 1);
    f.cx.simulate_input("ow");
    assert_eq!(f.draft(), "throw");

    // One that reaches into the prompt that went keeps the rest.
    let mut f = sent("two");
    f.cx.simulate_input(" three");
    f.cx.simulate_keystrokes("ctrl-a");
    taken(&mut f, 1);
    f.cx.simulate_input("four");
    assert_eq!(f.draft(), "four");
}

#[test]
fn a_composition_goes_on_through_the_answer() {
    let mut f = sent("two");
    let area = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).area().clone());
    let compose = |f: &mut Fixture, text: &str| {
        f.cx.update(|window, cx| area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, text, None, window, cx)));
    };
    f.cx.simulate_input("a ");
    compose(&mut f, "k");
    compose(&mut f, "ka");
    taken(&mut f, 1);
    assert_eq!(f.draft(), "a ka");
    assert!(area.read_with(f.cx, |area, _| area.composing()));
    f.cx.update(|window, cx| area.update(cx, |area, cx| area.replace_text_in_range(None, "KA", window, cx)));
    assert_eq!(f.draft(), "a KA", "the commit replaces what was composed");
}

/// The text typed over the sent prompt starts as it did, by chance.
#[test]
fn text_that_replaces_the_sent_prompt_loses_nothing() {
    for (prompt, next) in [("y", "yes please"), ("go", "good idea, first the tests")] {
        let mut f = sent(prompt);
        f.cx.simulate_keystrokes("ctrl-a");
        f.cx.simulate_input(next);
        taken(&mut f, 1);
        assert_eq!(f.draft(), next);
    }
    // Backspaced and typed again.
    let mut f = sent("run testz");
    f.cx.simulate_keystrokes("backspace");
    f.cx.simulate_input("s");
    taken(&mut f, 1);
    assert_eq!(f.draft(), "run tests");
}

#[test]
fn only_the_sent_prompt_goes_when_text_was_typed_before_it_and_an_edit_inside_it_keeps_it_all() {
    let mut f = sent("two");
    f.cx.simulate_keystrokes("left left left");
    f.cx.simulate_input("first ");
    taken(&mut f, 1);
    assert_eq!(f.draft(), "first ");
    f.cx.simulate_input("X");
    assert_eq!(f.draft(), "first X", "the cursor is where it was");

    let mut f = sent("run tests");
    f.cx.simulate_keystrokes("left left left left left");
    f.cx.simulate_input("unit ");
    taken(&mut f, 1);
    assert_eq!(f.draft(), "run unit tests");
}

#[test]
fn a_command_goes_with_the_whitespace_typed_before_it() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("  /compact");
    f.cx.simulate_keystrokes("enter");
    let calls = f.calls();
    assert!(matches!(calls.as_slice(), [Call::Prompt(text)] if text.trim() == "/compact"), "{calls:?}");
    f.cx.simulate_input(" now");
    taken(&mut f, 1);
    assert_eq!(f.draft(), " now");
}

/// A prompt kept until the session runs goes by itself; what was typed
/// after its enter stays.
#[test]
fn text_typed_after_an_enter_before_the_session_runs_stays() {
    let mut app = app();
    let zone = Zone::starting(None, &mut app);
    let mut f = Fixture::over(zone, app);
    f.cx.simulate_input("early");
    f.cx.simulate_keystrokes("enter");
    assert!(f.calls().is_empty(), "held");
    f.cx.simulate_input(" bird");
    f.zone.sink.running();
    f.feed(&[ready()]);
    assert_eq!(f.calls(), [Call::Prompt("early".into())]);
    taken(&mut f, 1);
    assert_eq!(f.draft(), " bird");
}

#[test]
fn a_refused_prompt_stays_with_what_was_typed_since() {
    let mut f = sent("two");
    f.cx.simulate_input(" three");
    f.zone.sink.reply(1, Err("no".into()));
    f.settle();
    assert_eq!(f.draft(), "two three");
    assert_eq!(f.reason().as_ref().map(SharedString::as_ref), Some("no"));
    // The next enter sends both, and its answer takes both.
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Prompt("two three".into())]);
    taken(&mut f, 2);
    assert_eq!(f.draft(), "");
}

/// The link drops before the answer: the replay shows whether the prompt
/// was taken, and the input is left as an answer would leave it.
#[test]
fn a_prompt_the_reconnect_shows_was_taken_leaves_what_was_typed_since() {
    let lost = |events: &[Event]| {
        let mut f = sent("two");
        f.cx.simulate_input("three");
        f.zone.sink.link_down();
        f.zone.sink.reply(1, Err(ReplyError::Unanswered("the link dropped".into())));
        f.zone.sink.replay(true);
        f.zone.feed(events);
        f.zone.sink.replay(false);
        f.settle();
        f
    };
    let mut f = lost(&[ready(), added(1, user("two")), added(2, agent("Two."))]);
    assert_eq!(f.draft(), "three");
    let mut f = lost(&[ready()]);
    assert_eq!(f.draft(), "twothree");
    assert!(f.reason().is_some_and(|why| why.ends_with("before the prompt arrived; nothing was sent")));
}

/// A send's attachments are those it started with: a file attached while
/// they upload is the next prompt's.
#[test]
fn a_file_attached_during_an_upload_waits_for_the_next_prompt() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    attach(&mut f, Draft::text("notes", "some text"));
    f.cx.simulate_input("why?");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Upload(UploadKind::Text, "notes".into(), b"some text".to_vec())]);
    attach(&mut f, Draft::link("late.rs"));
    f.cx.simulate_input("and this?");
    taken(&mut f, 1);
    let upload = vec![PromptAttachment::Upload { upload: 1, at: None }];
    assert_eq!(f.calls(), [Call::PromptWith("why?".into(), upload)]);
    taken(&mut f, 2);
    assert_eq!((f.draft().as_str(), attached(&mut f)), ("and this?", vec!["late.rs".to_owned()]));
    f.cx.simulate_keystrokes("enter");
    let calls = f.calls();
    assert!(
        matches!(calls.as_slice(), [Call::PromptWith(text, parts)]
            if text == "and this?" && matches!(parts.as_slice(), [PromptAttachment::Link { path, .. }] if path == "late.rs")),
        "{calls:?}"
    );
}

/// `brindle agent -p`: a first prompt that comes back goes before what was
/// typed meanwhile, on a line of its own, and typing goes on where it was.
#[test]
fn a_refused_launch_prompt_goes_before_what_was_typed() {
    let mut app = app();
    let zone = Zone::new(Some("launch it"), &mut app);
    let mut f = Fixture::over(zone, app);
    f.feed(&[ready()]);
    assert_eq!(f.calls(), [Call::Prompt("launch it".into())]);
    f.cx.simulate_input("three");
    f.cx.simulate_keystrokes("left left");
    f.zone.sink.reply(1, Err("no".into()));
    f.settle();
    assert_eq!(f.draft(), "launch it\nthree");
    assert_eq!(f.reason().as_ref().map(SharedString::as_ref), Some("no"));
    f.cx.simulate_input("X");
    assert_eq!(f.draft(), "launch it\nthrXee");

    // Into an empty input it goes as it is, the cursor after it.
    let mut app = self::app();
    let zone = Zone::new(Some("launch it"), &mut app);
    let mut f = Fixture::over(zone, app);
    f.feed(&[ready()]);
    f.zone.sink.reply(1, Err("no".into()));
    f.settle();
    f.cx.simulate_input("!");
    assert_eq!(f.draft(), "launch it!");
}
