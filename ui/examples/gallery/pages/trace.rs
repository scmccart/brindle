//! The Trace page.

use crate::*;

impl Gallery {
    pub(crate) fn trace_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let toggled = cx.weak_entity();
        // A line that opens: its content under it, after a border line.
        let opening = TraceLine::new(TraceIcon::Icon(Icon::Route), "Plan the change")
            .id("demo-trace-open")
            .description("3 steps")
            .open(Some(self.trace_open))
            .on_toggle(move |open, _, cx| {
                toggled
                    .update(cx, |gallery, cx| {
                        gallery.trace_open = open;
                        cx.notify();
                    })
                    .ok();
            });
        let content = TraceContent::new()
            .child(TraceText::new("Read the workflow"))
            .child(TraceText::new("Set GPUI_FXC_PATH").font(self.code_font.clone()))
            .child(TraceText::new("Rerun the job"));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Trace", cx))
            .child(heading("Statuses", cx))
            .child(TraceLine::new(TraceIcon::Icon(Icon::FileText), "Read build-windows.yml"))
            .child(
                TraceLine::new(TraceIcon::Spinner(self.motion_step % SPINNER_STEPS), "Search for fxc.exe")
                    .status(TraceStatus::Running)
                    .shimmer((self.motion_step % 40) as f32),
            )
            .child(TraceLine::new(TraceIcon::Icon(Icon::Search), "Fetch the SDK release notes").status(TraceStatus::Pending))
            .child(
                TraceLine::new(TraceIcon::Icon(Icon::Terminal), "cargo build --release")
                    .status(TraceStatus::Error)
                    .description("exit 1"),
            )
            .child(heading("Description, struck text and an action", cx))
            .child(TraceLine::new(TraceIcon::Icon(Icon::Pencil), "Edit build-windows.yml").description("+16 \u{2212}4"))
            .child(TraceLine::new(TraceIcon::Icon(Icon::Check), "A cancelled step").struck(true))
            .child(
                TraceLine::new(TraceIcon::Icon(Icon::Terminal), "A step with an action").action(
                    Button::icon_only("demo-trace-action", Icon::X, "Dismiss")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconXs)
                        .tooltip_for("Dismiss", None),
                ),
            )
            .child(heading("Words below the title", cx))
            .child(
                TraceLine::new(TraceIcon::Icon(Icon::Terminal), "cargo test && git status")
                    .description("exit 0")
                    .below("Allowed by rules \"tests\" and \"git reads\""),
            )
            .child(heading("Opening", cx))
            .child(div().text_color(t.foreground).flex().flex_col().gap_1().child(opening).when(self.trace_open, |d| d.child(content)))
    }
}
