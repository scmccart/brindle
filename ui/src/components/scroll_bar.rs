//! Follows: https://ui.shadcn.com/docs/components/radix/scroll-area
//!
//! `ScrollBar`: Scroll Area's vertical scrollbar (Vega's `w-2.5`, `p-px`,
//! the thumb `bg-border rounded-full`), drawn beside its owner's content
//! rather than over it, since gpui has no native scrollbar (OpenSpec change
//! `agents-ui-reference-gaps`, decision 9). The track is always drawn, so
//! the content keeps its width whether the thumb shows or not; the thumb
//! shows while the content is taller than its view, its length and place
//! from [`thumb_of`]. The owner gives the view's and content's heights and
//! the scroll offset ([`ScrollMetrics`]) and is told of a drag (started, to
//! an offset, ended) and of a press on the track (a page toward it). The
//! bar takes no focus: the owner's keys are the keyboard path.
//!
//! Accessibility: no node (Radix's ScrollArea scrollbar has no role).

use std::rc::Rc;

use gpui::{
    App, Bounds, DispatchPhase, ElementId, HitboxBehavior, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, RenderOnce, Styled, Window, canvas, div, prelude::FluentBuilder, px, rems,
};

use crate::theme::ActiveTheme;

/// The track's width (`w-2.5`).
const WIDTH: f32 = 0.625;
/// The track's padding (`p-px`).
const PAD: f32 = 1.;
/// The thumb's least length, in rems, so a long content's thumb stays
/// pressable.
const LEAST: f32 = 2.;

/// What the bar scrolls: its view's height, its content's, and how far
/// from the content's top the view starts, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollMetrics {
    pub view: f32,
    pub content: f32,
    pub offset: f32,
}

/// The thumb's place on its track: its top and its length, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thumb {
    pub top: f32,
    pub length: f32,
}

/// The thumb on a track `track` long for `metrics`, at least `least` long
/// (never longer than the track); `None` while the content fits its view.
pub fn thumb_of(track: f32, metrics: ScrollMetrics, least: f32) -> Option<Thumb> {
    let ScrollMetrics { view, content, offset } = metrics;
    if content <= view || track <= 0. || view <= 0. {
        return None;
    }
    let length = (track * view / content).max(least).min(track);
    let room = track - length;
    let share = (offset / (content - view)).clamp(0., 1.);
    Some(Thumb { top: room * share, length })
}

/// The offset a drag gives: begun at `from` with the content at `start`,
/// moved `moved` pixels down the track, the thumb travelling the track's
/// room as the offset travels the content's.
pub fn dragged_offset(track: f32, metrics: ScrollMetrics, start: f32, moved: f32, least: f32) -> f32 {
    let Some(thumb) = thumb_of(track, metrics, least) else { return 0. };
    let most = metrics.content - metrics.view;
    let room = track - thumb.length;
    if room <= 0. {
        return start.clamp(0., most);
    }
    (start + moved * most / room).clamp(0., most)
}

/// What the bar tells its owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollBarEvent {
    DragStarted,
    /// The content's offset from its top the drag has reached.
    DraggedTo { offset: f32 },
    DragEnded,
    /// A press on the track: a page toward the end, or toward the start.
    Page { toward_end: bool },
}

type OnScroll = Rc<dyn Fn(ScrollBarEvent, &mut Window, &mut App) + 'static>;

/// A drag in progress: where the pointer was and the offset, when it began.
#[derive(Clone, Copy, Debug, Default)]
struct Drag {
    from: Option<(f32, f32)>,
}

/// A vertical scroll bar.
#[derive(IntoElement)]
pub struct ScrollBar {
    id: ElementId,
    metrics: ScrollMetrics,
    on_scroll: Option<OnScroll>,
    over_content: bool,
}

impl ScrollBar {
    pub fn new(id: impl Into<ElementId>, metrics: ScrollMetrics) -> Self {
        Self { id: id.into(), metrics, on_scroll: None, over_content: false }
    }

