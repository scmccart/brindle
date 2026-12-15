//! Selecting text in drawn texts, as pure rules (OpenSpec change
//! `agents-chat-selection`): where a point in a run of texts lands, what a
//! word is, how a selected range is drawn row by row, and how fast a drag
//! past a scroller's edge scrolls.
//!
//! Nothing here reads a layout or a window: the element that paints a text
//! (`primitives::selectable`) reads its rows and bounds and hands them over,
//! so every rule is unit-tested on plain numbers.

use std::cmp::Ordering;
use std::ops::Range;

use gpui::{Bounds, Pixels, Point, point, px};

/// A place in a run of texts: the text's index in reading order and a byte
/// offset in it. Points order as the texts are read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TextPoint {
    pub text: usize,
    pub offset: usize,
}

/// What a press selects by: characters, or words after a double click.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Granularity {
    #[default]
    Char,
    Word,
}

impl Granularity {
    /// A press's granularity from its click count: one click selects by
    /// characters, two or more by words (a third click acts as a second:
    /// there is no line selection).
    pub fn from_clicks(clicks: usize) -> Self {
        match clicks {
            0 | 1 => Self::Char,
            _ => Self::Word,
        }
    }

    /// `offset` in `text` snapped by this granularity, floored to a char
    /// boundary first: by characters as it is, by words to the start of
    /// the word under it, or its end when `toward_end`.
    pub fn snap(self, text: &str, offset: usize, toward_end: bool) -> usize {
        let offset = floor_char(text, offset);
        match self {
            Self::Char => offset,
            Self::Word => {
                let word = word_bounds(text, offset);
                if toward_end { word.end } else { word.start }
            }
        }
    }
}

/// Whether `c` belongs to a word: a letter, a digit or `_`.
pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `offset` clamped to `text` and moved back to the char boundary at or
/// before it, so slicing at it never panics.
pub fn floor_char(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// The word (a run of letters, digits and `_`) or the run of other
/// characters at `offset` in `text`: the character after the offset
/// decides which, or the one before it at the text's end. An empty text
/// gives an empty range.
pub fn word_bounds(text: &str, offset: usize) -> Range<usize> {
    let offset = floor_char(text, offset);
    let kind = text[offset..].chars().next().or_else(|| text[..offset].chars().next_back());
    let Some(kind) = kind.map(is_word_char) else { return offset..offset };
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word_char(*c) == kind)
        .last()
        .map_or(offset, |(ix, _)| ix);
    let end = offset + text[offset..].char_indices().find(|(_, c)| is_word_char(*c) != kind).map_or(text.len() - offset, |(ix, _)| ix);
    start..end
}

/// The two ends of a selection in order, whichever was the anchor.
pub fn ordered(a: TextPoint, b: TextPoint) -> (TextPoint, TextPoint) {
    match a.cmp(&b) {
        Ordering::Greater => (b, a),
        Ordering::Less | Ordering::Equal => (a, b),
    }
}

/// One drawn row of a text: its byte range (a wrapped row's end is where
/// the next row starts; a hard line's last row ends before its line
/// break), its top, its left edge and whether it ends at a line break the
/// text goes on past.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub range: Range<usize>,
    pub top: Pixels,
    pub left: Pixels,
    pub breaks: bool,
}

/// How far past a row's end a selection that goes on past a line break is
/// drawn, as a browser shows the selected break.
pub const BREAK_TAIL: Pixels = px(4.);

/// The quads that draw `range` over `rows`, one per row it covers: from the
/// range's start (or the row's start) to its end (or the row's end), plus
/// [`BREAK_TAIL`] when the range goes on past the row's line break.
/// `x_in_row(row, index)` is the x of byte `index` from the row's left
/// edge. An empty range draws nothing.
pub fn row_quads(
    range: Range<usize>,
    rows: &[Row],
    line_height: Pixels,
    x_in_row: impl Fn(&Row, usize) -> Pixels,
) -> Vec<Bounds<Pixels>> {
    if range.start >= range.end {
        return Vec::new();
    }
    rows.iter()
        .filter(|row| row.range.start < range.end && range.start <= row.range.end)
        // A range that starts at a row's very end belongs to the next row,
        // unless it takes the row's line break.
        .filter(|row| range.start < row.range.end || (row.breaks && range.end > row.range.end))
        .map(|row| {
            let from = x_in_row(row, range.start.max(row.range.start));
            let mut to = x_in_row(row, range.end.min(row.range.end));
            if row.breaks && range.end > row.range.end {
                to += BREAK_TAIL;
            }
            Bounds::from_corners(point(row.left + from, row.top), point(row.left + to, row.top + line_height))
        })
        .filter(|quad| quad.size.width > px(0.))
        .collect()
}

