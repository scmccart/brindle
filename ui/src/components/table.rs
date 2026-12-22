//! Gap: G30 of `agents-usage-ledger`, approved by the user 2026-12-13
//! (its design's decision 14): shadcn's Table,
//! https://ui.shadcn.com/docs/components/table, which `brindle-ui` lacked.
//!
//! `Table`: a caption, a header, a body and a footer of rows, as shadcn's
//! `Table`, `TableHeader`, `TableBody`, `TableFooter`, `TableRow`,
//! `TableHead`, `TableCell` and `TableCaption` compose it, in the Vega
//! style (`cn-table*`): `text-sm`; a `border-b` line under each row but
//! the body's last; a row on `muted/50` under the pointer; the footer on
//! `muted/50` with a `border-t` line over it and its text `font-medium`;
//! a head cell `h-10 px-2 font-medium` in the foreground, a body cell
//! `p-2`, both centred on the row's middle and aligned to the start (or as
//! the owner says, `text-right` in the reference's examples); the caption
//! muted `text-sm` `mt-4` under the table, centred as a browser centres a
//! `<caption>`.
//!
//! Its columns are sized to their content, as a browser sizes the
//! reference's (`primitives::columns`): each at its widest cell when all
//! fit, the spare shared in proportion; else the ones that can wrap between
//! words give way, so a number, a date or a word isn't broken while there
//! is room for it.
//!
//! One constraint (`ui/README.md`): a cell wraps and a head cell is at
//! least `h-10` rather than exactly, where the reference keeps a cell on
//! one line (`whitespace-nowrap`) inside a container that scrolls sideways
//! (`overflow-x-auto`). In a table too narrow for its longest words, words
//! break, those of the columns that wrap first.
//!
//! What it costs: a cell's text is measured when the table's texts or font
//! change, once a cell, and the drawn text finds that shaping in gpui's
//! line cache. Every other frame compares the texts and shapes nothing. A
//! table isn't virtualized: each frame builds and lays out every row, which
//! costs far more than comparing them, so a table of thousands of rows
//! needs a list and not this.
//!
//! Its parts are named from `brindle_ui::table` (`table::Table`): the
//! crate's top-level `Table` is Response's rich-text table.
//!
//! A row is as wide as the widest row: a shorter one is padded with empty
//! cells, so every row lines up on the same columns.
//!
//! Accessibility (`design R9`): a `table` node named by its owner, with
//! its row and column counts; a `row` node per row, with its index among
//! all the rows (the header's first, the footer's last); a `columnheader`
//! node per head cell and a `cell` node per body or footer cell, named by
//! its text, with its row and column. The caption is read as the table's
//! description. Ids: a row's from its owner's key, a cell's from its
//! column under its row.

use gpui::{
    AnyElement, App, ElementId, Font, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, TextAlign, Window, div, prelude::FluentBuilder, px, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics, TablePlace};
use crate::components::ColumnAlign;
use crate::primitives::columns::{ColumnTrack, ColumnWidth, LaidOut, column_tracks, text_width};
use crate::theme::ActiveTheme;

/// Which kind of cell: a head cell (`TableHead`, `<th>`) or a body or
/// footer cell (`TableCell`, `<td>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CellKind {
    Head,
    Data,
}

/// A cell of a row: its text, what the owner adds after it, and its
/// alignment.
struct Cell {
    kind: CellKind,
    text: SharedString,
    name: Option<SharedString>,
    align: ColumnAlign,
    children: Vec<AnyElement>,
}

impl Cell {
    fn new(kind: CellKind, text: SharedString) -> Self {
        Self { kind, text, name: None, align: ColumnAlign::Start, children: Vec::new() }
    }
}

/// shadcn's `TableHead`: a header cell reading `text`.
pub struct TableHead(Cell);

impl TableHead {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(Cell::new(CellKind::Head, text.into()))
    }

    /// Lines the text up as `align` says (`text-right` for a number's
    /// column in the reference's examples).
    pub fn align(mut self, align: ColumnAlign) -> Self {
        self.0.align = align;
        self
    }
}

/// shadcn's `TableCell`: a body or footer cell reading `text`, then any
/// element the owner adds after it (a badge).
pub struct TableCell(Cell);

