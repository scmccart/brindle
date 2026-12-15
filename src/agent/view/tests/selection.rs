//! Selecting and copying the conversation's text in a GPUI test window
//! (OpenSpec change `agents-chat-selection`, tasks 3.3 and 3.4): presses,
//! drags and copy keys through the window's own dispatch.

use gpui::{Bounds, MouseButton, MouseDownEvent, point};

use super::*;
use crate::actions::Copy as CopySelection;
use crate::agent::test_support::agent;

/// A paragraph long enough to wrap at any window width, so its first row
/// fills the text's width.
fn long_paragraph() -> String {
    (0..80).map(|n| format!("word{n}")).collect::<Vec<_>>().join(" ")
}

/// A ready zone with a user message (entry 1) and an agent reply (entry 2)
/// of `reply`.
fn conversation(f: &mut Fixture, reply: &str) {
    f.feed(&[ready(), added(1, user("hello there")), added(2, agent(reply)), ended(StopReason::EndTurn)]);
}

/// The bounds text `name` (`text:N.P.K`) painted at in a frame drawn now.
fn text_bounds(f: &mut Fixture, name: &str) -> Bounds<Pixels> {
    f.record_hits();
    let found = f.cx.update(|window, cx| {
        brindle_ui::hit_targets(window, cx).iter().find(|record| record.name.as_ref() == name).map(|record| record.bounds)
    });
    found.unwrap_or_else(|| panic!("no {name} recorded: {:?}", f.hit_names()))
}

/// A point `dx` across and 2px down into `bounds`, on its first row.
fn on_first_row(bounds: Bounds<Pixels>, dx: Pixels) -> gpui::Point<Pixels> {
    point(bounds.left() + dx, bounds.top() + px(2.))
}

/// A press of the left button at `at` with `clicks` and `modifiers`, the
/// pointer moved there first, and a frame after it.
fn press_at(f: &mut Fixture, at: gpui::Point<Pixels>, clicks: usize, modifiers: Modifiers) {
    f.cx.simulate_mouse_move(at, None, modifiers);
    f.cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: at, modifiers, click_count: clicks, first_mouse: false });
    f.settle();
}

fn release_at(f: &mut Fixture, at: gpui::Point<Pixels>) {
    f.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    f.settle();
}

/// A drag from `from` to `to`: down, a move with the button held, up.
fn drag(f: &mut Fixture, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
    press_at(f, from, 1, Modifiers::none());
    f.cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    f.settle();
    release_at(f, to);
}

/// What `Copy` would give from the shown conversation now.
fn selected(f: &mut Fixture) -> Option<String> {
    f.zone.agent.read_with(f.cx, |agent, _| agent.model().selection_text(agent.model().shown_which()))
}

fn dragging(f: &mut Fixture) -> bool {
    f.zone.agent.read_with(f.cx, |agent, _| agent.model().selection_of(Which::Main).dragging())
}

fn clipboard(f: &mut Fixture) -> Option<String> {
    f.cx.read_from_clipboard().and_then(|item| item.text())
}

/// A drag over part of a paragraph selects from where it went down to
/// where it came up, by characters; the release makes it, and `Copy`
/// writes it.
#[test]
fn a_drag_over_part_of_a_paragraph_selects_it() {
    let mut f = Fixture::new();
    let paragraph = long_paragraph();
    conversation(&mut f, &paragraph);
    let bounds = text_bounds(&mut f, "text:2.0.0");
    press_at(&mut f, on_first_row(bounds, px(1.)), 1, Modifiers::none());
    assert!(dragging(&mut f), "the press starts a drag");
    f.cx.simulate_mouse_move(on_first_row(bounds, bounds.size.width / 2.), Some(MouseButton::Left), Modifiers::none());
    f.settle();
    let during = selected(&mut f).expect("the drag selects as it goes");
    release_at(&mut f, on_first_row(bounds, bounds.size.width / 2.));
    assert!(!dragging(&mut f), "the release ends it");
    let text = selected(&mut f).expect("a made selection");
    assert_eq!(text, during);
    assert!(text.len() > 4 && text.len() < paragraph.len() / 2, "{text:?}");
    assert!(paragraph.starts_with(&text), "{text:?} starts where the drag went down");
    f.cx.dispatch_action(CopySelection);
    assert_eq!(clipboard(&mut f), Some(text));
}

/// A user message's part is a text too, named `text:N.P.0`.
#[test]
fn a_drag_over_a_user_message_selects_it() {
    let mut f = Fixture::new();
    conversation(&mut f, "Hi.");
    let bounds = text_bounds(&mut f, "text:1.0.0");
    drag(&mut f, on_first_row(bounds, px(0.)), on_first_row(bounds, bounds.size.width));
    assert_eq!(selected(&mut f).as_deref(), Some("hello there"), "past its end: to its end");
}