/// Where a point lands among a run of drawn texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit<K> {
    /// On or beside this text: its layout gives the offset (a point beside
    /// a row, the row's nearest end; above the text, its start).
    Over(K),
    /// After this text: its end.
    End(K),
}

/// Which of `texts` (each a key and its drawn bounds, in reading order) a
/// point lands on: a text whose bounds hold it wins (a table row's cells
/// share rows, so the first holding it); else one whose rows it is beside;
/// a point in the gap between two texts lands at the end of the upper one;
/// above them all, on the first; below them all, at the end of the last.
/// No texts, no hit.
pub fn nearest<K: Copy>(at: Point<Pixels>, texts: &[(K, Bounds<Pixels>)]) -> Option<Hit<K>> {
    if let Some((key, _)) = texts.iter().find(|(_, bounds)| bounds.contains(&at)) {
        return Some(Hit::Over(*key));
    }
    if let Some((key, _)) = texts.iter().find(|(_, bounds)| bounds.top() <= at.y && at.y <= bounds.bottom()) {
        return Some(Hit::Over(*key));
    }
    let above = texts.iter().filter(|(_, bounds)| bounds.bottom() < at.y).max_by(|a, b| {
        a.1.bottom().partial_cmp(&b.1.bottom()).unwrap_or(Ordering::Equal)
    });
    let below = texts.iter().find(|(_, bounds)| bounds.top() > at.y);
    match (above, below) {
        (Some((key, _)), Some(_)) => Some(Hit::End(*key)),
        (None, Some((key, _))) => Some(Hit::Over(*key)),
        (Some(_), None) | (None, None) => texts.last().map(|(key, _)| Hit::End(*key)),
    }
}

/// How far into the scroller's edge a drag counts as past it: half a rem
/// at the default size.
pub const EDGE_BAND: Pixels = px(8.);

/// The fastest an edge scroll goes, in pixels a step.
pub const EDGE_MAX_STEP: Pixels = px(48.);

/// How far a drag at `pointer_y` scrolls a view from `top` to `bottom` in
/// one step: up (negative) when it is above the top or within
/// [`EDGE_BAND`] of it, down when below the bottom or within the band of
/// it, faster the farther it is (a quarter of the distance past the band's
/// inner edge, at least a pixel and at most [`EDGE_MAX_STEP`]); `None`
/// between the bands.
pub fn edge_speed(pointer_y: Pixels, top: Pixels, bottom: Pixels) -> Option<Pixels> {
    let step = |distance: Pixels| (distance * 0.25).max(px(1.)).min(EDGE_MAX_STEP);
    if pointer_y < top + EDGE_BAND {
        Some(-step(top + EDGE_BAND - pointer_y))
    } else if pointer_y > bottom - EDGE_BAND {
        Some(step(pointer_y - (bottom - EDGE_BAND)))
    } else {
        None
    }
}

/// How often a held drag's edge scroll steps: about a frame.
pub const EDGE_STEP: std::time::Duration = std::time::Duration::from_millis(16);