impl TableCell {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(Cell::new(CellKind::Data, text.into()))
    }

    pub fn align(mut self, align: ColumnAlign) -> Self {
        self.0.align = align;
        self
    }

    /// What assistive technology reads for the cell, in place of its text:
    /// the text and what an added element says.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.0.name = Some(name.into());
        self
    }
}

impl ParentElement for TableCell {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.0.children.extend(elements);
    }
}

/// A cell a row takes: a [`TableHead`] or a [`TableCell`].
pub struct RowCell(Cell);

impl From<TableHead> for RowCell {
    fn from(head: TableHead) -> Self {
        Self(head.0)
    }
}

impl From<TableCell> for RowCell {
    fn from(cell: TableCell) -> Self {
        Self(cell.0)
    }
}

/// shadcn's `TableRow`, keyed by `id` (its item's key, never its index).
pub struct TableRow {
    id: ElementId,
    cells: Vec<Cell>,
}

impl TableRow {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), cells: Vec::new() }
    }

    pub fn cell(mut self, cell: impl Into<RowCell>) -> Self {
        self.cells.push(cell.into().0);
        self
    }

    pub fn cells(mut self, cells: impl IntoIterator<Item = impl Into<RowCell>>) -> Self {
        self.cells.extend(cells.into_iter().map(|cell| cell.into().0));
        self
    }
}

/// shadcn's `TableHeader`: the head rows.
#[derive(Default)]
pub struct TableHeader {
    rows: Vec<TableRow>,
}

impl TableHeader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn row(mut self, row: TableRow) -> Self {
        self.rows.push(row);
        self
    }
}

/// shadcn's `TableBody`: the body rows.
#[derive(Default)]
pub struct TableBody {
    rows: Vec<TableRow>,
}

impl TableBody {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn row(mut self, row: TableRow) -> Self {
        self.rows.push(row);
        self
    }

    pub fn rows(mut self, rows: impl IntoIterator<Item = TableRow>) -> Self {
        self.rows.extend(rows);
        self
    }
}

/// shadcn's `TableFooter`: the footer rows (a sum).
#[derive(Default)]
pub struct TableFooter {
    rows: Vec<TableRow>,
}

impl TableFooter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn row(mut self, row: TableRow) -> Self {
        self.rows.push(row);
        self
    }
}

/// Which part of the table a row is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TablePart {
    Header,
    Body,
    Footer,
}

/// How a row is drawn: its line under it and its fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowLook {
    /// A `border-b` line under it.
    pub ruled: bool,
    /// On `muted/50` (a footer row).
    pub filled: bool,
    /// A `border-t` line over it (the footer's first row).
    pub topped: bool,
}

/// How row `index` of the `count` rows of `part` is drawn: a line under
/// every row but the body's last (`[&_tr:last-child]:border-0`) and the
/// footer's last (`[&>tr]:last:border-b-0`), the footer filled with a line
/// over it.
pub fn row_look(part: TablePart, index: usize, count: usize) -> RowLook {
    let last = index + 1 == count;
    match part {
        TablePart::Header => RowLook { ruled: true, filled: false, topped: false },
        TablePart::Body => RowLook { ruled: !last, filled: false, topped: false },
        TablePart::Footer => RowLook { ruled: !last, filled: true, topped: index == 0 },
    }
}

/// A cell's text size (`text-sm`), padding either side (`px-2`), and the
/// gap before an owner's element, in rems.
const TEXT: f32 = 0.875;
const PADDING: f32 = 0.5;
const GAP: f32 = 0.25;

/// The weight a cell's text is drawn in: medium in the head and the footer.
fn cell_weight(part: TablePart) -> Option<FontWeight> {
    match part {
        TablePart::Header | TablePart::Footer => Some(FontWeight::MEDIUM),
        TablePart::Body => None,
    }
}

/// The widths of a table's texts, kept from frame to frame: measured again
/// only when a text, the font or the size changed.
#[derive(Default)]
struct Measured {
    font: Option<(Font, Pixels)>,
    texts: Vec<(TablePart, SharedString)>,
    widths: Vec<ColumnWidth>,
}

