//! The Conversation page: the messages, a suggestion and the prompt input
//! together, as an agent zone composes them. Each part has its own page.

use crate::*;
use crate::check::*;
use super::prompt_input::{focus_prompt, prompt_state, type_text};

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
    /// The messages in their scroller, a suggestion while the prompt input is
    /// idle, and the prompt input.
    pub(crate) fn conversation_section(&self, cx: &mut Context<Self>) -> Div {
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
                    .child(self.message_list(cx))
                    .children(self.suggestion_row(cx))
                    .child(recorded(self.prompt.clone(), "prompt-input", &self.records)),
            )
    }
}

/// The spec's "Blank text", then enter with text submits it, and the
/// gallery, as owner, clears the draft and adds the text to the
/// conversation, which follows its end.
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
