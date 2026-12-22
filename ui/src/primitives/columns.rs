//! Columns sized to their content, as a browser's auto table layout sizes
//! them (`table::Table`; gap G30's constraint, `agents-billing-plan`).
//!
//! gpui 0.3.0 has no table layout: its grid sizes columns evenly or each
//! grid on its own, and a table's rows are separate boxes (each has a line,
//! a fill under the pointer and an accessibility node). An element also
//! can't learn its width before its height is asked for. So the decision is
//! made as flex terms, not as widths: [`column_tracks`] turns what each
//! column holds ([`ColumnWidth`]) into a basis, a grow and a shrink factor
//! ([`ColumnTrack`]), and every row, being as wide as the table and given
//! the same terms, comes out with the same columns.
//!
//! What a column holds is measured from the shaped text ([`text_width`]):
//! the whole line, and its widest part that a wrap leaves whole
//! ([`unbroken`]).

use std::ops::Range;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    SharedString, Size, Style, TextStyle, Window,
};

/// What a column holds, in pixels: the width its widest cell takes on one
/// line, and the narrowest that breaks no word, number or date in it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ColumnWidth {
    pub(crate) natural: f32,
    pub(crate) narrowest: f32,
}

impl ColumnWidth {
    /// Wide enough for both.
    pub(crate) fn max(self, other: Self) -> Self {
        Self { natural: self.natural.max(other.natural), narrowest: self.narrowest.max(other.narrowest) }
    }

    /// Whether a narrower column wraps its text between words, rather than
    /// breaking one.
    fn wraps(self) -> bool {
        self.natural > self.narrowest
    }
}

/// A column's flex terms, the same in every row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColumnTrack {
    pub(crate) basis: f32,
    pub(crate) grow: f32,
    pub(crate) shrink: f32,
    pub(crate) floor: f32,
}

/// Room past the shaped text, so rounding a column to whole device pixels
/// never leaves it narrower than its text.
const SLACK: f32 = 1.;

/// How much faster a column that wraps between words gives way than one
/// that would break a word, so the second keeps its width (within a
/// thousandth of a pixel, and [`SLACK`] is more) until the first is at its
/// floor.
const WRAPS_FIRST: f32 = 100_000.;

/// The narrowest a column that wraps gets before the others give way too: a
/// few letters a line between its paddings.
const FLOOR: f32 = 48.;

/// The flex terms that size `columns` as a browser sizes a table's:
///
/// - **All fit:** each at its natural width, the spare shared in proportion
///   to it (the grow factor).
/// - **They don't:** each column gives way in proportion to what it can
///   give, natural less narrowest (a flex item shrinks by its shrink factor
///   times its basis less its `padding`, both sides), so all reach their narrowest at the same table width
///   and none breaks a word before that. One that can't wrap keeps its width.
/// - **Narrower than that,** where a browser's table would overflow its
///   container: the columns that wrap go on giving way, down to [`FLOOR`],
///   breaking words, so numbers and dates are whole for longest; then the
///   others do. The table is wider than its owner only when those floors
///   alone are.
pub(crate) fn column_tracks(columns: &[ColumnWidth], padding: f32) -> Vec<ColumnTrack> {
    let track = |column: &ColumnWidth| {
        let basis = column.natural + SLACK;
        let (shrink, floor) = if column.wraps() {
            let inner = (basis - padding).max(SLACK);
            (WRAPS_FIRST * (column.natural - column.narrowest) / inner, (column.narrowest + SLACK).min(FLOOR))
        } else {
            (1., 0.)
        };
        ColumnTrack { basis, grow: basis, shrink, floor }
    };
    columns.iter().map(track).collect()
}

/// How many ems of the text size one unbroken part may insist on: a longer
/// one (a path, a URL, an identifier, kana) breaks inside its own cell once
/// the column is that narrow. Past this, a title that is one long word would
/// count as a column that can't wrap, and the dates and numbers beside it
/// would shrink to give it room.
const LONGEST_PART: f32 = 12.;

/// The narrowest a column holding a part `widest` wide asks to be, with the
/// text `size` pixels high: the part's width, to a cap that follows the size
/// ([`LONGEST_PART`]).
fn insisted_on(widest: f32, size: f32) -> f32 {
    widest.min((size * LONGEST_PART).ceil())
}

