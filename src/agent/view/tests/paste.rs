//! A large paste is attached with a marker in the prompt input's text
//! (OpenSpec change `agents-prompt-paste-attachment`, tasks 5.1 to 5.3): the
//! text goes to the server as an attachment placed where the marker stood;
//! the marker and the attachment are one, whichever of them the person
//! removes.

use gpui::ClipboardItem;

use super::*;
use crate::agent::AttachNotice;
use crate::agent::transcript::EntryId;
use crate::agent::model::Draft;
use crate::server::agent::ReplyError;
use brindle_remote_protocol::client::{PromptAttachment, UploadKind};

/// `count` lines, each ending in a line break.
pub(super) fn lines_of(count: usize) -> String {
    (1..=count).map(|n| format!("{n}\n")).collect()
}

pub(super) fn paste(f: &mut Fixture, text: &str) {
    // A person's next press, not a held key's repeat.
    f.cx.executor().advance_clock(std::time::Duration::from_millis(500));
    f.cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
    f.cx.dispatch_action(brindle_ui::TextInputPaste);
    f.settle();
}

fn names(f: &mut Fixture) -> Vec<String> {
    f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).attachments().iter().map(|item| item.name.to_string()).collect())
}

fn details(f: &mut Fixture) -> Vec<Option<String>> {
    f.view.read_with(f.cx, |view, cx| {
        view.prompt.read(cx).attachments().iter().map(|item| item.detail.as_ref().map(|detail| detail.to_string())).collect()
    })
}

/// The labels of the input's tokens, each with its character's offset.
fn tokens(f: &mut Fixture) -> Vec<(usize, String)> {
    f.view.read_with(f.cx, |view, cx| {
        view.prompt.read(cx).area().read(cx).tokens().map(|(at, token)| (at, token.label.to_string())).collect()
    })
}

fn said(refused: &mut futures::channel::mpsc::UnboundedReceiver<AttachNotice>) -> Vec<String> {
    std::iter::from_fn(|| refused.try_recv().ok()).map(|AttachNotice(text)| text).collect()
}

/// The token character as the input holds it.
const TOKEN: char = brindle_ui::TOKEN_CHAR;

/// Task 5.2: a 300-line paste after `why? ` leaves a marker and an
/// attachment, the notice naming them; the same text pasted at once again
/// goes in as text in the marker's place, the attachment gone.
#[test]
fn a_large_paste_is_attached_and_the_same_paste_again_inserts_it() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let mut notices = f.cx.events::<AttachNotice, _>(&f.zone.agent);
    let big = lines_of(300);
    f.cx.simulate_input("why? ");
    paste(&mut f, &big);
    assert_eq!(f.draft(), format!("why? {TOKEN}"));
    assert_eq!(tokens(&mut f), [(5, "pasted text · 300 lines".to_string())]);
    assert_eq!(names(&mut f), ["pasted text"]);
    assert_eq!(details(&mut f), [Some("300 lines · 1.1 KiB".to_string())]);
    assert_eq!(
        said(&mut notices),
        ["the pasted text (300 lines, 1.1 KiB) is attached as \"pasted text\"; pasting again right away inserts it as text"]
    );

    paste(&mut f, &big);
    assert_eq!(f.draft(), format!("why? {big}"), "inserted as text, in the marker's place");
    assert!(tokens(&mut f).is_empty());
    assert!(names(&mut f).is_empty(), "the attachment went with its marker");
    assert!(said(&mut notices).is_empty());
}

/// Task 5.2: a key between the two pastes makes the second a new one; the
/// attachments are numbered.
#[test]
fn a_key_between_two_pastes_makes_a_second_attachment() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let big = lines_of(300);
    paste(&mut f, &big);
    f.cx.simulate_keystrokes("x");
    paste(&mut f, &big);
    assert_eq!(f.draft(), format!("{TOKEN}x{TOKEN}"));
    assert_eq!(names(&mut f), ["pasted text", "pasted text 2"]);
    assert_eq!(tokens(&mut f).len(), 2);

    // A paste of other text, then the first text again: nothing to undo.
    paste(&mut f, "other");
    paste(&mut f, &big);
    assert_eq!(names(&mut f).len(), 3);
}

