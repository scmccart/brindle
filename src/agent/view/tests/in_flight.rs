//! What a person types or attaches between a prompt's enter and its answer
//! (issue #337): the answer takes the prompt that was sent out of the
//! input, and nothing else. An enter pressed in between is remembered
//! (OpenSpec change `agents-enter-while-sending`).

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

/// A zone whose session doesn't run yet, with the launch's `first` prompt.
fn before_the_session(first: Option<&str>) -> Fixture {
    let mut app = app();
    let zone = Zone::starting(first, &mut app);
    Fixture::over(zone, app)
}

/// The prompt a call sent, and the names of the links it went with.
fn links(calls: &[Call]) -> Vec<(String, Vec<String>)> {
    let name = |part: &PromptAttachment| match part {
        PromptAttachment::Link { name, .. } => name.clone(),
        PromptAttachment::Upload { upload, .. } => format!("upload {upload}"),
    };
    let prompt = |call: &Call| {
        if let Call::Prompt(text) = call {
            return Some((text.clone(), vec![]));
        }
        let Call::PromptWith(text, parts) = call else { return None };
        Some((text.clone(), parts.iter().map(name).collect()))
    };
    calls.iter().filter_map(prompt).collect()
}

fn with(text: &str, links: &[&str]) -> Vec<(String, Vec<String>)> {
    vec![(text.into(), links.iter().map(|name| name.to_string()).collect())]
}

fn remove(f: &mut Fixture, name: &str) {
    f.zone.agent.update(f.cx, |agent, cx| {
        let key = agent.model().attachments().iter().find(|attached| attached.draft.name() == name).expect("in the row").key;
        agent.remove_attachment(key, cx);
    });
    f.settle();
}

/// OpenSpec change `agents-held-prompt-attachments`: a prompt held until
/// the session runs goes with what the row held at its enter; one attached
/// since stays for the next, and one removed meanwhile doesn't go.
#[test]
fn a_held_prompt_goes_with_the_attachments_of_its_enter() {
    let mut f = before_the_session(None);
    attach(&mut f, Draft::link("a.rs"));
    attach(&mut f, Draft::link("wrong.rs"));
    f.cx.simulate_input("early");
    f.cx.simulate_keystrokes("enter");
    attach(&mut f, Draft::link("late.rs"));
    remove(&mut f, "wrong.rs");
    assert_eq!(attached(&mut f), ["a.rs", "late.rs"], "the row shows both prompts'");
    f.zone.sink.running();
    f.feed(&[ready()]);
    assert_eq!(links(&f.calls()), with("early", &["a.rs"]));
    taken(&mut f, 1);
    assert_eq!(attached(&mut f), ["late.rs"]);
    f.cx.simulate_input("next");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(links(&f.calls()), with("next", &["late.rs"]));
}

/// Held again by a refusal: the same set goes again, but for what was
/// removed since.
#[test]
fn a_held_prompt_refused_as_not_ready_goes_again_with_the_same_attachments() {
    let mut f = before_the_session(None);
    attach(&mut f, Draft::link("a.rs"));
    attach(&mut f, Draft::link("b.rs"));
    f.cx.simulate_input("early");
    f.cx.simulate_keystrokes("enter");
    attach(&mut f, Draft::link("late.rs"));
    f.zone.sink.running();
    f.feed(&[ready()]);
    for (request, sent) in [(1, &["a.rs", "b.rs"][..]), (2, &["a.rs", "b.rs"])] {
        assert_eq!(links(&f.calls()), with("early", sent));
        f.zone.sink.reply(request, Err("the agent isn't ready".into()));
        f.settle();
        if request == 2 {
            remove(&mut f, "b.rs");
        }
        f.feed(&[ready()]);
    }
    assert_eq!(links(&f.calls()), with("early", &["a.rs"]));
    taken(&mut f, 3);
    assert_eq!((attached(&mut f), f.draft().as_str()), (vec!["late.rs".to_owned()], ""));
}

