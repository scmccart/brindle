//! The Conversation page.

use crate::*;
use crate::check::*;

/// One item of the demo conversation.
#[derive(Clone)]
pub(crate) enum DemoItem {
    Message(MessageFrom, BubblePart, SharedString),
    Tool(Icon, &'static str, TraceStatus),
}

pub(crate) fn demo_conversation() -> Vec<DemoItem> {
    use DemoItem::{Message, Tool};
    let mut items = vec![
        Message(MessageFrom::User, BubblePart::Whole, "Why does the build fail on Windows?".into()),
        Tool(Icon::FileText, "Read build-windows.yml", TraceStatus::Plain),
        Tool(Icon::Terminal, "cargo build --release --locked --target x86_64-pc-windows-msvc", TraceStatus::Error),
        Message(MessageFrom::Assistant, BubblePart::First, "The release build needs the SDK's fxc.exe.".into()),
        Message(
            MessageFrom::Assistant,
            BubblePart::Middle,
            "It is looked for on PATH, then in SDK 10.0.26100.0, then where GPUI_FXC_PATH says.".into(),
        ),
        Message(MessageFrom::Assistant, BubblePart::Last, "Set GPUI_FXC_PATH from the runner's newest SDK.".into()),
    ];
    for n in 1..=6 {
        items.push(Message(MessageFrom::User, BubblePart::Whole, format!("Another question, number {n}.").into()));
        items.push(Message(MessageFrom::Assistant, BubblePart::Whole, format!("Another answer,\nnumber {n}.").into()));
    }
    items
}

pub(crate) fn render_demo_item(item: &DemoItem, ix: usize) -> gpui::AnyElement {
    let item = match item {
        DemoItem::Message(from, part, text) => {
            let message = Message::text(("demo-message", ix), *from, text.clone()).part(*part);
            let message = match (from, part) {
                (MessageFrom::Assistant, BubblePart::Whole | BubblePart::Last) => message.action(
                    Button::icon_only(("demo-copy", ix), Icon::Copy, "Copy")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconXs)
                        .tooltip_for("Copy", None),
                ),
                (MessageFrom::Assistant, BubblePart::First | BubblePart::Middle) | (MessageFrom::User, _) => message,
            };
            message.into_any_element()
        }
        DemoItem::Tool(icon, title, status) => {
            div().py_1().child(Tool::new(TraceIcon::Icon(*icon), *title, *status)).into_any_element()
        }
    };
    div().px_4().child(item).into_any_element()
}

/// The demo conversation's top row: an agent zone's "Earlier messages"
/// while it loads, its loader still.
pub(crate) fn render_demo_top_row(cx: &App) -> gpui::AnyElement {
    let t = cx.ui_theme();
    div()
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .text_size(px(12.))
        .text_color(t.muted_foreground)
        .child(Spinner::new().id("loading-earlier").color(t.muted_foreground))
        .child("Earlier messages")
        .into_any_element()
}