/// Task 5.2: backspace over the marker removes its attachment, and the
/// remove mark of the attachment removes its marker.
#[test]
fn the_marker_and_its_attachment_are_removed_together() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let big = lines_of(300);
    paste(&mut f, &big);
    f.cx.simulate_keystrokes("x");
    paste(&mut f, &big);
    f.cx.simulate_keystrokes("backspace");
    f.settle();
    assert_eq!(f.draft(), format!("{TOKEN}x"), "the second marker went");
    assert_eq!(names(&mut f), ["pasted text"], "with its attachment");

    let key = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().attachments()[0].key);
    f.zone.agent.update(f.cx, |agent, cx| agent.remove_attachment(key, cx));
    f.settle();
    assert_eq!(f.draft(), "x", "the marker went with the attachment");
    assert!(names(&mut f).is_empty());

    // Clear Attachments takes the markers too.
    paste(&mut f, &big);
    f.cx.dispatch_action(crate::actions::AgentClearAttachments);
    f.settle();
    assert_eq!(f.draft(), "x");
    assert!(tokens(&mut f).is_empty());
}

/// Task 5.2: a paste of 2 KiB goes in as text, as it always did.
#[test]
fn a_small_paste_goes_in_as_text() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let small = "x".repeat(2048);
    paste(&mut f, &small);
    assert_eq!((f.draft(), names(&mut f)), (small, Vec::<String>::new()));
}

/// Task 5.2: one past 5 MiB and a ninth attachment are refused on the notice
/// line; nothing is attached and no marker is left.
#[test]
fn a_paste_that_cant_be_attached_is_refused_and_leaves_no_marker() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let mut notices = f.cx.events::<AttachNotice, _>(&f.zone.agent);
    paste(&mut f, &"x".repeat(6 * 1024 * 1024));
    assert_eq!(said(&mut notices), ["the pasted text is 6 MiB, and an attachment takes at most 5 MiB"]);
    assert_eq!((f.draft(), names(&mut f)), (String::new(), Vec::<String>::new()));
    for n in 0..8 {
        f.zone.agent.update(f.cx, |agent, cx| agent.attach_draft(Draft::link(&format!("f{n}.rs")), "it", cx));
    }
    paste(&mut f, &lines_of(300));
    assert_eq!(said(&mut notices), ["a prompt takes at most 8 attachments"]);
    assert_eq!((f.draft(), names(&mut f).len(), tokens(&mut f).len()), (String::new(), 8, 0));
}

/// Task 5.2: a second paste that would pass the prompt's bound leaves the
/// attachment, and the notice line says so.
#[test]
fn a_second_paste_past_the_prompt_bound_stays_attached() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let mut notices = f.cx.events::<AttachNotice, _>(&f.zone.agent);
    // 300 short lines, and a prompt text that leaves them no room.
    let big = lines_of(300);
    let text = "a".repeat(crate::agent::transcript::MAX_PROMPT - 100);
    f.view.update(f.cx, |view, cx| view.prompt.update(cx, |prompt, cx| prompt.set_text(&text, cx)));
    paste(&mut f, &big);
    assert_eq!(names(&mut f), ["pasted text"]);
    said(&mut notices);
    paste(&mut f, &big);
    assert_eq!(names(&mut f), ["pasted text"], "it stays");
    assert_eq!(tokens(&mut f).len(), 1);
    assert_eq!(
        said(&mut notices),
        ["inserting \"pasted text\" would pass the 256 KiB a prompt's text takes, so it stays attached"]
    );
}