/// A start that fails keeps everything in the input, and the next enter is
/// for all of it.
#[test]
fn a_held_prompt_dropped_for_good_leaves_the_whole_row() {
    let mut f = before_the_session(None);
    attach(&mut f, Draft::link("a.rs"));
    f.cx.simulate_input("early");
    f.cx.simulate_keystrokes("enter");
    attach(&mut f, Draft::link("late.rs"));
    f.feed(&[Event::Agent { state: AgentState::Failed { message: "bad".into() } }]);
    f.zone.sink.running();
    f.feed(&[ready()]);
    assert_eq!((attached(&mut f), f.calls()), (vec!["a.rs".to_owned(), "late.rs".to_owned()], vec![]));
    f.cx.simulate_keystrokes("enter");
    assert_eq!(links(&f.calls()), with("early", &["a.rs", "late.rs"]));
}

/// The remove mark of a pasted text takes it from the held prompt, as it
/// does a file, and a prompt of nothing else is dropped, not sent empty.
/// (Its marker deleted leaves the prompt as it was: `paste.rs`.)
#[test]
fn a_pasted_text_removed_from_the_row_leaves_the_held_prompt() {
    for (text, goes) in [("look ", with("look ", &[])), ("", vec![])] {
        let mut f = before_the_session(None);
        f.cx.simulate_input(text);
        super::paste::paste(&mut f, &super::paste::lines_of(300));
        f.cx.simulate_keystrokes("enter");
        remove(&mut f, "pasted text");
        f.zone.sink.running();
        f.feed(&[ready()]);
        assert_eq!(links(&f.calls()), goes, "{text:?}");
    }
    // Nothing is held in its place: the next enter goes.
    let mut f = before_the_session(None);
    super::paste::paste(&mut f, &super::paste::lines_of(300));
    f.cx.simulate_keystrokes("enter");
    remove(&mut f, "pasted text");
    f.cx.simulate_input("again");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.reason(), None);
    f.zone.sink.running();
    f.feed(&[ready()]);
    assert_eq!(links(&f.calls()), with("again", &[]));
}

/// `-p`'s prompt has no attachments: a file attached before the session
/// runs is the next prompt's.
#[test]
fn a_file_attached_before_a_launchs_prompt_goes_is_the_next_prompts() {
    let mut f = before_the_session(Some("launch it"));
    attach(&mut f, Draft::link("mine.rs"));
    f.zone.sink.running();
    f.feed(&[ready()]);
    assert_eq!(links(&f.calls()), with("launch it", &[]));
    taken(&mut f, 1);
    assert_eq!(attached(&mut f), ["mine.rs"]);
}

/// The row takes 8 in all, the held prompt's with the later ones, since a
/// start that fails leaves them to one prompt; they free their places as
/// the held prompt is taken.
#[test]
fn the_row_takes_eight_with_a_held_prompts() {
    let mut f = before_the_session(None);
    for n in 0..5 {
        attach(&mut f, Draft::link(&format!("held{n}")));
    }
    f.cx.simulate_input("early");
    f.cx.simulate_keystrokes("enter");
    for n in 0..3 {
        attach(&mut f, Draft::link(&format!("late{n}")));
    }
    let ninth = |f: &mut Fixture| f.zone.agent.update(f.cx, |agent, cx| agent.attach_draft(Draft::link("ninth"), "it", cx));
    assert!(!ninth(&mut f));
    f.zone.sink.running();
    f.feed(&[ready()]);
    assert_eq!(links(&f.calls())[0].1.len(), 5);
    taken(&mut f, 1);
    assert_eq!(attached(&mut f), ["late0", "late1", "late2"]);
    assert!(ninth(&mut f));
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

/// `one` sent and its turn started, then `two` typed and entered, neither
/// answered yet.
fn two_behind_one() -> Fixture {
    let mut f = sent("one");
    f.cx.simulate_input("two");
    f.cx.simulate_keystrokes("enter");
    assert_eq!((f.draft().as_str(), f.reason(), f.calls()), ("onetwo", None, vec![]), "remembered");
    f
}

#[test]
fn an_enter_behind_a_prompt_goes_at_its_answer_and_keeps_what_was_typed_since() {
    let mut f = two_behind_one();
    f.cx.simulate_input(" three");
    f.cx.simulate_keystrokes("left left enter");
    assert_eq!(f.calls(), [], "one enter is remembered");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("two three", vec![Call::Prompt("two".into())]));
    f.feed(&[Event::Queue { slot: Slot::waiting("two") }]);
    taken(&mut f, 2);
    assert_eq!((f.draft().as_str(), f.calls(), f.reason()), (" three", vec![], None));
    f.cx.simulate_input("X");
    assert_eq!(f.draft(), " thrXee", "the cursor is where it was");
}

