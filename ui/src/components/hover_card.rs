//! Follows: https://ui.shadcn.com/docs/components/hover-card
//!
//! The hover card's timing, a pure model (`fcis R2`: the times are passed
//! in): Radix's `openDelay` and `closeDelay`, so a pointer passing over the
//! trigger opens nothing, and one moving from the trigger to the card, or
//! back within the close delay, keeps it open. The card's content and
//! placement are task 3.7's; until then a zone shows its usage as text.

use std::time::{Duration, Instant};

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