impl Gallery {
    pub(crate) fn conversation_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let records = &self.records;
        let parts = div()
            .w(px(LAYOUT_ROW))
            .flex()
            .flex_col()
            .child(
                Message::new("layout-short", MessageFrom::Assistant)
                    .part(BubblePart::First)
                    .child(recorded(div().child("Short."), "parts:short", records)),
            )
            .child(
                Message::new("layout-long", MessageFrom::Assistant).part(BubblePart::Last).child(recorded(
                    div().child(
                        "A paragraph longer than the row is wide, which wraps inside the bubble rather than \
                         widening it, so both parts keep the row's width and their edges line up.",
                    ),
                    "parts:long",
                    records,
                )),
            )
            .child(Message::new("layout-user", MessageFrom::User).child(recorded(div().child("ok"), "parts:user", records)));
        let [reason, reference] = &self.narrow_prompts;
        let reasons = div()
            .flex()
            .items_start()
            .gap_6()
            .child(div().w(px(LAYOUT_NARROW)).child(recorded(reason.clone(), "reason:long", records)))
            .child(div().w(px(LAYOUT_NARROW)).child(recorded(reference.clone(), "reason:x", records)))
            .child(recorded(div().text_size(rems(0.75)).child("x"), "line:xs", records));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Conversation", cx))
            .child(
                div()
                    .w(px(480.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .h(px(260.))
                            .flex()
                            .flex_col()
                            .rounded(t.radius_lg())
                            .border_1()
                            .border_color(t.border)
                            .overflow_hidden()
                            .child(self.conversation.clone()),
                    )
                    .children({
                        // AI Elements' Suggestion above the prompt
                        // input, a press logged as `suggest:KEY`;
                        // as in the agent zone, shown only while the
                        // prompt input is idle.
                        let gallery = cx.weak_entity();
                        self.prompt_idle(cx).then(|| Suggestions::new("demo-suggestions")
                            .suggestion(
                                Suggestion::new("Run the tests and fix what fails")
                                    .key("tests")
                                    .focus(&self.handle("suggestion")),
                            )
                            .on_suggest(move |key, _, cx| {
                                let key = key.as_str().to_string();
                                gallery
                                    .update(cx, |gallery, cx| {
                                        gallery.prompt_log.push(format!("suggest:{key}"));
                                        cx.notify();
                                    })
                                    .ok();
                            }))
                    })
                    .child(recorded(self.prompt.clone(), "prompt-input", &self.records))
                    .child(self.full_prompt.clone()),
            )
            .child(parts)
            .child(reasons)
    }
}

/// The prompt input's text, cursor and what it asked the gallery.
fn prompt_state(c: &mut Checker) -> Result<(String, usize, Vec<String>), Failure> {
    c.with(|gallery, _, cx| {
        let area = gallery.prompt.read(cx).area().read(cx);
        (area.text().to_string(), area.cursor(), gallery.prompt_log.clone())
    })
}

async fn focus_prompt(c: &mut Checker) -> Result<(), Failure> {
    let handle = c.with(|gallery, _, cx| gallery.prompt.focus_handle(cx))?;
    c.focus_handle(&handle).await
}

async fn type_text(c: &mut Checker, text: &str) -> Result<(), Failure> {
    for ch in text.chars() {
        c.key(&ch.to_string()).await?;
    }
    Ok(())
}

/// The `text-input` scenarios keys drive in a text area, through the
/// app's keymap: shift-enter breaks the line, up and down keep the
/// column, and enter goes on to the owner.
pub(crate) async fn textarea_line_keys(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    type_text(c, "abc").await?;
    c.key("shift-enter").await?;
    type_text(c, "d").await?;
    let (text, cursor, _) = prompt_state(c)?;
    ensure!(text == "abc\nd" && cursor == 5, "shift-enter and d gave {text:?} at {cursor}");
    c.key("up").await?;
    let (_, cursor, _) = prompt_state(c)?;
    ensure!(cursor == 1, "up from the second line's column 1 went to {cursor}, not 1");
    c.key("end").await?;
    c.key("down").await?;
    let (_, cursor, _) = prompt_state(c)?;
    ensure!(cursor == 5, "down from the end of `abc` went to {cursor}, not the end of `d` (5)");
    Ok(())
}

/// The spec's "Blank text", then enter with text submits it, and the
/// gallery, as owner, clears the draft.
pub(crate) async fn prompt_enter_submits_and_blank_asks_nothing(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    c.key("enter").await?;
    c.key("space").await?;
    c.key("enter").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log.is_empty(), "enter in a blank prompt asked {log:?}");
    ensure!(text == " ", "the blank prompt's text is {text:?}");
    let items = c.with(|gallery, _, _| gallery.conversation_items.borrow().len())?;
    type_text(c, "hi").await?;
    c.key("enter").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log == [" hi"].map(|t| format!("submit:{t}")), "enter with text asked {log:?}");
    ensure!(text.is_empty(), "the owner's clear left {text:?}");
    let after = c.with(|gallery, _, cx| (gallery.conversation_items.borrow().len(), gallery.conversation.read(cx).follow()))?;
    ensure!(after == (items + 1, Follow::AtEnd), "the conversation is {after:?}, not one longer and at its end");
    Ok(())
}

