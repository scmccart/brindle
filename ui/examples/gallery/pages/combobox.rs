//! The Combobox page.

use crate::*;

/// The combobox's options: font families, monospace ones first under their
/// own heading, as the settings dialog lists them.
pub(crate) fn families() -> Vec<CommandGroup> {
    vec![
        CommandGroup::unnamed(["Default"]),
        CommandGroup::new("Monospace", ["Cascadia Mono", "Consolas", "DejaVu Sans Mono", "JetBrains Mono"]),
        CommandGroup::new("Other", ["Arial", "Cantarell", "DejaVu Sans", "Inter", "Segoe UI", "Ubuntu"]),
    ]
}

impl Gallery {
    pub(crate) fn combobox_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Combobox", cx))
            .child(div().w(px(260.)).child(recorded(self.family.clone(), "family", &self.records)))
    }
}
