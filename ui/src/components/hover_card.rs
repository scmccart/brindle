//! Follows: https://ui.shadcn.com/docs/components/hover-card
//!
//! The hover card's timing, a pure model (`fcis R2`: the times are passed
//! in): Radix's `openDelay` and `closeDelay`, so a pointer passing over the
//! trigger opens nothing, and one moving from the trigger to the card, or
//! back within the close delay, keeps it open.
//!
//! `HoverCard`: the card itself, a `RenderOnce` its owner draws with the
//! state's `open` and a callback for the pointer's moves over the trigger
//! and the card (Radix's `onOpenChange` read the other way: the owner
//! holds [`HoverCardState`] and its timer). The card is drawn above its
//! trigger, its end aligned with the trigger's (`side="top"`,
//! `align="end"`, `sideOffset=4`), on top of what follows
//! (`HoverCardContent`: `w-64 rounded-lg border bg-popover p-4
//! shadow-md`). The trigger and the card take no focus: a hover card is
//! for a pointer (G9 of `agents-ui-ai-elements`). The card occludes what
//! it is drawn over, as every other overlay does: a press, a hover style,
//! a cursor, a tooltip or a wheel turn over it goes to the card, not to
//! what is under it, and a press on it moves no focus.
//!
//! Accessibility: the trigger is the owner's button; the card, shown on
//! hover alone, adds no node (Radix's HoverCard is for sighted pointer
//! users).

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, StatefulInteractiveElement, Styled,
    Window, deferred,
    div, prelude::FluentBuilder, rems,
};

use crate::style::popover_style;
use crate::theme::ActiveTheme;

type OnHover = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

/// Which edge of its trigger the card's lines up with (Radix's
/// `HoverCardContent` `align`, without `center`, which nothing here uses).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverAlign {
    /// The card begins where the trigger begins.
    Start,
    /// The card ends where the trigger ends.
    #[default]
    End,
}

/// A hover card: a trigger, and while `open` its card above it.
#[derive(IntoElement)]
pub struct HoverCard {
    id: ElementId,
    trigger: AnyElement,
    content: Option<AnyElement>,
    on_hover: Option<OnHover>,
    align: HoverAlign,
}

impl HoverCard {
    /// A hover card of `trigger`, closed until [`HoverCard::open`].
    pub fn new(id: impl Into<ElementId>, trigger: impl IntoElement) -> Self {
        Self { id: id.into(), trigger: trigger.into_any_element(), content: None, on_hover: None, align: HoverAlign::End }
    }

    /// Which edge of the trigger the card lines up with (`align`); `End` by
    /// default.
    pub fn align(mut self, align: HoverAlign) -> Self {
        self.align = align;
        self
    }

    /// Open, showing `content` in the card.
    pub fn open(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// Called with `true` as the pointer comes over the trigger or the
    /// card, and `false` as it leaves.
    pub fn on_hover(mut self, on_hover: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(on_hover));
        self
    }
}

impl RenderOnce for HoverCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = popover_style(&cx.ui_theme());
        let id = self.id;
        let card_hover = self.on_hover.clone();
        let align = self.align;
        let card = self.content.map(|content| {
            let card_id = ElementId::Name(format!("{id}-card").into());
            deferred(
                div().absolute().bottom_full().pb_1().map(|d| match align {
                    HoverAlign::Start => d.left_0(),
                    HoverAlign::End => d.right_0(),
                }).child(
                    div()
                        .id(card_id)
                        .debug_selector(|| "ui-hover-card".into())
                        // Drawn over the rest, so it takes the pointer from
                        // it: presses, hover styles, cursors, tooltips and
                        // the wheel go to the card, not to what is under it.
                        // It sets no focus, and a press on it moves none.
                        .occlude()
                        .w(rems(16.))
                        .p_4()
                        .rounded(style.radius)
                        .border_1()
                        .border_color(style.border)
                        .bg(style.background)
                        .text_color(style.foreground)
                        .shadow_md()
                        .when_some(card_hover, |d, on_hover| d.on_hover(move |hovered, window, cx| on_hover(*hovered, window, cx)))
                        .child(content),
                ),
            )
            .with_priority(1)
        });
        let trigger_hover = self.on_hover;
        div()
            .id(id)
            .debug_selector(|| "ui-hover-card-trigger".into())
            .relative()
            .flex_none()
            .when_some(trigger_hover, |d, on_hover| d.on_hover(move |hovered, window, cx| on_hover(*hovered, window, cx)))
            .child(self.trigger)
            .children(card)
    }
}