/// A third prompt behind the second, once that one is on its way.
#[test]
fn each_prompt_on_its_way_can_have_one_behind_it() {
    let mut f = two_behind_one();
    f.cx.simulate_input("three");
    taken(&mut f, 1);
    f.cx.simulate_keystrokes("enter");
    f.calls();
    taken(&mut f, 2);
    assert_eq!((f.draft().as_str(), f.calls()), ("three", vec![Call::Prompt("three".into())]));
    taken(&mut f, 3);
    assert_eq!(f.draft(), "");
}

#[test]
fn enter_twice_on_one_text_sends_it_once() {
    let mut f = sent("one");
    f.cx.simulate_keystrokes("enter ctrl-enter");
    f.cx.dispatch_action(crate::actions::AgentSubmit);
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("", vec![]));
}

/// Typed on both sides of the prompt on its way: both go, as they would
/// with it gone.
#[test]
fn an_enter_covers_what_was_typed_around_the_prompt_ahead() {
    let mut f = sent("one");
    f.cx.simulate_input(" after");
    f.cx.simulate_keystrokes("home");
    f.cx.simulate_input("before");
    f.cx.simulate_keystrokes("enter");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("before after", vec![Call::Prompt("before after".into())]));
    taken(&mut f, 2);
    assert_eq!(f.draft(), "");
}

/// The prompt ahead was edited after its enter: its text is the person's,
/// and the enter is for all of the input.
#[test]
fn an_enter_after_the_prompt_ahead_was_edited_covers_it_all() {
    let mut f = sent("run testz");
    f.cx.simulate_keystrokes("backspace");
    f.cx.simulate_input("s");
    f.cx.simulate_keystrokes("enter");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("run tests", vec![Call::Prompt("run tests".into())]));
    taken(&mut f, 2);
    assert_eq!(f.draft(), "");
}

/// An edit inside the remembered text takes the enter back: deleting,
/// typing in it, or over it. What is left stays for the next enter.
#[test]
fn an_edit_inside_the_remembered_text_takes_the_enter_back() {
    let edits = [("backspace", "", "tw"), ("left", "X", "twXo"), ("shift-left shift-left shift-left", "three", "three")];
    for (keys, typed, left) in edits {
        let mut f = two_behind_one();
        f.cx.simulate_keystrokes(keys);
        f.cx.simulate_input(typed);
        taken(&mut f, 1);
        assert_eq!((f.draft().as_str(), f.calls()), (left, vec![]), "{keys} {typed}");
        f.cx.simulate_keystrokes("enter");
        assert_eq!(f.calls(), [Call::Prompt(left.into())], "{keys} {typed}");
    }
    // Entered again before the answer.
    let mut f = two_behind_one();
    f.cx.simulate_keystrokes("backspace enter");
    taken(&mut f, 1);
    assert_eq!(f.calls(), [Call::Prompt("tw".into())]);
}

/// The first prompt's text edited, or typed around: the enter holds, and
/// is still taken back when its own text goes (review S3).
#[test]
fn an_edit_of_the_prompt_ahead_leaves_the_enter_and_doesnt_hide_the_next() {
    let edited = || {
        let mut f = two_behind_one();
        f.cx.simulate_keystrokes("home delete");
        assert_eq!(f.draft(), "netwo");
        f
    };
    let mut f = edited();
    f.cx.simulate_keystrokes("home");
    f.cx.simulate_input("X");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("Xnetwo", vec![Call::Prompt("two".into())]));
    taken(&mut f, 2);
    assert_eq!(f.draft(), "Xne");

    let mut f = edited();
    f.cx.simulate_keystrokes("end backspace backspace backspace");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("ne", vec![]));
}

