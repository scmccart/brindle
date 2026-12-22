//! The Kbd page.

use crate::*;

impl Gallery {
    pub(crate) fn kbd_section(&self, cx: &mut Context<Self>) -> Div {
        let row = |name: &'static str| div().flex().items_center().gap_3().child(label(name, cx));
        let keys = row("Kbd")
            .child(Kbd::new("enter"))
            .child(Kbd::new("ctrl-shift-t"))
            .child(Kbd::new("ctrl-k ctrl-c"))
            .child(Kbd::new("alt-1"))
            .child(Kbd::new("ctrl--"));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Kbd", cx))
            .child(keys)
    }
}