/// Radix's default open delay (700 ms).
pub const HOVER_OPEN_DELAY: Duration = Duration::from_millis(700);

/// Radix's default close delay (300 ms).
pub const HOVER_CLOSE_DELAY: Duration = Duration::from_millis(300);

/// Where the pointer is, with when it got there: over the trigger or the
/// card, or away from both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Over { since: Instant },
    Away { since: Instant },
}

/// A hover card's open state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoverCardState {
    pub open: bool,
    pub pointer: Pointer,
}

impl HoverCardState {
    /// A closed card, the pointer away since `now`.
    pub fn closed(now: Instant) -> Self {
        Self { open: false, pointer: Pointer::Away { since: now } }
    }

    /// The pointer moved over the trigger or the card (`over`) or away at
    /// `now`; nothing changes when it stays where it was.
    pub fn hover(self, over: bool, now: Instant) -> Self {
        let pointer = match (self.pointer, over) {
            (Pointer::Over { .. }, true) | (Pointer::Away { .. }, false) => self.pointer,
            (Pointer::Away { .. }, true) => Pointer::Over { since: now },
            (Pointer::Over { .. }, false) => Pointer::Away { since: now },
        };
        Self { pointer, ..self }.at(now)
    }

    /// The state at `now`: open once the pointer has been over it the open
    /// delay, closed once it has been away the close delay.
    pub fn at(self, now: Instant) -> Self {
        let open = match self.pointer {
            Pointer::Over { since } => self.open || now.saturating_duration_since(since) >= HOVER_OPEN_DELAY,
            Pointer::Away { since } => self.open && now.saturating_duration_since(since) < HOVER_CLOSE_DELAY,
        };
        Self { open, ..self }
    }

    /// When the state next changes by itself, for the owner's timer.
    pub fn next_change(self) -> Option<Instant> {
        match (self.open, self.pointer) {
            (false, Pointer::Over { since }) => Some(since + HOVER_OPEN_DELAY),
            (true, Pointer::Away { since }) => Some(since + HOVER_CLOSE_DELAY),
            (true, Pointer::Over { .. }) | (false, Pointer::Away { .. }) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(start: Instant, at: u64) -> Instant {
        start + Duration::from_millis(at)
    }

    use std::cell::RefCell;

    use gpui::{Context, Render, point, px};

    use crate::test_support::{self, Reach, Reached};

    /// A hover card open over an element with a cursor, a hover style and
    /// press, move and wheel handlers; its trigger is lower in the window.
    struct Host {
        reach: Reach,
        open: bool,
        hovers: Rc<RefCell<Vec<bool>>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let hovers = self.hovers.clone();
            let card = HoverCard::new("card", div().debug_selector(|| "trigger".into()).w(px(80.)).h(px(24.)).child("trigger"))
                .on_hover(move |over, _, _| hovers.borrow_mut().push(over));
            let card = if self.open { card.open(div().debug_selector(|| "content".into()).h(px(60.)).child("the card")) } else { card };
            div()
                .relative()
                .w(px(600.))
                .h(px(400.))
                .child(self.reach.element().absolute().top_0().left_0().size_full())
                .child(div().absolute().top(px(300.)).left(px(400.)).child(card))
        }
    }

    fn host() -> (gpui::TestAppContext, Reach, Rc<RefCell<Vec<bool>>>) {
        (test_support::app(), Reach::default(), Rc::new(RefCell::new(Vec::new())))
    }

    /// The card over a clickable element: a press, a hover and a wheel turn
    /// on the card reach nothing under it; beside it they still do.
    #[test]
    fn the_card_takes_the_pointer_from_what_is_under_it() {
        let (mut app, reach, hovers) = host();
        let (shared, seen) = (reach.clone(), hovers.clone());
        let (_, cx) = app.add_window_view(move |_, _| Host { reach: shared, open: true, hovers: seen });
        cx.run_until_parked();
        let card = cx.debug_bounds("ui-hover-card").expect("the card is drawn");
        assert_eq!(reach.probe(cx, card.center()), Reached::NONE, "over the card");
        assert_eq!(reach.probe(cx, point(card.left() + px(2.), card.top() + px(2.))), Reached::NONE, "over its padding");
        assert_eq!(reach.probe(cx, point(px(20.), px(20.))), Reached::ALL, "beside the card");
        assert_eq!(reach.probe(cx, point(card.left() - px(8.), card.center().y)), Reached::ALL, "just off its side");
    }

    /// The card's callback hears the pointer come to the card and leave it.
    #[test]
    fn the_card_still_hears_the_pointer_over_it() {
        let (mut app, reach, hovers) = host();
        let (shared, seen) = (reach.clone(), hovers.clone());
        let (_, cx) = app.add_window_view(move |_, _| Host { reach: shared, open: true, hovers: seen });
        cx.run_until_parked();
        let card = cx.debug_bounds("ui-hover-card").expect("drawn");
        let trigger = cx.debug_bounds("trigger").expect("drawn");
        hovers.borrow_mut().clear();
        reach.probe(cx, card.center());
        assert_eq!(hovers.borrow().last(), Some(&true), "over the card");
        reach.probe(cx, point(px(20.), px(20.)));
        assert_eq!(hovers.borrow().last(), Some(&false), "away from it");
        reach.probe(cx, trigger.center());
        assert_eq!(hovers.borrow().last(), Some(&true), "over the trigger");
    }

    /// A card with its trigger near the window's left edge.
    struct Aligned(HoverAlign);

    impl Render for Aligned {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let trigger = div().debug_selector(|| "trigger".into()).w(px(80.)).h(px(24.)).child("trigger");
            let card = HoverCard::new("card", trigger).align(self.0).open(div().h(px(60.)).child("the card"));
            div().relative().w(px(600.)).h(px(400.)).child(div().absolute().top(px(300.)).left(px(20.)).child(card))
        }
    }

