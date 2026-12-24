//! Presses on a permission request that has just moved, or just come
//! (OpenSpec change `agents-moved-request-guard`), in a GPUI test window.
//! The time is the test executor's, moved by hand: nothing here sleeps.

use super::background::{ask_event, asking, child};
use super::*;
use crate::agent::test_support::agent;
use crate::agent::transcript::{ChildState, ThreadId};

fn later(f: &mut Fixture, ms: u64) {
    f.cx.executor().advance_clock(Duration::from_millis(ms));
    f.settle();
}

/// One click of the left button at `at`, the first of its run, as two
/// clicks too far apart to be a double click each are.
fn click(f: &mut Fixture, at: gpui::Point<Pixels>) {
    f.cx.simulate_click(at, Modifiers::none());
    f.settle();
}

fn allow(thread: u32) -> String {
    format!("ask:{thread}:3:allow-once")
}

fn allowed(thread: u32) -> Call {
    Call::AnswerIn(thread, 3, Some("allow-once".into()))
}

/// Subagent `thread`'s request went: answered, withdrawn, or its subagent
/// ended.
fn settled(thread: u32) -> Event {
    Event::AskSettled { thread: ThreadId(thread), entry: EntryId(3) }
}

/// Two subagents asking, on screen for a while, the pointer resting on the
/// second's `Allow once`; and where that is.
fn resting_on_the_second() -> (Fixture, gpui::Point<Pixels>) {
    let mut f = asking((800., 600.), 40, &["npm test", "rm -r build"]);
    let at = f.hit_or_panic(&allow(2));
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.rest();
    (f, at)
}

/// Whether subagent `thread`'s `Allow once` is under `at`.
fn under(f: &mut Fixture, thread: u32, at: gpui::Point<Pixels>) -> bool {
    let button = f.hit_or_panic(&allow(thread));
    (button.y - at.y).abs() < px(8.) && (button.x - at.x).abs() < px(8.)
}

/// The spec's "Two slow clicks": the second click, too late for a double
/// click, lands on the request that slid under the pointer, and answers
/// nothing; one more, half a second after the slide, answers it.
#[test]
fn a_second_slow_click_never_answers_the_request_that_slid_under_it() {
    let (mut f, at) = resting_on_the_second();
    click(&mut f, at);
    assert_eq!(f.calls(), [allowed(2)]);
    f.feed(&[settled(2)]);
    assert!(under(&mut f, 1, at), "the first request is under the pointer now");
    later(&mut f, 400);
    click(&mut f, at);
    assert_eq!(f.calls(), [], "a click meant for the second");
    later(&mut f, 100);
    click(&mut f, at);
    assert_eq!(f.calls(), [allowed(1)], "half a second on, a click is meant for what is there");
}

/// The spec's "Withdrawn under the pointer": the request goes by itself as
/// the person clicks on it. The click does nothing at all: focus, the
/// selection, and what is open stay as they were.
#[test]
fn a_click_on_a_request_withdrawn_under_the_pointer_does_nothing() {
    let (mut f, at) = resting_on_the_second();
    let first = f.view.read_with(f.cx, |view, _| view.ask_handle(ThreadId(1), EntryId(3), "reject-once").cloned()).expect("a button");
    f.focus(&first);
    let before = f.focused();
    f.feed(&[settled(2)]);
    assert!(under(&mut f, 1, at));
    click(&mut f, at);
    assert_eq!(f.calls(), []);
    assert_eq!(f.focused(), before, "no focus moved, to the button or to the prompt");
    f.rest();
    click(&mut f, at);
    assert_eq!(f.calls(), [allowed(1)]);
}

/// The spec's "A new request under a resting pointer", with nothing there
/// before, and with another request there that it pushed up.
#[test]
fn a_click_on_a_request_that_just_came_answers_nothing() {
    for waiting in [false, true] {
        let mut f = asking((800., 600.), 40, if waiting { &["npm test"] } else { &[] });
        f.feed(&[child(9, None, ChildState::Running)]);
        f.rest();
        f.feed(&[ask_event(9, 3, "rm -r build")]);
        let at = f.hit_or_panic(&allow(9));
        f.cx.simulate_mouse_move(at, None, Modifiers::none());
        click(&mut f, at);
        assert_eq!(f.calls(), [], "waiting: {waiting}");
        f.rest();
        click(&mut f, at);
        assert_eq!(f.calls(), [allowed(9)], "waiting: {waiting}");
    }
}

