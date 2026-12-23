//! The Table page.

use crate::*;
use crate::check::*;

/// The width the many-column table is drawn at where its columns all fit.
const TABLE_WIDE: f32 = 660.;

/// The width the narrow copy of it is drawn at for a person: one where, in
/// the UI font, the columns with words give way. Its check doesn't rest on
/// that: another font is wider or narrower, and it narrows the table itself
/// ([`Gallery::table_narrow`]) until a word would break.
pub(crate) const TABLE_NARROW: f32 = 440.;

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
            .children([("table-wide", TABLE_WIDE), ("table-narrow", self.table_narrow)].map(|(name, width)| {
                recorded(self.sized_table(name), name, &self.records).w(px(width))
            }))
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

/// How much narrower the check makes the narrow table at each step.
const TABLE_STEP: f32 = 10.;

/// What the check reads of one of the two tables: its height, and how far
/// the last row's badge is above its bottom, which changes when a word of
/// that row, all single words, numbers and a date, wraps onto a second line.
struct Fit {
    height: Pixels,
    badge_to_bottom: Pixels,
}

/// Reads the table `name`, and whether its last column lines up from row to
/// row and stays inside it.
async fn read_table(c: &mut Checker, name: &str) -> Result<(Fit, Check), Failure> {
    c.reveal(name).await?;
    let table = c.recorded(name)?;
    let (running, ended) = (c.recorded(&format!("{name}:running"))?, c.recorded(&format!("{name}:ended"))?);
    let aligned = (|| {
        ensure!((running.left() - ended.left()).abs() <= SNAPPED, "{name}'s last column doesn't line up: {running:?} {ended:?}");
        ensure!(running.left() > table.left() && running.right() <= table.right(), "{name}'s last column is outside it: {running:?} {table:?}");
        Ok(())
    })();
    Ok((Fit { height: table.size.height, badge_to_bottom: table.bottom() - ended.bottom() }, aligned))
}

/// The columns line up from row to row and stay inside their table, and the
/// long title gives way before any number or word breaks: narrowed a step
/// at a time from the width where everything fits, the table is a row
/// taller (the title wraps) at the last width where its row of single words,
/// numbers and a date is still one line tall. Where that is depends on the
/// font, so the check finds it and doesn't name a width.
pub(crate) async fn table_columns_fit(c: &mut Checker) -> Check {
    let result = narrowing_keeps_words_whole(c).await;
    c.with(|gallery, _, cx| {
        gallery.table_narrow = TABLE_NARROW;
        cx.notify();
    })?;
    c.tick().await;
    result
}

async fn narrowing_keeps_words_whole(c: &mut Checker) -> Check {
    let (wide, aligned) = read_table(c, "table-wide").await?;
    aligned?;
    let mut whole = None;
    let mut width = TABLE_WIDE;
    while width > TABLE_STEP * 4. {
        c.with(move |gallery, _, cx| {
            gallery.table_narrow = width;
            cx.notify();
        })?;
        c.tick().await;
        let (narrow, aligned) = read_table(c, "table-narrow").await?;
        if (narrow.badge_to_bottom - wide.badge_to_bottom).abs() > SNAPPED {
            break;
        }
        aligned?;
        whole = Some((width, narrow.height));
        width -= TABLE_STEP;
    }
    let Some((width, height)) = whole else {
        fail!("a number or a word breaks in the table at {TABLE_WIDE}px, where all its columns fit the wide one")
    };
    ensure!(
        height > wide.height,
        "at {width}px, the narrowest the table goes with no number or word broken, it is {height:?} tall: no title wrapped, as the wide one ({:?}) has none",
        wide.height
    );
    Ok(())
}
