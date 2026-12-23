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
            .child(heading("Syntax highlighting", cx))
            .child(self.highlighted(cx))
    }

    /// Highlighted code, which the owner computes: a block, the same block
    /// plain, a block highlighted over its first line only (as one cut at a
    /// bound or still streaming is), and a diff whose lines are highlighted.
    /// Each block is one run of a longer text (joined above: no header), so
    /// its first line sits at its top.
    fn highlighted(&self, cx: &mut Context<Self>) -> Div {
        let records = &self.records;
        let spans = |spans: &[(Range<usize>, CodeToken)]| spans.to_vec();
        let block = |id: &'static str, text: &'static str, highlight: Option<CodeHighlight>| {
            let block = CodeBlock::new(id, Code::new(None, text.to_string())).font(self.code_font.clone()).joined(true, false);
            match highlight {
                Some(highlight) => block.highlight(highlight),
                None => block,
            }
        };
        let main = "fn main() {}";
        let highlighted = CodeHighlight::new(main, spans(&[(0..2, CodeToken::Keyword), (3..7, CodeToken::Entity)]));
        let two = "fn a() {}\nfn b() {}";
        let prefix = CodeHighlight::new(two, spans(&[(0..2, CodeToken::Keyword)]));
        let diff_line = |variant, text: &'static str| CodeLine {
            variant,
            number: None,
            text: text.into(),
            hunk_start: false,
            highlight: CodeHighlight::new(text, spans(&[(0..2, CodeToken::Keyword)])),
        };
        let diff = Diff::new(
            "demo-code-diff",
            [diff_line(CodeLineVariant::Removed, "fn old() {}"), diff_line(CodeLineVariant::Added, "fn new() {}")],
        )
        .font(self.code_font.clone());
        div()
            .w(px(320.))
            .flex()
            .flex_col()
            .gap_3()
            .child(recorded(block("demo-code-highlighted", main, highlighted), "code-block:highlighted", records))
            .child(recorded(block("demo-code-unhighlighted", main, None), "code-block:unhighlighted", records))
            .child(recorded(block("demo-code-prefix", two, prefix), "code-block:prefix", records))
            .child(recorded(diff, "diff:highlighted", records))
            .child(div().text_size(px(12.)).text_color(cx.ui_theme().muted_foreground).child(
                "The first block's `fn` and `main` are coloured, the second is the same plain, the third is coloured on its first line only.",
            ))
    }
}

/// The points over a rectangle, a pixel apart.
fn grid(x: std::ops::Range<f32>, y: std::ops::Range<f32>) -> Vec<Point<Pixels>> {
    let (x, y) = ((x.start as usize)..(x.end as usize), (y.start as usize)..(y.end as usize));
    y.flat_map(|y| x.clone().map(move |x| point(px(x as f32), px(y as f32)))).collect()
}

/// The spec's "Highlights change only colours": a highlighted block is
/// laid out where, and as large as, the same block plain.
pub(crate) async fn code_block_highlight_keeps_layout(c: &mut Checker) -> Check {
    let highlighted = c.reveal("code-block:highlighted").await?;
    let plain = c.recorded("code-block:unhighlighted")?;
    ensure!(
        highlighted.size == plain.size && highlighted.left() == plain.left(),
        "highlighted it is {highlighted:?}, plain {plain:?}"
    );
    Ok(())
}

/// The spec's "A keyword and a string", "Spans over the start only" and
/// "A highlighted removed line": read from the pixels, the keyword's ink
/// is the set's keyword colour where a span covers it, and the
/// foreground where none does or no highlight is given. Each ink is the
/// per-channel value farthest from the surface under the text, as the
/// card title's check reads its.
pub(crate) async fn code_block_highlight_ink(c: &mut Checker) -> Check {
    let (t, rem, scale) = c.with(|_, window, cx| (cx.ui_theme(), f32::from(window.rem_size()), window.scale_factor()))?;
    let line = f32::from(brindle_ui::whole_pixel_line_height(px(rem * 0.875), scale));
    // The first two characters of a block's line `row`: past the border and
    // the block's padding, in the line's own rows.
    let first_word = |bounds: Bounds<Pixels>, row: f32, line: f32, inset: f32| {
        let left = f32::from(bounds.left()) + 1. + inset;
        grid(left..left + 12., f32::from(bounds.top()) + row * line + 3.0..f32::from(bounds.top()) + (row + 1.) * line - 3.)
    };
    let surface = over(t.background, t.background);
    let keyword = over(t.code_keyword, t.background);
    let foreground = over(t.foreground, t.background);
    let read = |pixels: Vec<[u8; 3]>| ink(&pixels, surface);
    // Each block is revealed (scrolled into the window) just before its
    // pixels are read: the page is taller than the window, and a block below
    // it is read where it was recorded, outside the window.
    let highlighted = c.reveal("code-block:highlighted").await?;
    let shown = read(c.pixels(&first_word(highlighted, 0., line, rem)).await?);
    ensure!(within(shown, keyword, 40), "the highlighted block's `fn` is {shown:?}, not the keyword {keyword:?}");
    let plain = c.reveal("code-block:unhighlighted").await?;
    let shown = read(c.pixels(&first_word(plain, 0., line, rem)).await?);
    ensure!(within(shown, foreground, 40), "the plain block's `fn` is {shown:?}, not the foreground {foreground:?}");
    let prefix = c.reveal("code-block:prefix").await?;
    let shown = read(c.pixels(&first_word(prefix, 0., line, rem)).await?);
    ensure!(within(shown, keyword, 40), "the prefix block's first line is {shown:?}, not the keyword {keyword:?}");
    let shown = read(c.pixels(&first_word(prefix, 1., line, rem)).await?);
    ensure!(within(shown, foreground, 40), "the prefix block's second line is {shown:?}, not the foreground {foreground:?}");
    // A diff's lines: removed on the destructive tint, added on `muted`, each
    // with a one-character sign column before its text.
    let diff = c.reveal("diff:highlighted").await?;
    let small = f32::from(brindle_ui::whole_pixel_line_height(px(rem * 0.75), scale));
    for (row, surface_color, which) in [(0., t.destructive_tint, "removed"), (1., t.muted, "added")] {
        let (surface, keyword) = (over(surface_color, surface_color), over(t.code_keyword, surface_color));
        let shown = ink(&c.pixels(&first_word(diff, row, small, rem * 0.75 + rem)).await?, surface);
        ensure!(within(shown, keyword, 40), "the {which} line's `fn` is {shown:?}, not the keyword {keyword:?}");
    }
    Ok(())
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