/// Taking away what was entered with it takes the enter back (review S1):
/// by the item's mark, Clear Attachments, backspace at the start, or its
/// marker. An item of the prompt ahead, or one attached since, doesn't.
#[test]
fn removing_an_attachment_of_the_remembered_enter_takes_it_back() {
    let entered = |uploading: bool| {
        let mut f = Fixture::new();
        f.feed(&[ready()]);
        attach(&mut f, if uploading { Draft::text("first", "a") } else { Draft::link("first.rs") });
        f.cx.simulate_input("one");
        f.cx.simulate_keystrokes("enter");
        attach(&mut f, Draft::link("secret.rs"));
        f.cx.simulate_input("two");
        f.cx.simulate_keystrokes("enter");
        assert_eq!(f.calls().len(), 1);
        f
    };
    let remove = |f: &mut Fixture, name: &str| {
        let key = f.view.read_with(f.cx, |view, cx| {
            let model = view.agent.read(cx).model();
            model.attachments().iter().find(|attached| attached.draft.name() == name).expect("in the row").key
        });
        f.zone.agent.update(f.cx, |agent, cx| agent.remove_attachment(key, cx));
        f.settle();
    };
    let held = |f: &mut Fixture| f.zone.agent.read_with(f.cx, |agent, _| agent.model().enter_behind());
    for uploading in [false, true] {
        let mut f = entered(uploading);
        remove(&mut f, "secret.rs");
        assert_eq!((held(&mut f), f.draft().as_str()), (false, "onetwo"), "uploading: {uploading}");
        assert_eq!(attached(&mut f).len(), 1, "the first's stays");

        let mut f = entered(uploading);
        f.cx.dispatch_action(crate::actions::AgentClearAttachments);
        f.settle();
        assert!(!held(&mut f), "uploading: {uploading}");

        let mut f = entered(uploading);
        f.cx.simulate_keystrokes("home backspace");
        assert_eq!((held(&mut f), attached(&mut f).len()), (false, 1), "uploading: {uploading}");

        let mut f = entered(uploading);
        attach(&mut f, Draft::link("late.rs"));
        remove(&mut f, "late.rs");
        assert!(held(&mut f), "one attached since");
    }
    let mut f = entered(false);
    remove(&mut f, "first.rs");
    taken(&mut f, 1);
    assert!(matches!(f.calls().as_slice(), [Call::PromptWith(text, parts)] if text == "two" && parts.len() == 1));

    // A pasted text's marker.
    let mut f = sent("one");
    f.cx.simulate_input("look ");
    super::paste::paste(&mut f, &super::paste::lines_of(300));
    f.cx.simulate_keystrokes("enter backspace");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), attached(&mut f), f.calls()), ("look ", vec![], vec![]));
}

/// Enter again says what it says behind a held prompt, whether more was
/// typed or not, and the line goes with the enter.
#[test]
fn a_second_enter_says_that_a_prompt_is_queued() {
    let queued = Some(SharedString::from(crate::agent::model::ALREADY_QUEUED));
    let mut f = two_behind_one();
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.reason(), queued);
    f.cx.simulate_input(" three");
    f.cx.simulate_keystrokes("ctrl-enter");
    assert_eq!((f.reason(), f.draft().as_str()), (queued.clone(), "onetwo three"));
    taken(&mut f, 1);
    assert_eq!((f.reason(), f.calls()), (None, vec![Call::Prompt("two".into())]));

    let mut f = two_behind_one();
    f.cx.simulate_keystrokes("enter backspace");
    assert_eq!(f.reason(), None, "taken back");
}

/// A list item added above a list prompt on its way goes in at the cursor,
/// not inside that prompt's text, which then isn't sent again (review N13).
#[test]
fn a_list_continued_above_the_prompt_ahead_leaves_its_text_whole() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("- one");
    f.cx.simulate_keystrokes("ctrl-enter");
    assert_eq!(f.calls(), [Call::Prompt("- one".into())]);
    f.cx.simulate_keystrokes("home");
    f.cx.simulate_input("- x");
    f.cx.simulate_keystrokes("shift-enter left enter");
    f.cx.simulate_input("y");
    assert_eq!(f.draft(), "- x\n- y\n- one");
    f.cx.simulate_keystrokes("ctrl-enter");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("- x\n- y\n", vec![Call::Prompt("- x\n- y\n".into())]));
}

