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
        // A lone block with its label and copy button, as it is drawn in a
        // message; a press on the button logs `copy:TEXT`.
        let copied = cx.weak_entity();
        let lone = CodeBlock::new(
            "demo-code-block",
            Code::new(Some("sh".into()), "cargo run -p brindle-ui --example gallery\n".into()),
        )
        .font(self.code_font.clone())
        .on_copy(move |text, _, cx| {
            let entry = format!("copy:{text}");
            copied
                .update(cx, |gallery, cx| {
                    gallery.response_log.push(entry);
                    cx.notify();
                })
                .ok();
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Code Block", cx))
            .child(div().w(px(320.)).child(recorded(lone, "code-block", records)))
            .child(div().text_size(px(12.)).text_color(cx.ui_theme().muted_foreground).child(format!(
                "Copied: {}",
                self.response_log.last().map_or("—", String::as_str)
            )))
            .child(labels)
    }
}

/// The spec's "Copy button": a press on the lone code block's copy
/// button reports its text, and focus stays where it was.
pub(crate) async fn code_block_copy_press(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    let block = c.reveal("code-block").await?;
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    // The ghost IconXs button (1.5rem) at the header's end, inside the
    // 1px border, `pr-1` and `py-1`.
    let at = point(block.right() - px(1. + rem), block.top() + px(1. + rem));
    c.press(at).await?;
    let log = c.with(|gallery, _, _| gallery.response_log.clone())?;
    ensure!(
        log == ["copy:cargo run -p brindle-ui --example gallery\n"],
        "the copy button told the gallery {log:?}"
    );
    ensure!(c.focused_name("behind")?, "the press on the copy button moved focus");
    Ok(())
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
