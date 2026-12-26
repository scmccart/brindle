//! The Prompt Input page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn prompt_input_section(&self, cx: &mut Context<Self>) -> Div {
        let records = &self.records;
        // Two narrow disabled inputs: a reason that wraps, and a one-letter
        // one to measure it against, with a line of the reason's own text
        // size (the reason line's `text-sm`), which is what a wrap adds.
        let [reason, reference] = &self.narrow_prompts;
        let reasons = div()
            .flex()
            .items_start()
            .gap_6()
            .child(div().w(px(LAYOUT_NARROW)).child(recorded(reason.clone(), "reason:long", records)))
            .child(div().w(px(LAYOUT_NARROW)).child(recorded(reference.clone(), "reason:x", records)))
            .child(recorded(div().text_size(rems(0.875)).child("x"), "line:sm", records));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Prompt Input", cx))
            .child(
                div()
                    .w(px(480.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(recorded(self.prompt.clone(), "prompt-input", records))
                    // Its Context alone in the footer.
                    .child(self.full_prompt.clone())
                    // A pasted text's attachment, and its token (G37).
                    .child(self.token_prompt.clone()),
            )
            .child(reasons)
    }
}

/// The prompt input's text, cursor and what it asked the gallery.
pub(crate) fn prompt_state(c: &mut Checker) -> Result<(String, usize, Vec<String>), Failure> {
    c.with(|gallery, _, cx| {
        let area = gallery.prompt.read(cx).area().read(cx);
        (area.text().to_string(), area.cursor(), gallery.prompt_log.clone())
    })
}

pub(crate) async fn focus_prompt(c: &mut Checker) -> Result<(), Failure> {
    let handle = c.with(|gallery, _, cx| gallery.prompt.focus_handle(cx))?;
    c.focus_handle(&handle).await
}

pub(crate) async fn type_text(c: &mut Checker, text: &str) -> Result<(), Failure> {
    for ch in text.chars() {
        c.key(&ch.to_string()).await?;
    }
    Ok(())
}

/// The spec's "Tab fills the prompt with the prediction", by its keys: the
/// page's second prompt input shows its prediction as ghost text with its
/// key hint, enter on it asks nothing, tab fills the input with the whole
/// prediction and asks nothing, and a second tab moves focus on.
pub(crate) async fn prompt_ghost_text_tab_fills(c: &mut Checker) -> Check {
    let handle = c.with(|gallery, _, cx| gallery.full_prompt.focus_handle(cx))?;
    c.focus_handle(&handle).await?;
    let state = |c: &mut Checker| {
        c.with(|gallery, _, cx| {
            let prompt = gallery.full_prompt.read(cx);
            (prompt.text(cx).to_string(), prompt.ghost_visible(cx), gallery.prompt_log.len())
        })
    };
    let (text, shown, asked) = state(c)?;
    ensure!(text.is_empty() && shown, "the second prompt input holds {text:?}, ghost text showing: {shown}");
    c.key("enter").await?;
    let (text, shown, after) = state(c)?;
    ensure!(text.is_empty() && shown && after == asked, "enter on ghost text changed {text:?}, shown {shown}, or asked the owner");
    c.key("tab").await?;
    let (text, shown, after) = state(c)?;
    ensure!(text == GHOST_DEMO && !shown, "tab left {text:?} with the ghost text shown: {shown}");
    ensure!(after == asked, "tab asked the owner");
    ensure!(c.focused(&handle)?, "tab moved focus off the filled input");
    c.key("tab").await?;
    ensure!(!c.focused(&handle)?, "a second tab left focus in the input");
    // Back as it was: the input empty, the ghost text showing again.
    c.with(|gallery, _, cx| gallery.full_prompt.update(cx, |prompt, cx| prompt.set_text("", cx)))?;
    let (_, shown, _) = state(c)?;
    ensure!(shown, "clearing the input didn't bring the ghost text back");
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
    let why = brindle_ui::HeldWhy::NotSent("the turn was stopped".into());
    let held = Queued::Held { text: "next".into(), why, resend: Resend::Available };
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
    // With the owner's offer, Send now comes first, then remove; a message
    // on its way (`Sending…`) has neither unless the owner allows removal.
    let offered = Queued::Waiting { text: "next".into(), until: None, send_now: Some("Stop the turn, then send".into()) };
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_queued(Some(offered), cx)))?;
    c.tick().await;
    let stops = c.with(|gallery, _, cx| gallery.prompt.read(cx).row_stops())?;
    ensure!(stops.len() == 2, "a row with Send now has {} stops, not Send now and remove", stops.len());
    c.focus_handle(&stops[0]).await?;
    c.key("space").await?;
    c.key("tab").await?;
    ensure!(c.focused(&stops[1])?, "Tab from Send now didn't reach remove");
    c.key("space").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log.ends_with(&["send-now".to_string(), "remove".to_string()]), "Send now and remove asked {log:?}");
    ensure!(text == "draft", "the row changed the draft to {text:?}");
    let sending = Queued::Sending { text: "next".into(), remove: None };
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_queued(Some(sending), cx)))?;
    c.tick().await;
    let stops = c.with(|gallery, _, cx| gallery.prompt.read(cx).row_stops())?;
    ensure!(stops.is_empty(), "a sending row with no removal has {} stops", stops.len());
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
    ensure!(stops == (0, 0, 7), "the footer's items are {stops:?}, not seven items and no stops");
    // A status in each of its states (G48): its menu's rows, and none while
    // it changes.
    let menus = c.with(|gallery, _, cx| {
        ["remote-on", "remote-off", "remote-busy"].map(|key| {
            let menu = gallery.prompt.read(cx).footer_menu(key);
            menu.map(|menu| menu.read(cx).entries().iter().filter_map(brindle_ui::MenuEntry::item).count())
        })
    })?;
    ensure!(menus == [Some(3), Some(1), None], "the statuses' menus have {menus:?} rows");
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

/// The spec's "Reason line in a narrow input", with the platform's
/// fonts: a 240px prompt input's `connecting to the terminal server` is
/// at most a line taller than a one-letter reason's input (so on at
/// most two lines), and the input stays in its column. A line is the
/// height of the reason's own text size, which the font sets: a wider font
/// wraps the reason where a narrower one doesn't, and neither takes more.
pub(crate) async fn prompt_reason_wraps(c: &mut Checker) -> Check {
    let long = c.recorded("reason:long")?;
    let short = c.recorded("reason:x")?;
    let line = c.recorded("line:sm")?;
    ensure!(
        long.size.height <= short.size.height + line.size.height + HALF,
        "the reason's input is {long:?}, more than a line ({line:?}) taller than a one-letter reason's ({short:?})"
    );
    ensure!(long.size.width <= px(crate::LAYOUT_NARROW) + HALF, "the reason pushed its input to {long:?}");
    Ok(())
}