impl Measured {
    /// The width of each of `texts`, in order, in the window's text style
    /// at `size`.
    fn widths<'a>(
        &mut self,
        texts: impl Iterator<Item = (TablePart, &'a SharedString)> + Clone,
        size: Pixels,
        window: &Window,
    ) -> Vec<ColumnWidth> {
        let style = window.text_style();
        let font = (style.font(), size);
        let unchanged = self.font.as_ref() == Some(&font)
            && self.texts.len() == texts.clone().count()
            && self.texts.iter().zip(texts.clone()).all(|((part, text), now)| *part == now.0 && text == now.1);
        if !unchanged {
            let width = |(part, text): (TablePart, &SharedString)| {
                let mut style = style.clone();
                if let Some(weight) = cell_weight(part) {
                    style.font_weight = weight;
                }
                text_width(text, &style, size, window)
            };
            self.widths = texts.clone().map(width).collect();
            self.texts = texts.map(|(part, text)| (part, text.clone())).collect();
            self.font = Some(font);
        }
        self.widths.clone()
    }
}

/// A cell's width: its text's with its owner's elements, `children` wide,
/// after it on one line, a gap between each two, or the widest of them alone
/// once they wrap; and the padding. `rem` pixels to a rem.
fn cell_width(text: ColumnWidth, children: &[f32], rem: f32) -> ColumnWidth {
    let padding = 2. * PADDING * rem;
    let gaps = if text.natural > 0. { children.len() } else { children.len().saturating_sub(1) };
    let beside = children.iter().sum::<f32>() + gaps as f32 * GAP * rem;
    let widest = children.iter().copied().fold(text.narrowest, f32::max);
    ColumnWidth { natural: text.natural + beside + padding, narrowest: widest + padding }
}

/// Each column's width: its widest cell's, over `rows` of cells.
fn column_widths(columns: usize, rows: impl IntoIterator<Item = Vec<ColumnWidth>>) -> Vec<ColumnWidth> {
    let mut widths = vec![ColumnWidth::default(); columns];
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = width.max(cell);
        }
    }
    widths
}

/// The columns a table has: as many as its widest row's cells.
pub fn table_columns(rows: impl IntoIterator<Item = usize>) -> usize {
    rows.into_iter().max().unwrap_or(0)
}

/// The table's node: named by its owner, described by its caption, with
/// its row and column counts.
pub fn table_semantics(name: &SharedString, caption: Option<&SharedString>, rows: usize, columns: usize) -> Semantics {
    Semantics::new(Role::Table)
        .name(name.clone())
        .maybe_description(caption.cloned())
        .table(TablePlace::Table { rows, columns })
}

/// Row `row`'s node.
pub fn row_semantics(row: usize) -> Semantics {
    Semantics::new(Role::Row).table(TablePlace::Row { row })
}

/// A cell's node: a column header for a head cell, else a cell, named by
/// `name`, at `row` and `column`.
fn cell_semantics(kind: CellKind, name: &SharedString, row: usize, column: usize) -> Semantics {
    let role = match kind {
        CellKind::Head => Role::ColumnHeader,
        CellKind::Data => Role::Cell,
    };
    Semantics::new(role).name(name.clone()).table(TablePlace::Cell { row, column })
}

fn text_align(align: ColumnAlign) -> TextAlign {
    match align {
        ColumnAlign::Start => TextAlign::Left,
        ColumnAlign::Center => TextAlign::Center,
        ColumnAlign::End => TextAlign::Right,
    }
}

/// shadcn's `TableCaption`: muted text under the table.
pub struct TableCaption(SharedString);

impl TableCaption {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(text.into())
    }
}

/// A table. `name` is what assistive technology calls it.
#[derive(IntoElement)]
pub struct Table {
    id: ElementId,
    name: SharedString,
    caption: Option<SharedString>,
    header: Vec<TableRow>,
    body: Vec<TableRow>,
    footer: Vec<TableRow>,
}

impl Table {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), name: name.into(), caption: None, header: Vec::new(), body: Vec::new(), footer: Vec::new() }
    }

    pub fn header(mut self, header: TableHeader) -> Self {
        self.header.extend(header.rows);
        self
    }

    pub fn body(mut self, body: TableBody) -> Self {
        self.body.extend(body.rows);
        self
    }

    pub fn footer(mut self, footer: TableFooter) -> Self {
        self.footer.extend(footer.rows);
        self
    }

    pub fn caption(mut self, caption: TableCaption) -> Self {
        self.caption = Some(caption.0);
        self
    }
}

