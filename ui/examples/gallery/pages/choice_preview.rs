//! The Choice Preview page.

use crate::*;

/// The choices of the demo list and what each previews.
const CHOICES: [(&str, &str, &str); 3] = [
    ("compact", "Compact", "cargo run --release"),
    ("verbose", "Verbose", "cargo run --release -- --verbose"),
    ("quiet", "Quiet", "cargo run --release -- --quiet"),
];

impl Gallery {
    /// A radio group of the choices; its focus and its choice decide which
    /// preview shows.
    fn choice_list(&self, id: &'static str, handle: &'static str, cx: &mut Context<Self>) -> RadioGroup {
        let (chosen, focused) = (cx.weak_entity(), cx.weak_entity());
        RadioGroup::new(
            id,
            "Output",
            &self.handle(handle),
            CHOICES
                .iter()
                .map(|(key, label, _)| RadioItem {
                    key: (*key).into(),
                    label: (*label).into(),
                    description: None,
                    disabled: false,
                })
                .collect(),
        )
        .chosen(self.preview_choice.clone())
        .on_focus_row(move |key, _, cx| {
            let key = key.clone();
            focused
                .update(cx, |gallery, cx| {
                    gallery.preview_choice = Some(key);
                    cx.notify();
                })
                .ok();
        })
        .on_choose(move |key, _, cx| {
            let key = key.clone();
            chosen
                .update(cx, |gallery, cx| {
                    gallery.preview_choice = Some(key);
                    cx.notify();
                })
                .ok();
        })
    }

    /// The card's content for the choice shown: a code block, as an
    /// agent's option preview draws it.
    fn choice_preview(&self) -> Option<CodeBlock> {
        let key = self.preview_choice.as_ref()?;
        let (_, _, command) = CHOICES.iter().find(|(choice, _, _)| *choice == key.as_ref())?;
        Some(
            CodeBlock::new(SharedString::from(format!("choice-preview-{key}")), Code::new(Some("sh".into()), format!("{command}\n")))
                .font(self.code_font.clone()),
        )
    }

    pub(crate) fn choice_preview_section(&self, cx: &mut Context<Self>) -> Div {
        let beside = ChoicePreview::new("demo-choice-beside", self.choice_list("demo-choice-list-beside", "choice-beside", cx))
            .preview(self.choice_preview());
        let below = ChoicePreview::new("demo-choice-below", self.choice_list("demo-choice-list-below", "choice-below", cx))
            .placement(PreviewPlacement::Below)
            .preview(self.choice_preview());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Choice Preview", cx))
            .child(heading("Beside the list", cx))
            .child(div().w(px(560.)).child(beside))
            .child(heading("Below it, for a narrow area", cx))
            .child(div().w(px(260.)).child(below))
    }
}
