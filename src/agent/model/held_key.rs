//! Whether a key-down is a held key's repeat (OpenSpec change
//! `agents-stop-own-turn`, decision 6), so that holding escape is one stop
//! and not one for each repeat. GPUI runs a key's action before any
//! listener sees the event with its `is_held`, which X11 never sets, so
//! repeats are told by the key-up that hasn't come.

use std::time::{Duration, Instant};

use gpui::Keystroke;

/// The longest a held key takes to its next repeat: Windows waits up to a
/// second for the first. A later press of the same key is a new one, so a
/// key-up that went to another window or zone can't silence the key.
const REPEATS_WITHIN: Duration = Duration::from_millis(1200);

/// The key last pressed, while no key-up of it has come.
#[derive(Debug, Clone, Default)]
pub struct HeldKey {
    down: Option<(Keystroke, Instant)>,
    repeats: bool,
}

impl HeldKey {
    /// `keystroke` went down at `now`, before its action runs.
    pub fn pressed(&mut self, keystroke: &Keystroke, now: Instant) {
        self.repeats = self.down.as_ref().is_some_and(|(held, at)| {
            held == keystroke && now.saturating_duration_since(*at) < REPEATS_WITHIN
        });
        self.down = Some((keystroke.clone(), now));
    }

    /// A key came up. Any: what is pressed after it is a new press.
    pub fn released(&mut self) {
        *self = Self::default();
    }

    /// Whether the key-down now running its action is a repeat.
    pub fn repeats(&self) -> bool {
        self.repeats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(source: &'static str) -> Keystroke {
        Keystroke::parse(source).expect("a keystroke")
    }

    #[test]
    fn a_key_held_for_seconds_is_one_press() {
        let (mut held, start) = (HeldKey::default(), Instant::now());
        held.pressed(&key("escape"), start);
        assert!(!held.repeats(), "the press itself");
        // The first repeat late, as on Windows, then 30 a second for 3 s.
        for n in 0..90 {
            held.pressed(&key("escape"), start + Duration::from_secs(1) + Duration::from_millis(33) * n);
            assert!(held.repeats(), "{n}");
        }
        held.released();
        held.pressed(&key("escape"), start + Duration::from_millis(4010));
        assert!(!held.repeats(), "a new press at once");
    }

    #[test]
    fn another_key_or_a_lost_key_up_makes_a_new_press() {
        let (mut held, start) = (HeldKey::default(), Instant::now());
        held.pressed(&key("escape"), start);
        held.pressed(&key("a"), start);
        assert!(!held.repeats());
        held.pressed(&key("escape"), start);
        assert!(!held.repeats());
        held.pressed(&key("escape"), start + REPEATS_WITHIN);
        assert!(!held.repeats(), "its key-up never came");
    }
}