/// The parts of `text` that a wrap leaves whole, spaces after a word
/// included: gpui breaks a line at Unicode's line break opportunities,
/// which it doesn't expose, so these are the plain ones among them, and no
/// column is sized for a break gpui wouldn't make. They are after a run of
/// spaces, after a hyphen between a letter or digit and a letter
/// (`claude-opus`, not `2026-12` or `5-5`), and between two Han characters
/// or Hangul syllables.
fn unbroken(text: &str) -> Vec<Range<usize>> {
    let space = |c: char| c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}');
    let ideograph = |c: char| matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}');
    let mut parts = Vec::new();
    let mut start = 0;
    let (mut before, mut last) = (None::<char>, None::<char>);
    for (at, c) in text.char_indices() {
        let breaks = last.is_some_and(|last| {
            space(last) && !space(c)
                || last == '-' && c.is_alphabetic() && before.is_some_and(char::is_alphanumeric)
                || ideograph(last) && ideograph(c)
        });
        if breaks && at > start {
            parts.push(start..at);
            start = at;
        }
        (before, last) = (last, Some(c));
    }
    if start < text.len() {
        parts.push(start..text.len());
    }
    parts
}

/// What `text` takes in `style` at `size`: its longest line's width, and
/// its widest [`unbroken`] part's, to the cap ([`insisted_on`]). Shapes each line once, which the drawn
/// text then finds shaped.
pub(crate) fn text_width(text: &SharedString, style: &TextStyle, size: Pixels, window: &Window) -> ColumnWidth {
    #[cfg(test)]
    shapings::note();
    let mut width = ColumnWidth::default();
    for line in text.split('\n').filter(|line| !line.is_empty()) {
        let layout = window.text_system().layout_line(SharedString::from(line.to_owned()), size, &[style.to_run(line.len())], None);
        let part = |part: Range<usize>| f32::from(layout.x_for_index(part.end) - layout.x_for_index(part.start)).abs();
        let whole = f32::from(layout.width).ceil();
        let widest = unbroken(line).into_iter().map(part).fold(0f32, f32::max).ceil();
        width = width.max(ColumnWidth { natural: whole, narrowest: insisted_on(widest.min(whole), f32::from(size)) });
    }
    width
}

/// A cell's own element, laid out before the table's columns are decided,
/// since they depend on its size, and drawn at that size where the cell
/// puts it.
pub(crate) struct LaidOut {
    child: AnyElement,
    size: Size<Pixels>,
}

impl LaidOut {
    /// Lays `child` out at the size it wants. While a layout is being
    /// requested or prepainted, as `uniform_list` measures its item.
    pub(crate) fn new(mut child: AnyElement, window: &mut Window, cx: &mut App) -> Self {
        let size = child.layout_as_root(Size { width: AvailableSpace::MaxContent, height: AvailableSpace::MaxContent }, window, cx);
        Self { child, size }
    }

    pub(crate) fn width(&self) -> f32 {
        f32::from(self.size.width).ceil()
    }
}