/// A prompt of text around a marker goes to the server with the text split
/// at the marker: the prompt's text has no marker character, and the
/// attachment its place.
#[test]
fn a_prompt_with_a_marker_sends_the_attachment_where_it_stood() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("look at ");
    paste(&mut f, &lines_of(300));
    f.cx.simulate_input(" and fix it");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    let calls = f.calls();
    let [Call::Upload(UploadKind::Text, name, bytes)] = &calls[..] else { panic!("an upload first: {calls:?}") };
    assert_eq!((name.as_str(), bytes.len()), ("pasted text", lines_of(300).len()));
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    let calls = f.calls();
    assert_eq!(
        calls,
        [Call::PromptWith("look at  and fix it".into(), vec![PromptAttachment::Upload { upload: 1, at: Some(8) }])]
    );
    // The prompt is on its way: the input holds it until the server takes it.
    assert_eq!(f.draft(), format!("look at {TOKEN} and fix it"));
    f.zone.sink.reply(2, Ok(()));
    f.settle();
    assert_eq!(f.draft(), "", "the prompt left, its marker with it");
    assert!(tokens(&mut f).is_empty());
    assert!(names(&mut f).is_empty());
}

/// A marker alone is a prompt: its text is empty and the attachment goes
/// alone.
#[test]
fn a_marker_alone_is_sent_as_a_prompt_of_no_text() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    paste(&mut f, &lines_of(300));
    f.cx.simulate_keystrokes("enter");
    f.settle();
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    assert_eq!(f.calls().last(), Some(&Call::PromptWith(String::new(), vec![PromptAttachment::Upload { upload: 1, at: Some(0) }])));
}

/// While the prompt is on its way: a marker the person deletes takes its
/// attachment from the row, and the prompt, which is taken whole, is as it
/// was sent; text typed since stays.
#[test]
fn a_marker_deleted_while_its_prompt_is_on_its_way_keeps_the_prompt_whole() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("look ");
    paste(&mut f, &lines_of(300));
    f.cx.simulate_keystrokes("enter");
    f.settle();
    f.calls();
    f.cx.simulate_keystrokes("backspace");
    f.settle();
    assert!(tokens(&mut f).is_empty(), "the person deleted it");
    assert!(names(&mut f).is_empty(), "the row lost it with its token");
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    let calls = f.calls();
    assert_eq!(
        calls,
        [Call::PromptWith("look ".into(), vec![PromptAttachment::Upload { upload: 1, at: Some(5) }])],
        "the prompt goes as the person sent it"
    );
    f.zone.sink.reply(2, Ok(()));
    f.settle();
    assert!(names(&mut f).is_empty(), "taken with its prompt");
}

/// A fixture over a zone whose session doesn't run yet, so enter holds.
fn starting() -> Fixture {
    let mut app = app();
    let zone = Zone::starting(None, &mut app);
    Fixture::over(zone, app)
}

/// Review B1: a prompt held until the session runs takes the paste it was
/// sent with, and a paste made after enter waits in the input for the next
/// prompt.
#[test]
fn a_held_prompt_leaves_a_paste_made_after_its_enter_for_the_next_prompt() {
    let mut f = starting();
    f.cx.simulate_input("look at ");
    paste(&mut f, "first\n".repeat(300).as_str());
    f.cx.simulate_keystrokes("enter");
    assert!(f.calls().is_empty(), "held");
    f.cx.simulate_input(" and");
    paste(&mut f, "second\n".repeat(300).as_str());
    f.zone.sink.running();
    f.feed(&[ready()]);
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    let calls = f.calls();
    let Some(Call::PromptWith(text, attachments)) = calls.last() else { panic!("a prompt last") };
    assert_eq!((text.as_str(), attachments.len()), ("look at ", 1));
    assert_eq!(attachments, &[PromptAttachment::Upload { upload: 1, at: Some(8) }]);
    f.zone.sink.reply(2, Ok(()));
    f.settle();
    assert_eq!(f.draft(), format!(" and{TOKEN}"), "the second paste is the next prompt's");
    assert_eq!(names(&mut f), ["pasted text 2"]);
}

