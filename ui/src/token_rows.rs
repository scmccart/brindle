//! A text area's lines laid out in rows, inline tokens included (gap G37):
//! gpui's shaped text holds no box of its own width, so a line with a token
//! in it is wrapped here, the token one unbreakable box, and each row's
//! texts are shaped apart. A line without one is gpui's [`WrappedLine`], as
//! it always was.

use std::ops::Range;

use gpui::{
    Div, ElementId, IndentAdjustment, LineFragment, ParentElement as _, Pixels, ShapedLine, ShapedRun, SharedString, Styled as _,
    TextRun, Window, WrappedLine, div, px,
};

use crate::components::{Attachment, AttachmentSize};
use crate::icon::Icon;

use crate::text_input::{TOKEN_CHAR, WrapMap, WrapRow};

/// An inline chip: a compact attachment in the middle of a row `height`
/// high, as wide as its label asks, or `width` (gap G37). The one chip the
/// prompt's tokens and a sent message's placed attachments are drawn as.
pub(crate) fn chip_box(id: ElementId, label: SharedString, height: Pixels, width: Option<Pixels>) -> Div {
    let chip = div().flex().items_center().h(height);
    let chip = match width {
        Some(width) => chip.w(width),
        None => chip,
    };
    chip.child(Attachment::new(id, Icon::FileText, label).size(AttachmentSize::Inline))
}

/// One line of the text, laid out.
pub(crate) enum LaidLine {
    /// No token in it.
    Text(WrappedLine),
    /// Its length in bytes, and its rows.
    Tokens(usize, Vec<TokenRow>),
}

/// A row of a line that holds tokens: its bytes in the line, and what is on
/// it from left to right.
pub(crate) struct TokenRow {
    range: Range<usize>,
    pub pieces: Vec<Piece>,
}

/// Part of a row, `x` from the row's start.
pub(crate) enum Piece {
    Text { x: Pixels, line: Box<ShapedLine> },
    /// The text's `ix`-th token, its box `width` wide.
    Token { x: Pixels, ix: usize, width: Pixels },
}

impl LaidLine {
    /// How many rows it takes.
    pub fn rows(&self) -> usize {
        match self {
            Self::Text(line) => line.wrap_boundaries().len() + 1,
            Self::Tokens(_, rows) => rows.len(),
        }
    }
}

/// The lines of `text`, styled by `runs`, in rows at most `width` wide;
/// `tokens` is each token's natural width, in order. A token wider than a
/// row is as wide as the row.
pub(crate) fn lay_out(
    text: &SharedString,
    runs: &[TextRun],
    tokens: &[Pixels],
    font_size: Pixels,
    width: Option<Pixels>,
    window: &Window,
) -> Vec<LaidLine> {
    let shape = |text: SharedString, runs: &[TextRun]| {
        let lines = window.text_system().shape_text(text, font_size, runs, width, None);
        lines.map(|lines| lines.into_vec()).unwrap_or_default().into_iter().map(LaidLine::Text)
    };
    if tokens.is_empty() {
        return shape(text.clone(), runs).collect();
    }
    let mut lines = Vec::new();
    let (mut start, mut first) = (0, 0);
    for line in text.split('\n') {
        let end = start + line.len();
        let runs = runs_in(runs, start..end);
        let held = line.matches(TOKEN_CHAR).count();
        if held == 0 {
            lines.extend(shape(line.to_string().into(), &runs));
        } else {
            let widths: Vec<Pixels> = (first..first + held)
                .map(|ix| tokens.get(ix).copied().unwrap_or_default().min(width.unwrap_or(Pixels::MAX)))
                .collect();
            lines.push(LaidLine::Tokens(line.len(), token_rows(line, &runs, first, &widths, font_size, width, window)));
        }
        first += held;
        start = end + 1;
    }
    lines
}