    /// Radix's `align`: an end-aligned card (the default) ends where its
    /// trigger ends, so it runs left of a trigger that is narrower than it;
    /// a start-aligned one begins where the trigger begins.
    #[test]
    fn the_cards_edge_follows_its_align() {
        for (align, at_start) in [(HoverAlign::End, false), (HoverAlign::Start, true)] {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(move |_, _| Aligned(align));
            cx.run_until_parked();
            let card = cx.debug_bounds("ui-hover-card").expect("the card is drawn");
            let trigger = cx.debug_bounds("trigger").expect("the trigger is drawn");
            if at_start {
                assert_eq!(card.left(), trigger.left(), "{align:?}: {card:?} {trigger:?}");
            } else {
                assert_eq!(card.right(), trigger.right(), "{align:?}: {card:?} {trigger:?}");
                assert!(card.left() < trigger.left(), "the end-aligned card runs left of a narrow trigger");
            }
            assert!(card.bottom() <= trigger.top(), "{align:?}: above the trigger");
        }
    }

    /// A closed card draws nothing: where the card would be, the pointer
    /// reaches what is there.
    #[test]
    fn a_closed_card_draws_nothing() {
        let (mut app, reach, hovers) = host();
        let (shared, seen) = (reach.clone(), hovers.clone());
        let (_, cx) = app.add_window_view(move |_, _| Host { reach: shared, open: false, hovers: seen });
        cx.run_until_parked();
        assert!(cx.debug_bounds("ui-hover-card").is_none());
        assert_eq!(reach.probe(cx, point(px(440.), px(250.))), Reached::ALL);
    }

    /// Task 2.1: a leave before the open delay opens nothing.
    #[test]
    fn a_leave_before_the_open_delay_opens_nothing() {
        let start = Instant::now();
        let state = HoverCardState::closed(start).hover(true, ms(start, 0));
        assert_eq!(state.next_change(), Some(ms(start, 700)));
        let state = state.hover(false, ms(start, 500));
        assert!(!state.open);
        assert_eq!(state.next_change(), None);
        assert!(!state.at(ms(start, 800)).open);
    }

    /// Task 2.1: open after the delay; a return within the close delay
    /// keeps it open, a longer absence closes it.
    #[test]
    fn a_return_within_the_close_delay_keeps_it_open() {
        let start = Instant::now();
        let state = HoverCardState::closed(start).hover(true, ms(start, 0)).at(ms(start, 700));
        assert!(state.open);
        let away = state.hover(false, ms(start, 1000));
        assert!(away.open);
        assert_eq!(away.next_change(), Some(ms(start, 1300)));
        let back = away.hover(true, ms(start, 1200));
        assert!(back.open && back.at(ms(start, 2000)).open);
        assert!(!away.at(ms(start, 1300)).open, "away the close delay");
    }
}