/// Review B2: a held prompt the server refuses as the agent not being ready
/// is held again, and goes again with its paste.
#[test]
fn a_held_prompt_refused_as_not_ready_goes_again_with_its_paste() {
    let mut f = starting();
    f.cx.simulate_input("look at ");
    paste(&mut f, &lines_of(300));
    f.cx.simulate_keystrokes("enter");
    f.zone.sink.running();
    f.feed(&[ready()]);
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    let first = f.calls();
    assert!(matches!(first.last(), Some(Call::PromptWith(text, parts)) if text == "look at " && parts.len() == 1), "{first:?}");
    f.zone.sink.reply(2, Err(ReplyError::Failed("the agent isn't ready".into())));
    f.settle();
    f.feed(&[ready()]);
    f.settle();
    // The second send uploads the paste again, then names it in the prompt.
    f.zone.sink.reply(3, Ok(()));
    f.settle();
    let again = f.calls();
    assert!(
        matches!(again.last(), Some(Call::PromptWith(text, parts)) if text == "look at " && parts.len() == 1),
        "the second send keeps the paste: {again:?}"
    );
}

/// Review B1: the chip of a held prompt deleted before the session runs
/// doesn't change what was sent: its attachment goes, and nothing empty.
#[test]
fn a_held_prompt_goes_with_its_attachment_when_its_chip_is_deleted() {
    let mut f = starting();
    paste(&mut f, &lines_of(300));
    f.cx.simulate_keystrokes("enter");
    f.cx.simulate_keystrokes("backspace");
    f.settle();
    assert!(tokens(&mut f).is_empty());
    f.zone.sink.running();
    f.feed(&[ready()]);
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    assert_eq!(f.calls().last(), Some(&Call::PromptWith(String::new(), vec![PromptAttachment::Upload { upload: 1, at: Some(0) }])));
}

/// Review S1: while a prompt's upload runs, a paste for the next prompt is
/// its own: pasted again at once it goes in as text, not attached again,
/// and the chip of the first, deleted, doesn't change its send.
#[test]
fn a_paste_during_an_upload_is_the_next_prompts_own() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let big = lines_of(300);
    f.cx.simulate_input("look ");
    paste(&mut f, &big);
    f.cx.simulate_keystrokes("enter");
    f.settle();
    f.cx.simulate_input(" next ");
    paste(&mut f, &big);
    paste(&mut f, &big);
    assert_eq!(names(&mut f), ["pasted text"], "the second paste was inserted, not attached again");
    assert_eq!(tokens(&mut f).len(), 1, "only the first prompt's chip is left");
    assert_eq!(f.draft(), format!("look {TOKEN} next {big}"));
}

/// Review S3: a Brindle command with a chip in the input doesn't run: the
/// zone isn't closed, the draft and its attachment stay, and the line
/// beside the input says why.
#[test]
fn a_brindle_command_with_a_chip_keeps_the_draft_and_says_why() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    paste(&mut f, &lines_of(300));
    f.cx.simulate_input("/exit");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.draft(), format!("{TOKEN}/exit"));
    assert_eq!(names(&mut f), ["pasted text"]);
    assert!(f.reason().is_some_and(|why| why.contains("pasted text")), "{:?}", f.reason());
    assert!(f.calls().is_empty());
}

/// Review N8 and S6: a held paste key after a large paste: its first repeat,
/// after the system's delay, is a second paste and inserts the text; the
/// repeats after it, every 30 ms for a second, do nothing.
#[test]
fn a_held_paste_key_inserts_the_text_once() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let big = lines_of(300);
    paste(&mut f, &big);
    f.cx.write_to_clipboard(ClipboardItem::new_string(big.clone()));
    f.cx.executor().advance_clock(std::time::Duration::from_millis(500));
    f.cx.dispatch_action(brindle_ui::TextInputPaste);
    f.settle();
    assert_eq!((f.draft(), names(&mut f).len()), (big.clone(), 0), "the first repeat inserts the text");
    for _ in 0..34 {
        f.cx.executor().advance_clock(std::time::Duration::from_millis(30));
        f.cx.dispatch_action(brindle_ui::TextInputPaste);
    }
    f.settle();
    assert_eq!((f.draft(), names(&mut f).len(), tokens(&mut f).len()), (big, 0, 0), "a second of repeats added nothing");
}