/// A submit while an input method composes changes nothing (review N1): the
/// action alone can make one.
#[test]
fn a_submit_while_composing_keeps_the_remembered_enter() {
    let mut f = two_behind_one();
    let area = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).area().clone());
    f.cx.update(|window, cx| area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, "k", None, window, cx)));
    f.cx.dispatch_action(crate::actions::AgentSubmit);
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("twok", vec![Call::Prompt("two".into())]));
}

#[test]
fn an_enter_behind_a_prompt_that_took_the_queue_keeps_its_text_with_the_reason() {
    let mut f = Fixture::new();
    f.feed(&[ready(), working()]);
    f.cx.simulate_input("one");
    f.cx.simulate_keystrokes("enter");
    f.cx.simulate_input("two");
    f.cx.simulate_keystrokes("enter");
    f.feed(&[Event::Queue { slot: Slot::waiting("one") }]);
    taken(&mut f, 1);
    assert_eq!(f.calls(), [Call::Prompt("one".into())]);
    assert_eq!(f.draft(), "two");
    assert_eq!(f.reason().as_ref().map(SharedString::as_ref), Some(crate::agent::model::ALREADY_QUEUED));
    // The next enter is for it alone, once the slot is free.
    f.feed(&[Event::Queue { slot: Slot::Empty }]);
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Prompt("two".into())]);
}

#[test]
fn a_refusal_of_the_prompt_ahead_keeps_both_texts_and_sends_neither() {
    let mut f = two_behind_one();
    f.zone.sink.reply(1, Err("no".into()));
    f.settle();
    assert_eq!((f.draft().as_str(), f.calls()), ("onetwo", vec![]));
    assert_eq!(f.reason().as_ref().map(SharedString::as_ref), Some("no"));
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Prompt("onetwo".into())], "the next enter is for both");
    taken(&mut f, 2);
    assert_eq!((f.draft().as_str(), f.calls()), ("", vec![]));
}

#[test]
fn emptying_the_input_takes_the_enter_back() {
    // What was typed behind the first, or everything.
    for keys in ["backspace backspace backspace", "ctrl-a backspace"] {
        let mut f = two_behind_one();
        f.cx.simulate_keystrokes(keys);
        taken(&mut f, 1);
        assert_eq!((f.draft().as_str(), f.calls()), ("", vec![]), "{keys}");
    }
    // One entered again after it.
    let mut f = two_behind_one();
    f.cx.simulate_keystrokes("backspace backspace backspace");
    f.cx.simulate_input("three");
    f.cx.simulate_keystrokes("enter");
    taken(&mut f, 1);
    assert_eq!(f.calls(), [Call::Prompt("three".into())]);
}

/// Decision 6's order: a list closes alone; the uploads stop; the turn
/// stops; with neither, only the enter is forgotten.
#[test]
fn escape_forgets_the_enter_and_stops_what_runs() {
    let mut f = two_behind_one();
    f.cx.simulate_keystrokes("escape");
    assert_eq!(f.calls(), [Call::Cancel], "one press");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("two", vec![]));

    // No turn yet.
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("one");
    f.cx.simulate_keystrokes("enter");
    f.cx.simulate_input("two");
    f.cx.simulate_keystrokes("enter escape");
    taken(&mut f, 1);
    assert_eq!((f.draft().as_str(), f.calls()), ("two", vec![Call::Prompt("one".into())]));

    // During the uploads.
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    attach(&mut f, Draft::text("notes", "some text"));
    f.cx.simulate_input("one");
    f.cx.simulate_keystrokes("enter");
    f.cx.simulate_input("two");
    f.cx.simulate_keystrokes("enter");
    f.calls();
    f.cx.simulate_keystrokes("escape");
    assert_eq!(f.calls(), [Call::StopUpload(1)]);
    assert_eq!((f.draft().as_str(), attached(&mut f)), ("onetwo", vec!["notes".to_owned()]));

    // A list open over the remembered enter.
    let mut f = sent("one");
    f.cx.simulate_input("two");
    f.cx.simulate_keystrokes("enter");
    f.cx.simulate_input(" @ma");
    for (request, query) in [(2, ""), (3, "ma")] {
        let paths = vec!["src/main.rs".into()];
        f.zone.sink.files(request, crate::server::agent::FoundFiles { query: query.into(), paths, partial: false });
        f.settle();
    }
    assert!(f.zone.agent.read_with(f.cx, |agent, _| agent.model().completion().is_some()));
    f.calls();
    f.cx.simulate_keystrokes("escape");
    assert!(f.zone.agent.read_with(f.cx, |agent, _| agent.model().completion().is_none()));
    taken(&mut f, 1);
    assert_eq!(f.calls(), [Call::Prompt("two".into())], "it closed the list alone");
}

