//! The Badge page.

use crate::*;

impl Gallery {
    pub(crate) fn badge_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let row = |name: &'static str| div().flex().items_center().gap_3().child(label(name, cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Badge", cx))
            // The reference's variants: outline, secondary and destructive.
            .child(
                row("Variants")
                    .child(Badge::outline("Outline"))
                    .child(Badge::secondary("Secondary"))
                    .child(Badge::destructive("Destructive")),
            )
            // Brindle's: one colour the owner gives, for the text and the
            // border, and an icon in that colour alone.
            .child(
                row("Owner colour")
                    .child(Badge::new("Primary", t.primary))
                    .child(Badge::new("Muted", t.muted_foreground))
                    .child(Badge::new("Destructive", t.destructive)),
            )
            .child(
                row("Icon")
                    .child(Badge::icon(Icon::TriangleAlert, t.destructive))
                    .child(Badge::icon(Icon::Check, t.primary)),
            )
            .child(
                row("Tooltip")
                    .child(Badge::new("Hover me", t.muted_foreground).tooltip("A badge's tooltip"))
                    .child(Badge::icon(Icon::TriangleAlert, t.destructive).tooltip("An icon badge's tooltip")),
            )
    }
}
