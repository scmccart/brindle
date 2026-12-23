//! Where the last half second's frames drew the pending permission
//! requests' buttons, and whether a pointer press on one counts (OpenSpec
//! change `agents-moved-request-guard`).
//!
//! A click is aimed at what was on screen a moment before it. When a
//! request leaves the list, another one's button can slide under a pointer
//! that hasn't moved, and a click meant for the first then allows a command
//! nobody read. So a press counts only when, at every moment of the last
//! [`HOLD`], the pressed button was at the pressed point or close to it
//! ([`REACH`]), and no other request's button, nor another of its own
//! request's, was at that point.
//!
//! The test is of the point pressed, not of whether the request moved: text
//! arriving above moves a request a line at a time, and it stays
//! answerable. What the person does themselves, a scroll or a resize, moves
//! the history with it ([`Viewed`]).
//!
//! A whole pure module (`fcis R1`–`R3`): the frames, the point and the
//! times are values.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{Bounds, Pixels, Point, SharedString, Size};

use crate::agent::transcript::{EntryId, ThreadId};

use super::Shown;

/// How long a press is aimed at what was there before: about the time a
/// person takes to see a change and stop a click already begun.
pub const HOLD: Duration = Duration::from_millis(500);

/// How far from the pressed point the pressed button may have been within
/// [`HOLD`], in heights of the button: about four lines of text. A button
/// that came from further came too fast to be aimed at.
pub const REACH: f32 = 3.;

/// A pending request as a conversation draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestKey {
    pub drawn_in: Shown,
    /// The subagent that asked, `None` for the conversation's own request.
    pub asker: Option<ThreadId>,
    /// Its entry in the log of the one that asked.
    pub entry: EntryId,
}

/// One of a request's buttons, by its option's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestButton {
    pub request: RequestKey,
    pub option: SharedString,
}

/// A button where a frame drew it, in window coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub button: RequestButton,
    pub bounds: Bounds<Pixels>,
}

/// What the person has done to the view themselves: a frame where it
/// changed moved by their hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewed {
    /// How many times the conversation shown was scrolled.
    pub scrolls: u64,
    /// The window's size.
    pub window: Size<Pixels>,
}

/// The buttons as frames drew them from `from` until the next one's.
#[derive(Debug, Clone, PartialEq)]
struct Layout {
    from: Instant,
    buttons: Vec<Placed>,
}

impl Layout {
    fn bounds(&self, button: &RequestButton) -> Option<Bounds<Pixels>> {
        self.buttons.iter().find(|placed| placed.button == *button).map(|placed| placed.bounds)
    }

    /// Whether a person looking at this could be aiming at `button` with a
    /// press at `at`: it is there or near, and no other button is there.
    fn aims_at(&self, button: &RequestButton, at: Point<Pixels>) -> bool {
        let near = self.bounds(button).is_some_and(|bounds| bounds.dilate(bounds.size.height * REACH).contains(&at));
        near && !self.buttons.iter().any(|placed| placed.button != *button && placed.bounds.contains(&at))
    }
}

/// The distinct layouts of the last [`HOLD`], oldest first, the one in
/// effect as it began included. A frame that changed nothing adds none, so
/// it holds at most a frame's worth of the buttons drawn per frame of half
/// a second, whatever the conversation's length.
#[derive(Debug, Default)]
pub struct RequestPlaces {
    layouts: VecDeque<Layout>,
    /// The requests waiting at the last frame, drawn or not.
    waiting: Vec<RequestKey>,
    viewed: Option<Viewed>,
}

impl RequestPlaces {
    /// A frame drew `buttons` at `now`, with `waiting` the requests pending,
    /// in view or not.
    pub fn drawn(&mut self, buttons: Vec<Placed>, waiting: Vec<RequestKey>, viewed: Viewed, now: Instant) {
        let by_person = self.viewed.replace(viewed).is_some_and(|was| was != viewed);
        // A request that comes or goes in the same frame as a scroll moves
        // the others by more than the scroll, so it is no scroll.
        let by_person = std::mem::replace(&mut self.waiting, waiting) == self.waiting && by_person;
        match self.layouts.back() {
            Some(last) if last.buttons == buttons => {}
            Some(_) if by_person => self.carry(&buttons),
            Some(_) | None => self.layouts.push_back(Layout { from: now, buttons }),
        }
        while self.layouts.get(1).is_some_and(|next| now.saturating_duration_since(next.from) >= HOLD) {
            self.layouts.pop_front();
        }
    }

