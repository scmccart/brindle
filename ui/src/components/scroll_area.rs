//! Follows: https://ui.shadcn.com/docs/components/radix/scroll-area
//!
//! `ScrollArea`: shadcn/ui's Scroll Area, content that scrolls up and down
//! in a view at most [`ScrollArea::max_height`] tall, with its
//! [`ScrollBar`] over the view's end. Content that fits is drawn as it is,
//! with no bar and no stop.
//!
//! The bar shows as long as the content doesn't fit (Radix's
//! `type="auto"`), not only on hover. The owner holds the area's
//! [`ScrollAreaState`] (its offset, its focus handle and the wheel's last
//! step), so a redraw keeps its place, and gives the content room for the
//! bar.
//!
//! The wheel, as nested scroll areas do on the web: a step over the area
//! scrolls it, and at its end what is around it; a step of a scroll that
//! something else took, which brought the area under a still pointer, goes
//! on there ([`wheel_step`]).
//!
//! The keyboard: an area that scrolls is a stop through its focus handle
//! (Radix's viewport has a `focus-visible` ring, and browsers make a scroll
//! container a stop), and the arrow keys, page up and down, home, end and
//! space scroll it. A press takes no focus.
//!
//! Accessibility: a stop needs a node to be read, so while it scrolls the
//! area is a group with the owner's name; Radix's has no role.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, DispatchPhase, ElementId, FocusHandle, HitboxBehavior, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Pixels, Point, RenderOnce, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, canvas,
    div, point, px, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::FocusRing as _;
use crate::components::scroll_bar::{ScrollBar, ScrollBarEvent, ScrollMetrics};
use crate::primitives::focus_visible::{modality, shows_ring};
use crate::style::focus_ring;
use crate::theme::ActiveTheme;

/// How long after a wheel's step the next one, with the pointer still, is
/// of the same scroll: Chromium's latching time.
const SAME_SCROLL: Duration = Duration::from_millis(500);
/// How far the pointer moves and still counts as still.
const STILL: f32 = 2.;
/// What an arrow key scrolls, in rems: a browser's 40px.
const ARROW: f32 = 2.5;
/// Less than this, a difference in heights is rounding.
const FITS: f32 = 0.5;

/// A wheel's step: when, where, and whether the area took it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelStep {
    pub at: Instant,
    pub position: Point<Pixels>,
    pub taken: bool,
}

/// The offset a wheel step of `delta` pixels (down positive) at `now` and
/// `position` scrolls the area to, or `None` when it is for what is around
/// it: the area can't go that way, or `last`, the step before, was another's
/// and this one goes on with it (`SAME_SCROLL`, the pointer still).
pub fn wheel_step(metrics: ScrollMetrics, delta: f32, last: Option<WheelStep>, now: Instant, position: Point<Pixels>) -> Option<f32> {
    let most = (metrics.content - metrics.view).max(0.);
    let offset = (metrics.offset + delta).clamp(0., most);
    let moved = |last: WheelStep| {
        let gone = position - last.position;
        f32::from(gone.x).abs() > STILL || f32::from(gone.y).abs() > STILL
    };
    let goes_on = last.is_some_and(|last| !last.taken && now.saturating_duration_since(last.at) <= SAME_SCROLL && !moved(last));
    (!goes_on && (offset - metrics.offset).abs() > f32::EPSILON).then_some(offset)
}

/// The offset `key` scrolls to, an arrow by `arrow` pixels and a page by
/// the view less one; `None` for any other key, or one that can't go on.
pub fn key_offset(metrics: ScrollMetrics, key: &str, shift: bool, arrow: f32) -> Option<f32> {
    let most = (metrics.content - metrics.view).max(0.);
    let page = (metrics.view - arrow).max(arrow);
    let to = match key {
        "up" => metrics.offset - arrow,
        "down" => metrics.offset + arrow,
        "pageup" => metrics.offset - page,
        "pagedown" => metrics.offset + page,
        "space" if shift => metrics.offset - page,
        "space" => metrics.offset + page,
        "home" => 0.,
        "end" => most,
        _ => return None,
    };
    let to = to.clamp(0., most);
    ((to - metrics.offset).abs() > f32::EPSILON).then_some(to)
}

