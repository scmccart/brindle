//! The Attachment page.

use crate::*;

impl Gallery {
    pub(crate) fn attachment_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Attachment", cx))
            // Attachments done, uploading and failed, and
            // a small one; a sheet over its own box, as an
            // agent zone's attachment sheet covers its zone.
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Attachment::new("att-done", Icon::FileText, "notes.md").description("2 KiB"))
                    .child(
                        Attachment::new("att-up", Icon::Image, "shot.png")
                            .state(AttachmentState::Uploading)
                            .shimmer((self.motion_step % 40) as f32 / 40.),
                    )
                    .child(
                        Attachment::new("att-error", Icon::Image, "big.png")
                            .state(AttachmentState::Error)
                            .description("too large"),
                    )
                    .child(
                        Attachment::new("att-sm", Icon::FileText, "main.rs").size(AttachmentSize::Sm),
                    ),
            )
    }
}