/// The spec's "Stop while streaming", by its keys: escape in the text
/// area and enter on the stop button ask to stop; ready, escape asks
/// nothing.
pub(crate) async fn prompt_stop_while_streaming(c: &mut Checker) -> Check {
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_status(PromptStatus::Streaming, cx)))?;
    focus_prompt(c).await?;
    c.key("escape").await?;
    let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).stop_button())?;
    let Some(stop) = stop else { fail!("streaming, the prompt input has no stop button") };
    // The stop button is the page's last stop: Tab from the prompt, with
    // no queued row or reason line, lands on it.
    focus_prompt(c).await?;
    c.key("tab").await?;
    ensure!(c.focused(&stop)?, "Tab from the prompt input didn't reach the stop button");
    c.key("enter").await?;
    let (_, _, log) = prompt_state(c)?;
    ensure!(log == ["stop", "stop"], "escape and enter on the stop button asked {log:?}");
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_status(PromptStatus::Ready, cx)))?;
    focus_prompt(c).await?;
    c.key("escape").await?;
    let (_, _, log) = prompt_state(c)?;
    ensure!(log.len() == 2, "escape while ready asked {log:?}");
    Ok(())
}

/// The spec's "Queued row" and "Held row", by keys: the row's buttons
/// follow the text area in Tab order, each asks the owner, and the
/// draft is untouched.
pub(crate) async fn prompt_queue_row(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    type_text(c, "draft").await?;
    let held = Queued::Held { text: "next".into(), reason: "the turn was stopped".into(), resend: Resend::Available };
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_queued(Some(held), cx)))?;
    c.tick().await;
    let stops = c.with(|gallery, _, cx| gallery.prompt.read(cx).row_stops())?;
    ensure!(stops.len() == 2, "a held row has {} stops, not send again and discard", stops.len());
    c.key("tab").await?;
    ensure!(c.focused(&stops[0])?, "Tab from the text area didn't reach send again");
    c.key("space").await?;
    c.key("tab").await?;
    ensure!(c.focused(&stops[1])?, "Tab from send again didn't reach discard");
    c.key("enter").await?;
    let waiting = Queued::waiting("next");
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_queued(Some(waiting), cx)))?;
    c.tick().await;
    let stops = c.with(|gallery, _, cx| gallery.prompt.read(cx).row_stops())?;
    ensure!(stops.len() == 1, "a waiting row has {} stops, not its remove button", stops.len());
    c.focus_handle(&stops[0]).await?;
    c.key("space").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log == ["resend", "remove", "remove"], "the row's buttons asked {log:?}");
    ensure!(text == "draft", "the row changed the draft to {text:?}");
    Ok(())
}

/// The spec's "Action after the reason", by keys: disabled with a reason
/// and an action, Tab from the text area reaches the action, enter and
/// space on it ask the owner, and the draft is untouched; taken away,
/// it is no stop.
pub(crate) async fn prompt_reason_action(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    type_text(c, "draft").await?;
    c.with(|gallery, _, cx| {
        gallery.prompt.update(cx, |prompt, cx| {
            prompt.set_status(PromptStatus::Disabled, cx);
            prompt.set_reason(Some("the agent has exited".into()), cx);
            prompt.set_action(Some("Continue conversation".into()), cx);
        })
    })?;
    c.tick().await;
    let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).action_stop())?;
    let Some(stop) = stop else { fail!("with an action, the prompt input has no action stop") };
    c.key("tab").await?;
    ensure!(c.focused(&stop)?, "Tab from the text area didn't reach the action");
    c.key("enter").await?;
    c.key("space").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log == ["action", "action"], "enter and space on the action asked {log:?}");
    ensure!(text == "draft", "the action changed the draft to {text:?}");
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_action(None, cx)))?;
    c.tick().await;
    let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).action_stop())?;
    ensure!(stop.is_none(), "the action taken away is still a stop");
    Ok(())
}

