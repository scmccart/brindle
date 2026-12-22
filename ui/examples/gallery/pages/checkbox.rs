//! The Checkbox page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn checkbox_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Checkbox", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(label("Checkbox", cx))
                    .child(recorded(
                        Checkbox::new("checkbox", "Checkbox", self.checked)
                            .focus(&self.handle("checkbox"))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.checked = *checked;
                                cx.notify();
                            })),
                        "checkbox",
                        &self.records,
                    ))
                    .child(recorded(
                        Checkbox::new("checkbox-off", "Disabled checkbox", true)
                            .disabled(true)
                            .focus(&self.handle("checkbox-off"))
                            .on_click(self.count_toggle("checkbox-off")),
                        "checkbox-off",
                        &self.records,
                    ))
                    .child(Checkbox::new("checkbox-off-unchecked", "Disabled unchecked checkbox", false).disabled(true)),
            )
    }
}

pub(crate) async fn checkbox_space(c: &mut Checker) -> Check {
    c.focus("checkbox").await?;
    let before = c.with(|gallery, _, _| gallery.checked)?;
    c.key("space").await?;
    c.key_up("space").await?;
    let after = c.with(|gallery, _, _| gallery.checked)?;
    ensure!(after == !before, "space didn't ask the owner to flip the checkbox");
    c.key("enter").await?;
    c.key_up("enter").await?;
    let after_enter = c.with(|gallery, _, _| gallery.checked)?;
    ensure!(after_enter == after, "enter toggled the checkbox");
    c.key("space").await?;
    c.key_up("space").await?;
    let back = c.with(|gallery, _, _| gallery.checked)?;
    ensure!(back == before, "space again didn't flip it back");
    Ok(())
}

pub(crate) async fn checkbox_disabled(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    let at = center(c.reveal("checkbox-off").await?);
    c.press(at).await?;
    ensure!(c.clicks("checkbox-off")? == 0, "a disabled checkbox asked for a change");
    ensure!(c.focused_name("behind")?, "pressing a disabled checkbox moved focus");
    Ok(())
}
