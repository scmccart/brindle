//! The Chain of Thought page.

use crate::*;

impl Gallery {
    pub(crate) fn chain_of_thought_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Chain of Thought", cx))
            // Chains of thought (`agents-tool-steps`):
            // running and open, done and open, and closed
            // with a failed step.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        ChainOfThought::new("demo-steps-running", "Working\u{2026}", true)
                            .running(self.motion_step % SPINNER_STEPS, (self.motion_step % 40) as f32),
                    )
                    .child(StepInset::new(true, false).child(Tool::new(
                        TraceIcon::Icon(Icon::FileText),
                        "Read build-windows.yml",
                        TraceStatus::Plain,
                    )))
                    .child(StepInset::new(false, true).child(Tool::new(
                        TraceIcon::Icon(Icon::Search),
                        "Search for fxc.exe",
                        TraceStatus::Running,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(ChainOfThought::new("demo-steps-done", "Took 3 steps", true).description("+16 \u{2212}4"))
                    .child(StepInset::new(true, false).child(Tool::new(
                        TraceIcon::Icon(Icon::FileText),
                        "Read build-windows.yml",
                        TraceStatus::Plain,
                    )))
                    .child(StepInset::new(false, false).child(
                        Tool::new(TraceIcon::Icon(Icon::Pencil), "Edit build-windows.yml", TraceStatus::Plain)
                            .summary("+16 \u{2212}4"),
                    ))
                    .child(StepInset::new(false, true).child(Tool::new(
                        TraceIcon::Icon(Icon::Terminal),
                        "cargo build",
                        TraceStatus::Plain,
                    ))),
            )
            .child(ChainOfThought::new("demo-steps-closed", "Took 2 steps, 1 failed", false).failed(true))
    }
}