/// A double click takes the word under it, and a third click keeps the
/// word (it acts as a second: no line selection).
#[test]
fn a_double_click_takes_a_word_and_a_third_keeps_it() {
    let mut f = Fixture::new();
    conversation(&mut f, &long_paragraph());
    let bounds = text_bounds(&mut f, "text:2.0.0");
    let at = on_first_row(bounds, px(3.));
    press_at(&mut f, at, 1, Modifiers::none());
    press_at(&mut f, at, 2, Modifiers::none());
    release_at(&mut f, at);
    assert_eq!(selected(&mut f).as_deref(), Some("word0"));
    press_at(&mut f, at, 3, Modifiers::none());
    release_at(&mut f, at);
    assert_eq!(selected(&mut f).as_deref(), Some("word0"), "a third click acts as a double");
}

/// A shift press moves a made selection's head, the anchor kept.
#[test]
fn a_shift_press_extends_the_selection() {
    let mut f = Fixture::new();
    let paragraph = long_paragraph();
    conversation(&mut f, &paragraph);
    let bounds = text_bounds(&mut f, "text:2.0.0");
    drag(&mut f, on_first_row(bounds, px(1.)), on_first_row(bounds, bounds.size.width / 4.));
    let short = selected(&mut f).expect("a selection");
    press_at(&mut f, on_first_row(bounds, bounds.size.width / 2.), 1, Modifiers::shift());
    release_at(&mut f, on_first_row(bounds, bounds.size.width / 2.));
    let long = selected(&mut f).expect("still one");
    assert!(long.len() > short.len() && long.starts_with(&short), "{short:?} then {long:?}");
    assert!(paragraph.starts_with(&long));
}

/// A press that no text took clears the selection; a press on a text
/// starts another.
#[test]
fn a_press_elsewhere_clears_the_selection() {
    let mut f = Fixture::new();
    conversation(&mut f, &long_paragraph());
    let bounds = text_bounds(&mut f, "text:2.0.0");
    drag(&mut f, on_first_row(bounds, px(1.)), on_first_row(bounds, bounds.size.width / 2.));
    assert!(selected(&mut f).is_some());
    let user = text_bounds(&mut f, "text:1.0.0");
    // Beside the user's bubble, at the row's start: no text there.
    let beside = point(px(2.), user.center().y);
    press_at(&mut f, beside, 1, Modifiers::none());
    release_at(&mut f, beside);
    assert_eq!(selected(&mut f), None);
}

/// A plain drag that starts on a link selects and opens nothing: a link
/// takes a press only with ctrl held.
#[test]
fn a_plain_drag_over_a_link_opens_nothing() {
    let mut f = Fixture::new();
    let reply = format!("[a link](brindle-test://nowhere) then {}", long_paragraph());
    conversation(&mut f, &reply);
    let asked = Rc::new(RefCell::new(Vec::<String>::new()));
    let (confirms, fails) = (asked.clone(), asked.clone());
    let _confirm = f.cx.update(|_, cx| {
        cx.subscribe(&f.view, move |_, event: &ConfirmLink, _| confirms.borrow_mut().push(event.uri.clone()))
    });
    let _fail = f.cx.update(|_, cx| {
        cx.subscribe(&f.view, move |_, event: &LinkFailed, _| fails.borrow_mut().push(event.0.clone()))
    });
    let link = f.hit_or_panic("link:2.0.0");
    let bounds = text_bounds(&mut f, "text:2.0.0");
    drag(&mut f, link, on_first_row(bounds, bounds.size.width / 2.));
    let text = selected(&mut f).expect("the drag selects");
    assert!(text.starts_with("a link"), "{text:?}");
    assert!(asked.borrow().is_empty(), "the link did nothing: {:?}", asked.borrow());
}

/// Text streaming into the selected message mid-drag (a new paragraph
/// after it, then more text in it) keeps the selection, and the drag goes
/// on over the frame drawn since.
#[test]
fn a_drag_goes_on_while_the_message_streams() {
    let mut f = Fixture::new();
    let paragraph = long_paragraph();
    f.feed(&[ready(), added(1, user("hello there")), working(), added(2, agent(&paragraph))]);
    let bounds = text_bounds(&mut f, "text:2.0.0");
    press_at(&mut f, on_first_row(bounds, px(1.)), 1, Modifiers::none());
    f.cx.simulate_mouse_move(on_first_row(bounds, bounds.size.width / 4.), Some(MouseButton::Left), Modifiers::none());
    f.settle();
    let before = selected(&mut f).expect("a selection");
    f.feed(&[Event::Appended { id: EntryId(2), text: "\n\nA second paragraph.".into() }]);
    assert!(dragging(&mut f), "still dragging");
    assert_eq!(selected(&mut f), Some(before.clone()), "the append keeps it");
    let bounds = text_bounds(&mut f, "text:2.0.0");
    f.cx.simulate_mouse_move(on_first_row(bounds, bounds.size.width / 2.), Some(MouseButton::Left), Modifiers::none());
    f.settle();
    release_at(&mut f, on_first_row(bounds, bounds.size.width / 2.));
    let after = selected(&mut f).expect("a selection");
    assert!(after.len() > before.len() && after.starts_with(&before), "{before:?} then {after:?}");
}

