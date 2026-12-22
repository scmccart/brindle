//! The Progress page.

use crate::*;

impl Gallery {
    pub(crate) fn progress_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Progress", cx))
            // Progress bars at 0, a third and past full
            // (clamped), an empty state, and a Context
            // whose card is drawn open.
            .child(div().flex().flex_col().gap_2().children(
                [0., 0.33, 1.5].into_iter().enumerate().map(|(ix, share)| {
                    Progress::new(("progress", ix), "Progress", share)
                }),
            ))
    }
}