    /// Moves the whole history as the person moved the last layout to
    /// `now`: each button by its own distance, one that is out of view now
    /// by the others' (forgotten when none stayed in view), and one that
    /// came into view was there all along.
    fn carry(&mut self, now: &[Placed]) {
        let Some(last) = self.layouts.back().cloned() else { return };
        let moved = |placed: &Placed| last.bounds(&placed.button).map(|was| placed.bounds.origin - was.origin);
        let common = now.iter().find_map(moved);
        for layout in &mut self.layouts {
            let gone = layout.buttons.iter().filter(|placed| !now.iter().any(|new| new.button == placed.button));
            let gone = gone.zip(common.into_iter().cycle()).map(|(placed, by)| Placed {
                button: placed.button.clone(),
                bounds: Bounds { origin: placed.bounds.origin + by, size: placed.bounds.size },
            });
            let mut buttons: Vec<Placed> = gone.collect();
            buttons.extend(now.iter().filter_map(|new| {
                let bounds = match (layout.bounds(&new.button), moved(new)) {
                    (Some(was), Some(by)) => Bounds { origin: was.origin + by, size: new.bounds.size },
                    // It came after this layout, and not by the person.
                    (None, Some(_)) => return None,
                    (_, None) => new.bounds,
                };
                Some(Placed { button: new.button.clone(), bounds })
            }));
            layout.buttons = buttons;
        }
        // Drawn now exactly, whatever left the view.
        if let Some(last) = self.layouts.back_mut() {
            last.buttons = now.to_vec();
        }
    }

    /// Whether a press at `at` on `button`, at `now`, counts.
    pub fn takes_press(&self, button: &RequestButton, at: Point<Pixels>, now: Instant) -> bool {
        for layout in self.layouts.iter().rev() {
            if !layout.aims_at(button, at) {
                return false;
            }
            if now.saturating_duration_since(layout.from) >= HOLD {
                return true;
            }
        }
        // Half a second ago nothing was drawn.
        false
    }

    /// Whether a press at `at` lands on a button and doesn't count.
    pub fn holds_back(&self, at: Point<Pixels>, now: Instant) -> bool {
        let under = self.layouts.back().and_then(|last| last.buttons.iter().find(|placed| placed.bounds.contains(&at)));
        under.is_some_and(|placed| !self.takes_press(&placed.button, at, now))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size};

    use super::*;

    fn request(entry: u64) -> RequestKey {
        RequestKey { drawn_in: Shown::Main, asker: None, entry: EntryId(entry) }
    }

    fn button(entry: u64, option: &'static str) -> RequestButton {
        RequestButton { request: request(entry), option: option.into() }
    }

    /// `Allow once` of request `entry` with its top at `top`, 30 pixels
    /// tall, its `Reject` to its left.
    fn row(entry: u64, top: f32) -> [Placed; 2] {
        let at = |option, left| Placed {
            button: button(entry, option),
            bounds: Bounds { origin: point(px(left), px(top)), size: size(px(80.), px(30.)) },
        };
        [at("reject", 100.), at("allow", 200.)]
    }

    /// Requests drawn at tops, by frames at milliseconds.
    struct Shows {
        places: RequestPlaces,
        start: Instant,
        scrolls: u64,
    }