/// The conversation's own requests are guarded the same way: a second one
/// comes at the end, exactly where the first was waiting for a click.
#[test]
fn a_main_request_that_takes_anothers_place_is_guarded_too() {
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(800.), px(600.)));
    f.feed(&[ready(), added(1, user("go")), working(), added(2, permission())]);
    let at = f.hit_or_panic("permission:2:allow-once");
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.rest();
    f.calls();
    f.feed(&[added(3, permission())]);
    assert_eq!(f.hit_or_panic("permission:3:allow-once"), at, "under the pointer");
    click(&mut f, at);
    assert_eq!(f.calls(), []);
    f.rest();
    click(&mut f, at);
    assert_eq!(f.calls(), [Call::Answer(3, Some("allow-once".into()))]);
}

/// A request whose buttons were covered, by a sheet over the zone, was not
/// in place: a click at its button right after the cover goes is held back,
/// and the half second starts when it goes (`agents-sent-files`, the image
/// view over the conversation).
#[test]
fn a_request_covered_for_a_while_is_guarded_when_it_is_uncovered() {
    use crate::agent::model::ZoneSheet;
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(800.), px(600.)));
    f.feed(&[ready(), added(1, user("go")), working(), added(2, permission())]);
    let at = f.hit_or_panic("permission:2:allow-once");
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.rest();
    f.calls();
    f.zone.agent.update(f.cx, |agent, cx| {
        agent.open_sheet(ZoneSheet::Message { entry: EntryId(1) }, cx);
    });
    f.settle();
    f.rest();
    f.rest();
    f.zone.agent.update(f.cx, |agent, cx| agent.close_sheet(cx));
    f.settle();
    click(&mut f, at);
    assert_eq!(f.calls(), [], "it was covered a moment ago");
    f.rest();
    click(&mut f, at);
    assert_eq!(f.calls(), [Call::Answer(2, Some("allow-once".into()))]);
}

/// The spec's "While the agent writes": text below a waiting request moves
/// it up a line at a time while the end is followed, and text above it
/// pushes it down once the person has scrolled away. A click where its
/// button is now answers it, at any moment of the writing.
#[test]
fn a_request_is_answerable_while_text_moves_it() {
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(800.), px(700.)));
    f.feed(&[ready(), added(1, user("go")), working(), added(2, permission()), added(3, agent("Line 0"))]);
    streams(&mut f, 3, "permission:2:allow-once", Call::Answer(2, Some("allow-once".into())), -100.);

    let mut f = asking((800., 700.), 40, &["npm test", "rm -r build"]);
    let middle = bounds_of(&mut f, "message-scroller").center();
    wheel(&mut f, middle, -20.);
    streams(&mut f, 41, &allow(1), allowed(1), 100.);
}

/// Six lines written to message `entry`, 150 ms apart, `button` pressed
/// after each: every press gives `call`, and in all it moved by `far` or
/// more.
fn streams(f: &mut Fixture, entry: u64, button: &str, call: Call, far: f32) {
    f.rest();
    f.calls();
    let start = f.hit_or_panic(button);
    let mut last = start;
    for line in 1..=6 {
        f.feed(&[Event::Appended { id: EntryId(entry), text: format!("  \nLine {line}") }]);
        later(f, 130);
        last = f.hit_or_panic(button);
        click(f, last);
        assert_eq!(f.calls(), std::slice::from_ref(&call), "{button} after line {line}");
    }
    let moved = f32::from(last.y - start.y);
    assert!(moved.abs() >= far.abs() && moved.signum() == far.signum(), "{button} moved by {moved}");
}

/// Several requests worked through without moving the pointer: each next
/// one takes a click from half a second after it came under the pointer.
#[test]
fn several_requests_are_answered_one_click_each_half_second() {
    let mut f = asking((800., 600.), 40, &["a", "b", "c", "d"]);
    let at = f.hit_or_panic(&allow(4));
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.rest();
    for thread in (1..=4).rev() {
        assert!(under(&mut f, thread, at), "{thread}");
        click(&mut f, at);
        assert_eq!(f.calls(), [allowed(thread)]);
        f.feed(&[settled(thread)]);
        f.rest();
    }
}

/// A request that stays where it is while another goes takes a click at
/// once: from the top down, the pointer moving to each.
#[test]
fn a_request_that_kept_its_place_is_answered_at_once() {
    let mut f = asking((800., 600.), 40, &["npm test", "rm -r build"]);
    let first = f.hit_or_panic(&allow(1));
    click(&mut f, first);
    let second = f.hit_or_panic(&allow(2));
    f.feed(&[settled(1)]);
    assert_eq!(f.hit_or_panic(&allow(2)), second, "the end is followed: the last request stays");
    click(&mut f, second);
    assert_eq!(f.calls(), [allowed(1), allowed(2)]);
}