/// The spec's "Prompt input suggestions" and "Prompt input footer
/// items", by keys: while suggestions show, down, tab, enter and escape
/// ask the owner and leave the text and focus alone; taken away, Tab
/// from the text area passes the footer by.
pub(crate) async fn prompt_suggestions_and_footer(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    type_text(c, "/co").await?;
    let row = |key: &str| brindle_ui::Suggestion {
        key: key.to_string().into(),
        label: format!("/{key}").into(),
        hint: None,
        description: Some("a command".into()),
        badge: (key == "context").then(|| "Brindle".into()),
    };
    // Grouped under headings (Command's `CommandGroup`), the
    // highlight moving across them by the owner's keys.
    let rows = brindle_ui::Suggestions {
        rows: vec![row("compact"), row("context")],
        highlighted: 0,
        headings: vec![("Commands".into(), 0), ("Skills".into(), 1)],
    };
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_suggestions(Some(rows), cx)))?;
    c.tick().await;
    for key in ["down", "tab", "enter", "escape"] {
        c.key(key).await?;
    }
    let (text, _, log) = prompt_state(c)?;
    let asked = ["Down", "Tab", "Enter", "Escape"].map(|key| format!("suggestion-key:{key}"));
    ensure!(log == asked, "the keys asked {log:?}");
    ensure!(text == "/co", "the keys changed the text to {text:?}");
    let area = c.with(|gallery, _, cx| gallery.prompt.focus_handle(cx))?;
    ensure!(c.focused(&area)?, "the text area lost focus to the suggestions");
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_suggestions(None, cx)))?;
    c.tick().await;
    let stops = c.with(|gallery, _, cx| {
        let prompt = gallery.prompt.read(cx);
        (prompt.row_stops().len(), prompt.action_stops().len(), prompt.footer().len())
    })?;
    ensure!(stops == (0, 0, 4), "the footer's items are {stops:?}, not four items and no stops");
    Ok(())
}

/// The spec's "Prompt input attachments", "Tab skips them": the
/// gallery's prompt shows its three attachments (a command's output, a
/// file and a pasted image with its picture), and the window's focus
/// stops are the same with them as without.
pub(crate) async fn prompt_attachments_add_no_stops(c: &mut Checker) -> Check {
    use brindle_ui::FocusStops as _;
    let (shown, with) = c.with(|gallery, _, cx| (gallery.prompt.read(cx).attachments().to_vec(), gallery.stops(cx)))?;
    ensure!(shown.len() == 3, "the prompt shows {} attachments, not 3", shown.len());
    let pictures = shown.iter().filter(|item| item.picture.is_some()).count();
    ensure!(pictures == 1, "the prompt's attachments carry {pictures} pictures, not the pasted image's one");
    let restore = shown.clone();
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_attachments(Vec::new(), cx)))?;
    c.tick().await;
    let without = c.with(|gallery, _, cx| gallery.stops(cx))?;
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_attachments(restore, cx)))?;
    c.tick().await;
    ensure!(with == without, "the attachments changed the stops: {} with, {} without", with.len(), without.len());
    Ok(())
}

/// The spec's "Suggestion": the button is the stop right after the
/// prompt input, and enter on it asks the owner with its key.
pub(crate) async fn suggestion_after_the_prompt_input(c: &mut Checker) -> Check {
    let suggestion = c.handle("suggestion")?;
    let after = c.with(move |gallery, _, cx| {
        use brindle_ui::FocusStops as _;
        let stops = gallery.stops(cx);
        let prompt = gallery.prompt.read(cx).focus_handle(cx);
        stops.iter().position(|stop| *stop == prompt).map(|at| stops.get(at + 1) == Some(&suggestion))
    })?;
    ensure!(after == Some(true), "the suggestion isn't the stop after the prompt input ({after:?})");
    c.focus("suggestion").await?;
    c.key("enter").await?;
    let log = c.with(|gallery, _, _| gallery.prompt_log.clone())?;
    ensure!(log.last().map(String::as_str) == Some("suggest:tests"), "enter on the suggestion asked {log:?}");
    Ok(())
}

