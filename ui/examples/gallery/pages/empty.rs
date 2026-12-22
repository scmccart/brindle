//! The Empty page.

use crate::*;

impl Gallery {
    pub(crate) fn empty_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Empty", cx))
            .child(
                div().h(px(160.)).child(
                    Empty::new("Choose a conversation")
                        .icon(Icon::Brain)
                        .description("The agent can resume one of its conversations.")
                        .child(Button::new("empty-new", "New conversation").size(ButtonSize::Sm)),
                ),
            )
    }
}
