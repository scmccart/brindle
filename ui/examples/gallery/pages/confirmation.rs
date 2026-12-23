//! The Confirmation page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn confirmation_section(&self, cx: &mut Context<Self>) -> Div {
        let gallery = cx.weak_entity();
        // A pending request is a risk (Brindle's permission rows): the
        // destructive tone while requested, the default tone once answered.
        let permission = Confirmation::new("demo-permission", "Run `cargo test --workspace`?", self.permission.clone())
            .tone(ConfirmationTone::Destructive)
            .action(
                ConfirmationAction::new("Allow once")
                    .key("allow-once")
                    .variant(ButtonVariant::Destructive)
                    .focus(&self.handle("confirm-allow")),
            )
            .action(ConfirmationAction::new("Reject").key("reject").focus(&self.handle("confirm-reject")))
            .hit_targets(|key| format!("permission:{}", key.as_str()).into())
            .on_action(move |key, _, cx| {
                let (label, state): (SharedString, fn(SharedString) -> ConfirmationState) = match key.as_str() {
                    "allow-once" => ("Allow once".into(), |label| ConfirmationState::Accepted { label }),
                    _ => ("Reject".into(), |label| ConfirmationState::Rejected { label }),
                };
                gallery
                    .update(cx, |gallery, cx| {
                        gallery.permission_log.push(label.to_string());
                        gallery.permission = state(label);
                        cx.notify();
                    })
                    .ok();
            });
        // An answered destructive request draws as a plain one.
        let answered = Confirmation::new(
            "demo-permission-answered",
            "Write `.github/workflows/build-windows.yml`?",
            ConfirmationState::Accepted { label: "Allow once".into() },
        )
        .tone(ConfirmationTone::Destructive);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Confirmation", cx))
            .child(permission)
            .child(recorded(answered, "permission-answered", &self.records))
    }
}

/// The spec's "Requested" and "Answered": space on the focused Reject
/// asks for it; answered, the outcome shows and the buttons are no
/// stops.
pub(crate) async fn confirmation_space_on_reject(c: &mut Checker) -> Check {
    c.focus("confirm-reject").await?;
    c.key("space").await?;
    let (log, state) = c.with(|gallery, _, _| (gallery.permission_log.clone(), gallery.permission.clone()))?;
    ensure!(log == ["Reject"], "space on Reject asked {log:?}");
    ensure!(
        state == ConfirmationState::Rejected { label: "Reject".into() },
        "the permission is {state:?}, not rejected with Reject"
    );
    let reject = c.handle("confirm-reject")?;
    let listed = c.with(move |gallery, _, cx| {
        use brindle_ui::FocusStops as _;
        gallery.stops(cx).contains(&reject)
    })?;
    ensure!(!listed, "an answered permission's button is still a stop");
    Ok(())
}

/// A double click's second click presses no action: it may have been meant
/// for a request that left the list. A first click does.
pub(crate) async fn confirmation_second_click(c: &mut Checker) -> Check {
    let at = center(c.hit_target("permission:allow-once")?);
    c.click(at, 2).await?;
    let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
    ensure!(log.is_empty(), "a double click's second click asked {log:?}");
    c.click(at, 1).await?;
    let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
    ensure!(log == ["Allow once"], "a click on Allow once asked {log:?}");
    Ok(())
}

/// The spec's "Destructive tone": requested, the frame is the tint with
/// the destructive border and the warning icon; answered, it is the
/// default tone's, and the answered demo row reads the card colour
/// inside its border (a pixel read, on Windows).
pub(crate) async fn confirmation_destructive_answered(c: &mut Checker) -> Check {
    use brindle_ui::{ConfirmationState, ConfirmationTone, confirmation_frame};
    let tokens = c.with(|_, _, cx| cx.window_theme())?;
    let requested = confirmation_frame(ConfirmationTone::Destructive, &ConfirmationState::Requested, &tokens);
    ensure!(
        requested.warning && requested.background == tokens.destructive_tint && requested.border == tokens.destructive,
        "a requested destructive confirmation draws {requested:?}"
    );
    let answered = ConfirmationState::Accepted { label: "Allow once".into() };
    let frame = confirmation_frame(ConfirmationTone::Destructive, &answered, &tokens);
    let plain = confirmation_frame(ConfirmationTone::Default, &answered, &tokens);
    ensure!(frame == plain, "an answered destructive confirmation draws {frame:?}, not the default {plain:?}");
    let bounds = c.reveal("permission-answered").await?;
    // Inside the border, in the padding left of the title.
    let sample = point(bounds.left() + px(4.), bounds.top() + bounds.size.height / 2.);
    match c.pixel(sample).await {
        Ok(shown) => {
            let expected = over(tokens.card, tokens.background);
            ensure!(near(shown, expected), "the answered row at {sample:?} is {shown:?}, not the card {expected:?}");
            Ok(())
        }
        // Where the window's pixels can't be read: the frame's decision is
        // checked.
        Err(Failure::Skip(_)) => Ok(()),
        Err(failure) => Err(failure),
    }
}