/// The rows of `line`, whose tokens are the text's from the `first`-th, as
/// wide as `widths`.
fn token_rows(
    line: &str,
    runs: &[TextRun],
    first: usize,
    widths: &[Pixels],
    font_size: Pixels,
    width: Option<Pixels>,
    window: &Window,
) -> Vec<TokenRow> {
    let boxes: Vec<(usize, Pixels)> =
        line.match_indices(TOKEN_CHAR).map(|(at, _)| at).zip(widths.iter().copied()).collect();
    let mut fragments = Vec::with_capacity(2 * boxes.len() + 1);
    let mut from = 0;
    for &(at, width) in &boxes {
        fragments.push(LineFragment::text(&line[from..at]));
        fragments.push(LineFragment::element(width, TOKEN_CHAR.len_utf8()));
        from = at + TOKEN_CHAR.len_utf8();
    }
    fragments.push(LineFragment::text(&line[from..]));
    // gpui's wrapper adds up single characters' widths, which a kerning font
    // makes wider than the text shaped whole, and the owner sizes a box by
    // the shaped width: a line that fits shaped is one row, whatever the
    // wrapper's sum says.
    let shaped = |range: Range<usize>| {
        let runs = runs_in(runs, range.clone());
        window.text_system().shape_line(line[range].to_string().into(), font_size, &runs, None).width()
    };
    let mut ends: Vec<usize> = match (width, runs.first()) {
        (Some(width), Some(run))
            if wraps(
                boxes.iter().map(|(_, width)| *width).sum::<Pixels>()
                    + texts_between(&boxes, line.len()).into_iter().map(shaped).sum::<Pixels>(),
                width,
            ) =>
        {
            window
                .text_system()
                .line_wrapper(run.font.clone(), font_size)
                .wrap_line(&fragments, width, IndentAdjustment::NoIndent)
                .map(|boundary| boundary.ix)
                .collect()
        }
        (Some(_), Some(_)) | (None, _) | (_, None) => Vec::new(),
    };
    ends.push(line.len());
    let mut start = 0;
    ends.into_iter()
        .map(|end| {
            let range = start..end;
            start = end;
            let mut pieces = Vec::new();
            let (mut x, mut from) = (px(0.), range.start);
            let text = |range: Range<usize>, x: &mut Pixels, pieces: &mut Vec<Piece>| {
                if !range.is_empty() {
                    let runs = runs_in(runs, range.clone());
                    let line = window.text_system().shape_line(line[range].to_string().into(), font_size, &runs, None);
                    let shaped = line.width();
                    pieces.push(Piece::Text { x: *x, line: Box::new(line) });
                    *x += shaped;
                }
            };
            for (ix, &(at, width)) in boxes.iter().enumerate().filter(|(_, (at, _))| range.contains(at)) {
                text(from..at, &mut x, &mut pieces);
                pieces.push(Piece::Token { x, ix: first + ix, width });
                x += width;
                from = at + TOKEN_CHAR.len_utf8();
            }
            text(from..range.end, &mut x, &mut pieces);
            TokenRow { range, pieces }
        })
        .collect()
}

/// The slack, in pixels, between a line's width shaped whole and the room it
/// is given: layout rounds.
const FIT_SLACK: f32 = 1.;

/// Whether a line `total` wide, as shaped, needs more than one row in `width`.
pub(crate) fn wraps(total: Pixels, width: Pixels) -> bool {
    total > width + px(FIT_SLACK)
}

/// The byte ranges of a line of `len` bytes that are text: before, between
/// and after the token boxes at `boxes`' offsets.
fn texts_between(boxes: &[(usize, Pixels)], len: usize) -> Vec<Range<usize>> {
    let mut ranges = Vec::with_capacity(boxes.len() + 1);
    let mut from = 0;
    for &(at, _) in boxes {
        ranges.push(from..at);
        from = at + TOKEN_CHAR.len_utf8();
    }
    ranges.push(from..len);
    ranges.into_iter().filter(|range| !range.is_empty()).collect()
}

/// The part of `runs` that styles bytes `range` of their text.
fn runs_in(runs: &[TextRun], range: Range<usize>) -> Vec<TextRun> {
    let mut start = 0;
    runs.iter()
        .filter_map(|run| {
            let own = start..start + run.len;
            start = own.end;
            let len = own.end.min(range.end).saturating_sub(own.start.max(range.start));
            (len > 0).then(|| TextRun { len, ..run.clone() })
        })
        .collect()
}

