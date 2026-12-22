//! The Sheet page.

use crate::*;

impl Gallery {
    pub(crate) fn sheet_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Sheet", cx))
            .child(
                div()
                    .relative()
                    .h(px(200.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.border)
                    .child("A zone under its sheet")
                    .child(
                        Sheet::new("demo-sheet", "shot.png")
                            .description("PNG · 2 KiB")
                            .child("The attachment, whole."),
                    ),
            )
    }
}
