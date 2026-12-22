//! The Collapsible page.

use crate::*;

impl Gallery {
    pub(crate) fn collapsible_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let gallery = cx.weak_entity();
        let set = |gallery: &gpui::WeakEntity<Gallery>, f: fn(&mut Gallery, bool)| {
            let gallery = gallery.clone();
            move |open: &bool, _: &mut Window, cx: &mut App| {
                let open = *open;
                gallery
                    .update(cx, |gallery, cx| {
                        f(gallery, open);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let alone = Collapsible::new("collapsible-demo", self.collapsible_open)
            .on_open_change(set(&gallery, |gallery, open| gallery.collapsible_open = open))
            .child(
                div().flex().items_center().gap_2().child("3 starred repositories").child(
                    // The reference's `<CollapsibleTrigger asChild><Button …>`:
                    // the button is the trigger, not a button inside one.
                    Button::new("collapsible-demo-button", "Toggle")
                        .name("Toggle repositories")
                        .collapsible_trigger()
                        .focus(&self.handle("collapsible-trigger"))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm),
                ),
            )
            .child(div().rounded_md().border_1().border_color(t.border).px_3().py_2().child("brindle-ui"))
            .child(
                CollapsibleContent::new()
                    .child(div().rounded_md().border_1().border_color(t.border).px_3().py_2().child("gpui"))
                    .child(div().rounded_md().border_1().border_color(t.border).px_3().py_2().child("alacritty_terminal")),
            )
            .w(px(320.));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Collapsible", cx))
            .child(alone)
    }
}