/// What an area keeps between frames, held by its owner. A clone is the
/// same area's.
#[derive(Clone, Debug)]
pub struct ScrollAreaState {
    scroll: ScrollHandle,
    focus: FocusHandle,
    wheel: Rc<Cell<Option<WheelStep>>>,
}

impl ScrollAreaState {
    pub fn new(cx: &App) -> Self {
        Self { scroll: ScrollHandle::new(), focus: cx.focus_handle(), wheel: Rc::default() }
    }

    /// The area's keyboard stop, for its owner's order; one only while it
    /// [`scrolls`](Self::scrolls).
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Whether its content didn't fit its view when it was last laid out.
    pub fn scrolls(&self) -> bool {
        f32::from(self.scroll.max_offset().y) > FITS
    }

    /// Its heights and offset when it was last laid out.
    pub fn metrics(&self) -> ScrollMetrics {
        let view = f32::from(self.scroll.bounds().size.height);
        let most = f32::from(self.scroll.max_offset().y);
        ScrollMetrics { view, content: view + most, offset: (-f32::from(self.scroll.offset().y)).clamp(0., most) }
    }

    fn scroll_to(&self, offset: f32) {
        self.scroll.set_offset(point(px(0.), px(-offset)));
    }
}

/// Content that scrolls in a view of a bounded height.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    state: ScrollAreaState,
    name: SharedString,
    max_height: Pixels,
    children: Vec<AnyElement>,
}