impl Element for LaidOut {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style { flex_shrink: 0., ..Style::default() };
        style.size.width = self.size.width.into();
        style.size.height = self.size.height.into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint_at(bounds.origin, window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// How many texts were measured on this thread (tests only).
#[cfg(test)]
pub(crate) mod shapings {
    use std::cell::Cell;

    thread_local! {
        static SHAPED: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn note() {
        SHAPED.with(|shaped| shaped.set(shaped.get() + 1));
    }

    pub(crate) fn take() -> usize {
        SHAPED.with(Cell::take)
    }
}

/// The widths a browser's auto table layout gives `columns` in a table
/// `table` wide, which the drawn rows are held to (tests only: gpui
/// resolves the [`ColumnTrack`]s itself). Below the sum of the narrowest a
/// browser overflows, so there is nothing to compare.
#[cfg(test)]
pub(crate) fn browser_widths(columns: &[ColumnWidth], table: f32) -> Option<Vec<f32>> {
    let columns: Vec<ColumnWidth> = columns
        .iter()
        .map(|column| ColumnWidth { natural: column.natural + SLACK, narrowest: column.narrowest + SLACK })
        .collect();
    let natural: f32 = columns.iter().map(|column| column.natural).sum();
    let narrowest: f32 = columns.iter().map(|column| column.narrowest).sum();
    if table >= natural {
        return Some(columns.iter().map(|column| column.natural * table / natural).collect());
    }
    let share = (table - narrowest) / (natural - narrowest);
    (table >= narrowest).then(|| columns.iter().map(|column| column.narrowest + (column.natural - column.narrowest) * share).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cells' padding, both sides.
    const PADDING: f32 = 16.;

    /// What a flex row `table` wide makes of `tracks`, by the flexbox
    /// algorithm: grow by the factors, or shrink by factor times inner
    /// basis, holding each item at its floor and sharing its part again.
    fn resolved(tracks: &[ColumnTrack], table: f32) -> Vec<f32> {
        let mut widths: Vec<f64> = tracks.iter().map(|track| f64::from(track.basis)).collect();
        let mut held = vec![false; tracks.len()];
        let spare = f64::from(table) - widths.iter().sum::<f64>();
        if spare >= 0. {
            let grow: f64 = tracks.iter().map(|track| f64::from(track.grow)).sum();
            return tracks.iter().map(|track| (f64::from(track.basis) + spare * f64::from(track.grow) / grow) as f32).collect();
        }
        loop {
            let taken: f64 = (0..tracks.len()).map(|at| if held[at] { widths[at] } else { f64::from(tracks[at].basis) }).sum();
            let over = taken - f64::from(table);
            let weight = |at: usize| f64::from(tracks[at].shrink) * f64::from(tracks[at].basis - PADDING);
            let all: f64 = (0..tracks.len()).filter(|at| !held[*at]).map(weight).sum();
            let mut again = false;
            for at in 0..tracks.len() {
                if held[at] || all == 0. {
                    continue;
                }
                widths[at] = f64::from(tracks[at].basis) - over * weight(at) / all;
                if widths[at] < f64::from(tracks[at].floor) {
                    widths[at] = f64::from(tracks[at].floor);
                    held[at] = true;
                    again = true;
                }
            }
            if !again {
                return widths.into_iter().map(|width| width as f32).collect();
            }
        }
    }

    fn close(got: &[f32], want: &[f32]) -> bool {
        got.len() == want.len() && got.iter().zip(want).all(|(got, want)| (got - want).abs() < 0.05)
    }

    const fn column(natural: f32, narrowest: f32) -> ColumnWidth {
        ColumnWidth { natural, narrowest }
    }

    /// A text column, a number, a wrapping head, and a date.
    const COLUMNS: [ColumnWidth; 4] = [column(299., 79.), column(59., 59.), column(99., 59.), column(89., 89.)];

    /// The spare is shared as a browser shares it, in proportion to the
    /// natural widths.
    #[test]
    fn columns_that_fit_share_the_spare_by_their_natural_widths() {
        let tracks = column_tracks(&COLUMNS, PADDING);
        assert!(close(&resolved(&tracks, 550.), &[300., 60., 100., 90.]), "exactly: each its own");
        assert!(close(&resolved(&tracks, 1100.), &[600., 120., 200., 180.]), "twice that");
    }

    /// Too narrow for all, the ones that can wrap give way by what they can
    /// give, and all are at their longest word at the same table width.
    #[test]
    fn columns_that_wrap_give_way_and_numbers_keep_their_width() {
        let tracks = column_tracks(&COLUMNS, PADDING);
        // 260 can be given: 220 by the text and 40 by the head.
        assert!(close(&resolved(&tracks, 420.), &[190., 60., 80., 90.]), "{:?}", resolved(&tracks, 420.));
        assert!(close(&resolved(&tracks, 290.), &[80., 60., 60., 90.]), "{:?}", resolved(&tracks, 290.));
        for table in 290..=1200 {
            let table = table as f32;
            let (got, want) = (resolved(&tracks, table), browser_widths(&COLUMNS, table).unwrap());
            assert!(close(&got, &want), "at {table}: {got:?}, a browser's {want:?}");
        }
        assert_eq!(browser_widths(&COLUMNS, 289.), None, "a browser's table overflows");
    }

    /// Narrower still, words break before a number does, and the table never
    /// overflows.
    #[test]
    fn past_the_longest_words_numbers_are_the_last_to_give_way() {
        let tracks = column_tracks(&COLUMNS, PADDING);
        let narrow = resolved(&tracks, 250.);
        assert!(close(&narrow[1..2], &[60.]) && close(&narrow[3..], &[90.]), "{narrow:?}");
        assert!(narrow[0] < 80. && narrow[0] >= FLOOR && narrow[2] >= FLOOR, "{narrow:?}");
        for table in [30., 120., 200., 246., 280.] {
            let widths = resolved(&tracks, table);
            let sum: f32 = widths.iter().sum();
            // At their floors the two that wrap take 96.
            assert!((sum - table.max(2. * FLOOR)).abs() < 0.1, "at {table}: {widths:?}");
        }
        // None can wrap: they give way together.
        let numbers = column_tracks(&[column(65., 65.), column(115., 115.)], PADDING);
        assert!(close(&resolved(&numbers, 107.), &[41., 66.]), "{:?}", resolved(&numbers, 107.));
        assert!(column_tracks(&[], PADDING).is_empty());
    }

    /// A long unbroken part is held to a cap that follows the text size, so
    /// its column wraps (and gives way first) and the numbers beside it don't.
    #[test]
    fn a_longest_part_is_capped_by_the_text_size() {
        assert_eq!(insisted_on(100., 14.), 100., "an ordinary word is as wide as it is");
        assert_eq!(insisted_on(546., 14.), 168.);
        assert_eq!(insisted_on(546., 20.), 240., "a larger text size, a larger cap");
        let path = column(546. + PADDING, 168. + PADDING);
        assert!(path.wraps());
        let columns = [path, column(99., 99.), column(59., 59.), column(85., 85.)];
        let tracks = column_tracks(&columns, PADDING);
        let widths = resolved(&tracks, 400.);
        assert!(close(&widths[1..], &[100., 60., 86.]), "only the title gives way: {widths:?}");
    }

    #[test]
    fn a_word_a_number_and_a_date_are_unbroken() {
        let parts = |text: &'static str| unbroken(text).into_iter().map(|part| &text[part]).collect::<Vec<_>>();
        assert_eq!(parts("Cache read"), ["Cache ", "read"]);
        assert_eq!(parts("fake · claude-opus-5-5"), ["fake ", "· ", "claude-", "opus-5-5"]);
        for whole in ["2026-12-22", "12,345,678", "$1234.56", "0.20\u{a0}EUR", "-x", "a\u{202f}b", "—"] {
            assert_eq!(parts(whole), [whole]);
        }
        assert_eq!(parts("  two  words "), ["  ", "two  ", "words "]);
        assert_eq!(parts("$0.42, 0.20 EUR"), ["$0.42, ", "0.20 ", "EUR"]);
        assert_eq!(parts("修正する"), ["修", "正する"]);
        assert!(parts("").is_empty());
    }

    /// gpui makes every break these parts count on: wrapped at the widest
    /// part, a text's lines each start where a part does, so no word breaks.
    #[test]
    fn gpui_breaks_a_line_only_between_the_parts() {
        let mut app = crate::test_support::app();
        app.add_empty_window().update(|window, _| {
            let (style, size) = (window.text_style(), gpui::px(14.));
            for text in [
                "Cache read",
                "fake · claude-opus-5-5",
                "Claude API · Unknown model",
                "Fix the parser's handling of nested quotes (and 12,345,678 more)",
                "$0.42, 0.20 EUR",
                "a long-running well-known job, finished 2026-12-22",
                "修正修正 the build",
                "한국 and more",
            ] {
                let width = text_width(&text.into(), &style, size, window);
                assert!(width.narrowest < width.natural, "{text}: {width:?}");
                let starts: Vec<usize> = unbroken(text).iter().map(|part| part.start).collect();
                let lines = window
                    .text_system()
                    .shape_text(text.into(), size, &[style.to_run(text.len())], Some(gpui::px(width.narrowest)), None)
                    .expect("shaped");
                let wraps = lines[0].wrap_boundaries();
                assert!(!wraps.is_empty(), "{text} wraps at {width:?}");
                for wrap in wraps {
                    let at = lines[0].runs()[wrap.run_ix].glyphs[wrap.glyph_ix].index;
                    assert!(starts.contains(&at), "{text} breaks at {at}, inside a part ({starts:?})");
                }
            }
        });
    }
}
