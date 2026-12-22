//! The Marker page.

use crate::*;

impl Gallery {
    pub(crate) fn marker_section(&self, cx: &mut Context<Self>) -> Div {
        let working = "Read .github/workflows/build-windows.yml";
        let sweep = (self.motion_step % 20) as f32 / 19.;
        let position = -3. + sweep * (working.chars().count() as f32 + 6.);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Marker", cx))
            // Markers (the working row, the history's
            // separator, notices) and an untitled alert.
            .child(Marker::new(working).shimmer(position))
            .child(
                Marker::new("Earlier messages")
                    .variant(MarkerVariant::Separator)
                    .spinner(self.motion_step % SPINNER_STEPS),
            )
            .child(Marker::new("The agent restarted.").icon(Icon::Info))
            .child(
                Marker::new("The agent's output was lost.").icon(Icon::CircleAlert).destructive(true),
            )
    }
}
