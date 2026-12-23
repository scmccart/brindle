//! The Code Block page.

use gpui::{ScrollDelta, ScrollEvent};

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
        // A long code in a Scroll Area, as a permission request's raw input.
        let log = (1..=312).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
        let long = CodeBlock::new("long-code", Code::new(Some("log".into()), log))
            .font(self.code_font.clone())
            .scroll_area(&self.code_scroll, 8, "log, 312 lines");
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
            .child(div().w(px(320.)).child(recorded(long, "long-code", records)))
            .child(labels)
    }
}

/// OpenSpec change `agents-permission-input-scroll`: a long code's bar is
/// painted with the pointer elsewhere, and the wheel over it scrolls it and
/// not the page, then the page once the code is at its end.
pub(crate) async fn code_block_scroll_area(c: &mut Checker) -> Check {
    let block = c.reveal("long-code").await?;
    let reads = |c: &mut Checker| c.with(|gallery, _, _| (gallery.code_scroll.metrics(), f32::from(gallery.scroll.offset().y)));
    let (metrics, page) = reads(c)?;
    ensure!(metrics.offset == 0. && metrics.content > metrics.view, "a long code doesn't scroll: {metrics:?}");
    // The bar's middle, 0.3125rem in from the block's border, near its top.
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let thumb = point(block.right() - px(1. + 0.3125 * rem), block.bottom() - px(metrics.view - 8.));
    let (muted, background) = c.with(|_, _, cx| (cx.ui_theme().muted_foreground, cx.ui_theme().background))?;
    let drawn = c.pixel(thumb).await?;
    ensure!(near(drawn, over(muted, background)), "no thumb at {thumb:?}, but {drawn:?}");
    let at = center(block);
    let wheel = |down: f32| {
        PlatformInput::Scroll(ScrollEvent { position: at, delta: ScrollDelta::Pixels(point(px(0.), px(-down))), ..ScrollEvent::default() })
    };
    c.hover(at).await?;
    c.send(wheel(100.))?;
    c.tick().await;
    let (scrolled, still) = reads(c)?;
    ensure!(scrolled.offset == 100. && still == page, "the wheel moved the code to {scrolled:?} and the page from {page} to {still}");
    c.send(wheel(metrics.content))?;
    c.tick().await;
    c.send(wheel(20.))?;
    c.tick().await;
    let (end, moved) = reads(c)?;
    ensure!(end.offset == end.content - end.view, "the code isn't at its end: {end:?}");
    // A page already at its own end can't go on.
    let room = c.with(|gallery, _, _| f32::from(gallery.scroll.max_offset().y))? + page;
    ensure!(room <= 0. || moved < page, "at the code's end the page stayed at {moved}");
    Ok(())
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
