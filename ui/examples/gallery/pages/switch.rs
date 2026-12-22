//! The Switch page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn switch_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Switch", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(label("Switch", cx))
                    .child(
                        Switch::new("switch", "Switch", self.switched)
                            .focus(&self.handle("switch"))
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.switched = *on;
                                cx.notify();
                            })),
                    )
                    .child(Switch::new("switch-off", "Disabled switch", true).disabled(true).focus(&self.handle("switch-off")))
                    .child(Switch::new("switch-off-unchecked", "Disabled unchecked switch", false).disabled(true)),
            )
    }
}

pub(crate) async fn switch_space_and_enter(c: &mut Checker) -> Check {
    c.focus("switch").await?;
    let before = c.with(|gallery, _, _| gallery.switched)?;
    c.key("space").await?;
    c.key_up("space").await?;
    let after = c.with(|gallery, _, _| gallery.switched)?;
    ensure!(after == !before, "space didn't ask the owner to flip the switch");
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(c.with(|gallery, _, _| gallery.switched)? == before, "space again didn't flip it back");
    // Enter too, as Radix's switch (a plain button) takes it, unlike a
    // checkbox.
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.switched)? == !before, "enter didn't ask the owner to flip the switch");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.switched)? == before, "enter again didn't flip it back (or flipped twice)");
    Ok(())
}