/// The spec's "From the keyboard": enter and space answer a request that
/// came or moved this instant.
#[test]
fn enter_and_space_answer_a_request_that_just_moved() {
    for key in ["enter", "space"] {
        let (mut f, _) = resting_on_the_second();
        f.feed(&[settled(2), child(9, None, ChildState::Running), ask_event(9, 3, "make")]);
        for thread in [1, 9] {
            let button = f.view.read_with(f.cx, |view, _| view.ask_handle(ThreadId(thread), EntryId(3), "allow-once").cloned());
            f.focus(&button.expect("a button"));
            f.cx.simulate_keystrokes(key);
            f.settle();
            assert_eq!(f.calls(), [allowed(thread)], "{key}");
        }
    }
}

/// The person's own scroll isn't a move: a request the wheel or a page key
/// brings under the pointer takes a click at once. One that slid there just
/// before the wheel moved still doesn't.
#[test]
fn the_persons_own_scroll_holds_nothing_back() {
    let mut f = asking((800., 400.), 40, &["npm test", "rm -r build"]);
    let middle = bounds_of(&mut f, "message-scroller").center();
    wheel(&mut f, middle, -60.);
    let at = f.hit_or_panic(&allow(1));
    click(&mut f, at);
    assert_eq!(f.calls(), [allowed(1)], "by the wheel");
    page_up(&mut f);
    page_up(&mut f);
    f.rest();
    f.view.update(f.cx, |view, cx| view.scroll_to_end(cx));
    f.settle();
    let at = f.hit_or_panic(&allow(2));
    click(&mut f, at);
    assert_eq!(f.calls(), [allowed(2)], "from out of view, by a key");

    let (mut f, _) = resting_on_the_second();
    f.feed(&[settled(2)]);
    let middle = bounds_of(&mut f, "message-scroller").center();
    wheel(&mut f, middle, -20.);
    let at = f.hit_or_panic(&allow(1));
    click(&mut f, at);
    assert_eq!(f.calls(), [], "a slide the wheel followed");
}

/// Nor is the person resizing the window.
#[test]
fn the_persons_own_resize_holds_nothing_back() {
    let (mut f, at) = resting_on_the_second();
    f.cx.simulate_resize(gpui::size(px(800.), px(400.)));
    f.settle();
    let now = f.hit_or_panic(&allow(2));
    assert!(now.y < at.y - px(150.), "it moved up, {at:?} to {now:?}");
    click(&mut f, now);
    assert_eq!(f.calls(), [allowed(2)]);
}

/// A row that grows by many lines at once moves a request far, with no
/// other request near: that is held back as well.
#[test]
fn a_request_a_growing_row_moved_far_is_held_back() {
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(800.), px(900.)));
    f.feed(&[ready(), added(1, user("go")), working(), added(2, permission()), added(3, agent("Line 0"))]);
    f.rest();
    f.calls();
    let before = f.hit_or_panic("permission:2:allow-once");
    f.feed(&[Event::Appended { id: EntryId(3), text: "  \nLine".repeat(12) }]);
    let at = f.hit_or_panic("permission:2:allow-once");
    assert!(at.y < before.y - px(200.), "{before:?} to {at:?}");
    click(&mut f, at);
    assert_eq!(f.calls(), []);
    f.rest();
    click(&mut f, at);
    assert_eq!(f.calls(), [Call::Answer(2, Some("allow-once".into()))]);
}

/// OpenSpec change `agents-permission-looks`: a wrapped option, taller than
/// a short one, is guarded like it: a click on it right after its request
/// came under the pointer answers nothing, and one half a second on does.
#[test]
fn a_wrapped_option_is_guarded_like_a_short_one() {
    use super::permission_with_long_options;
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(500.), px(900.)));
    f.feed(&[ready(), added(1, user("go")), working(), added(2, permission_with_long_options())]);
    let at = f.hit_or_panic("permission:2:allow-always");
    let wrapped = bounds_of(&mut f, "confirmation-button-1");
    assert!(wrapped.contains(&at) && wrapped.size.height > bounds_of(&mut f, "confirmation-button-0").size.height, "{wrapped:?}");
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.rest();
    f.calls();
    f.feed(&[added(3, permission_with_long_options())]);
    assert_eq!(f.hit_or_panic("permission:3:allow-always"), at, "under the pointer");
    click(&mut f, at);
    assert_eq!(f.calls(), []);
    f.rest();
    click(&mut f, at);
    assert_eq!(f.calls(), [Call::Answer(3, Some("allow-always".into()))]);
}