/// Small text repeats as it always did.
#[test]
fn a_held_paste_key_repeats_small_text() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.write_to_clipboard(ClipboardItem::new_string("ab".into()));
    for _ in 0..3 {
        f.cx.executor().advance_clock(std::time::Duration::from_millis(30));
        f.cx.dispatch_action(brindle_ui::TextInputPaste);
    }
    f.settle();
    assert_eq!(f.draft(), "ababab");
}

/// Review N9: a paste over a selected chip replaces it, so at the limit it
/// is no ninth attachment, and it takes the name the chip leaves.
#[test]
fn a_paste_over_a_selected_chip_replaces_its_attachment() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    paste(&mut f, &lines_of(300));
    for n in 0..7 {
        let link = Draft::link(&format!("f{n}.rs"));
        f.zone.agent.update(f.cx, |agent, cx| agent.attach_draft(link, "f.rs", cx));
    }
    assert_eq!(names(&mut f).len(), 8);
    f.cx.simulate_keystrokes("ctrl-a");
    paste(&mut f, &"other\n".repeat(300));
    assert_eq!(names(&mut f).len(), 8, "the chip's attachment went, the new one took its place");
    assert!(names(&mut f).contains(&"pasted text".to_string()), "{:?}", names(&mut f));
    assert_eq!(tokens(&mut f).len(), 1);
}

/// Review N13: the input losing focus between two pastes makes the second a
/// new one.
#[test]
fn losing_focus_between_two_pastes_makes_a_second_attachment() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let big = lines_of(300);
    paste(&mut f, &big);
    // Focus listeners run for an active window only.
    f.cx.update(|window, _| window.activate_window());
    f.settle();
    let other = f.cx.update(|_, cx| cx.focus_handle());
    f.focus(&other);
    // The focus listeners run with the next frame.
    f.cx.update(|window, cx| window.draw(cx).clear(cx));
    f.settle();
    f.focus_prompt();
    f.settle();
    paste(&mut f, &big);
    assert_eq!(names(&mut f), ["pasted text", "pasted text 2"]);
}

/// A prompt the server refuses keeps its text, its marker and its
/// attachment as they were.
#[test]
fn a_refused_prompt_keeps_its_marker_and_its_attachment() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("look ");
    paste(&mut f, &lines_of(300));
    f.cx.simulate_keystrokes("enter");
    f.settle();
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    f.calls();
    f.zone.sink.reply(2, Err(ReplyError::Failed("no".into())));
    f.settle();
    assert_eq!(f.draft(), format!("look {TOKEN}"));
    assert_eq!(tokens(&mut f).len(), 1);
    assert_eq!(names(&mut f), ["pasted text"]);
}

/// The cursor after `why` puts the marker there, the rest of the text after
/// it.
#[test]
fn the_marker_goes_at_the_cursor_in_the_middle_of_the_text() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("why?");
    f.cx.simulate_keystrokes("left");
    paste(&mut f, &lines_of(300));
    assert_eq!(f.draft(), format!("why{TOKEN}?"));
    assert_eq!(tokens(&mut f)[0].0, 3);
}

/// A pointer press in the zone between two pastes makes the second a new
/// one, though it leaves the cursor where it was.
#[test]
fn a_pointer_press_between_two_pastes_makes_a_second_attachment() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let big = lines_of(300);
    paste(&mut f, &big);
    let at = f.hit_or_panic("prompt");
    f.cx.simulate_click(at, gpui::Modifiers::none());
    f.settle();
    paste(&mut f, &big);
    assert_eq!(names(&mut f), ["pasted text", "pasted text 2"]);
}

