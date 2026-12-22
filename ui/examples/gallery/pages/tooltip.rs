//! The Tooltip page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn tooltip_section(&self, cx: &mut Context<Self>) -> Div {
        let tooltips = div()
            .flex()
            .items_center()
            .gap_3()
            .child(label("Tooltips", cx))
            .child(recorded(
                // As a tab strip's new-tab button: a legible stroke.
                Button::icon_only("tip-new", Icon::Plus, "New tab")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::IconSm)
                    .icon_min_stroke(brindle_ui::LEGIBLE_ICON_STROKE)
                    .on_click(self.count("tip-new"))
                    .tooltip_for("New tab", Some("ctrl-shift-t".into())),
                "tip-new",
                &self.records,
            ))
            .child(recorded(
                // The text is worked out when the tooltip shows.
                Button::icon_only("tip-find", Icon::Search, "Find")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::IconSm)
                    .tooltip_with(|_, _| Tooltip::new("Find").shortcut("ctrl-shift-f")),
                "tip-find",
                &self.records,
            ))
            .child(Button::new("tip-save", "Save").variant(ButtonVariant::Outline).tooltip_for("Save the profile", None))
            .child(recorded(
                Button::new("tip-disabled", "Disabled")
                    .variant(ButtonVariant::Outline)
                    .disabled(true)
                    .tooltip_for("Never shown", None),
                "tip-disabled",
                &self.records,
            ))
            .child(
                div()
                    .id("tip-text")
                    .text_color(cx.ui_theme().muted_foreground)
                    .child("Hover me (a plain element)")
                    .tooltip_for("Any stateful element", None),
            );
        let look = div()
            .flex()
            .items_center()
            .gap_3()
            .child(label("Tooltip look", cx))
            .child(Tooltip::new("New tab").shortcut("ctrl-shift-t"))
            .child(Tooltip::new("Close tab"))
            .child(Tooltip::new("Split").shortcut("ctrl-k ctrl-v"));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Tooltip", cx))
            .child(tooltips)
            .child(look)
    }
}

pub(crate) async fn tooltip_hover_and_press(c: &mut Checker) -> Check {
    let at = center(c.reveal("tip-new").await?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    let before = c.pixel(sample).await?;
    ensure!(!near(before, tooltip), "the tooltip's colour {tooltip:?} shows at {sample:?} before any hover");
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on the button showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
    let clicks = c.clicks("tip-new")?;
    c.press(at).await?;
    ensure!(c.clicks("tip-new")? == clicks + 1, "the press under the tooltip didn't click the button");
    let after = c.pixel(sample).await?;
    ensure!(!near(after, tooltip), "the tooltip stayed up after a press ({after:?})");
    Ok(())
}

pub(crate) async fn tooltip_escape(c: &mut Checker) -> Check {
    let at = center(c.reveal("tip-find").await?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on the button showed {shown:?}, not the tooltip {tooltip:?}");
    c.key("escape").await?;
    let after = c.pixel(sample).await?;
    ensure!(!near(after, tooltip), "the tooltip stayed up after Escape ({after:?})");
    Ok(())
}

pub(crate) async fn tooltip_disabled(c: &mut Checker) -> Check {
    let at = center(c.reveal("tip-disabled").await?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(!near(shown, tooltip), "a disabled button showed a tooltip ({shown:?})");
    Ok(())
}