/// Every char boundary of `text` with its x, in one pass over its shaped
/// `runs`, which are `width` wide together.
fn char_stops(text: &str, runs: &[ShapedRun], width: Pixels) -> Vec<(usize, Pixels)> {
    let glyphs: Vec<(usize, Pixels)> =
        runs.iter().flat_map(|run| run.glyphs.iter().map(|glyph| (glyph.index, glyph.position.x))).collect();
    let mut glyph = 0;
    text.char_indices()
        .map(|(ix, _)| ix)
        .chain([text.len()])
        .map(|ix| {
            while glyphs.get(glyph).is_some_and(|(index, _)| *index < ix) {
                glyph += 1;
            }
            (ix, glyphs.get(glyph).map_or(width, |(_, x)| *x))
        })
        .collect()
}

/// The rows of laid out lines as a [`WrapMap`]: the text's lines in order
/// with one line break between each.
pub(crate) fn wrap_map(lines: &[LaidLine]) -> WrapMap {
    let mut rows = Vec::new();
    let mut base = 0;
    for line in lines {
        let len = match line {
            LaidLine::Text(line) => {
                text_line_rows(line, base, &mut rows);
                line.text.len()
            }
            LaidLine::Tokens(len, laid) => {
                let last = laid.len().saturating_sub(1);
                rows.extend(laid.iter().enumerate().map(|(ix, row)| token_row_stops(row, base, ix < last)));
                *len
            }
        };
        base += len + 1;
    }
    WrapMap::new(rows)
}

/// The rows of a line that holds no token, by its shaped glyphs and wrap
/// boundaries; `base` is where the line starts in the text.
fn text_line_rows(line: &WrappedLine, base: usize, rows: &mut Vec<WrapRow>) {
    let layout = &line.unwrapped_layout;
    let glyph_at = |run_ix: usize, glyph_ix: usize| {
        layout.runs.get(run_ix).and_then(|run| run.glyphs.get(glyph_ix)).map(|g| (g.index, g.position.x))
    };
    // Where each row starts, as (index in the line, x).
    let mut starts = vec![(0, px(0.))];
    starts.extend(line.wrap_boundaries.iter().filter_map(|b| glyph_at(b.run_ix, b.glyph_ix)));
    let bounds = char_stops(&line.text, &layout.runs, layout.width);
    for (row, &(start, start_x)) in starts.iter().enumerate() {
        let next = starts.get(row + 1).map(|(ix, _)| *ix);
        let end = next.unwrap_or(line.text.len());
        let stops = bounds
            .iter()
            .filter(|(ix, _)| (start..=end).contains(ix))
            .map(|(ix, x)| (base + ix, f32::from(*x - start_x)))
            .collect();
        rows.push(WrapRow { start: base + start, end: base + end, wraps: next.is_some(), stops });
    }
}

/// A row that holds tokens: a stop at each character of its texts and on
/// each side of a token, none inside one.
fn token_row_stops(row: &TokenRow, base: usize, wraps: bool) -> WrapRow {
    let mut stops = Vec::new();
    let (mut at, mut end) = (base + row.range.start, px(0.));
    for piece in &row.pieces {
        match piece {
            Piece::Text { x, line } => {
                let within = char_stops(&line.text, &line.runs, line.width());
                stops.extend(within.iter().take(within.len() - 1).map(|(ix, own)| (at + ix, f32::from(*x + *own))));
                at += line.text.len();
                end = *x + line.width();
            }
            Piece::Token { x, width, .. } => {
                stops.push((at, f32::from(*x)));
                at += TOKEN_CHAR.len_utf8();
                end = *x + *width;
            }
        }
    }
    stops.push((at, f32::from(end)));
    WrapRow { start: base + row.range.start, end: base + row.range.end, wraps, stops }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line that fits shaped is one row, with a pixel of slack for layout's
    /// rounding; one past that wraps.
    #[test]
    fn a_line_that_fits_shaped_is_not_wrapped() {
        assert!(!wraps(px(200.), px(200.)));
        assert!(!wraps(px(200.5), px(200.)));
        assert!(wraps(px(201.5), px(200.)));
    }

    /// The texts around the boxes, none empty.
    #[test]
    fn the_texts_between_boxes_are_the_line_without_them() {
        let boxes = [(2, px(10.)), (2 + TOKEN_CHAR.len_utf8(), px(10.))];
        let len = 2 + 2 * TOKEN_CHAR.len_utf8() + 3;
        assert_eq!(texts_between(&boxes, len), [0..2, len - 3..len]);
        assert_eq!(texts_between(&[], 4), vec![0..4]);
        assert!(texts_between(&[], 0).is_empty());
    }
}