    /// The bar lies over its owner's content, on any surface, rather than in
    /// a gutter on the background: its thumb is `muted_foreground`, since a
    /// theme's `border` is made for its background and can vanish on a tint.
    pub fn over_content(mut self) -> Self {
        self.over_content = true;
        self
    }

    /// Called with each drag step and track press.
    pub fn on_scroll(mut self, on_scroll: impl Fn(ScrollBarEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_scroll = Some(Rc::new(on_scroll));
        self
    }
}

impl RenderOnce for ScrollBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let least = f32::from(rems(LEAST).to_pixels(window.rem_size()));
        let drag = window.use_keyed_state(self.id.clone(), cx, |_, _| Drag::default());
        let metrics = self.metrics;
        let track = (metrics.view - 2. * PAD).max(0.);
        let thumb = thumb_of(track, metrics, least);
        let on_scroll = self.on_scroll;
        let events = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox, window, cx| {
                let Some(on_scroll) = on_scroll else { return };
                let Some(thumb) = thumb else { return };
                let top = f32::from(bounds.origin.y) + PAD;
                let state = drag.clone();
                let tell = on_scroll.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                        return;
                    }
                    let at = f32::from(event.position.y) - top;
                    if at >= thumb.top && at <= thumb.top + thumb.length {
                        state.update(cx, |drag, cx| {
                            drag.from = Some((at, metrics.offset));
                            cx.notify();
                        });
                        tell(ScrollBarEvent::DragStarted, window, cx);
                    } else {
                        tell(ScrollBarEvent::Page { toward_end: at > thumb.top }, window, cx);
                    }
                    cx.stop_propagation();
                });
                let Some((from, start)) = drag.read(cx).from else { return };
                let (state, tell) = (drag.clone(), on_scroll.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || state.read(cx).from.is_none() {
                        return;
                    }
                    let moved = f32::from(event.position.y) - top - from;
                    let offset = dragged_offset(track, metrics, start, moved, least);
                    tell(ScrollBarEvent::DraggedTo { offset }, window, cx);
                });
                let (state, tell) = (drag.clone(), on_scroll);
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || state.read(cx).from.is_none() {
                        return;
                    }
                    state.update(cx, |drag, cx| {
                        drag.from = None;
                        cx.notify();
                    });
                    tell(ScrollBarEvent::DragEnded, window, cx);
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div()
            .id(self.id)
            .debug_selector(|| "scroll-bar".into())
            .relative()
            .flex_none()
            .h_full()
            .w(rems(WIDTH))
            .p(px(PAD))
            .when_some(thumb, |bar, thumb| {
                bar.child(
                    div()
                        .debug_selector(|| "scroll-bar-thumb".into())
                        .absolute()
                        .left(px(PAD))
                        .right(px(PAD))
                        .top(px(PAD + thumb.top))
                        .h(px(thumb.length))
                        .rounded_full()
                        .bg(if self.over_content { t.muted_foreground } else { t.border }),
                )
            })
            .child(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    use gpui::{Context, FocusHandle, Modifiers, Render, point};

    use crate::test_support;

    /// A 302px-tall bar (a 300px track) over content three times its view,
    /// following the offset its events give, as an owner does.
    struct Host {
        root: FocusHandle,
        offset: f32,
        told: Rc<RefCell<Vec<ScrollBarEvent>>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let told = self.told.clone();
            let host = cx.entity().downgrade();
            div().track_focus(&self.root).size_full().flex().child(div().h(px(302.)).child(
                ScrollBar::new("bar", ScrollMetrics { view: 302., content: 906., offset: self.offset }).on_scroll(
                    move |event, _, cx| {
                        told.borrow_mut().push(event);
                        if let ScrollBarEvent::DraggedTo { offset } = event {
                            host.update(cx, |host, cx| {
                                host.offset = offset;
                                cx.notify();
                            })
                            .ok();
                        }
                    },
                ),
            ))
        }
    }

    /// The spec's "Drag": a drag from the thumb at the bottom to the top
    /// scrolls to the start, telling the owner as it goes; a press on the
    /// track above the thumb pages toward the start; the bar takes no focus.
    #[test]
    fn dragging_the_thumb_scrolls_and_a_track_press_pages() {
        let mut app = test_support::app();
        let told = Rc::new(RefCell::new(Vec::new()));
        let held = told.clone();
        let (host, cx) = app.add_window_view(move |_, cx| Host { root: cx.focus_handle(), offset: 604., told: held });
        cx.run_until_parked();
        let thumb = cx.debug_bounds("scroll-bar-thumb").expect("a thumb");
        let bar = cx.debug_bounds("scroll-bar").expect("the bar");
        assert!((f32::from(thumb.bottom()) - (f32::from(bar.bottom()) - PAD)).abs() < 0.5, "at the bottom: {thumb:?} {bar:?}");
        let grab = thumb.center();
        cx.simulate_mouse_down(grab, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        cx.simulate_mouse_move(point(grab.x, grab.y - thumb.size.height), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(point(grab.x, grab.y - px(400.)), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(point(grab.x, grab.y - px(400.)), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| host.read(cx).offset), 0., "{:?}", told.borrow());
        let events = told.borrow().clone();
        assert_eq!(events.first(), Some(&ScrollBarEvent::DragStarted));
        assert_eq!(events.last(), Some(&ScrollBarEvent::DragEnded));
        assert!(events.contains(&ScrollBarEvent::DraggedTo { offset: 302. }), "{events:?}");
        // Now at the start: a press below the thumb pages toward the end.
        told.borrow_mut().clear();
        cx.simulate_click(point(bar.center().x, bar.bottom() - px(4.)), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(told.borrow().as_slice(), &[ScrollBarEvent::Page { toward_end: true }]);
        assert!(cx.update(|window, cx| window.focused(cx).is_none()), "the bar took focus");
    }

    fn metrics(view: f32, content: f32, offset: f32) -> ScrollMetrics {
        ScrollMetrics { view, content, offset }
    }

    /// The spec's "Fits": no thumb while the content fits its view.
    #[test]
    fn content_that_fits_has_no_thumb() {
        assert_eq!(thumb_of(300., metrics(300., 300., 0.), 32.), None);
        assert_eq!(thumb_of(300., metrics(300., 120., 0.), 32.), None);
        assert_eq!(thumb_of(0., metrics(0., 120., 0.), 32.), None);
    }

    /// The spec's "A third in view": three times the view, at the end, is a
    /// third of the track at its bottom; at the start, at its top.
    #[test]
    fn a_third_in_view_is_a_third_of_the_track() {
        assert_eq!(thumb_of(300., metrics(300., 900., 600.), 32.), Some(Thumb { top: 200., length: 100. }));
        assert_eq!(thumb_of(300., metrics(300., 900., 0.), 32.), Some(Thumb { top: 0., length: 100. }));
        assert_eq!(thumb_of(300., metrics(300., 900., 300.), 32.), Some(Thumb { top: 100., length: 100. }));
    }

    /// A long content's thumb is at least the least length, and travels the
    /// rest of the track.
    #[test]
    fn a_long_contents_thumb_keeps_the_least_length() {
        let thumb = thumb_of(300., metrics(300., 30_000., 29_700.), 32.).expect("a thumb");
        assert_eq!(thumb, Thumb { top: 268., length: 32. });
        assert_eq!(thumb_of(20., metrics(300., 900., 0.), 32.).expect("a thumb").length, 20., "never past the track");
    }

    /// The spec's "Drag": from the bottom to the top scrolls to the start;
    /// a drag moves the offset in the content's proportion, within it.
    #[test]
    fn a_drag_moves_the_offset_in_proportion() {
        let end = metrics(300., 900., 600.);
        assert_eq!(dragged_offset(300., end, 600., -200., 32.), 0.);
        assert_eq!(dragged_offset(300., end, 600., -100., 32.), 300.);
        assert_eq!(dragged_offset(300., end, 600., -500., 32.), 0., "clamped at the start");
        assert_eq!(dragged_offset(300., end, 0., 400., 32.), 600., "clamped at the end");
    }
}