    impl Shows {
        fn new() -> Self {
            Self { places: RequestPlaces::default(), start: Instant::now(), scrolls: 0 }
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        fn viewed(&self) -> Viewed {
            Viewed { scrolls: self.scrolls, window: size(px(800.), px(600.)) }
        }

        /// A frame at `ms` drawing `rows`, every one of `waiting` pending.
        fn frame(&mut self, ms: u64, rows: &[(u64, f32)], waiting: &[u64]) {
            let buttons = rows.iter().flat_map(|(entry, top)| row(*entry, *top)).collect();
            let now = self.at(ms);
            self.places.drawn(buttons, waiting.iter().map(|entry| request(*entry)).collect(), self.viewed(), now);
        }

        /// As [`Self::frame`], once the person scrolled.
        fn scrolled(&mut self, ms: u64, rows: &[(u64, f32)], waiting: &[u64]) {
            self.scrolls += 1;
            self.frame(ms, rows, waiting);
        }

        /// A frame of the agent's doing, every request in view.
        fn drawn(&mut self, ms: u64, rows: &[(u64, f32)]) {
            let waiting: Vec<u64> = rows.iter().map(|(entry, _)| *entry).collect();
            self.frame(ms, rows, &waiting);
        }

        /// Whether a press on `entry`'s `Allow once` at height `y` counts.
        fn takes(&self, entry: u64, y: f32, ms: u64) -> bool {
            self.places.takes_press(&button(entry, "allow"), point(px(240.), px(y)), self.at(ms))
        }
    }

    /// Request 2's place taken by request 1 at 1000 ms.
    fn slid() -> Shows {
        let mut shows = Shows::new();
        shows.drawn(0, &[(1, 100.), (2, 300.)]);
        shows.drawn(1000, &[(1, 300.)]);
        shows
    }

    /// The bound, on both sides, for a request that took another's place.
    #[test]
    fn a_press_where_another_requests_button_was_counts_half_a_second_later() {
        let shows = slid();
        assert!(!shows.takes(1, 315., 1000));
        assert!(!shows.takes(1, 315., 1499));
        assert!(shows.takes(1, 315., 1500));
    }

    #[test]
    fn a_new_request_counts_half_a_second_after_it_is_drawn() {
        let mut shows = Shows::new();
        shows.drawn(0, &[]);
        shows.drawn(1000, &[(1, 300.)]);
        assert!(!shows.takes(1, 315., 1499));
        assert!(shows.takes(1, 315., 1500));
        // The first frame of all is no different.
        let mut first = Shows::new();
        first.drawn(0, &[(1, 300.)]);
        assert!(!first.takes(1, 315., 499));
        assert!(first.takes(1, 315., 500));
    }

    /// Text arriving moves a request 20 pixels every 150 ms: each press on
    /// its button counts, at the button's top as at its bottom.
    #[test]
    fn a_request_that_drifts_with_the_text_takes_every_press() {
        for step in [20., -20.] {
            let mut shows = Shows::new();
            shows.drawn(0, &[(1, 1000.)]);
            for n in 1..30u16 {
                let top = 1000. + step * f32::from(n);
                let now = 1000 + 150 * u64::from(n);
                shows.drawn(now, &[(1, top)]);
                assert!(shows.takes(1, top + 1., now) && shows.takes(1, top + 29., now), "step {step}, line {n}");
            }
        }
    }

    /// A move of more than the reach in half a second is held back, with
    /// nothing else near, in one go or in many.
    #[test]
    fn a_request_that_came_from_far_is_held_back() {
        for jumps in [1u16, 10] {
            let mut shows = Shows::new();
            shows.drawn(0, &[(1, 100.)]);
            for n in 1..=jumps {
                shows.drawn(1000 + u64::from(n), &[(1, 100. + 200. * f32::from(n) / f32::from(jumps))]);
            }
            assert!(!shows.takes(1, 315., 1100), "{jumps} jumps");
            assert!(shows.takes(1, 315., 1600), "{jumps} jumps");
        }
    }

    /// Another button of the same request under the point is as wrong as
    /// another request's: a row that wraps can put one where the other was.
    #[test]
    fn a_press_where_the_requests_other_button_was_is_held_back() {
        let mut shows = Shows::new();
        let [reject, allow] = row(1, 300.);
        let swapped = vec![
            Placed { bounds: allow.bounds, ..reject.clone() },
            Placed { bounds: reject.bounds, ..allow.clone() },
        ];
        shows.places.drawn(swapped, vec![request(1)], shows.viewed(), shows.start);
        shows.places.drawn(vec![reject, allow], vec![request(1)], shows.viewed(), shows.at(1000));
        assert!(!shows.takes(1, 315., 1400));
        assert!(shows.takes(1, 315., 1500));
    }

