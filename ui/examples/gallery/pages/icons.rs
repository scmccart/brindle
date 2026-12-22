//! The Icons page.

use crate::*;

impl Gallery {
    pub(crate) fn icons_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let row = |name: &'static str| div().flex().items_center().gap_3().child(label(name, cx));
        let mut icons = row("Icons");
        for icon in Icon::ALL {
            icons = icons.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(icon.size(gpui::rems(1.5)))
                    .child(div().text_size(px(10.)).text_color(t.muted_foreground).child(format!("{icon:?}"))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Icons", cx))
            .child(icons)
    }
}
