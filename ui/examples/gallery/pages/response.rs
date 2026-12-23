//! The Response page.

use crate::*;
use crate::check::*;

/// A piece of a demo text: its text, its style and, when it is a link, its
/// target and whether it shows the target as a tooltip.
pub(crate) type Piece<'a> = (&'a str, RunStyle, Option<(&'a str, bool)>);

/// A text from pieces.
pub(crate) fn rich(pieces: &[Piece]) -> Inline {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut links = Vec::new();
    for (piece, style, link) in pieces {
        let start = text.len();
        text.push_str(piece);
        runs.push((piece.len(), *style));
        if let Some((target, tooltip)) = link {
            let target: SharedString = target.to_string().into();
            links.push(InlineLink { range: start..text.len(), tooltip: tooltip.then(|| target.clone()), target });
        }
    }
    Inline::new(text, runs, links).expect("the demo's texts are valid")
}

/// The demo response: every block kind, every inline style, links with and
/// without tooltips, a labelled and an unlabelled code block and a table
/// with each alignment.
/// A table of seven rows drawn as three pieces, as an agent zone draws a
/// long one (OpenSpec change `agents-markdown-long-blocks`): first, middle
/// and last, each its own block, one under another with no gap.
pub(crate) fn table_pieces() -> Vec<(&'static str, Arc<RichBlock>)> {
    let text = |s: String| Inline::plain(s);
    let head = vec![text("Row".into()), text("Note".into())];
    let rows = |range: std::ops::Range<usize>| -> Vec<Vec<Inline>> {
        range.map(|n| vec![text(n.to_string()), text(if n == 4 { "a longer note that wraps".into() } else { format!("note {n}") })]).collect()
    };
    let piece = |rows: Vec<Vec<Inline>>, piece: TablePiece| {
        Arc::new(RichBlock::Table(Table::new(vec![ColumnAlign::End, ColumnAlign::Start], head.clone(), rows).with_piece(piece)))
    };
    vec![
        ("table-piece:first", piece(rows(1..3), TablePiece::First)),
        ("table-piece:middle", piece(rows(3..6), TablePiece::Middle)),
        ("table-piece:last", piece(rows(6..8), TablePiece::Last)),
    ]
}

/// A small table, whole, for the copy buttons' header (OpenSpec change
/// `agents-table-copy`).
pub(crate) fn copy_table() -> Arc<RichBlock> {
    let text = |s: &str| Inline::plain(s.to_string());
    Arc::new(RichBlock::Table(Table::new(
        vec![ColumnAlign::Start, ColumnAlign::End],
        vec![text("Page"), text("Load")],
        vec![vec![text("Home"), text("310 ms")], vec![text("Settings"), text("190 ms")]],
    )))
}

/// `copy_table` as a response whose buttons log what they were asked and
/// are named `{name}:{Format}` as hit targets.
fn copy_table_response(name: &'static str, log: impl Fn(String, &mut App) + 'static) -> Response {
    Response::new(name, [copy_table()])
        .on_copy_table(move |copy, _, cx| log(format!("table:{}.{}.{:?}", copy.block, copy.index, copy.format), cx))
        .hit_targets(move |target| match target {
            brindle_ui::ResponseTarget::CopyTable { format, .. } => format!("{name}:{format:?}").into(),
            brindle_ui::ResponseTarget::CopyCode { .. }
            | brindle_ui::ResponseTarget::Link { .. }
            | brindle_ui::ResponseTarget::Citation { .. } => SharedString::default(),
        })
}

pub(crate) fn demo_response() -> Vec<Arc<RichBlock>> {
    let plain = RunStyle::default();
    let strong = RunStyle { strong: true, ..plain };
    let emphasis = RunStyle { emphasis: true, ..plain };
    let strike = RunStyle { strike: true, ..plain };
    let code = RunStyle { code: true, ..plain };
    let muted = RunStyle { muted: true, ..plain };
    let text = |s: &str| Inline::plain(s.to_string());
    let paragraph = |s: &str| RichBlock::Paragraph(text(s));
    let item = |task, blocks| ListItem { task, blocks };
    let blocks = vec![
        RichBlock::Heading { level: HeadingLevel::H1, text: text("Why the Windows build fails") },
        RichBlock::Paragraph(rich(&[
            ("The release build needs ", plain, None),
            ("fxc.exe", code, None),
            (", which is ", plain, None),
            ("not", strong, None),
            (" on ", plain, None),
            ("every", emphasis, None),
            (" runner (", plain, None),
            ("it was", strike, None),
            ("). See ", plain, None),
            ("the SDK notes", plain, Some(("https://learn.microsoft.com/windows/sdk", true))),
            (" or ", plain, None),
            ("https://github.com/zed-industries/zed", plain, Some(("https://github.com/zed-industries/zed", false))),
            (".", plain, None),
        ])),
        RichBlock::Heading { level: HeadingLevel::H2, text: text("Steps") },
        RichBlock::List {
            kind: ListKind::Numbered { start: 3 },
            items: vec![
                item(None, vec![paragraph("Find the newest SDK.")]),
                item(
                    None,
                    vec![
                        paragraph("Point the build at it:"),
                        RichBlock::List {
                            kind: ListKind::Bullet,
                            items: vec![
                                item(None, vec![paragraph("set GPUI_FXC_PATH")]),
                                item(None, vec![paragraph("or put fxc.exe on PATH")]),
                            ],
                        },
                    ],
                ),
            ],
        },
        RichBlock::Heading { level: HeadingLevel::H3, text: text("Done so far") },
        RichBlock::List {
            kind: ListKind::Bullet,
            items: vec![
                item(Some(Task::Done), vec![paragraph("read the workflow")]),
                item(Some(Task::Open), vec![paragraph("rerun the job")]),
            ],
        },
        RichBlock::Quote(vec![paragraph("fxc.exe is part of the Windows SDK, not of Visual Studio.")]),
        RichBlock::Code(Code::new(
            Some("powershell".into()),
            "$sdk = Get-ChildItem 'C:/Program Files (x86)/Windows Kits/10/bin' |\n    Sort-Object Name | Select-Object -Last 1\n$env:GPUI_FXC_PATH = \"$sdk/x64/fxc.exe\"\n".into(),
        )),
        RichBlock::Code(Code::new(None, "error: fxc.exe not found\n".into())),
        RichBlock::Rule,
        RichBlock::Table(Table::new(
            vec![ColumnAlign::Start, ColumnAlign::Center, ColumnAlign::End],
            vec![text("SDK"), text("fxc.exe"), text("Size")],
            vec![
                vec![text("10.0.22621.0"), text("yes"), text("1.2 MB")],
                vec![text("10.0.26100.0, the newest, which moved its tools into a versioned folder"), text("yes")],
            ],
        )),
        RichBlock::Paragraph(rich(&[
            ("[image: the build log]", muted, Some(("https://example.com/build-log.png", true))),
        ])),
    ];
    blocks.into_iter().map(Arc::new).collect()
}

impl Gallery {
    /// A response in an agent's bubble with every block kind, and a code
    /// block on its own.
    pub(crate) fn response_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let log = |gallery: &gpui::WeakEntity<Gallery>| {
            let gallery = gallery.clone();
            move |entry: String, cx: &mut App| {
                gallery
                    .update(cx, |gallery, cx| {
                        gallery.response_log.push(entry);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let weak = cx.weak_entity();
        let (on_link, on_copy, on_block_copy) = (log(&weak), log(&weak), log(&weak));
        let (on_wide, on_narrow) = (log(&weak), log(&weak));
        // Selectable within one text, as an agent zone's first step: a press
        // anchors, a double click takes the word, a drag moves the head.
        self.response_frame.clear();
        let selected = self.response_selection.map(|(text, anchor, head)| (text, anchor.min(head)..anchor.max(head)));
        let pressed = weak.clone();
        let response = Response::new("demo-response", self.response.iter().cloned())
            .code_font(self.code_font.clone())
            .link_modifiers(gpui::Modifiers::control())
            .on_link(move |link, modifiers, _, cx| {
                let held = if modifiers.control { "ctrl" } else { "plain" };
                on_link(format!("link:{}:{held}", link.target), cx);
            })
            .on_copy_code(move |text, _, cx| on_copy(format!("copy:{text}"), cx))
            .selectable(&self.response_frame, |n| n)
            .selected(selected)
            .on_select_press(move |press, _, cx| {
                pressed
                    .update(cx, |gallery, cx| {
                        let leaves = brindle_ui::text_leaves(gallery.response.iter().map(|block| block.as_ref()));
                        let text = leaves.get(press.text).map(|leaf| leaf.text.to_string()).unwrap_or_default();
                        let (anchor, head) = match brindle_ui::Granularity::from_clicks(press.clicks) {
                            brindle_ui::Granularity::Char => (press.offset, press.offset),
                            brindle_ui::Granularity::Word => {
                                let word = brindle_ui::primitives::text_selection::word_bounds(&text, press.offset);
                                (word.start, word.end)
                            }
                        };
                        gallery.response_selection = Some((press.text, anchor, head));
                        gallery.response_dragging = true;
                        cx.notify();
                    })
                    .ok();
            });
        let (moved, released) = (weak.clone(), weak.clone());
        let response = div()
            .on_mouse_move(move |event: &gpui::MouseMoveEvent, _, cx| {
                moved
                    .update(cx, |gallery, cx| {
                        let Some((text, anchor, head)) = gallery.response_selection.filter(|_| gallery.response_dragging) else {
                            return;
                        };
                        let hit = gallery.response_frame.hit(event.position, |key| *key == text);
                        if let Some((_, offset)) = hit.filter(|(_, offset)| *offset != head) {
                            gallery.response_selection = Some((text, anchor, offset));
                            cx.notify();
                        }
                    })
                    .ok();
            })
            .on_mouse_up(gpui::MouseButton::Left, move |_, _, cx| {
                released.update(cx, |gallery, _| gallery.response_dragging = false).ok();
            })
            .child(response);
        let block = CodeBlock::new(
            "demo-code-block",
            Code::new(Some("sh".into()), "cargo run -p brindle-ui --example gallery\n".into()),
        )
        .font(self.code_font.clone())
        .on_copy(move |text, _, cx| on_block_copy(format!("copy:{text}"), cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Responses", cx))
            // One column: the response, then a lone code block and a long
            // table's pieces in a narrower one. Side by side they are wider
            // than the page beside the sidebar.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_6()
                    .child(recorded(
                        div().w(px(560.)).child(Message::new("demo-response-message", MessageFrom::Assistant).child(response)),
                        "response",
                        &self.records,
                    ))
                    .child(
                        div()
                            .w(px(320.))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(recorded(block, "code-block", &self.records))
                            .child(div().flex().flex_col().children(table_pieces().into_iter().map(|(name, piece)| {
                                recorded(Response::new(name, [piece]), name, &self.records)
                            })))
                            // A whole table with its copy buttons, in this
                            // column and in a 160px one.
                            .child(recorded(copy_table_response("table-copy-wide", on_wide), "table-copy:wide", &self.records))
                            .child(
                                div()
                                    .w(px(160.))
                                    .child(recorded(copy_table_response("table-copy-narrow", on_narrow), "table-copy:narrow", &self.records)),
                            ),
                    ),
            )
            .child(div().text_size(px(12.)).text_color(t.muted_foreground).child(format!(
                "Response: {}",
                self.response_log.last().map_or("—", String::as_str)
            )))
    }
}

/// The response with every block kind paints in its bubble (the
/// components' own tests check the layout of each), taller than the
/// lone code block under it, which keeps its width.
pub(crate) async fn response_paints(c: &mut Checker) -> Check {
    // Taller than the window, so not revealed: painted is enough.
    let response = c.recorded("response")?;
    let block = c.recorded("code-block")?;
    ensure!(response.size.width > px(500.), "the response's bubble is {response:?}, narrower than its row");
    ensure!(
        response.size.height > block.size.height * 4.,
        "the response ({response:?}) isn't much taller than one code block ({block:?})"
    );
    ensure!(block.size.width <= px(320.), "the code block ({block:?}) outgrew its 320px column");
    Ok(())
}

/// OpenSpec change `agents-chat-selection`: the demo response records
/// every text it draws for its owner's hit tests, a point over a text
/// lands in it, and a drag over the first paragraph (where the platform
/// lets the checks post a pointer) selects within it.
pub(crate) async fn response_selects(c: &mut Checker) -> Check {
    // Taller than the window: scrolled until its top shows, which is
    // as far as a reveal goes.
    let _ = c.reveal("response").await;
    c.with(|gallery, _, cx| {
        gallery.response_selection = Some((1, 0, 3));
        cx.notify();
    })?;
    c.tick().await;
    let texts = c.with(|gallery, _, _| gallery.response_frame.texts())?;
    let leaves = c.with(|gallery, _, _| brindle_ui::text_leaves(gallery.response.iter().map(|block| block.as_ref())).len())?;
    ensure!(!texts.is_empty() && texts.len() <= leaves, "{} texts recorded of {leaves}", texts.len());
    let Some((_, first)) = texts.iter().find(|(key, _)| *key == 1).copied() else { fail!("the first paragraph wasn't drawn") };
    let hit = c.with(move |gallery, _, _| gallery.response_frame.hit(first.center(), |_| true))?;
    ensure!(hit.map(|(key, _)| key) == Some(1), "a point over the first paragraph landed at {hit:?}");
    c.with(|gallery, _, cx| {
        gallery.response_selection = None;
        cx.notify();
    })?;
    c.tick().await;
    let from = point(first.left() + px(1.), first.top() + px(4.));
    let to = point(first.left() + px(60.), first.top() + px(4.));
    c.drag(from, to).await?;
    let selection = c.with(|gallery, _, _| gallery.response_selection)?;
    ensure!(
        matches!(selection, Some((1, 0, head)) if head > 0),
        "a drag over the first paragraph selected {selection:?}"
    );
    Ok(())
}

/// OpenSpec change `agents-table-copy`: a table's two buttons sit in a
/// header above its head, inside its frame, side by side at its end; in a
/// 160px column both show whole, one under the other, inside the frame.
pub(crate) async fn table_copy_header_places_its_buttons(c: &mut Checker) -> Check {
    let wide = c.reveal("table-copy:wide").await?;
    let (markdown, html) = (c.hit_target("table-copy-wide:Markdown")?, c.hit_target("table-copy-wide:Html")?);
    ensure!(
        wide.contains(&markdown.origin) && wide.contains(&html.origin),
        "the buttons ({markdown:?}, {html:?}) aren't inside the frame {wide:?}"
    );
    ensure!((markdown.top() - html.top()).abs() <= HALF && markdown.right() <= html.left(), "side by side in a wide table: {markdown:?} {html:?}");
    ensure!(html.top() < wide.top() + wide.size.height / 2., "the buttons aren't in a header above the rows: {html:?} in {wide:?}");
    let narrow = c.reveal("table-copy:narrow").await?;
    let (markdown, html) = (c.hit_target("table-copy-narrow:Markdown")?, c.hit_target("table-copy-narrow:Html")?);
    for button in [markdown, html] {
        ensure!(
            narrow.contains(&button.origin) && narrow.contains(&point(button.right() - px(1.), button.bottom() - px(1.))),
            "{button:?} isn't whole inside the narrow table {narrow:?}"
        );
    }
    ensure!(html.top() >= markdown.bottom(), "wrapped, one under the other: {markdown:?} {html:?}");
    Ok(())
}

/// A press on a table's button asks the owner for that table in that form
/// and leaves focus where it was.
pub(crate) async fn table_copy_press(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    c.reveal("table-copy:wide").await?;
    let (markdown, html) = (c.hit_target("table-copy-wide:Markdown")?, c.hit_target("table-copy-wide:Html")?);
    c.press(center(html)).await?;
    c.press(center(markdown)).await?;
    let log = c.with(|gallery, _, _| gallery.response_log.clone())?;
    ensure!(
        log.ends_with(&["table:0.0.Html".to_string(), "table:0.0.Markdown".to_string()]),
        "the buttons told the gallery {log:?}"
    );
    ensure!(c.focused_name("behind")?, "a press on a copy button moved focus");
    Ok(())
}

/// A long table's pieces, each its own block, one under another: they
/// meet with no gap, at the same edges, the first (with the head)
/// taller than the last, which has as many rows and no head.
pub(crate) async fn table_pieces_join(c: &mut Checker) -> Check {
    c.reveal("table-piece:last").await?;
    let first = c.recorded("table-piece:first")?;
    let middle = c.recorded("table-piece:middle")?;
    let last = c.recorded("table-piece:last")?;
    for (above, below) in [(first, middle), (middle, last)] {
        // Snapped where the reveal leaves them, two pieces can meet a
        // pixel apart.
        ensure!((below.top() - above.bottom()).abs() <= SNAPPED, "a gap between pieces: {above:?} {below:?}");
        ensure!((below.left() - above.left()).abs() <= HALF, "the pieces' edges differ: {above:?} {below:?}");
        ensure!((below.size.width - above.size.width).abs() <= HALF, "the pieces' widths differ: {above:?} {below:?}");
    }
    ensure!(first.size.height > last.size.height, "the first piece ({first:?}) has no head over the last's ({last:?}) rows");
    Ok(())
}
