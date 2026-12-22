//! The Code Block page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn code_block_section(&self, cx: &mut Context<Self>) -> Div {
        let records = &self.records;
        let code = |label: Option<&str>| Code::new(label.map(|l| l.to_string().into()), "let x = 1;\n".into());
        let block = |id: &'static str, label: Option<&str>| CodeBlock::new(id, code(label)).font(self.code_font.clone());
        let labels = div()
            .flex()
            .items_start()
            .gap_6()
            // As an agent zone draws a message's code block: a response of
            // one block in a part of an agent's message.
            .child(
                div().w(px(LAYOUT_ROW)).flex().flex_col().children([("rust", Some("rust")), ("none", None)].map(
                    |(name, label)| {
                        let response = Response::new(("layout-response", name.len()), [Arc::new(RichBlock::Code(code(label)))])
                            .code_font(self.code_font.clone());
                        Message::new(("layout-code", name.len()), MessageFrom::Assistant)
                            .child(recorded(response, &format!("label:{name}"), records))
                    },
                )),
            )
            .child(
                div()
                    .w(px(LAYOUT_NARROW))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(recorded(
                        block("layout-long-label", Some("a-language-label-much-too-long-for-this-column")),
                        "label:long",
                        records,
                    ))
                    .child(recorded(block("layout-none-narrow", None), "label:none-narrow", records)),
            );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Code Block", cx))
            .child(labels)
    }
}

/// The spec's "A short label inside a message" and "A label too long
/// for its row": a block labelled `rust` in an agent's message, and one
/// whose label is wider than its 240px column, are each as tall as a
/// block of the same code with no label beside them (whose header is the
/// copy button's row), so each label is one line; the long one stays in
/// its column.
pub(crate) async fn code_block_label_one_line(c: &mut Checker) -> Check {
    let rust = c.recorded("label:rust")?;
    let none = c.recorded("label:none")?;
    let long = c.recorded("label:long")?;
    let none_narrow = c.recorded("label:none-narrow")?;
    ensure!(
        (rust.size.height - none.size.height).abs() <= SNAPPED,
        "labelled rust it is {rust:?}, unlabelled {none:?}: the label wrapped"
    );
    ensure!(
        (long.size.height - none_narrow.size.height).abs() <= SNAPPED,
        "with a long label it is {long:?}, unlabelled {none_narrow:?}: the label wrapped"
    );
    ensure!(long.size.width <= px(crate::LAYOUT_NARROW) + HALF, "the long label pushed the block to {long:?}");
    Ok(())
}