impl RenderOnce for Table {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let Self { id, name, caption, header, body, footer } = self;
        let parts = [(TablePart::Header, header), (TablePart::Body, body), (TablePart::Footer, footer)];
        let all = || parts.iter().flat_map(|(part, rows)| rows.iter().map(|row| (*part, row)));
        let columns = table_columns(all().map(|(_, row)| row.cells.len()));
        let count = all().count();
        let semantics = table_semantics(&name, caption.as_ref(), count, columns);

        let rem = window.rem_size();
        let measured = window.use_keyed_state(id.clone(), cx, |_, _| Measured::default());
        let texts = all().flat_map(|(part, row)| row.cells.iter().map(move |cell| (part, &cell.text)));
        let mut widths = measured.update(cx, |measured, _| measured.widths(texts, rem * TEXT, window)).into_iter();
        // Each cell's own elements, laid out now: its column's width depends
        // on theirs.
        let parts = parts.map(|(part, rows)| {
            let sized = rows.into_iter().map(|TableRow { id, cells }| {
                let cells = cells.into_iter().map(|mut cell| {
                    let children = std::mem::take(&mut cell.children);
                    let children: Vec<LaidOut> = children.into_iter().map(|child| LaidOut::new(child, window, cx)).collect();
                    let beside: Vec<f32> = children.iter().map(LaidOut::width).collect();
                    let width = cell_width(widths.next().unwrap_or_default(), &beside, rem.into());
                    (cell, children, width)
                });
                (id, cells.collect::<Vec<_>>())
            });
            (part, sized.collect::<Vec<_>>())
        });
        let rows = parts.iter().flat_map(|(_, rows)| rows);
        let widths = column_widths(columns, rows.map(|(_, cells)| cells.iter().map(|cell| cell.2).collect()));
        let tracks = column_tracks(&widths, 2. * PADDING * f32::from(rem));
        // Every row is as wide as the table and has the same tracks, so the
        // columns line up. The padding is part of a track: a flex item
        // shrinks by its width less its padding, so a short row's missing
        // cells have it too.
        let tracked = |cell: gpui::Stateful<gpui::Div>, column: usize| match tracks.get(column) {
            Some(&ColumnTrack { basis, grow, shrink, floor }) => {
                cell.px(rems(PADDING)).flex_basis(px(basis)).flex_grow(grow).flex_shrink(shrink).min_w(px(floor))
            }
            None => cell,
        };
        let mut index = 0;
        let mut rows = Vec::with_capacity(count);
        for (part, part_rows) in parts {
            let in_part = part_rows.len();
            for (at, (id, row)) in part_rows.into_iter().enumerate() {
                let look = row_look(part, at, in_part);
                let row_index = index;
                index += 1;
                let mut cells: Vec<AnyElement> = Vec::with_capacity(columns);
                let drawn = row.len();
                for (column, (cell, children, _)) in row.into_iter().enumerate() {
                    let Cell { kind, text, name, align, .. } = cell;
                    let name = name.unwrap_or_else(|| text.clone());
                    let base = tracked(div().id(("table-cell", column)), column)
                        .semantics(&cell_semantics(kind, &name, row_index, column))
                        .debug_selector(move || format!("table-cell {row_index},{column}"))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(rems(GAP))
                        .text_align(text_align(align))
                        .when(align == ColumnAlign::End, |d| d.justify_end())
                        .when(align == ColumnAlign::Center, |d| d.justify_center());
                    let base = match kind {
                        CellKind::Head => base.min_h(rems(2.5)).font_weight(FontWeight::MEDIUM).text_color(t.foreground),
                        CellKind::Data => base.py_2(),
                    };
                    // No text before an owner's element: no gap either.
                    let text = (!text.is_empty() || children.is_empty()).then(|| div().min_w_0().child(text));
                    cells.push(base.children(text).children(children).into_any_element());
                }
                // A short row's missing cells, so its columns line up.
                cells.extend((drawn..columns).map(|column| tracked(div().id(("table-pad", column)), column).into_any_element()));
                rows.push(
                    div()
                        .id(id)
                        .semantics(&row_semantics(row_index))
                        .flex()
                        .w_full()
                        .when(look.topped, |d| d.border_t_1().border_color(t.border))
                        .when(look.ruled, |d| d.border_b_1().border_color(t.border))
                        .when(look.filled, |d| d.bg(t.muted.opacity(0.5)).font_weight(FontWeight::MEDIUM))
                        .hover(|d| d.bg(t.muted.opacity(0.5)))
                        .children(cells),
                );
            }
        }
        div()
            .id(id)
            .semantics(&semantics)
            .debug_selector(|| "table".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .text_size(rems(TEXT))
            .children(rows)
            .when_some(caption, |d, caption| {
                d.child(
                    div()
                        .debug_selector(|| "table-caption".into())
                        .mt_4()
                        .w_full()
                        .text_align(TextAlign::Center)
                        .text_color(t.muted_foreground)
                        .child(caption),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, Context, Entity, Render, VisualTestContext};

    use super::*;

    /// A line under every row but the body's last and the footer's last;
    /// the footer filled, a line over its first row.
    #[test]
    fn rows_are_ruled_but_the_bodys_last() {
        let plain = |ruled| RowLook { ruled, filled: false, topped: false };
        assert_eq!(row_look(TablePart::Header, 0, 1), plain(true));
        assert_eq!(row_look(TablePart::Body, 0, 2), plain(true));
        assert_eq!(row_look(TablePart::Body, 1, 2), plain(false));
        assert_eq!(row_look(TablePart::Footer, 0, 2), RowLook { ruled: true, filled: true, topped: true });
        assert_eq!(row_look(TablePart::Footer, 1, 2), RowLook { ruled: false, filled: true, topped: false });
    }

    /// A table of `rows` of cells `width` wide, its first row the head and
    /// its last the footer; `badge` after the first body cell.
    struct Drawn {
        rows: Vec<Vec<&'static str>>,
        badge: Option<&'static str>,
        width: f32,
    }

    impl Render for Drawn {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = |at: usize| TableRow::new(("row", at));
            let last = self.rows.len() - 1;
            let cells = |at: usize| self.rows[at].iter().map(|text| TableCell::new(*text)).collect::<Vec<_>>();
            let body = (1..last).map(|at| {
                let mut cells = cells(at);
                if at == 1
                    && let Some(badge) = self.badge
                {
                    let first = cells.remove(0).child(crate::Badge::outline(badge));
                    cells.insert(0, first);
                }
                row(at).cells(cells)
            });
            div().w(px(self.width)).child(
                Table::new("table", "Usage")
                    .header(TableHeader::new().row(row(0).cells(self.rows[0].iter().map(|text| TableHead::new(*text)))))
                    .body(TableBody::new().rows(body))
                    .footer(TableFooter::new().row(row(last).cells(cells(last)))),
            )
        }
    }

    /// The bounds of the cells drawn, by row.
    fn cells(cx: &mut VisualTestContext, rows: &[Vec<&'static str>]) -> Vec<Vec<Bounds<Pixels>>> {
        let mut cell = |row: usize, column: usize| {
            let selector: &'static str = format!("table-cell {row},{column}").leak();
            cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't drawn"))
        };
        rows.iter().enumerate().map(|(at, row)| (0..row.len()).map(|column| cell(at, column)).collect()).collect()
    }

    fn drawn(rows: Vec<Vec<&'static str>>, badge: Option<&'static str>, width: f32) -> (Entity<Drawn>, &'static mut VisualTestContext) {
        let app = Box::leak(Box::new(crate::test_support::app()));
        app.add_window_view(|_, _| Drawn { rows, badge, width })
    }

    fn at_width(view: &Entity<Drawn>, cx: &mut VisualTestContext, width: f32) {
        view.update(cx, |view, cx| {
            view.width = width;
            cx.notify();
        });
        cx.run_until_parked();
    }

    const USAGE: [&[&str]; 4] = [
        &["Profile", "Agent · model", "Cache read", "Billed"],
        &["Claude API", "Claude Agent · claude-opus-5-5", "12.3M", "$1234.56"],
        &["Claude", "Codex"],
        &["Sum", "", "24.7M", "$1234.56"],
    ];

    fn usage() -> Vec<Vec<&'static str>> {
        USAGE.iter().map(|row| row.to_vec()).collect()
    }

    /// The columns every row draws are a browser's, whatever the table's
    /// width, a short row's among them; no number breaks while there is
    /// room, and the table is as wide as its owner.
    #[test]
    fn the_columns_are_sized_to_their_content_and_line_up() {
        let (view, cx) = drawn(usage(), None, 1400.);
        // The test font's glyphs are all as wide, so the widths are the
        // characters'.
        let mut wide = |characters: usize| {
            cx.update(|window, _| {
                let text = "m".repeat(characters).into();
                text_width(&text, &window.text_style(), window.rem_size() * TEXT, window).natural + 16.
            })
        };
        let line = |cells: &[Vec<Bounds<Pixels>>]| cells[2][0].size.height;
        let columns = [
            ColumnWidth { natural: wide(10), narrowest: wide(7) },
            ColumnWidth { natural: wide(30), narrowest: wide(8) },
            ColumnWidth { natural: wide(10), narrowest: wide(6) },
            ColumnWidth { natural: wide(8), narrowest: wide(8) },
        ];
        let least: f32 = columns.iter().map(|column| column.narrowest + 1.).sum();
        for width in [1400., 900., 700., 600., 500., least.ceil()] {
            at_width(&view, cx, width);
            let cells = cells(cx, &usage());
            let want = crate::primitives::columns::browser_widths(&columns, width).expect("room for the longest words");
            for row in &cells {
                for (column, cell) in row.iter().enumerate() {
                    let (got, want) = (f32::from(cell.size.width), want[column]);
                    assert!((got - want).abs() <= 1., "column {column} at {width}: {got}, a browser's {want}");
                    assert!((cell.left() - cells[0][column].left()).abs() <= px(1.), "column {column} at {width} doesn't line up");
                }
            }
            assert!((f32::from(cells[0][3].right()) - width).abs() <= 1., "the table fills its owner at {width}");
            // A row is as tall as its tallest cell, so a number is looked at
            // in the footer, whose cells hold nothing longer.
            assert_eq!(cells[3][3].size.height, line(&cells), "a cost breaks at {width}");
        }
        // Narrower than the longest words: still no wider than its owner.
        at_width(&view, cx, 240.);
        let cells = cells(cx, &usage());
        assert!(cells[0][3].right() <= px(241.), "{cells:?}");
        let cost = columns[3].natural + 1.;
        assert!((f32::from(cells[0][3].size.width) - cost).abs() <= 1.5, "the cost keeps its width: {cells:?}");
    }

    /// A title that is one long word (a path, a URL, kana) breaks inside its
    /// own cell: the model, date, tokens and cost beside it keep their
    /// widths and stay on one line, and no row grows tall for them.
    #[test]
    fn a_long_unbroken_title_breaks_inside_its_own_cell() {
        const DATE: &str = "2026-12-22 10:00";
        let titles = [
            "/home/example/projects/brindle-worktrees/billing/ui/src/primitives/columns.rs.orig",
            "https://example.invalid/projects/brindle-worktrees/billing/ui/src/primitives/columns",
            "ひらがなとかたかなだけでできているながいながいたいとるでどこにもくぎりがありませんひらがなとかたかなだけでできている",
        ];
        let head = vec!["Title", "Model", "Last active", "Tokens", "Cost"];
        for title in titles {
            let rows = || {
                vec![head.clone(), vec![title, "claude-opus-5-5", DATE, "12.3M", "$1234.56"], vec!["Sum", "", DATE, "24.7M", "$1234.56"]]
            };
            for width in [640., 900., 1000.] {
                let (_, cx) = drawn(rows(), None, width);
                let cells = cells(cx, &rows());
                let line = cells[2][0].size.height;
                for column in 2..5 {
                    let (cell, text) = (&cells[1][column], rows()[1][column]);
                    let shaped = cx.update(|window, _| text_width(&text.into(), &window.text_style(), window.rem_size() * TEXT, window));
                    // The date may wrap between its two parts, but breaks
                    // neither; a number is never wrapped.
                    let wants = shaped.narrowest + 17.;
                    assert!(f32::from(cell.size.width) >= wants - 1., "{title} at {width}: column {column} is {cell:?}, wants {wants}");
                    if column > 2 {
                        assert_eq!(cells[2][column].size.height, line, "{title} at {width}: column {column} breaks");
                    }
                }
                assert!(cells[1][0].size.width >= px(100.), "{title} at {width}: the title keeps room: {cells:?}");
                assert!(cells[1][1].size.height < line * 3., "{title} at {width}: the row stays short: {cells:?}");
            }
        }
    }

    /// A cell's badge counts in its column's width: beside the text while
    /// there is room, under it when there isn't, and never cut off.
    #[test]
    fn a_cells_badge_counts_in_its_columns_width() {
        let rows = || vec![vec!["Profile", "Tokens"], vec!["Old", "12.3M"], vec!["Sum", "12.3M"]];
        let (view, cx) = drawn(rows(), Some("No current profile"), 600.);
        let wide = cells(cx, &rows());
        let (_, plain) = drawn(rows(), None, 600.);
        assert!(wide[1][0].size.width > cells(plain, &rows())[1][0].size.width, "the badge widens its column");
        assert_eq!(wide[1][0].size.height, wide[2][0].size.height, "on one line with its text");
        let badge: f32 = f32::from(wide[1][0].size.width);
        at_width(&view, cx, 230.);
        let narrow = cells(cx, &rows());
        assert!(narrow[1][0].size.height > wide[1][0].size.height, "the badge wraps under the text: {narrow:?}");
        assert!(f32::from(narrow[1][0].size.width) < badge && narrow[1][1].right() <= px(231.), "{narrow:?}");
    }

    /// A frame with the same texts measures none (`process R14`); a changed
    /// text measures them again.
    #[test]
    fn texts_are_measured_only_when_one_changed() {
        use crate::primitives::columns::shapings;
        shapings::take();
        let (view, cx) = drawn(usage(), None, 900.);
        assert!(shapings::take() >= 14, "each cell's text once");
        for width in [900., 640.] {
            at_width(&view, cx, width);
            assert_eq!(shapings::take(), 0, "the same texts at {width}");
        }
        view.update(cx, |view, cx| {
            view.rows[1][3] = "$0.42";
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(shapings::take(), 14);
    }

    #[test]
    fn a_cell_is_as_wide_as_its_text_and_what_follows_it() {
        let text = ColumnWidth { natural: 60., narrowest: 30. };
        assert_eq!(cell_width(text, &[], 16.), ColumnWidth { natural: 76., narrowest: 46. });
        assert_eq!(cell_width(text, &[40.], 16.), ColumnWidth { natural: 120., narrowest: 56. });
        assert_eq!(cell_width(ColumnWidth::default(), &[40.], 16.), ColumnWidth { natural: 56., narrowest: 56. });
        let number = ColumnWidth { natural: 50., narrowest: 50. };
        assert_eq!(column_widths(2, [vec![text], vec![number, text]]), [ColumnWidth { natural: 60., narrowest: 50. }, text]);
    }

    #[test]
    fn a_table_is_as_wide_as_its_widest_row() {
        assert_eq!(table_columns([3, 5, 2]), 5);
        assert_eq!(table_columns([]), 0);
    }

    /// The table names itself, reads its caption as its description and
    /// counts its rows and columns; a row and a cell say where they are.
    #[test]
    fn the_table_and_its_parts_say_where_they_are() {
        let s = table_semantics(&"Usage".into(), Some(&"Days are UTC days".into()), 3, 4);
        assert_eq!((s.role, s.name.as_deref(), s.description.as_deref()), (Role::Table, Some("Usage"), Some("Days are UTC days")));
        assert_eq!(s.table, Some(TablePlace::Table { rows: 3, columns: 4 }));
        assert_eq!(table_semantics(&"Usage".into(), None, 0, 0).description, None);
        assert_eq!(row_semantics(2).table, Some(TablePlace::Row { row: 2 }));
        let head = cell_semantics(CellKind::Head, &"Input".into(), 0, 1);
        assert_eq!((head.role, head.table), (Role::ColumnHeader, Some(TablePlace::Cell { row: 0, column: 1 })));
        assert_eq!(cell_semantics(CellKind::Data, &"12".into(), 1, 1).role, Role::Cell);
    }
}