/// Focus stays in the prompt through a press and a drag on text.
#[test]
fn focus_stays_in_the_prompt() {
    let mut f = Fixture::new();
    conversation(&mut f, &long_paragraph());
    let prompt = f.prompt_handle();
    let bounds = text_bounds(&mut f, "text:2.0.0");
    drag(&mut f, on_first_row(bounds, px(1.)), on_first_row(bounds, bounds.size.width / 2.));
    assert_eq!(f.focused(), Some(prompt), "the prompt keeps focus");
    assert!(selected(&mut f).is_some());
}

/// Task 3.4: each copy key copies the conversation's selection while the
/// prompt has none; with a selection in the prompt (which clears the
/// conversation's) it copies the prompt's.
#[test]
fn each_copy_key_copies_the_selection_the_zone_has() {
    let mut f = Fixture::new();
    conversation(&mut f, &long_paragraph());
    let bounds = text_bounds(&mut f, "text:2.0.0");
    for key in ["ctrl-c", "ctrl-shift-c", "ctrl-insert"] {
        drag(&mut f, on_first_row(bounds, px(1.)), on_first_row(bounds, bounds.size.width / 3.));
        let text = selected(&mut f).expect("a selection");
        f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
        f.focus_prompt();
        f.cx.simulate_keystrokes(key);
        assert_eq!(clipboard(&mut f), Some(text), "{key}");
    }
    // A selection made in the prompt clears the conversation's, and the
    // keys copy the prompt's.
    f.cx.simulate_input("typed words");
    f.cx.simulate_keystrokes("ctrl-a");
    f.settle();
    assert_eq!(selected(&mut f), None, "one selection per zone");
    for key in ["ctrl-c", "ctrl-shift-c", "ctrl-insert"] {
        f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
        f.cx.simulate_keystrokes(key);
        assert_eq!(clipboard(&mut f).as_deref(), Some("typed words"), "{key}");
    }
    // A conversation press collapses the prompt's selection.
    drag(&mut f, on_first_row(bounds, px(1.)), on_first_row(bounds, bounds.size.width / 3.));
    let (start, end) = f.view.read_with(f.cx, |view, cx| {
        let range = view.prompt.read(cx).area().read(cx).selection();
        (range.start, range.end)
    });
    assert_eq!(start, end, "the prompt's selection collapsed");
    let text = selected(&mut f).expect("the conversation's");
    f.cx.simulate_keystrokes("ctrl-c");
    assert_eq!(clipboard(&mut f), Some(text));
}

/// `Copy` with nothing selected leaves the clipboard alone.
#[test]
fn copy_with_nothing_selected_leaves_the_clipboard() {
    let mut f = Fixture::new();
    conversation(&mut f, "Hello!");
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    f.cx.dispatch_action(CopySelection);
    f.cx.simulate_keystrokes("ctrl-c");
    assert_eq!(clipboard(&mut f).as_deref(), Some("before"));
}

/// Decision 11: finishing a selection (a drag's release, a double click)
/// writes neither the clipboard, even with `copy_on_select` on, nor the
/// primary selection.
#[test]
fn a_finished_selection_writes_nothing() {
    let mut f = Fixture::with_config(Some("copy_on_select = true\n"));
    conversation(&mut f, &long_paragraph());
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    let bounds = text_bounds(&mut f, "text:2.0.0");
    drag(&mut f, on_first_row(bounds, px(1.)), on_first_row(bounds, bounds.size.width / 2.));
    assert!(selected(&mut f).is_some());
    let at = on_first_row(bounds, px(3.));
    press_at(&mut f, at, 2, Modifiers::none());
    release_at(&mut f, at);
    assert_eq!(selected(&mut f).as_deref(), Some("word0"));
    assert_eq!(clipboard(&mut f).as_deref(), Some("before"), "the clipboard is untouched");
    let primary = f.cx.update(|_, cx| crate::primary::read_primary(cx).and_then(|item| item.text()));
    assert_eq!(primary, None, "the primary selection is untouched");
}