    /// A request that kept its place while another went takes a press at
    /// once, and one frame drawn again changes nothing.
    #[test]
    fn a_request_that_kept_its_place_takes_a_press_at_once() {
        let mut shows = Shows::new();
        shows.drawn(0, &[(1, 100.), (2, 300.)]);
        shows.drawn(1000, &[(2, 300.)]);
        assert!(shows.takes(2, 315., 1000));
        shows.drawn(1010, &[(2, 300.)]);
        assert_eq!(shows.places.layouts.len(), 2, "the same places are no new layout");
        assert!(shows.takes(2, 315., 1010));
    }

    /// One conversation's request is never another's, whatever its number.
    #[test]
    fn a_request_of_another_conversation_is_another_request() {
        let mut shows = Shows::new();
        shows.drawn(0, &[(1, 300.)]);
        let elsewhere = RequestKey { drawn_in: Shown::Child(ThreadId(1)), asker: None, entry: EntryId(1) };
        let buttons: Vec<Placed> =
            row(1, 300.).into_iter().map(|p| Placed { button: RequestButton { request: elsewhere, ..p.button }, ..p }).collect();
        let allow = buttons[1].button.clone();
        shows.places.drawn(buttons, vec![elsewhere], shows.viewed(), shows.at(1000));
        let at = point(px(240.), px(315.));
        assert!(!shows.places.takes_press(&allow, at, shows.at(1499)));
        assert!(shows.places.takes_press(&allow, at, shows.at(1500)));
    }

    /// The person's scroll carries the history with it: a request it moved,
    /// however far, or brought into view takes a press at once.
    #[test]
    fn the_persons_scroll_is_no_move() {
        let mut shows = Shows::new();
        shows.frame(0, &[(2, 300.)], &[1, 2]);
        shows.scrolled(1000, &[(1, 350.), (2, 550.)], &[1, 2]);
        assert!(shows.takes(2, 565., 1000), "moved by 250");
        assert!(shows.takes(1, 365., 1000), "from out of view");
        shows.scrolled(1010, &[(1, 100.)], &[1, 2]);
        assert!(shows.takes(1, 115., 1010));
    }

    /// What slid just before the person scrolled is still held back, at the
    /// place the scroll took it to, until its own half second is over.
    #[test]
    fn a_slide_the_person_then_scrolled_is_still_held_back() {
        let mut shows = slid();
        shows.scrolled(1100, &[(1, 340.)], &[1]);
        assert!(!shows.takes(1, 355., 1499));
        assert!(shows.takes(1, 355., 1500));
    }

    /// A request that goes in the very frame of a scroll makes it no
    /// scroll: the slide is held back.
    #[test]
    fn a_request_gone_in_a_scrolled_frame_is_a_move() {
        let mut shows = Shows::new();
        shows.drawn(0, &[(1, 100.), (2, 300.)]);
        shows.scrolled(1000, &[(1, 310.)], &[1]);
        assert!(!shows.takes(1, 325., 1100));
        // Nor does one that came in it count as scrolled into view.
        let mut shows = Shows::new();
        shows.drawn(0, &[(1, 100.)]);
        shows.scrolled(1000, &[(1, 100.), (2, 300.)], &[1, 2]);
        assert!(!shows.takes(2, 315., 1100));
    }

    /// Only the last half second is kept, however many frames are drawn.
    #[test]
    fn the_history_is_bounded() {
        let mut shows = Shows::new();
        for frame in 0..1000u16 {
            shows.drawn(u64::from(frame) * 10, &[(1, f32::from(frame))]);
        }
        assert!(shows.places.layouts.len() <= 51, "{}", shows.places.layouts.len());
    }

    #[test]
    fn only_a_press_on_a_button_is_held_back() {
        let shows = slid();
        let at = |x, y| point(px(x), px(y));
        assert!(shows.places.holds_back(at(240., 315.), shows.at(1100)));
        assert!(!shows.places.holds_back(at(240., 315.), shows.at(1500)));
        assert!(!shows.places.holds_back(at(240., 200.), shows.at(1100)), "beside the buttons");
        assert!(!RequestPlaces::default().holds_back(at(240., 315.), shows.start), "nothing drawn");
    }
}
