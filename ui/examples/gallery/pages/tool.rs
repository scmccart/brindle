//! The Tool page.

use crate::*;

impl Gallery {
    pub(crate) fn tool_section(&self, cx: &mut Context<Self>) -> Div {
        // A tool row that opens its diff in a sheet over the box below it.
        let (opened, closed) = (cx.weak_entity(), cx.weak_entity());
        let set_open = |gallery: gpui::WeakEntity<Self>, open: bool, cx: &mut App| {
            gallery
                .update(cx, |gallery, cx| {
                    gallery.tool_open = open;
                    cx.notify();
                })
                .ok();
        };
        let edit = Tool::new(TraceIcon::Icon(Icon::Pencil), "Edit build-windows.yml", TraceStatus::Plain)
            .id("demo-tool-edit")
            .summary("+1 \u{2212}1")
            .opens_sheet(move |_, cx| set_open(opened.clone(), true, cx));
        let row = |variant, number, text: &str, hunk_start| CodeLine { variant, number: Some(number), text: text.to_string().into(), hunk_start, highlight: None };
        let diff = Diff::new(
            "demo-diff",
            [
                row(CodeLineVariant::Default, 12, "      - name: Build", false),
                row(CodeLineVariant::Removed, 13, "        run: cargo build", false),
                row(CodeLineVariant::Added, 13, "        run: cargo build --release --locked", false),
                row(CodeLineVariant::Added, 40, "        GPUI_FXC_PATH: ${{ steps.sdk.outputs.fxc }}", true),
            ],
        )
        .header("Modified", ".github/workflows/build-windows.yml", None);
        let tool_open = self.tool_open;
        let edit = div().flex().flex_col().gap_1().child(edit).when(tool_open, |d| {
            d.child(
                div().relative().h(px(240.)).overflow_hidden().child(
                    Sheet::new("demo-tool-sheet", "Edit build-windows.yml")
                        .description("+1 \u{2212}1")
                        .on_close({
                            let closed = closed.clone();
                            move |_, cx| set_open(closed.clone(), false, cx)
                        })
                        .child(diff)
                        // The reference's footer, as a background task's
                        // sheet holds its Stop.
                        .footer(
                            SheetFooter::new().child(
                                Button::new("demo-sheet-stop", "Stop")
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Sm)
                                    .on_click(move |_, _, cx| set_open(closed.clone(), false, cx)),
                            ),
                        ),
                ),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Tool", cx))
            .child(Tool::new(TraceIcon::Icon(Icon::Search), "Search for fxc.exe", TraceStatus::Pending))
            .child(Tool::new(TraceIcon::Icon(Icon::Globe), "Fetch the Windows SDK release notes", TraceStatus::Running))
            .child(
                Tool::new(TraceIcon::Icon(Icon::Pencil), "Edit .github/workflows/build-windows.yml", TraceStatus::Error)
                    .summary("exit 1"),
            )
            .child(edit)
    }
}
