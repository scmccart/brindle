//! The Separator page.

use crate::*;

impl Gallery {
    pub(crate) fn separator_section(&self, cx: &mut Context<Self>) -> Div {
        let row = |name: &'static str| div().flex().items_center().gap_3().child(label(name, cx));
        let separators = row("Separator")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w(px(160.))
                    .child("Above")
                    .child(Separator::horizontal())
                    .child("Below"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(20.))
                    .child("Docs")
                    .child(Separator::vertical())
                    .child("Source")
                    .child(Separator::vertical())
                    .child("Releases"),
            );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Separator", cx))
            .child(separators)
    }
}
