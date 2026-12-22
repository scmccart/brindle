//! The Skeleton page.

use crate::*;

impl Gallery {
    pub(crate) fn skeleton_section(&self, cx: &mut Context<Self>) -> Div {
        // The first row is steady; the second pulses at the gallery's
        // motion step, which `--check` keeps still.
        let card = |pulse: Option<u32>| {
            let block = |skeleton: Skeleton| match pulse {
                Some(step) => skeleton.pulse(step),
                None => skeleton,
            };
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(block(Skeleton::new().size(px(48.)).rounded_full()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(block(Skeleton::new().h(px(16.)).w(px(250.))))
                        .child(block(Skeleton::new().h(px(16.)).w(px(200.)))),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Skeleton", cx))
            .child(heading("Steady", cx))
            .child(card(None))
            .child(heading("Pulsing", cx))
            .child(card(Some(self.motion_step % SKELETON_STEPS)))
            .child(heading("Blocks", cx))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_3()
                    .child(Skeleton::new().h(px(48.)).w(px(240.)))
                    .child(Skeleton::new().h(px(125.)).w(px(250.)).rounded_xl())
                    .child(Skeleton::new().h(px(16.)).w(px(96.))),
            )
    }
}
