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
//! Two constraints, as Response's tables (`ui/README.md`): the columns
//! are equal-width and a cell wraps, where a browser sizes columns to
//! their content and the reference keeps a cell on one line
//! (`whitespace-nowrap`) inside a container that scrolls sideways
//! (`overflow-x-auto`). gpui 0.3.0 has no table layout (its grid sizes
//! columns evenly, not to content), so a long cell would push past the
//! table's width with nowhere to scroll; it wraps instead, and a head cell
//! is at least `h-10` rather than exactly.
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
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, TextAlign, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics, TablePlace};
use crate::components::ColumnAlign;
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let Self { id, name, caption, header, body, footer } = self;
        let all = || header.iter().chain(&body).chain(&footer);
        let columns = table_columns(all().map(|row| row.cells.len()));
        let count = all().count();
        let semantics = table_semantics(&name, caption.as_ref(), count, columns);
        let grid_columns = u16::try_from(columns.max(1)).unwrap_or(u16::MAX);
        let parts = [(TablePart::Header, header), (TablePart::Body, body), (TablePart::Footer, footer)];
        let mut index = 0;
        let mut rows = Vec::with_capacity(count);
        for (part, part_rows) in parts {
            let in_part = part_rows.len();
            for (at, row) in part_rows.into_iter().enumerate() {
                let look = row_look(part, at, in_part);
                let row_index = index;
                index += 1;
                let mut cells: Vec<AnyElement> = Vec::with_capacity(columns);
                let drawn = row.cells.len();
                for (column, cell) in row.cells.into_iter().enumerate() {
                    let Cell { kind, text, name, align, children } = cell;
                    let name = name.unwrap_or_else(|| text.clone());
                    let base = div()
                        .id(("table-cell", column))
                        .semantics(&cell_semantics(kind, &name, row_index, column))
                        .debug_selector(move || format!("table-cell {row_index},{column}"))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .min_w_0()
                        .px_2()
                        .text_align(text_align(align))
                        .when(align == ColumnAlign::End, |d| d.justify_end())
                        .when(align == ColumnAlign::Center, |d| d.justify_center());
                    let base = match kind {
                        CellKind::Head => base.min_h(rems(2.5)).font_weight(FontWeight::MEDIUM).text_color(t.foreground),
                        CellKind::Data => base.py_2(),
                    };
                    cells.push(base.child(div().min_w_0().child(text)).children(children).into_any_element());
                }
                // A short row's missing cells, so its columns line up.
                cells.extend((drawn..columns).map(|_| div().into_any_element()));
                rows.push(
                    div()
                        .id(row.id)
                        .semantics(&row_semantics(row_index))
                        .grid()
                        .grid_cols(grid_columns)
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
            .text_sm()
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
