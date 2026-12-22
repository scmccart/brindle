//! The Table page.

use crate::*;
use crate::check::*;

/// The widths the many-column table is drawn at: one its columns all fit,
/// and one where those with words give way.
const WIDTHS: [(&str, f32); 2] = [("table-wide", 660.), ("table-narrow", 440.)];

impl Gallery {
    pub(crate) fn table_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Table", cx))
            // A table (G30): a header, two body rows
            // (one with an outline badge, one short), a
            // footer summing them, and a caption.
            .child(
                table::Table::new("demo-table", "Usage")
                    .header(TableHeader::new().row(
                        TableRow::new("head")
                            .cell(TableHead::new("Profile"))
                            .cell(TableHead::new("Model"))
                            .cell(TableHead::new("Output").align(ColumnAlign::End))
                            .cell(TableHead::new("Cost").align(ColumnAlign::End)),
                    ))
                    .body(TableBody::new().rows([
                        TableRow::new("claude")
                            .cell(TableCell::new("Claude"))
                            .cell(TableCell::new("opus"))
                            .cell(TableCell::new("12,400").align(ColumnAlign::End))
                            .cell(TableCell::new("$1.20").align(ColumnAlign::End)),
                        TableRow::new("work")
                            .cell(
                                TableCell::new("Work")
                                    .name("Work, no current profile")
                                    .child(Badge::outline("No current profile")),
                            )
                            .cell(TableCell::new("gpt-5")),
                    ]))
                    .footer(TableFooter::new().row(
                        TableRow::new("sum")
                            .cell(TableCell::new("Sum"))
                            .cell(TableCell::new(""))
                            .cell(TableCell::new("12,400").align(ColumnAlign::End))
                            .cell(TableCell::new("$1.20").align(ColumnAlign::End)),
                    ))
                    .caption(TableCaption::new("Days are UTC days.")),
            )
            // Columns sized to their content: one table at two widths.
            .children(WIDTHS.map(|(name, width)| recorded(self.sized_table(name), name, &self.records).w(px(width))))
    }

    /// A table whose first two columns wrap between words and whose others
    /// are numbers, a date and a badge the check looks at.
    fn sized_table(&self, name: &'static str) -> table::Table {
        let end = |text: &'static str| TableCell::new(text).align(ColumnAlign::End);
        let row = |key: &'static str, title: &'static str, model: &'static str, tokens: &'static str, cost: &'static str| {
            let badge = recorded(Badge::outline(key), &format!("{name}:{key}"), &self.records);
            TableRow::new(key)
                .cell(TableCell::new(title))
                .cell(TableCell::new(model))
                .cell(end(tokens))
                .cell(end(cost))
                .cell(end("2026-12-22"))
                .cell(TableCell::new("").name(key).child(badge))
        };
        table::Table::new(name, "Conversations")
            .header(TableHeader::new().row(
                TableRow::new("head")
                    .cell(TableHead::new("Title"))
                    .cell(TableHead::new("Model"))
                    .cell(TableHead::new("Tokens").align(ColumnAlign::End))
                    .cell(TableHead::new("Cost").align(ColumnAlign::End))
                    .cell(TableHead::new("Last day").align(ColumnAlign::End))
                    .cell(TableHead::new("State")),
            ))
            .body(TableBody::new().rows([
                row("running", "Fix the parser's handling of nested quotes", "claude-opus-5-5", "14.8M", "$1234.56"),
                row("ended", "Docs", "gpt-5", "950", "$0.42"),
            ]))
    }
}

/// The columns line up from row to row at either width and stay inside
/// their table; in the narrow one the long title wraps onto more lines, and
/// a row of single words, numbers and a date is still one line tall.
pub(crate) async fn table_columns_fit(c: &mut Checker) -> Check {
    let mut seen = Vec::new();
    for (name, _) in WIDTHS {
        c.reveal(name).await?;
        let table = c.recorded(name)?;
        let (running, ended) = (c.recorded(&format!("{name}:running"))?, c.recorded(&format!("{name}:ended"))?);
        ensure!((running.left() - ended.left()).abs() <= SNAPPED, "{name}'s last column doesn't line up: {running:?} {ended:?}");
        ensure!(running.left() > table.left() && running.right() <= table.right(), "{name}'s last column is outside it: {running:?} {table:?}");
        seen.push((table.size.height, table.bottom() - ended.bottom()));
    }
    let [(wide, one_line), (narrow, kept)] = seen[..] else { fail!("not two tables: {seen:?}") };
    ensure!(narrow > wide, "the narrow table ({narrow:?} tall) wraps no title the wide one ({wide:?}) doesn't");
    ensure!((one_line - kept).abs() <= SNAPPED, "a number or a word broke in the narrow table: {one_line:?} {kept:?}");
    Ok(())
}
