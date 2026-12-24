//! A user message is one bubble (OpenSpec change
//! `agents-user-bubble-one-part`, tasks 3.2 to 3.4): its text and its
//! attachments in one, a long one trimmed with a button for the whole in the
//! zone's sheet, selected there as in the conversation.

use gpui::{Bounds, MouseButton, MouseDownEvent, point};

use super::*;
use crate::agent::transcript::{AttachmentId, Entry};

/// A line long enough to wrap at any window width.
fn long_line() -> String {
    (0..80).map(|n| format!("word{n}")).collect::<Vec<_>>().join(" ")
}

fn sent(f: &mut Fixture, text: &str, attachments: Vec<Attachment>) {
    f.feed(&[ready(), added(1, Entry::User { text: text.into(), attachments, point: None, steered: false })]);
}

fn kept(name: &str) -> Attachment {
    Attachment::Text { id: AttachmentId(1), name: name.into(), bytes: 2, at: None }
}

/// The bounds `name` painted at in a frame drawn now.
fn named(f: &mut Fixture, name: &str) -> Bounds<Pixels> {
    f.record_hits();
    let found = f.cx.update(|window, cx| {
        brindle_ui::hit_targets(window, cx).iter().find(|record| record.name.as_ref() == name).map(|record| record.bounds)
    });
    found.unwrap_or_else(|| panic!("no {name} recorded: {:?}", f.hit_names()))
}

fn contains(outer: Bounds<Pixels>, inner: Bounds<Pixels>) -> bool {
    outer.left() <= inner.left() && outer.top() <= inner.top() && outer.right() >= inner.right() && outer.bottom() >= inner.bottom()
}

/// A paragraph wider than the row, a blank line and `ok` are one bubble,
/// four fifths of the row, ending at its end, whose one text keeps the
/// blank line; a short line and `ok` are one bubble too.
#[test]
fn a_message_with_a_blank_line_is_one_bubble_four_fifths_wide() {
    let mut f = Fixture::new();
    let text = format!("{}\n\nok", long_line());
    sent(&mut f, &text, Vec::new());
    let names = f.hit_names();
    assert!(names.contains(&"text:1.0.0".to_string()), "{names:?}");
    assert!(!names.iter().any(|name| name.starts_with("text:1.1")), "one text: {names:?}");
    assert!(f.cx.debug_bounds("agent-part 1-0").is_some());
    assert!(f.cx.debug_bounds("agent-part 1-1").is_none(), "one part");
    let bubble = f.cx.debug_bounds("bubble").expect("the person's bubble");
    let list = f.cx.debug_bounds("message-scroller").expect("the list");
    let ratio = bubble.size.width / list.size.width;
    assert!(ratio > 0.7 && ratio <= 0.8, "four fifths of the row: {bubble:?} in {list:?}");
    assert!(bubble.right() <= list.right() && bubble.right() > list.right() - px(32.), "ends at the row's end: {bubble:?}");
    let whole = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks()[0].body.clone());
    let BlockBody::UserText { text: shown, shown: UserShown::Whole, .. } = whole else { panic!("{whole:?}") };
    assert_eq!(shown.as_ref(), text, "the blank line kept");

    let mut alone = Fixture::new();
    sent(&mut alone, "a short line", Vec::new());
    let line = alone.cx.debug_bounds("bubble").expect("the bubble of the line alone");

    let mut f = Fixture::new();
    sent(&mut f, "a short line\n\nok", Vec::new());
    assert!(f.cx.debug_bounds("agent-part 1-1").is_none());
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().len()), 1);
    let bubble = f.cx.debug_bounds("bubble").expect("the bubble");
    assert_eq!(bubble.size.width, line.size.width, "as wide as `a short line` and its padding: {bubble:?} {line:?}");
    assert!(bubble.size.height > line.size.height, "holding `ok` too");
}

/// A message's attachments are drawn inside its bubble, under its text.
#[test]
fn a_messages_attachments_are_inside_its_bubble() {
    let mut f = Fixture::new();
    sent(&mut f, "see this", vec![kept("out")]);
    let bubble = f.cx.debug_bounds("bubble").expect("the person's bubble");
    let text = named(&mut f, "text:1.0.0");
    let row = f.cx.debug_bounds("agent-attached-text").expect("the attachment's row");
    assert!(contains(bubble, row), "{row:?} in {bubble:?}");
    assert!(row.top() >= text.bottom(), "under the text: {row:?} under {text:?}");
    assert!(f.cx.debug_bounds("agent-part 1-1").is_none(), "no bubble of its own");
}

