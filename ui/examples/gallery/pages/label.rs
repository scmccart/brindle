//! The Label page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn label_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Label", cx))
            .child(
                // shadcn's Label demo beside a Switch: `flex items-center
                // gap-2`, the label's click running the switch's.
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(label("Switch label", cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Switch::new("airplane", "Airplane Mode", self.airplane)
                                    .focus(&self.handle("airplane"))
                                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                                        this.airplane = *on;
                                        cx.notify();
                                    })),
                            )
                            .child(recorded(
                                Label::new("airplane-label", "Airplane Mode").on_click(cx.listener(|this, _, window, cx| {
                                    window.focus(&this.handle("airplane"), cx);
                                    this.airplane = !this.airplane;
                                    cx.notify();
                                })),
                                "airplane-label",
                                &self.records,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Switch::new("airplane-off", "Disabled Airplane Mode", true).disabled(true))
                            .child(Label::new("airplane-off-label", "Disabled").disabled(true).on_click(|_, _, _| {})),
                    ),
            )
    }
}

pub(crate) async fn label_click_runs_the_switch(c: &mut Checker) -> Check {
    let before = c.with(|gallery, _, _| gallery.airplane)?;
    let at = center(c.reveal("airplane-label").await?);
    c.press(at).await?;
    ensure!(c.with(|gallery, _, _| gallery.airplane)? == !before, "a press on the label didn't run the switch's toggle");
    ensure!(c.focused_name("airplane")?, "a press on the label didn't focus its switch");
    c.press(at).await?;
    ensure!(c.with(|gallery, _, _| gallery.airplane)? == before, "a second press on the label didn't flip it back");
    Ok(())
}
