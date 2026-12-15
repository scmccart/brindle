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

/// A point at the end of `bounds`' first row, past its last character.
fn past_first_row(bounds: Bounds<Pixels>) -> gpui::Point<Pixels> {
    point(bounds.right() - px(1.), bounds.top() + px(2.))
}

/// A point past the end of `bounds`' last row.
fn past_last_row(bounds: Bounds<Pixels>) -> gpui::Point<Pixels> {
    point(bounds.right() - px(1.), bounds.bottom() - px(2.))
}

/// A drag from the start of text `from` to the end of text `to`'s last
/// row, then what `Copy` writes.
fn drag_copy(f: &mut Fixture, from: &str, to: &str) -> Option<String> {
    let start = text_bounds(f, from);
    let end = text_bounds(f, to);
    drag(f, on_first_row(start, px(0.)), past_last_row(end));
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    f.cx.dispatch_action(CopySelection);
    clipboard(f)
}

/// Task 4.1: a drag from a paragraph into a list selects across the
/// message's parts, the items copied after their markers.
#[test]
fn a_drag_from_a_paragraph_into_a_list() {
    let mut f = Fixture::new();
    conversation(&mut f, "Intro words.\n\n- one\n- two");
    let copied = drag_copy(&mut f, "text:2.0.0", "text:2.1.1");
    assert_eq!(copied.as_deref(), Some("Intro words.\n\n\u{2022} one\n\u{2022} two"));
}

/// Task 4.1: a drag across a table's cells and rows.
#[test]
fn a_drag_across_a_tables_cells_and_rows() {
    let mut f = Fixture::new();
    conversation(&mut f, "| h | i |\n|---|---|\n| a | b |\n| c | d |");
    // Texts in reading order: h, i, a, b, c, d.
    let copied = drag_copy(&mut f, "text:2.0.2", "text:2.0.5");
    assert_eq!(copied.as_deref(), Some("a\tb\nc\td"));
}

/// Task 4.1: a drag from a paragraph into a code block, the code copied
/// as it is.
#[test]
fn a_drag_from_a_paragraph_into_a_code_block() {
    let mut f = Fixture::new();
    conversation(&mut f, "Run:\n\n```\ncargo test\n```");
    let copied = drag_copy(&mut f, "text:2.0.0", "text:2.1.0");
    assert_eq!(copied.as_deref(), Some("Run:\n\ncargo test\n"));
}

/// Task 4.1: a drag across a long table's two parts, its texts named on
/// from the first part's (`text:N.P.K` counts on through the group).
#[test]
fn a_drag_across_a_long_tables_continued_parts() {
    let mut f = Fixture::new();
    let rows = crate::agent::markdown::TABLE_ROWS;
    let mut table = String::from("| h |\n|---|\n");
    for n in 0..=rows {
        table.push_str(&format!("| r{n} |\n"));
    }
    conversation(&mut f, &table);
    // The first part draws the head and `rows` rows; the second part's
    // one row is the group's text `rows + 1`.
    let copied = drag_copy(&mut f, &format!("text:2.0.{rows}"), &format!("text:2.0.{}", rows + 1));
    assert_eq!(copied, Some(format!("r{}\nr{rows}", rows - 1)));
}

/// Task 4.1, the spec's "A drag stops at the message's end": a drag from
/// a user message onto the reply under it selects to the user message's
/// end and nothing of the reply.
#[test]
fn a_drag_toward_the_next_message_stops_at_the_first_ones_end() {
    let mut f = Fixture::new();
    conversation(&mut f, "Hi there");
    let user = text_bounds(&mut f, "text:1.0.0");
    let reply = text_bounds(&mut f, "text:2.0.0");
    drag(&mut f, on_first_row(user, px(0.)), on_first_row(reply, reply.size.width / 2.));
    assert_eq!(selected(&mut f).as_deref(), Some("hello there"));
    // And back up from the reply onto the user message: the reply's start.
    drag(&mut f, past_first_row(reply), on_first_row(user, px(2.)));
    assert_eq!(selected(&mut f).as_deref(), Some("Hi there"));
}

/// Ten long paragraphs in one message, taller than the view in a
/// [`small_window`].
fn ten_paragraphs() -> String {
    (0..10).map(|n| format!("P{n} {}", long_paragraph())).collect::<Vec<_>>().join("\n\n")
}

/// The window at 640 by 480 pixels.
fn small_window(f: &mut Fixture) {
    f.cx.simulate_resize(gpui::size(px(640.), px(480.)));
    f.settle();
}

fn scroll_top(f: &mut Fixture) -> gpui::ListOffset {
    f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).scroll_top())
}

