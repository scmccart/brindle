//! The Spinner page.

use crate::*;

impl Gallery {
    pub(crate) fn spinner_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        // A working agent's spinner and its working row, at the motion step.
        let working = "Read .github/workflows/build-windows.yml";
        let sweep = (self.motion_step % 20) as f32 / 19.;
        let position = -3. + sweep * (working.chars().count() as f32 + 6.);
        let motion = div()
            .flex()
            .items_center()
            .gap_2()
            .child(recorded(
                Spinner::new().step(self.motion_step % SPINNER_STEPS).color(t.primary),
                "loader",
                &self.records,
            ))
            .child(recorded(div().flex_1().min_w_0().child(Shimmer::new(working).position(position)), "shimmer", &self.records));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Spinner", cx))
            .child(motion)
    }
}