impl ScrollArea {
    /// An area of `state`, read as `name` while it scrolls.
    pub fn new(id: impl Into<ElementId>, state: &ScrollAreaState, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), state: state.clone(), name: name.into(), max_height: px(288.), children: Vec::new() }
    }

    /// The most its view is tall (`h-72` of the reference's example unless
    /// given); shorter content makes it shorter.
    pub fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = height;
        self
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let state = self.state;
        let (scrolls, drawn) = (state.scrolls(), state.metrics());
        let arrow = f32::from(rems(ARROW).to_pixels(window.rem_size()));
        let ring_shown = scrolls && shows_ring(state.focus.is_focused(window), modality(window, cx), false);
        // Over the content's end, which the owner keeps clear of text. A
        // press on the bar's track pages, as a key does.
        let bar = scrolls.then(|| {
            let (state, view) = (state.clone(), drawn.view);
            let bar = ScrollBar::new("bar", drawn).over_content().on_scroll(move |event, window, _| {
                let metrics = state.metrics();
                match event {
                    ScrollBarEvent::DraggedTo { offset } => state.scroll_to(offset),
                    ScrollBarEvent::Page { toward_end } => {
                        let page = (view - arrow).max(arrow);
                        let to = if toward_end { metrics.offset + page } else { metrics.offset - page };
                        state.scroll_to(to.clamp(0., metrics.content - metrics.view));
                    }
                    ScrollBarEvent::DragStarted | ScrollBarEvent::DragEnded => {}
                }
                window.refresh();
            });
            div().debug_selector(|| "scroll-area-bar".into()).absolute().top_0().right_0().bottom_0().child(bar)
        });
        // After the content, so its wheel handler runs before those around
        // the area, and it sees the heights this frame laid out.
        let wheel = {
            let (laid_out, state) = (state.clone(), state.clone());
            canvas(
                move |bounds, window, cx| {
                    if laid_out.metrics() != drawn {
                        let view = window.current_view();
                        cx.defer(move |cx| cx.notify(view));
                    }
                    window.insert_hitbox(bounds, HitboxBehavior::Normal)
                },
                move |_, hitbox, window, _| {
                    let line_height = window.line_height();
                    let view = window.current_view();
                    // Every step in the window is noted, so one that comes
                    // when the area is under the pointer knows what the
                    // scroll it belongs to was moving.
                    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                        let delta = -f32::from(event.delta.pixel_delta(line_height).y);
                        if phase != DispatchPhase::Bubble || delta == 0. {
                            return;
                        }
                        let (at, position) = (cx.background_executor().now(), event.position);
                        let to = hitbox
                            .should_handle_scroll(window)
                            .then(|| wheel_step(state.metrics(), delta, state.wheel.get(), at, position))
                            .flatten();
                        state.wheel.set(Some(WheelStep { at, position, taken: to.is_some() }));
                        if let Some(offset) = to {
                            state.scroll_to(offset);
                            cx.notify(view);
                            cx.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        let area = div()
            .id(self.id)
            .debug_selector(|| "scroll-area".into())
            .relative()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("viewport")
                    .debug_selector(|| "scroll-area-viewport".into())
                    .w_full()
                    .max_h(self.max_height)
                    .overflow_hidden()
                    .track_scroll(&state.scroll)
                    .child(div().debug_selector(|| "scroll-area-content".into()).children(self.children)),
            )
            .child(wheel)
            .children(bar);
        if !scrolls {
            return area;
        }
        let (keys, view) = (state.clone(), state.focus.clone());
        area.semantics(&Semantics::new(Role::Group).name(self.name))
            .track_focus(&view)
            // A tracked handle takes focus on a press; this stop is the
            // keyboard's, and a press leaves focus where it is.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                if let Some(offset) = key_offset(keys.metrics(), &event.keystroke.key, modifiers.shift, arrow) {
                    keys.scroll_to(offset);
                    window.refresh();
                    cx.stop_propagation();
                }
            })
            .focus_ring(ring_shown, focus_ring(&t), window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use gpui::{Context, Modifiers, Render, ScrollDelta, ScrollSource, TouchPhase, VisualTestContext};

    use crate::test_support;

    fn metrics(offset: f32) -> ScrollMetrics {
        ScrollMetrics { view: 100., content: 300., offset }
    }

    /// The wheel's rule, case by case.
    #[test]
    fn a_step_is_the_areas_until_its_end_or_when_it_goes_on_with_anothers() {
        let now = Instant::now();
        let at = point(px(50.), px(50.));
        let step = |offset: f32, delta: f32, last: Option<WheelStep>| wheel_step(metrics(offset), delta, last, now, at);
        assert_eq!(step(0., 30., None), Some(30.));
        assert_eq!(step(190., 30., None), Some(200.), "to its end");
        assert_eq!(step(200., 30., None), None, "at its end, what is around it");
        assert_eq!(step(0., -30., None), None, "at its start");
        let before = |ms: u64, moved: f32, taken: bool| {
            Some(WheelStep { at: now - Duration::from_millis(ms), position: point(at.x + px(moved), at.y), taken })
        };
        assert_eq!(step(0., 30., before(100, 0., false)), None, "a scroll already going on");
        assert_eq!(step(0., 30., before(100, 1., false)), None, "the pointer all but still");
        assert_eq!(step(0., 30., before(600, 0., false)), Some(30.), "a scroll that ended");
        assert_eq!(step(0., 30., before(100, 9., false)), Some(30.), "the pointer moved onto it");
        assert_eq!(step(0., 30., before(100, 0., true)), Some(30.), "its own scroll");
        let fits = ScrollMetrics { view: 100., content: 100., offset: 0. };
        assert_eq!(wheel_step(fits, 30., None, now, at), None);
    }

    #[test]
    fn keys_scroll_as_a_browsers_do() {
        let key = |offset: f32, key: &str, shift: bool| key_offset(metrics(offset), key, shift, 40.);
        assert_eq!((key(0., "down", false), key(100., "up", false)), (Some(40.), Some(60.)));
        assert_eq!((key(0., "pagedown", false), key(100., "pageup", false)), (Some(60.), Some(40.)));
        assert_eq!((key(0., "space", false), key(100., "space", true)), (Some(60.), Some(40.)));
        assert_eq!((key(50., "end", false), key(50., "home", false)), (Some(200.), Some(0.)));
        assert_eq!((key(200., "down", false), key(0., "home", false), key(0., "a", false)), (None, None, None));
    }

    /// An area of a 300px column in a box that counts the wheel's steps
    /// that reach it, as a conversation round it would take them.
    struct Host {
        state: ScrollAreaState,
        root: FocusHandle,
        height: f32,
        around: Rc<Cell<usize>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let around = self.around.clone();
            div()
                .track_focus(&self.root)
                .size_full()
                .on_scroll(move |_, _, _| around.set(around.get() + 1))
                .child(
                    div().w(px(300.)).child(
                        ScrollArea::new("area", &self.state, "the log")
                            .max_height(px(100.))
                            .child(div().h(px(self.height)).child("text")),
                    ),
                )
        }
    }

    fn host(height: f32) -> (gpui::Entity<Host>, &'static mut VisualTestContext) {
        let mut app = test_support::app();
        let (host, cx) = app.add_window_view(move |window, cx| {
            let host = Host { state: ScrollAreaState::new(cx), root: cx.focus_handle(), height, around: Rc::default() };
            window.focus(&host.root, cx);
            host
        });
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        cx.run_until_parked();
        (host, cx)
    }

    fn wheel(cx: &mut VisualTestContext, x: f32, y: f32, down: f32) {
        cx.simulate_event(ScrollEvent {
            position: point(px(x), px(y)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-down))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        });
        cx.run_until_parked();
    }

    /// Content that doesn't fit shows its bar at once, with the pointer
    /// elsewhere, in a view of the most height; content that fits has no bar
    /// and its own height.
    #[test]
    fn the_bar_shows_while_the_content_doesnt_fit() {
        let (host, cx) = host(300.);
        assert!(host.read_with(cx, |host, _| host.state.scrolls()));
        assert_eq!(cx.debug_bounds("scroll-area").map(|area| area.size.height), Some(px(100.)));
        assert!(cx.debug_bounds("scroll-bar-thumb").is_some(), "with no pointer near it");
        host.update(cx, |host, cx| {
            host.height = 80.;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!host.read_with(cx, |host, _| host.state.scrolls()));
        assert_eq!(cx.debug_bounds("scroll-area").map(|area| area.size.height), Some(px(80.)));
        assert!(cx.debug_bounds("scroll-bar-thumb").is_none());
    }

    /// A step over the area scrolls it and nothing else; at its end the
    /// steps go on to what is around it, whose scroll it doesn't catch until
    /// the pointer moves or the scroll ends.
    #[test]
    fn the_wheel_scrolls_the_area_then_what_is_around_it() {
        let (host, cx) = host(300.);
        let read = |cx: &mut VisualTestContext| host.read_with(cx, |host, _| (host.state.metrics().offset, host.around.get()));
        wheel(cx, 50., 50., 150.);
        assert_eq!(read(cx), (150., 0));
        wheel(cx, 50., 50., 150.);
        assert_eq!(read(cx), (200., 0));
        wheel(cx, 50., 50., 150.);
        assert_eq!(read(cx), (200., 1), "at its end");
        // That scroll goes on, back too, though the area could take it.
        wheel(cx, 50., 50., -50.);
        assert_eq!(read(cx), (200., 2));
        wheel(cx, 60., 50., -50.);
        assert_eq!(read(cx), (150., 2), "the pointer moved");
        // One that began outside, and brought the area under the pointer.
        wheel(cx, 50., 300., 20.);
        assert_eq!(read(cx), (150., 3));
        wheel(cx, 50., 50., 20.);
        assert_eq!(read(cx), (170., 3), "the pointer went to it");
        wheel(cx, 50., 300., 20.);
        cx.executor().advance_clock(SAME_SCROLL * 2);
        wheel(cx, 50., 50., 20.);
        assert_eq!(read(cx), (190., 4));
    }

    /// The keyboard reaches it through its handle and scrolls it; a press
    /// takes no focus, and neither does anything it does by itself.
    #[test]
    fn the_keyboard_scrolls_it_and_a_press_takes_no_focus() {
        let (host, cx) = host(300.);
        let (root, area) = host.read_with(cx, |host, _| (host.root.clone(), host.state.focus_handle().clone()));
        let offset = |cx: &mut VisualTestContext| host.read_with(cx, |host, _| host.state.metrics().offset);
        assert!(cx.update(|window, _| root.is_focused(window)));
        cx.simulate_click(point(px(50.), px(50.)), Modifiers::none());
        assert!(cx.update(|window, _| root.is_focused(window)), "a press");
        cx.simulate_keystrokes("end");
        assert_eq!(offset(cx), 0., "not its key yet");
        cx.update(|window, cx| window.focus(&area, cx));
        cx.simulate_keystrokes("end");
        cx.run_until_parked();
        assert_eq!(offset(cx), 200.);
        cx.simulate_keystrokes("home down");
        cx.run_until_parked();
        assert_eq!(offset(cx), f32::from(rems(ARROW).to_pixels(cx.update(|window, _| window.rem_size()))));
    }
}
