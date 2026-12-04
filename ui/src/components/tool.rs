//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/tool
//!
//! `Tool`: AI Elements' tool header, one tool call drawn as a
//! [`TraceLine`](crate::TraceLine): the icon the owner chooses (lucide
//! `file-text` for a read, `terminal` for a command, `wrench` for anything
//! else, or a spinner while it runs), the title on one line (its line
//! breaks read as spaces, [`one_line`](crate::one_line)) cut with an
//! ellipsis, an optional summary the owner gives (`+12 −3`, `exit 1`) as
//! its description, kept whole, and the trace's status: running shimmers
//! the title, pending dims it, an error draws it in the destructive colour.
//! There is no border and no badge.
//!
//! AI Elements' header is a collapsible's trigger over the call's input
//! and output. Here the owner holds the content and whether it shows: with
//! an open state ([`Tool::open`]) the line ends in a chevron that turns
//! over while open, and a primary press calls `on_toggle` with the state
//! asked for; the owner draws the content below, in a
//! [`TraceContent`](crate::TraceContent). Without one the line has no
//! chevron and a press does nothing. It takes no focus (gap G9).

use std::rc::Rc;

use gpui::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::components::trace::{TraceIcon, TraceLine, TraceStatus};

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Tool {
    id: Option<ElementId>,
    icon: TraceIcon,
    title: SharedString,
    status: TraceStatus,
    summary: Option<SharedString>,
    shimmer: Option<f32>,
    open: Option<bool>,
    on_toggle: Option<OnToggle>,
}

impl Tool {
    pub fn new(icon: TraceIcon, title: impl Into<SharedString>, status: TraceStatus) -> Self {
        Self {
            id: None,
            icon,
            title: title.into(),
            status,
            summary: None,
            shimmer: None,
            open: None,
            on_toggle: None,
        }
    }

    /// The line's id, unique among the lines of one list: a line that opens
    /// needs one to take presses.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// The muted words after the title, kept whole.
    pub fn summary(mut self, summary: impl Into<SharedString>) -> Self {
        self.summary = Some(summary.into());
        self
    }

    /// A running line's shimmer position (the owner's clock).
    pub fn shimmer(mut self, position: f32) -> Self {
        self.shimmer = Some(position);
        self
    }

    /// Whether the owner's content is open: `None`, the line doesn't open.
    pub fn open(mut self, open: Option<bool>) -> Self {
        self.open = open;
        self
    }

    /// Called on a primary press on a line that opens, with the state
    /// asked for: `true` to open.
    pub fn on_toggle(mut self, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on_toggle));
        self
    }
}

impl RenderOnce for Tool {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut line = TraceLine::new(self.icon, self.title)
            .status(self.status)
            .open(self.open);
        if let Some(id) = self.id {
            line = line.id(id);
        }
        if let Some(summary) = self.summary {
            line = line.description(summary);
        }
        if let Some(position) = self.shimmer {
            line = line.shimmer(position);
        }
        if let Some(on_toggle) = self.on_toggle {
            line = line.on_toggle(move |open, window, cx| on_toggle(open, window, cx));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, ParentElement, Render, Styled, div, px};

    use super::*;
    use crate::icon::Icon;
    use crate::test_support;

    /// Codex's command title from `codex-acp-2.12.1-command-tool-call.log`
    /// (OpenSpec change `agents-zone-review-fixes`): 11 lines joined by
    /// line feeds, its backslashes Codex's own.
    pub(crate) const CODEX_COMMAND: &str = "\"C:\\\\Program Files\\\\PowerShell\\\\7\\\\pwsh.exe\" -Command \"@'\n# Cycles in a Workflow Interpreter\n\nCycles let a workflow interpreter repeat a step or group of steps when a condition calls for another pass. The interpreter tracks the current state and checks the cycle condition so that each iteration can make progress.\n\nA well-designed cycle has a clear exit condition and predictable handling for errors or limits. Without those safeguards, a workflow can repeat indefinitely or leave its state difficult to understand.\n\n- Define an explicit exit condition.\n- Keep state changes visible between iterations.\n- Set a sensible iteration limit or failure path.\n'@ | Set-Content -LiteralPath 'cyc-notes.md' -Encoding utf8\"";

    struct Titled(&'static str, TraceStatus);

    impl Render for Titled {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(1500.)).child(
                Tool::new(TraceIcon::Icon(Icon::Terminal), self.0, self.1)
                    .summary("exit 1")
                    .open(Some(false)),
            )
        }
    }

    /// The spec's "A title of several lines": the captured 11-line command
    /// leaves the line as tall as a one-line title's, the summary on it.
    #[test]
    fn a_multi_line_title_keeps_the_line_one_line_high() {
        let measure = |title: &'static str, status| {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(move |_, _| Titled(title, status));
            cx.run_until_parked();
            (
                cx.debug_bounds("trace-line").expect("drawn"),
                cx.debug_bounds("trace-description").expect("drawn"),
            )
        };
        assert_eq!(CODEX_COMMAND.matches('\n').count(), 10);
        let (one, one_summary) = measure("cargo test", TraceStatus::Plain);
        let (many, many_summary) = measure(CODEX_COMMAND, TraceStatus::Error);
        assert_eq!(
            many.size.height, one.size.height,
            "no dead space under the title"
        );
        assert_eq!(
            many_summary.top(),
            one_summary.top(),
            "the summary stays on the line"
        );
    }
}