/// The spec's "Scrolled away": paged up, an item added at the end
/// leaves the list's position alone; the end follows again after.
pub(crate) async fn scroller_keeps_the_view_while_away(c: &mut Checker) -> Check {
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
    c.tick().await;
    let top = |c: &mut Checker| {
        c.with(|gallery, _, cx| {
            let s = gallery.conversation.read(cx);
            let top = s.scroll_top();
            (s.follow(), top.item_ix, top.offset_in_item)
        })
    };
    let before = top(c)?;
    ensure!(before.0 == Follow::Away, "a page up left the scroller following its end");
    c.with(|gallery, _, cx| {
        let count = {
            let mut items = gallery.conversation_items.borrow_mut();
            items.push(crate::DemoItem::Message(
                brindle_ui::MessageFrom::Assistant,
                brindle_ui::BubblePart::Whole,
                "A late answer.".into(),
            ));
            items.len()
        };
        gallery.conversation.update(cx, |s, cx| s.splice(count - 1..count - 1, 1, cx));
    })?;
    c.tick().await;
    let after = top(c)?;
    ensure!(after == before, "an item added while away moved the list from {before:?} to {after:?}");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    let end = top(c)?;
    ensure!(end.0 == Follow::AtEnd, "scrolling to the end didn't follow it ({end:?})");
    Ok(())
}

/// The spec's "The item at the top grows": scrolled away with an item's
/// middle at the view's top, that item replaced by a longer one keeps
/// the view where it was (the same item, the same offset into it).
pub(crate) async fn scroller_top_item_grows(c: &mut Checker) -> Check {
    let top = |c: &mut Checker| {
        c.with(|gallery, _, cx| {
            let s = gallery.conversation.read(cx);
            let top = s.scroll_top();
            (s.follow(), top.item_ix, top.offset_in_item)
        })
    };
    let mut before = top(c)?;
    for _ in 0..20 {
        if before.0 == Follow::Away && before.2 > px(0.) && before.1 > 0 {
            break;
        }
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
        c.tick().await;
        before = top(c)?;
    }
    ensure!(before.0 == Follow::Away && before.2 > px(0.) && before.1 > 0, "no item's middle at the top: {before:?}");
    c.with(|gallery, _, cx| {
        // The list's item 0 is the top row: the owner's index is one less.
        let ix = before.1 - 1;
        gallery.conversation_items.borrow_mut()[ix] = crate::DemoItem::Message(
            brindle_ui::MessageFrom::Assistant,
            brindle_ui::BubblePart::Whole,
            "A message that grew while it was read, ".repeat(40).into(),
        );
        gallery.conversation.update(cx, |s, cx| s.splice(ix..ix + 1, 1, cx));
    })?;
    c.tick().await;
    c.tick().await;
    let after = top(c)?;
    ensure!(after == before, "the item at the top grew and the view moved from {before:?} to {after:?}");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    Ok(())
}

/// Paging up from the end reaches the top row ("Earlier messages"),
/// which says so; scrolling to the end takes it out of view again.
pub(crate) async fn scroller_pages_up_to_the_top_row(c: &mut Checker) -> Check {
    let in_view = |c: &mut Checker| c.with(|gallery, _, cx| gallery.conversation.read(cx).top_row_in_view());
    ensure!(!in_view(c)?, "the top row is in view at the conversation's end");
    for _ in 0..20 {
        if in_view(c)? {
            break;
        }
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
        c.tick().await;
    }
    ensure!(in_view(c)?, "paging up never brought the top row into view");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    c.tick().await;
    ensure!(!in_view(c)?, "the top row stayed in view at the end");
    Ok(())
}

