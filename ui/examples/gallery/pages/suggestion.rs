//! The Suggestion page.

use crate::*;
use crate::check::*;

impl Gallery {
    /// AI Elements' Suggestion above the prompt input, a press logged as
    /// `suggest:KEY`; as in the agent zone, shown only while the prompt
    /// input is idle.
    pub(crate) fn suggestion_row(&self, cx: &mut Context<Self>) -> Option<Suggestions> {
        let gallery = cx.weak_entity();
        self.prompt_idle(cx).then(|| {
            Suggestions::new("demo-suggestions")
                .suggestion(Suggestion::new("Run the tests and fix what fails").key("tests").focus(&self.handle("suggestion")))
                .on_suggest(move |key, _, cx| {
                    let key = key.as_str().to_string();
                    gallery
                        .update(cx, |gallery, cx| {
                            gallery.prompt_log.push(format!("suggest:{key}"));
                            cx.notify();
                        })
                        .ok();
                })
        })
    }

    pub(crate) fn suggestion_section(&self, cx: &mut Context<Self>) -> Div {
        // Several suggestions in a row, none focusable: the draw alone.
        let several = Suggestions::new("demo-several-suggestions")
            .suggestion(Suggestion::new("Explain this error").key("explain"))
            .suggestion(Suggestion::new("Write a test").key("test"))
            .suggestion(Suggestion::new("Summarise the diff").key("summary"));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Suggestion", cx))
            .child(div().w(px(480.)).child(several))
            .child(heading("Above the prompt input, while it is idle", cx))
            .child(
                div()
                    .w(px(480.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(self.suggestion_row(cx))
                    .child(self.prompt.clone()),
            )
            .child(div().text_size(px(12.)).text_color(cx.ui_theme().muted_foreground).child(format!(
                "Prompt: {}",
                self.prompt_log.last().map_or("—", String::as_str)
            )))
    }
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
