//! The Table page.

use crate::*;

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
    }
}
