//! What the components' `TestAppContext` tests share: an app set up as an
//! app using the crate sets itself up.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    CursorStyle, Div, InteractiveElement, Modifiers, Pixels, Point, ScrollDelta, ScrollEvent, ScrollSource, Stateful,
    StatefulInteractiveElement, Styled, TestAppContext, TouchPhase, VisualTestContext, div, point, px, red,
};

use crate::theme::{Tokens, UiTheme};

/// What a pointer at one spot reached of a [`Reach`] element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reached {
    /// It was hovered (what hover styles, cursors and tooltips follow).
    pub hovered: bool,
    /// It saw the pointer move.
    pub moved: bool,
    /// It saw a press.
    pub pressed: bool,
    /// It saw the wheel.
    pub scrolled: bool,
}

impl Reached {
    /// Everything reached it: the spot is not covered.
    pub const ALL: Reached = Reached { hovered: true, moved: true, pressed: true, scrolled: true };
    /// Nothing reached it: the spot is covered by something that occludes.
    pub const NONE: Reached = Reached { hovered: false, moved: false, pressed: false, scrolled: false };
}

/// An element to put beneath an overlay, to see whether the overlay lets the
/// pointer through: it has a pointer cursor and a hover style, and counts
/// moves, presses and wheel turns over it. Size and place it with the
/// builder's methods.
#[derive(Clone, Default)]
pub(crate) struct Reach {
    moves: Rc<Cell<u32>>,
    downs: Rc<Cell<u32>>,
    scrolls: Rc<Cell<u32>>,
    hovered: Rc<Cell<bool>>,
}

impl Reach {
    /// The element, `reach` as its debug selector.
    pub(crate) fn element(&self) -> Stateful<Div> {
        let (moves, downs, scrolls, hovered) = (self.moves.clone(), self.downs.clone(), self.scrolls.clone(), self.hovered.clone());
        div()
            .id("reach")
            .debug_selector(|| "reach".into())
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(red()))
            .on_hover(move |over, _, _| hovered.set(*over))
            .on_mouse_move(move |_, _, _| moves.set(moves.get() + 1))
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, _| downs.set(downs.get() + 1))
            .on_scroll(move |_, _, _| scrolls.set(scrolls.get() + 1))
    }

    /// Moves the pointer to `at`, presses and turns the wheel there, and
    /// says what the element saw of it.
    pub(crate) fn probe(&self, cx: &mut VisualTestContext, at: Point<Pixels>) -> Reached {
        // Start from outside the window, so what is seen is `at`'s alone.
        cx.simulate_mouse_move(point(px(-5.), px(-5.)), None, Modifiers::none());
        cx.run_until_parked();
        let before = (self.moves.get(), self.downs.get(), self.scrolls.get());
        cx.simulate_mouse_move(at, None, Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let (moved, hovered) = (self.moves.get() > before.0, self.hovered.get());
        cx.simulate_click(at, Modifiers::none());
        cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(40.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        });
        Reached { hovered, moved, pressed: self.downs.get() > before.1, scrolled: self.scrolls.get() > before.2 }
    }
}

/// The debug selector of a tooltip drawn in `tokens` (`Tooltip::tokens`),
/// which names the set by its background.
pub(crate) fn tooltip_in(tokens: &Tokens) -> &'static str {
    Box::leak(format!("tooltip-in {:?}", tokens.background).into_boxed_str())
}

/// A test app with the crate set up: `init`, the default bindings and the
/// light tokens. Open the test's view with `add_window_view`.
pub(crate) fn app() -> TestAppContext {
    let cx = TestAppContext::single();
    cx.update(|cx| {
        crate::init(cx);
        cx.bind_keys(crate::default_bindings());
        UiTheme::set(Tokens::neutral_light(), cx);
    });
    cx
}
