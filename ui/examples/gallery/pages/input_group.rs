//! The Input Group page.

use crate::*;

impl Gallery {
    pub(crate) fn input_group_section(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let column = || div().w(px(420.)).flex().flex_col().gap_1();
        // A control with addons above and under it, as the prompt input
        // draws its text area: the frame shows the ring while the area
        // has focus.
        let focused = self.group_area.focus_handle(cx).is_focused(window);
        let ask = InputGroup::new()
            .focused(focused)
            .child(InputGroupAddon::new(InputGroupAlign::BlockStart).child(InputGroupText::new("Ask the agent")))
            .child(InputGroupTextarea::new(&self.group_area))
            .child(
                InputGroupAddon::new(InputGroupAlign::BlockEnd)
                    .child(input_group_button("group-attach", "Attach"))
                    .child(InputGroupText::new("0 / 4000"))
                    .child(input_group_button("group-send", "Send")),
            );
        // The destructive text (Brindle's `warning`), and a disabled group.
        let warned = InputGroup::new()
            .child(InputGroupAddon::new(InputGroupAlign::BlockStart).child(InputGroupText::new("The agent has exited").warning(true)))
            .child(InputGroupAddon::new(InputGroupAlign::BlockEnd).child(input_group_button("group-continue", "Continue")));
        let disabled = InputGroup::new()
            .disabled(true)
            .child(InputGroupAddon::new(InputGroupAlign::BlockStart).child(InputGroupText::new("Disabled")))
            .child(InputGroupAddon::new(InputGroupAlign::BlockEnd).child(input_group_button("group-off", "Send")));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Input Group", cx))
            .child(column().child(heading("With a text area", cx)).child(ask))
            .child(column().child(heading("Warning text", cx)).child(warned))
            .child(column().child(heading("Disabled", cx)).child(disabled))
    }
}