/// One step of a held drag's edge scroll ([`edge_speed`]), stopped where
/// nothing more can be selected: going up once `start_shown` (the start of
/// what the drag can reach is in view), going down once `end_shown`.
/// `None` stops the scroll.
pub fn edge_scroll(pointer_y: Pixels, top: Pixels, bottom: Pixels, start_shown: bool, end_shown: bool) -> Option<Pixels> {
    edge_speed(pointer_y, top, bottom).filter(|step| if *step < px(0.) { !start_shown } else { !end_shown })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_order_by_text_then_offset() {
        let a = TextPoint { text: 0, offset: 9 };
        let b = TextPoint { text: 1, offset: 0 };
        let c = TextPoint { text: 1, offset: 3 };
        assert!(a < b && b < c);
        assert_eq!(ordered(c, a), (a, c));
        assert_eq!(ordered(a, c), (a, c));
        assert_eq!(ordered(b, b), (b, b));
    }

    #[test]
    fn a_click_count_above_two_acts_as_two() {
        assert_eq!(Granularity::from_clicks(0), Granularity::Char);
        assert_eq!(Granularity::from_clicks(1), Granularity::Char);
        assert_eq!(Granularity::from_clicks(2), Granularity::Word);
        assert_eq!(Granularity::from_clicks(3), Granularity::Word);
        assert_eq!(Granularity::from_clicks(7), Granularity::Word);
    }

    #[test]
    fn snapping_by_words_goes_to_the_words_ends() {
        let text = "Run cargo test";
        assert_eq!(Granularity::Char.snap(text, 6, false), 6);
        assert_eq!(Granularity::Word.snap(text, 6, false), 4);
        assert_eq!(Granularity::Word.snap(text, 6, true), 9);
        assert_eq!(Granularity::Word.snap(text, 99, true), 14);
    }

    #[test]
    fn word_bounds_take_a_word_or_a_run_of_separators() {
        let text = "git -C work_1";
        assert_eq!(word_bounds(text, 9), 7..13);
        assert_eq!(word_bounds(text, 13), 7..13);
        assert_eq!(word_bounds(text, 3), 3..5);
        assert_eq!(word_bounds(text, 0), 0..3);
        assert_eq!(word_bounds("", 0), 0..0);
        assert_eq!(word_bounds("", 5), 0..0);
    }

    /// A multi-byte character at an offset: the offset floors to its start,
    /// and a word of such characters is whole.
    #[test]
    fn a_multi_byte_character_at_an_offset() {
        let text = "café au lait";
        // "é" is bytes 3..5.
        assert_eq!(floor_char(text, 4), 3);
        assert_eq!(floor_char(text, 5), 5);
        assert_eq!(floor_char(text, 99), text.len());
        assert_eq!(word_bounds(text, 4), 0..5);
        assert_eq!(Granularity::Char.snap(text, 4, true), 3);
    }

    fn row(range: Range<usize>, top: f32, breaks: bool) -> Row {
        Row { range, top: px(top), left: px(100.), breaks }
    }

    /// Ten pixels a byte from the row's start.
    fn mono(row: &Row, index: usize) -> Pixels {
        px(10. * (index - row.range.start) as f32)
    }

    fn quad(left: f32, top: f32, right: f32) -> Bounds<Pixels> {
        Bounds::from_corners(point(px(left), px(top)), point(px(right), px(top + 20.)))
    }

    #[test]
    fn a_range_in_one_row_is_one_quad() {
        let rows = [row(0..20, 0., false)];
        assert_eq!(row_quads(4..14, &rows, px(20.), mono), [quad(140., 0., 240.)]);
    }

    /// The spec's "A range over a wrapped line": the first row from the
    /// range's start to its end, the second whole, the third from its
    /// start to the range's end.
    #[test]
    fn a_range_over_wrapped_rows_covers_the_middle_row_whole() {
        let rows = [row(0..10, 0., false), row(10..20, 20., false), row(20..30, 40., false)];
        assert_eq!(
            row_quads(5..25, &rows, px(20.), mono),
            [quad(150., 0., 200.), quad(100., 20., 200.), quad(100., 40., 150.)]
        );
    }

    #[test]
    fn a_range_past_a_line_break_draws_a_tail() {
        // "ab\ncd": the first line's row ends at 2, its break at 2..3.
        let rows = [row(0..2, 0., true), row(3..5, 20., false)];
        assert_eq!(row_quads(1..4, &rows, px(20.), mono), [quad(110., 0., 124.), quad(100., 20., 110.)]);
        // A range from the line's end over the break alone: just the tail.
        assert_eq!(row_quads(2..3, &rows, px(20.), mono), [quad(120., 0., 124.)]);
    }

    #[test]
    fn an_empty_range_draws_nothing_and_rows_outside_none() {
        let rows = [row(0..10, 0., false), row(10..20, 20., false)];
        assert_eq!(row_quads(5..5, &rows, px(20.), mono), []);
        assert_eq!(row_quads(12..15, &rows, px(20.), mono), [quad(120., 20., 150.)]);
        // Starting at a wrapped row's end belongs to the next row.
        assert_eq!(row_quads(10..12, &rows, px(20.), mono), [quad(100., 20., 120.)]);
    }

    fn bounds(left: f32, top: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(left), px(top)), gpui::size(px(width), px(height)))
    }

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    #[test]
    fn a_text_holding_the_point_wins() {
        let texts = [(0, bounds(0., 0., 100., 20.)), (1, bounds(0., 30., 100., 20.))];
        assert_eq!(nearest(at(50., 10.), &texts), Some(Hit::Over(0)));
        assert_eq!(nearest(at(50., 40.), &texts), Some(Hit::Over(1)));
    }

    /// A table row's cells overlap in height: the one holding the point
    /// wins, and a point between two cells is beside the first.
    #[test]
    fn a_table_rows_overlapping_cells() {
        let texts = [(0, bounds(0., 0., 90., 20.)), (1, bounds(100., 0., 90., 40.))];
        assert_eq!(nearest(at(150., 30.), &texts), Some(Hit::Over(1)));
        assert_eq!(nearest(at(50., 10.), &texts), Some(Hit::Over(0)));
        assert_eq!(nearest(at(95., 10.), &texts), Some(Hit::Over(0)));
        assert_eq!(nearest(at(50., 30.), &texts), Some(Hit::Over(1)));
    }

    /// A point between two texts lands at the end of the upper one.
    #[test]
    fn a_point_between_two_texts_is_the_upper_ones_end() {
        let texts = [(0, bounds(0., 0., 100., 20.)), (1, bounds(0., 40., 100., 20.))];
        assert_eq!(nearest(at(50., 30.), &texts), Some(Hit::End(0)));
    }

    #[test]
    fn above_all_is_the_first_and_below_all_the_last_ones_end() {
        let texts = [(0, bounds(0., 20., 100., 20.)), (1, bounds(0., 50., 100., 20.))];
        assert_eq!(nearest(at(50., 5.), &texts), Some(Hit::Over(0)));
        assert_eq!(nearest(at(50., 99.), &texts), Some(Hit::End(1)));
        assert_eq!(nearest::<usize>(at(0., 0.), &[]), None);
    }

    #[test]
    fn edge_speed_grows_past_the_edges_and_is_none_between() {
        let (top, bottom) = (px(100.), px(500.));
        assert_eq!(edge_speed(px(300.), top, bottom), None);
        assert_eq!(edge_speed(px(108.), top, bottom), None);
        assert_eq!(edge_speed(px(492.), top, bottom), None);
        // Within the band: the slowest step.
        assert_eq!(edge_speed(px(107.), top, bottom), Some(px(-1.)));
        assert_eq!(edge_speed(px(493.), top, bottom), Some(px(1.)));
        // Past the edges: faster the farther, to the cap.
        assert_eq!(edge_speed(px(48.), top, bottom), Some(px(-15.)));
        assert_eq!(edge_speed(px(532.), top, bottom), Some(px(10.)));
        assert!(edge_speed(px(600.), top, bottom) > edge_speed(px(532.), top, bottom));
        assert_eq!(edge_speed(px(5000.), top, bottom), Some(EDGE_MAX_STEP));
        assert_eq!(edge_speed(px(-5000.), top, bottom), Some(-EDGE_MAX_STEP));
    }

    #[test]
    fn edge_scroll_stops_once_the_reachable_end_is_shown() {
        let (top, bottom) = (px(100.), px(500.));
        assert_eq!(edge_scroll(px(600.), top, bottom, false, false), Some(px(27.)));
        assert_eq!(edge_scroll(px(600.), top, bottom, true, false), Some(px(27.)), "the start shown: down goes on");
        assert_eq!(edge_scroll(px(600.), top, bottom, false, true), None, "the end shown: down stops");
        assert_eq!(edge_scroll(px(0.), top, bottom, false, true), Some(px(-27.)), "the end shown: up goes on");
        assert_eq!(edge_scroll(px(0.), top, bottom, true, false), None, "the start shown: up stops");
        assert_eq!(edge_scroll(px(300.), top, bottom, false, false), None, "between the bands");
    }
}