fn viewport(f: &mut Fixture) -> Bounds<Pixels> {
    f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).viewport()).expect("the scroller drew")
}

/// Scrolls the conversation by `delta` a view's worth at a time (the list
/// measures the items it passes as it goes), until it moves no more.
fn scroll_by(f: &mut Fixture, delta: Pixels) {
    let step = viewport(f).size.height * 0.75;
    let step = if delta < px(0.) { -step } else { step };
    let mut left = delta;
    while left.abs() > px(0.) {
        let before = scroll_top(f);
        let now = if left.abs() < step.abs() { left } else { step };
        f.view.update(f.cx, |view, cx| view.scroller.update(cx, |scroller, cx| scroller.scroll_by(now, cx)));
        f.settle();
        left -= now;
        if scroll_top(f) == before {
            break;
        }
    }
}

/// Whether the frame drawn now records text `name`.
fn drawn(f: &mut Fixture, name: &str) -> bool {
    f.hit_names().iter().any(|recorded| recorded == name)
}

/// Task 4.2, the spec's "Scrolled out of view": a selection from a long
/// message's first paragraph to its tenth copies all ten after the first
/// is scrolled out of view, by identity.
#[test]
fn a_selection_scrolled_out_of_view_still_copies() {
    let mut f = Fixture::new();
    let message = ten_paragraphs();
    conversation(&mut f, &message);
    small_window(&mut f);
    scroll_by(&mut f, px(-100_000.));
    let first = text_bounds(&mut f, "text:2.0.0");
    press_at(&mut f, on_first_row(first, px(0.)), 1, Modifiers::none());
    // Held, the view scrolls to the message's end, and the drag goes on.
    scroll_by(&mut f, px(100_000.));
    assert!(dragging(&mut f));
    let last = text_bounds(&mut f, "text:2.9.0");
    f.cx.simulate_mouse_move(past_last_row(last), Some(MouseButton::Left), Modifiers::none());
    f.settle();
    release_at(&mut f, past_last_row(last));
    assert!(!drawn(&mut f, "text:2.0.0"), "the first paragraph is out of view");
    f.cx.dispatch_action(CopySelection);
    assert_eq!(clipboard(&mut f), Some(message));
}

/// Task 4.3, the spec's "Drag below the end of the view": with the
/// pointer held still below the conversation, the view scrolls on each of
/// the executor's steps and the selection grows with the text that comes
/// into view; it stops once the message's end is in view, though the
/// message after it is not, and stays stopped.
#[test]
fn a_drag_held_below_the_view_scrolls_and_stops_at_the_messages_end() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("hello there")),
        added(2, agent(&ten_paragraphs())),
        added(3, user(&ten_paragraphs())),
        ended(StopReason::EndTurn),
    ]);
    small_window(&mut f);
    scroll_by(&mut f, px(-100_000.));
    let first = text_bounds(&mut f, "text:2.0.0");
    press_at(&mut f, on_first_row(first, px(0.)), 1, Modifiers::none());
    let below = point(first.center().x, viewport(&mut f).bottom() + px(60.));
    f.cx.simulate_mouse_move(below, Some(MouseButton::Left), Modifiers::none());
    f.settle();
    let (top, grown) = (scroll_top(&mut f), selected(&mut f).map_or(0, |text| text.len()));
    for _ in 0..5 {
        f.settle();
    }
    let (later, longer) = (scroll_top(&mut f), selected(&mut f).map_or(0, |text| text.len()));
    assert_ne!(later, top, "the view scrolls with the pointer held still");
    assert!(longer > grown, "the selection grows: {grown} then {longer}");
    assert!(dragging(&mut f));
    // On to the message's end, where it stops.
    for _ in 0..400 {
        f.settle();
    }
    let stopped = scroll_top(&mut f);
    for _ in 0..5 {
        f.settle();
    }
    assert_eq!(scroll_top(&mut f), stopped, "stopped");
    let last = text_bounds(&mut f, "text:2.9.0");
    assert!(last.bottom() <= viewport(&mut f).bottom(), "the message's end is in view");
    let ten = ten_paragraphs();
    assert_eq!(selected(&mut f).as_deref(), Some(ten.as_str()), "the whole message, nothing of the next");
    release_at(&mut f, below);
    assert_eq!(selected(&mut f), Some(ten));
}