/// The spec's "Parts of different lengths", "The other side fills the
/// row" and "The person's bubble fits its text", with the platform's
/// fonts: an agent's two parts (`Short.` and a paragraph wider than the
/// row) have the row's width and the same edges; the person's `ok` is
/// narrower than half the row, at its end.
pub(crate) async fn message_parts_line_up(c: &mut Checker) -> Check {
    let short = c.recorded("parts:short")?;
    let long = c.recorded("parts:long")?;
    let user = c.recorded("parts:user")?;
    // An agent's ghost bubble has no border and no padding: its text
    // is as wide as the row.
    let inside = px(crate::LAYOUT_ROW);
    ensure!((short.size.width - inside).abs() <= HALF, "the short part is {short:?}, not the row's width");
    ensure!(
        (short.left() - long.left()).abs() <= HALF && (short.right() - long.right()).abs() <= HALF,
        "the parts' edges don't line up: {short:?} over {long:?}"
    );
    ensure!(long.size.height > short.size.height, "the long part ({long:?}) didn't wrap");
    ensure!(user.size.width < px(crate::LAYOUT_ROW / 2.), "the person's ok is {user:?}, wider than half the row");
    // The person's muted bubble pads its text px-3, at the row's end.
    ensure!(
        (user.right() - (short.right() - px(12.))).abs() <= HALF,
        "the person's ok ({user:?}) isn't at the row's end ({short:?}) inside its bubble's px-3"
    );
    Ok(())
}

/// Short trails placed straight in a flex column, and the login
/// choices: their text is painted where their boxes are, on one line,
/// not a letter a line spilling below. Reads painted pixels: a box can
/// be right while its text was laid out at another width.
pub(crate) async fn text_paints_inside_its_box(c: &mut Checker) -> Check {
    for (name, page) in [
        ("breadcrumb:alone", Page::Breadcrumb),
        ("breadcrumb:link", Page::Breadcrumb),
        ("breadcrumb:deep", Page::Breadcrumb),
        ("breadcrumb:waiting", Page::Breadcrumb),
        ("login-choices", Page::RadioGroup),
    ] {
        c.open_page(page).await?;
        c.reveal(name).await?;
        let bounds = c.recorded(name)?;
        // The row just below the box, in the column's 12px gap: ink
        // there is text that spilled out of the box.
        let below = bounds.bottom() + px(6.);
        let bg = c.pixel(point(bounds.right() - px(2.), below)).await?;
        let row: Vec<_> = (0..100).map(|i| point(bounds.left() + px(2. + i as f32 * 3.), below)).collect();
        let spilled = c.pixels(&row).await?.into_iter().filter(|p| *p != bg).count();
        ensure!(spilled == 0, "{name} {bounds:?}: {spilled} inked pixels just below its box, its text spilled out");
        if name.starts_with("breadcrumb") {
            // Its first item's text reaches across, not down: ink 40px
            // in from its start on the middle line.
            let middle = bounds.top() + bounds.size.height / 2.;
            let across: Vec<_> = (0..12).map(|i| point(bounds.left() + px(28. + i as f32 * 2.), middle)).collect();
            let inked = c.pixels(&across).await?.into_iter().filter(|p| *p != bg).count();
            ensure!(inked > 0, "{name} {bounds:?}: no ink 28-50px along its middle line, its text isn't across");
        }
    }
    Ok(())
}

/// The spec's "Reason line in a narrow input", with the platform's
/// fonts: a 240px prompt input's `connecting to the terminal server` is
/// at most a line taller than a one-letter reason's input (so on at
/// most two lines), and the input stays in its column.
pub(crate) async fn prompt_reason_wraps(c: &mut Checker) -> Check {
    let long = c.recorded("reason:long")?;
    let short = c.recorded("reason:x")?;
    let line = c.recorded("line:xs")?;
    ensure!(
        long.size.height <= short.size.height + line.size.height + HALF,
        "the reason's input is {long:?}, more than a line ({line:?}) taller than a one-letter reason's ({short:?})"
    );
    ensure!(long.size.width <= px(crate::LAYOUT_NARROW) + HALF, "the reason pushed its input to {long:?}");
    Ok(())
}
