//! The Item page.

use crate::*;

impl Gallery {
    pub(crate) fn item_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Item", cx))
            .child(
                Item::new()
                    .variant(ItemVariant::Muted)
                    .size(ItemSize::Xs)
                    .title("next")
                    .description("queued"),
            )
    }
}
