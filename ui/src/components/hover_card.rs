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
//! for a pointer (G9 of `agents-ui-ai-elements`).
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

/// A hover card: a trigger, and while `open` its card above it.
#[derive(IntoElement)]
pub struct HoverCard {
    id: ElementId,
    trigger: AnyElement,
    content: Option<AnyElement>,
    on_hover: Option<OnHover>,
}

impl HoverCard {
    /// A hover card of `trigger`, closed until [`HoverCard::open`].
    pub fn new(id: impl Into<ElementId>, trigger: impl IntoElement) -> Self {
        Self { id: id.into(), trigger: trigger.into_any_element(), content: None, on_hover: None }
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
        let card = self.content.map(|content| {
            let card_id = ElementId::Name(format!("{id}-card").into());
            deferred(
                div().absolute().bottom_full().right_0().pb_1().child(
                    div()
                        .id(card_id)
                        .debug_selector(|| "ui-hover-card".into())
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