/// The reconnect's replay shows the first was taken: what was entered
/// behind it before the link dropped waits for another enter.
#[test]
fn a_dropped_link_keeps_the_text_behind_the_prompt() {
    let mut f = two_behind_one();
    f.zone.sink.link_down();
    f.zone.sink.reply(1, Err(ReplyError::Unanswered("the link dropped".into())));
    f.zone.sink.replay(true);
    f.zone.feed(&[ready(), added(1, user("one")), added(2, agent("One."))]);
    f.zone.sink.replay(false);
    f.settle();
    assert_eq!((f.draft().as_str(), f.calls()), ("two", vec![]));
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Prompt("two".into())]);
}

/// Each prompt goes with its own pasted text, at its own place, the
/// second's uploaded once the first is taken; a paste after both stays.
#[test]
fn pasted_texts_go_with_the_prompt_they_were_entered_with() {
    let (first, second, third) = (super::paste::lines_of(300), super::paste::lines_of(301), super::paste::lines_of(302));
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("a ");
    super::paste::paste(&mut f, &first);
    f.cx.simulate_keystrokes("enter");
    f.cx.simulate_input("b ");
    super::paste::paste(&mut f, &second);
    f.cx.simulate_keystrokes("enter");
    super::paste::paste(&mut f, &third);
    assert_eq!(f.calls(), [Call::Upload(UploadKind::Text, "pasted text".into(), first.into_bytes())]);
    taken(&mut f, 1);
    let placed = |upload: u64| vec![PromptAttachment::Upload { upload, at: Some(2) }];
    assert_eq!(f.calls(), [Call::PromptWith("a ".into(), placed(1))]);
    taken(&mut f, 2);
    assert_eq!(f.calls(), [Call::Upload(UploadKind::Text, "pasted text 2".into(), second.into_bytes())]);
    assert_eq!(f.draft(), format!("b {0}{0}", brindle_ui::TOKEN_CHAR));
    taken(&mut f, 3);
    assert_eq!(f.calls(), [Call::PromptWith("b ".into(), placed(3))]);
    taken(&mut f, 4);
    assert_eq!((f.draft(), attached(&mut f)), (brindle_ui::TOKEN_CHAR.to_string(), vec!["pasted text 3".to_owned()]));
    assert_eq!(f.calls(), []);
}

/// A command runs once the prompt ahead is taken, and takes only its own
/// text out of the input.
#[test]
fn a_command_behind_a_prompt_leaves_what_was_typed_after_it() {
    let mut f = sent("one");
    let mut asks = f.cx.events::<crate::agent::AgentAsk, _>(&f.zone.agent);
    f.cx.simulate_input("/exit");
    f.cx.simulate_keystrokes("enter");
    f.cx.simulate_input("more");
    assert!(asks.try_recv().is_err(), "not before the prompt ahead is taken");
    taken(&mut f, 1);
    assert_eq!(asks.try_recv().ok(), Some(crate::agent::AgentAsk::Close));
    assert_eq!((f.draft().as_str(), f.calls()), ("more", vec![]));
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