/// 300 lines past the trim: the bubble holds the first 200 and says how
/// many are left, with its attachment under; the button's stop opens the
/// whole in the sheet (focus inside, titled, sized), escape closes it and
/// gives focus back to the button.
#[test]
fn a_long_message_is_trimmed_and_opens_whole_in_the_sheet() {
    let mut f = Fixture::new();
    let text = lines_of(300);
    sent(&mut f, &text, vec![kept("out")]);
    let blocks = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().to_vec());
    assert_eq!(blocks.len(), 1);
    let BlockBody::UserText { text: shown, shown: UserShown::Trimmed { more_lines, .. }, attached, .. } = &blocks[0].body else {
        panic!("{:?}", blocks[0].body)
    };
    assert_eq!((shown.lines().count(), *more_lines, attached.len()), (200, 100, 1));
    let bubble = f.cx.debug_bounds("bubble").expect("the bubble");
    let more = f.cx.debug_bounds("agent-user-more").expect("the note");
    let button = named(&mut f, "show-message:1");
    let row = f.cx.debug_bounds("agent-attached-text").expect("the attachment");
    assert!(contains(bubble, more) && contains(bubble, button) && contains(bubble, row), "all inside {bubble:?}");
    assert!(more.bottom() <= button.top() && button.bottom() <= row.top(), "the note, the button, the row: {more:?} {button:?} {row:?}");

    // The button is a focus stop; enter opens the sheet.
    f.focus_prompt();
    let mut stop = None;
    for _ in 0..8 {
        f.cx.simulate_keystrokes("tab");
        stop = stop_of(&mut f);
        if stop.as_deref() == Some("show-message:1") {
            break;
        }
    }
    assert_eq!(stop.as_deref(), Some("show-message:1"));
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Message { entry: EntryId(1) });
    assert_eq!(stop_of(&mut f).as_deref(), Some("sheet"), "focus went into the sheet");
    assert!(f.cx.debug_bounds("agent-sheet-text").is_some(), "the whole text is drawn");
    let items = f.view.read_with(f.cx, |view, _| view.sheet_items.clone());
    assert_eq!(items, [SheetItem::Message(EntryId(1), text.clone().into())], "the whole message, one item");
    assert!(f.cx.debug_bounds("ui-sheet-title").is_some() && f.cx.debug_bounds("ui-sheet-description").is_some());
    // The sheet's size in words (300 lines of `line N\n`: 10 of 7 bytes, 90
    // of 8 and 200 of 9, 2,590 bytes), worked out once when it opened.
    assert_eq!(f.view.read_with(f.cx, |view, _| view.sheet_description.clone()).as_deref(), Some("300 lines \u{b7} 2.5 KiB"));
    f.cx.simulate_keystrokes("escape");
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Closed);
    assert_eq!(stop_of(&mut f).as_deref(), Some("show-message:1"), "back to the button");
}

/// A message under the trim has no note and no button.
#[test]
fn a_short_message_has_no_button() {
    let mut f = Fixture::new();
    sent(&mut f, &lines_of(10), Vec::new());
    assert!(f.cx.debug_bounds("agent-user-more").is_none());
    assert!(!f.hit_names().iter().any(|name| name.starts_with("show-message")));
}

fn press_at(f: &mut Fixture, at: gpui::Point<Pixels>) {
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    f.settle();
}

fn selected(f: &mut Fixture) -> Option<String> {
    f.zone.agent.read_with(f.cx, |agent, _| agent.model().selection_text(agent.model().shown_which()))
}

/// A drag in the sheet's text selects there and takes the conversation's
/// selection (the zone has one), `Copy` writes what it selected, and the
/// footer's `Copy` writes the whole message.
#[test]
fn a_drag_in_the_sheet_selects_there_and_the_footer_copies_the_whole() {
    let mut f = Fixture::new();
    let text = lines_of(300);
    sent(&mut f, &text, Vec::new());
    // A selection in the bubble first.
    let bubble_text = named(&mut f, "text:1.0.0");
    press_at(&mut f, point(bubble_text.left() + px(1.), bubble_text.top() + px(2.)));
    f.cx.simulate_mouse_move(point(bubble_text.left() + px(30.), bubble_text.top() + px(2.)), Some(MouseButton::Left), Modifiers::none());
    f.cx.simulate_mouse_up(point(bubble_text.left() + px(30.), bubble_text.top() + px(2.)), MouseButton::Left, Modifiers::none());
    f.settle();
    let before = selected(&mut f).expect("selected in the conversation");

    f.cx.update(|window, cx| f.view.update(cx, |view, cx| view.show_message(EntryId(1), window, cx)));
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Message { entry: EntryId(1) });
    let sheet_text = f.cx.debug_bounds("agent-sheet-text").expect("the sheet's text");
    let from = point(sheet_text.left() + px(1.), sheet_text.top() + px(2.));
    let to = point(sheet_text.left() + px(200.), sheet_text.top() + px(2.));
    press_at(&mut f, from);
    f.cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    f.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    f.settle();
    let picked = selected(&mut f).expect("selected in the sheet");
    assert!(!picked.is_empty() && picked.len() < text.len() / 2 && text.starts_with(&picked), "{picked:?}");
    assert_ne!(picked, before, "the sheet's drag replaced the conversation's selection");
    f.cx.dispatch_action(crate::actions::Copy);
    assert_eq!(f.cx.read_from_clipboard().and_then(|item| item.text()), Some(picked));

    // The footer's Copy writes the whole message.
    let copy = named(&mut f, "sheet:copy");
    f.cx.simulate_click(copy.center(), Modifiers::none());
    f.settle();
    assert_eq!(f.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(text.as_str()));
}
