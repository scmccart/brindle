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
//! Brindle addition (G46): `Tool::also_described`, words only assistive
//! technology reads after the description (a subagent's task, which the
//! line shows beneath it).
//! Brindle addition (G50): `Tool::below`, words on a line of their own below
//! the title that wrap and are never cut (the rules that decided the call).
//!
//! The call's input and output open in a sheet (the pattern's "Output in a
//! Sheet", OpenSpec change `agents-ui-reference-gaps`, decision 5): a line
//! the owner says opens ([`Tool::opens_sheet`]) ends in `chevron-right`, and
//! a primary press asks the owner to open its sheet, which the owner draws;
//! no output is drawn below the line. Without it the line has no chevron and
//! a press does nothing. It takes no focus (gap G9).

use std::rc::Rc;

use gpui::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::components::trace::{TraceIcon, TraceLine, TraceStatus};

type OnOpen = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Tool {
    id: Option<ElementId>,
    icon: TraceIcon,
    title: SharedString,
    status: TraceStatus,
    summary: Option<SharedString>,
    also_described: Option<SharedString>,
    below: Option<SharedString>,
    shimmer: Option<f32>,
    on_open: Option<OnOpen>,
    hit_target: Option<SharedString>,
}

impl Tool {
    pub fn new(icon: TraceIcon, title: impl Into<SharedString>, status: TraceStatus) -> Self {
        Self { id: None, icon, title: title.into(), status, summary: None,
            also_described: None,
            below: None,
            shimmer: None,
            on_open: None,
            hit_target: None,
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

    /// Words assistive technology reads after the summary and nothing shows
    /// ([`TraceLine::also_described`]).
    pub fn also_described(mut self, words: impl Into<SharedString>) -> Self {
        self.also_described = Some(words.into());
        self
    }

    /// Words on a line of their own below the title, whatever the width,
    /// wrapped and never cut ([`TraceLine::below`]).
    pub fn below(mut self, words: impl Into<SharedString>) -> Self {
        self.below = Some(words.into());
        self
    }

    /// A running line's shimmer position (the owner's clock).
    pub fn shimmer(mut self, position: f32) -> Self {
        self.shimmer = Some(position);
        self
    }

    /// Records the part a press opens the sheet from as a hit target under
    /// `name` ([`TraceLine::hit_target`], test instrumentation).
    pub fn hit_target(mut self, name: impl Into<SharedString>) -> Self {
        self.hit_target = Some(name.into());
        self
    }

    /// The line opens the call's sheet: it ends in `chevron-right`, and a
    /// primary press calls `on_open`. Without it the line doesn't open.
    pub fn opens_sheet(mut self, on_open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(on_open));
        self
    }
}

impl RenderOnce for Tool {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut line = TraceLine::new(self.icon, self.title).status(self.status).maybe_hit_target(self.hit_target);
        if let Some(id) = self.id {
            line = line.id(id);
        }
        if let Some(summary) = self.summary {
            line = line.description(summary);
        }
        if let Some(words) = self.also_described {
            line = line.also_described(words);
        }
        if let Some(words) = self.below {
            line = line.below(words);
        }
        if let Some(position) = self.shimmer {
            line = line.shimmer(position);
        }
        if let Some(on_open) = self.on_open {
            line = line.opens_sheet(move |window, cx| on_open(window, cx));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, InteractiveElement, ParentElement, Render, Styled, div, px};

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
            div()
                .w(px(1500.))
                .child(Tool::new(TraceIcon::Icon(Icon::Terminal), self.0, self.1).summary("exit 1").opens_sheet(|_, _| {}))
        }
    }

    /// A line that opens a sheet, or not, counting the asks.
    struct Opens(Option<Rc<std::cell::Cell<u32>>>);

    impl Render for Opens {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let tool = Tool::new(TraceIcon::Icon(Icon::FileText), "Read main.rs", TraceStatus::Plain).id("tool");
            let tool = match self.0.clone() {
                Some(asked) => tool.opens_sheet(move |_, _| asked.set(asked.get() + 1)),
                None => tool,
            };
            div().w(px(400.)).child(tool).child(div().debug_selector(|| "after".into()).h(px(10.)))
        }
    }

    /// The spec's "Asked to open" and "A row that doesn't open": a line
    /// that opens ends in `chevron-right`, a press asks the owner once and
    /// draws nothing below it, and no focus moves; one that doesn't has no
    /// chevron and a press does nothing.
    #[test]
    fn a_line_that_opens_a_sheet_asks_its_owner() {
        use gpui::Modifiers;
        let asked = Rc::new(std::cell::Cell::new(0));
        let mut app = test_support::app();
        let held = asked.clone();
        let (_, cx) = app.add_window_view(move |_, _| Opens(Some(held)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("trace-sheet-chevron").is_some());
        assert!(cx.debug_bounds("trace-chevron").is_none(), "no collapsible's chevron");
        let line = cx.debug_bounds("trace-line").expect("drawn");
        let after = cx.debug_bounds("after").expect("drawn");
        cx.simulate_click(line.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.get(), 1);
        assert_eq!(cx.debug_bounds("after").expect("drawn"), after, "something drawn below the line");
        assert!(cx.update(|window, cx| window.focused(cx).is_none()), "took focus");
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Opens(None));
        cx.run_until_parked();
        assert!(cx.debug_bounds("trace-sheet-chevron").is_none());
        let line = cx.debug_bounds("trace-line").expect("drawn");
        cx.simulate_click(line.center(), Modifiers::none());
        cx.run_until_parked();
    }

    /// The spec's "A title of several lines": the captured 11-line command
    /// leaves the line as tall as a one-line title's, the summary on it.
    #[test]
    fn a_multi_line_title_keeps_the_line_one_line_high() {
        let measure = |title: &'static str, status| {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(move |_, _| Titled(title, status));
            cx.run_until_parked();
            (cx.debug_bounds("trace-line").expect("drawn"), cx.debug_bounds("trace-description").expect("drawn"))
        };
        assert_eq!(CODEX_COMMAND.matches('\n').count(), 10);
        let (one, one_summary) = measure("cargo test", TraceStatus::Plain);
        let (many, many_summary) = measure(CODEX_COMMAND, TraceStatus::Error);
        assert_eq!(many.size.height, one.size.height, "no dead space under the title");
        assert_eq!(many_summary.top(), one_summary.top(), "the summary stays on the line");
    }
}
