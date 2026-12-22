//! The Alert page.

use crate::*;
use crate::check::*;

impl Gallery {
    /// Alerts: an untitled note, a heads-up, a failure and a failure with its actions.
    pub(crate) fn alert_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Alert", cx))
            .child(
                Alert::untitled("demo-alert-note")
                    .icon(Icon::Info)
                    .description("Reconnecting to the terminal server…"),
            )
            .child(
                Alert::new("demo-alert", "Heads up")
                    .description("The agent edits files in this directory."),
            )
            .child(
                Alert::new("demo-alert-failure", "Brindle could not start the agent")
                    .variant(AlertVariant::Destructive)
                    .description("npx: command not found"),
            )
            .child({
                // A failure with its actions (`AlertAction`),
                // a press logged as `alert:KEY`; as in the
                // agent zone, the actions show only while
                // the prompt input is idle.
                let gallery = cx.weak_entity();
                let mut alert = Alert::new("demo-alert-actions", "Rate limit reached")
                    .variant(AlertVariant::Destructive)
                    .description("The account's limit resets in 2 hours.");
                if self.prompt_idle(cx) {
                    alert = alert
                        .action(AlertAction::new("Retry").key("retry").focus(&self.handle("alert-retry")))
                        .action(
                            AlertAction::new("New conversation").key("new").focus(&self.handle("alert-new")),
                        );
                }
                alert.on_action(move |key, _, cx| {
                        let key = key.as_str().to_string();
                        gallery
                            .update(cx, |gallery, cx| {
                                gallery.permission_log.push(format!("alert:{key}"));
                                cx.notify();
                            })
                            .ok();
                    })
            })
    }
}

/// The spec's "Alert actions": enter on the focused Retry asks the
/// owner for `retry`, and it is a stop of the gallery's.
pub(crate) async fn alert_actions_ask_by_key(c: &mut Checker) -> Check {
    c.with(|gallery, _, _| gallery.permission_log.clear())?;
    c.focus("alert-retry").await?;
    c.key("enter").await?;
    let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
    ensure!(log == ["alert:retry"], "enter on Retry asked {log:?}");
    let retry = c.handle("alert-retry")?;
    let listed = c.with(move |gallery, _, cx| {
        use brindle_ui::FocusStops as _;
        gallery.stops(cx).contains(&retry)
    })?;
    ensure!(listed, "the alert's Retry is no stop");
    Ok(())
}