/// An input that takes no text takes no paste, large or small, and attaches
/// nothing.
#[test]
fn a_read_only_input_takes_no_paste() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.view.update(f.cx, |view, cx| {
        view.prompt.update(cx, |prompt, cx| prompt.set_status(brindle_ui::PromptStatus::Disabled, cx))
    });
    f.settle();
    paste(&mut f, &lines_of(300));
    paste(&mut f, "small");
    assert_eq!((f.draft(), names(&mut f)), (String::new(), Vec::<String>::new()));
}

fn sent_with_chip(f: &mut Fixture, text: &str, at: Option<u64>) {
    use crate::agent::transcript::{AttachmentId, Entry};
    let kept = Attachment::Text { id: AttachmentId(1), name: "pasted text".into(), bytes: 21 * 1024, at };
    f.feed(&[ready(), added(1, Entry::User { text: text.into(), attachments: vec![kept], point: None, steered: false })]);
}

/// The bounds a named element was recorded at in a frame drawn now.
fn bounds_of(f: &mut Fixture, name: &str) -> gpui::Bounds<Pixels> {
    f.record_hits();
    let found = f.cx.update(|window, cx| {
        brindle_ui::hit_targets(window, cx).iter().find(|record| record.name.as_ref() == name).map(|record| record.bounds)
    });
    found.unwrap_or_else(|| panic!("no {name}: {:?}", f.hit_names()))
}

/// Task 5.3: `look at [pasted text · 21 KiB] and fix it` is drawn in order,
/// the chip between the words on one row, and the attachment is not listed
/// again under the text.
#[test]
fn a_placed_attachment_is_a_chip_in_the_sent_message_and_not_listed_again() {
    let mut f = Fixture::new();
    sent_with_chip(&mut f, "look at  and fix it", Some(8));
    let names = f.hit_names();
    let text_name = names.iter().find(|name| name.starts_with("text:")).expect("the text").clone();
    let (chip, text) = (bounds_of(&mut f, "attachment:1:0"), bounds_of(&mut f, &text_name));
    assert!(f.cx.debug_bounds("agent-attached-text").is_none(), "no row under the text");
    assert!(chip.left() > text.left() + px(20.) && chip.right() < text.right() - px(20.), "{chip:?} in {text:?}");
    assert_eq!((chip.top(), chip.size.height), (text.top(), text.size.height), "on the text's one row");

    // Not placed: a listed item, as before.
    let mut f = Fixture::new();
    sent_with_chip(&mut f, "look at it", None);
    assert!(f.cx.debug_bounds("agent-attached-text").is_some());
    assert!(!f.hit_names().iter().any(|name| name.starts_with("text:") && name.contains("chip")));
}

/// Task 5.3: a press on the chip opens the attachment in the zone's sheet,
/// as a press on a listed one does, and closing it gives focus back to the
/// prompt.
#[test]
fn pressing_the_chip_opens_the_attachment_in_the_sheet() {
    let mut f = Fixture::new();
    sent_with_chip(&mut f, "look at  and fix it", Some(8));
    let at = f.hit_or_panic("attachment:1:0");
    f.cx.simulate_click(at, gpui::Modifiers::none());
    f.settle();
    let open = f.zone.agent.read_with(f.cx, |agent, _| agent.model().open_row());
    assert_eq!(open, Some((EntryId(1), 0)));
    let stop = f.cx.update(|window, cx| f.view.read(cx).focused_stop(window, cx));
    assert_eq!(stop.as_deref(), Some("sheet"));
    f.cx.simulate_keystrokes("escape");
    f.settle();
    let stop = f.cx.update(|window, cx| f.view.read(cx).focused_stop(window, cx));
    assert_eq!(stop.as_deref(), Some("prompt"), "no row to go back to");
}

/// A message of a chip alone has no text but the chip.
#[test]
fn a_message_of_a_chip_alone_is_drawn() {
    let mut f = Fixture::new();
    sent_with_chip(&mut f, "", Some(0));
    f.hit_or_panic("attachment:1:0");
    assert!(f.cx.debug_bounds("agent-attached-text").is_none());
}
