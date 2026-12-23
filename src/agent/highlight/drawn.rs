//! How many highlighted spans one redraw of a zone is handed
//! (`agents-code-highlighting`, design decision 5).
//!
//! Each span is a text run or two for every redraw, and any `notify` redraws
//! the window (`process R14`). One text's spans are bounded by the engine,
//! but a zone draws many texts at once: a list, a quote or a thought is one
//! block drawn whole and may hold any number of fences, and a few rows may
//! hold thousands of spans. So the bound is on the redraw: code is coloured
//! in the order it is drawn until the redraw has its spans, and the rest is
//! drawn plain.
//!
//! Pure: values in, values out (`fcis R1`).

use std::collections::HashSet;

use super::cache::CodeKey;
use super::engine::MAX_SPANS;

/// A redraw of a zone is handed at most this many spans: two texts' worth, so
/// two long blocks that meet in the view are both coloured.
pub const DRAWN_SPANS: usize = 2 * MAX_SPANS;

/// What the redraw under way has been handed.
#[derive(Debug, Default)]
pub struct Drawn {
    spans: usize,
    /// The texts handed out: a list lays out some of its rows twice in one
    /// redraw, and draws them once.
    texts: HashSet<CodeKey>,
}

impl Drawn {
    /// Whether the text `key`, of `spans` spans, is drawn highlighted in this
    /// redraw: yes while they fit, and again for a text that was.
    pub fn take(&mut self, key: CodeKey, spans: usize) -> bool {
        if self.texts.contains(&key) {
            return true;
        }
        if self.spans + spans > DRAWN_SPANS {
            return false;
        }
        self.spans += spans;
        self.texts.insert(key);
        true
    }

    /// How many spans it has been handed.
    #[cfg(test)]
    pub fn spans(&self) -> usize {
        self.spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::highlight::cache::List;
    use crate::agent::transcript::EntryId;

    fn key(entry: u64) -> CodeKey {
        CodeKey::Message { list: List::Main, entry: EntryId(entry), start: 0 }
    }

    #[test]
    fn texts_are_handed_out_in_order_until_the_redraw_has_its_spans() {
        let mut drawn = Drawn::default();
        assert!(drawn.take(key(1), MAX_SPANS));
        assert!(drawn.take(key(2), MAX_SPANS - 10));
        assert!(!drawn.take(key(3), 11), "it doesn't fit");
        assert!(drawn.take(key(4), 10), "a smaller one does");
        assert!(!drawn.take(key(5), 1));
        assert_eq!(drawn.spans(), DRAWN_SPANS);
    }

    #[test]
    fn a_text_laid_out_twice_in_a_redraw_counts_once() {
        let mut drawn = Drawn::default();
        for _ in 0..3 {
            assert!(drawn.take(key(1), MAX_SPANS));
        }
        assert_eq!(drawn.spans(), MAX_SPANS);
        assert!(drawn.take(key(2), MAX_SPANS));
    }
}