/// Task 4.3: the release stops the edge scroll.
#[test]
fn the_release_stops_the_edge_scroll() {
    let mut f = Fixture::new();
    conversation(&mut f, &ten_paragraphs());
    small_window(&mut f);
    scroll_by(&mut f, px(-100_000.));
    let first = text_bounds(&mut f, "text:2.0.0");
    press_at(&mut f, on_first_row(first, px(0.)), 1, Modifiers::none());
    let below = point(first.center().x, viewport(&mut f).bottom() + px(60.));
    f.cx.simulate_mouse_move(below, Some(MouseButton::Left), Modifiers::none());
    f.settle();
    release_at(&mut f, below);
    let released = scroll_top(&mut f);
    for _ in 0..5 {
        f.settle();
    }
    assert_eq!(scroll_top(&mut f), released, "no scroll after the release");
    assert!(!f.view.read_with(f.cx, |view, _| view.edge_scroll.is_some()), "the edge scroll's task went");
}

/// Task 4.3, the spec's "A reply arriving during a drag": a conversation
/// following its end doesn't move the text under a held drag as a message
/// arrives, and the scroller is held only while the drag is.
#[test]
fn a_message_arriving_during_a_drag_moves_nothing_under_the_pointer() {
    let mut f = Fixture::new();
    conversation(&mut f, &long_paragraph());
    let bounds = text_bounds(&mut f, "text:2.0.0");
    press_at(&mut f, on_first_row(bounds, px(1.)), 1, Modifiers::none());
    f.cx.simulate_mouse_move(on_first_row(bounds, bounds.size.width / 2.), Some(MouseButton::Left), Modifiers::none());
    f.settle();
    let held = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow_held());
    assert!(held(&mut f), "held while the drag is");
    f.feed(&[added(3, user("a new message")), added(4, agent(&ten_paragraphs()))]);
    assert_eq!(text_bounds(&mut f, "text:2.0.0"), bounds, "the text under the pointer stayed");
    release_at(&mut f, on_first_row(bounds, bounds.size.width / 2.));
    assert!(!held(&mut f), "let go with the release");
}

/// Decision 4's risk: a drag goes on over a frame where texts have left
/// the list (an earlier entry trimmed, then the anchor's own entry
/// rewound away) without reading a layout that isn't drawn, the pointer
/// moving over where the texts were before a frame is drawn again.
#[test]
fn a_drag_goes_on_across_a_frame_where_a_text_left() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hello there")), added(2, agent(&long_paragraph())), added(3, user("third words"))]);
    let user_text = text_bounds(&mut f, "text:1.0.0");
    let reply = text_bounds(&mut f, "text:2.0.0");
    press_at(&mut f, on_first_row(reply, px(1.)), 1, Modifiers::none());
    f.zone.feed(&[Event::Trimmed { through: EntryId(1), dropped: 1 }]);
    f.cx.simulate_mouse_move(on_first_row(user_text, px(4.)), Some(MouseButton::Left), Modifiers::none());
    f.settle();
    assert!(dragging(&mut f), "the drag goes on");
    let reply = text_bounds(&mut f, "text:2.0.0");
    f.cx.simulate_mouse_move(on_first_row(reply, reply.size.width / 2.), Some(MouseButton::Left), Modifiers::none());
    f.settle();
    assert!(selected(&mut f).is_some_and(|text| long_paragraph().starts_with(&text)));
    // The anchor's entry leaves mid-drag: the selection goes, and the
    // pointer over where it was reads nothing.
    f.zone.feed(&[Event::Rewound { from: EntryId(2) }]);
    f.cx.simulate_mouse_move(on_first_row(reply, px(8.)), Some(MouseButton::Left), Modifiers::none());
    f.settle();
    release_at(&mut f, on_first_row(reply, px(8.)));
    assert_eq!(selected(&mut f), None);
    assert!(!f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow_held()), "the scroller follows again");
}

/// A press and release inside one frame (before the drag's window
/// listeners are drawn) end the drag, and the scroller follows again.
#[test]
fn a_click_inside_one_frame_ends_the_drag() {
    let mut f = Fixture::new();
    conversation(&mut f, &long_paragraph());
    let at = on_first_row(text_bounds(&mut f, "text:2.0.0"), px(3.));
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    f.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    f.settle();
    assert!(!dragging(&mut f));
    assert!(!f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow_held()));
}

/// The scroll button over a text takes its press alone: no selection
/// starts under it, and the conversation goes back to its end.
#[test]
fn a_press_on_the_scroll_button_selects_nothing_under_it() {
    let mut f = Fixture::new();
    conversation(&mut f, &ten_paragraphs());
    small_window(&mut f);
    scroll_by(&mut f, px(-600.));
    f.press("scroll-to-bottom");
    assert!(!dragging(&mut f));
    assert_eq!(selected(&mut f), None);
    let follow = f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow());
    assert_eq!(follow, brindle_ui::Follow::AtEnd);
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
