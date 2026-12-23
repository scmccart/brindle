//! The zone's hover cards, the prompt input's Context and the git row's,
//! take the pointer from what they are drawn over, and keep the hover
//! card's own behaviour: the pointer moving between the trigger and the
//! card keeps it open, and neither takes focus or moves it.

use std::time::{Duration, Instant};

use brindle_ui::HOVER_OPEN_DELAY;

use super::git::{BRINDLE, activate, git_focus, repo, settled_in};
use super::*;

/// A zone whose conversation has a usage, so the prompt input has its
/// Context, the window active.
fn with_context() -> Fixture {
    let mut f = Fixture::new();
    activate(&mut f);
    f.feed(&[
        ready(),
        Event::Conversation {
            conversation: Conversation {
                id: "sess-1".into(),
                cwd: "/home/u/src".into(),
                continuation: Continuation::Resume,
                title: None,
                usage: Some(crate::agent::transcript::ContextUsage { used: 29_754, size: 400_000 }),
                retitle: false,
                fork: false,
                details: Default::default(),
            },
        },
    ]);
    f
}

/// Opens the Context's card as a pointer resting on its trigger for the
/// open delay does (the delay is real time, which a test doesn't wait).
fn open_context(f: &mut Fixture) {
    f.view.update(f.cx, |view, cx| {
        view.prompt.update(cx, |prompt, cx| {
            prompt.hover_context(false, Instant::now(), cx);
            prompt.hover_context(true, Instant::now() - HOVER_OPEN_DELAY, cx);
        })
    });
    f.cx.executor().advance_clock(Duration::from_millis(1));
    f.settle();
}

fn context_open(f: &mut Fixture) -> bool {
    f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).context_open())
}

fn pressed_on(f: &mut Fixture, at: gpui::Point<Pixels>) {
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.cx.simulate_mouse_down(at, gpui::MouseButton::Left, Modifiers::none());
    f.cx.simulate_mouse_up(at, gpui::MouseButton::Left, Modifiers::none());
    f.settle();
}

/// A press on the Context's card moves no focus: the zone's press rule
/// (a press no control took focuses the prompt) is for what is beneath.
#[test]
fn a_press_on_the_context_card_leaves_focus_where_it_was() {
    let mut f = with_context();
    open_context(&mut f);
    let card = bounds_of(&mut f, "ui-hover-card");
    // While a turn works, the stop button is a stop of its own.
    f.feed(&[working()]);
    let elsewhere = f.stop_button().expect("the stop button");
    f.focus(&elsewhere);
    assert_eq!(f.focused(), Some(elsewhere.clone()));
    pressed_on(&mut f, card.center());
    assert_eq!(f.focused(), Some(elsewhere), "the press moved focus");
    assert!(context_open(&mut f), "a press doesn't close the card");
}

/// Moving from the trigger to the card, and back, keeps the card open past
/// the close delay; the card isn't a stop and the trigger takes no focus.
#[test]
fn the_context_card_stays_open_between_its_trigger_and_itself() {
    let mut f = with_context();
    let stops = f.row_stops();
    open_context(&mut f);
    let (trigger, card) = (bounds_of(&mut f, "context-trigger"), bounds_of(&mut f, "ui-hover-card"));
    let focused = f.focused();
    for at in [trigger.center(), card.center(), trigger.center(), card.center()] {
        f.cx.simulate_mouse_move(at, None, Modifiers::none());
        f.settle();
        f.cx.executor().advance_clock(Duration::from_millis(1));
        f.settle();
        assert!(context_open(&mut f), "closed with the pointer at {at:?}");
    }
    // Well past the close delay with the pointer on the card.
    f.cx.executor().advance_clock(Duration::from_secs(1));
    f.settle();
    assert!(context_open(&mut f), "closed with the pointer on the card");
    assert!(f.cx.debug_bounds("ui-hover-card").is_some());
    assert_eq!(f.focused(), focused, "moving the pointer moved focus");
    assert_eq!(f.row_stops(), stops, "the card is no stop");
}

/// A press on the git row's card moves no focus either, and the card stays
/// open while the pointer goes between the row and itself.
#[test]
fn the_git_rows_card_takes_the_pointer_and_keeps_focus() {
    let mut f = settled_in(BRINDLE, repo(BRINDLE, "", 3));
    activate(&mut f);
    let git = git_focus(&mut f);
    f.focus(&git);
    let (row, card) = (bounds_of(&mut f, "agent-git"), bounds_of(&mut f, "ui-hover-card"));
    assert!(f.cx.debug_bounds("agent-git-card").is_some(), "the card opens on focus");
    for at in [row.center(), card.center(), row.center(), card.center()] {
        f.cx.simulate_mouse_move(at, None, Modifiers::none());
        f.settle();
        assert!(f.cx.debug_bounds("ui-hover-card").is_some(), "closed with the pointer at {at:?}");
    }
    pressed_on(&mut f, card.center());
    assert_eq!(f.focused(), Some(git), "the press moved focus");
    assert!(f.cx.debug_bounds("ui-hover-card").is_some());
}
