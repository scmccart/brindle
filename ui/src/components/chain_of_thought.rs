//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/chain-of-thought
//!
//! `ChainOfThought`: AI Elements' chain of thought, a `TraceCollapsible`
//! whose trigger is a summary [`TraceLine`](crate::TraceLine) over a run of
//! steps, and `StepInset`, the collapsible content's inset
//! (`.cn-trace-collapsible-content-inner`: `mt-2 mb-1
//! ml-[calc(--spacing(2)-1px)] border-l pr-1 pl-4 leading-relaxed`).
//!
//! The summary's icon follows the reference's `StatusIcon`: a spinner at
//! the owner's step while running, its title shimmering at the owner's
//! position; lucide `circle-alert` in the error tone once a step failed;
//! `circle-check` once done.
//!
//! Brindle addition (agents-tool-steps): `ChainOfThought::waiting`, a run held on the person's answer, drawn with `circle-dot` and no motion.
//!
//! The owner holds whether it is open and passes it in on each render; a
//! primary press on the line calls `on_toggle` with the state asked for and
//! moves no focus (gap G9), as [`Reasoning`](crate::Reasoning)'s does.
//!
//! Constraint: the content is not a child of the summary. A virtualized
//! list draws each step as its own item, so each step is wrapped in a
//! `StepInset` of its own, the first set apart from the summary (`mt-2`)
//! and the last from what follows (`mb-1`), and consecutive insets' borders
//! meet into one line.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, prelude::FluentBuilder,
    px,
};

use crate::components::trace::{TraceIcon, TraceLine, TraceStatus};
use crate::icon::Icon;
use crate::theme::ActiveTheme;

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

/// How the summary is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Done,
    Failed,
    Running { step: u32, position: f32 },
    Waiting,
}

/// A chain of thought's summary line.
#[derive(IntoElement)]
pub struct ChainOfThought {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    open: bool,
    state: State,
    on_toggle: Option<OnToggle>,
    hit_target: Option<SharedString>,
}

impl ChainOfThought {
    /// `id` is unique among the blocks of one list; `open` is the owner's.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, open: bool) -> Self {
        Self { id: id.into(), title: title.into(), description: None, open, state: State::Done, on_toggle: None, hit_target: None }
    }

    /// Records the part a press flips as a hit target under `name`
    /// ([`TraceLine::hit_target`], test instrumentation).
    pub fn hit_target(mut self, name: impl Into<SharedString>) -> Self {
        self.hit_target = Some(name.into());
        self
    }

    /// Words after the title, muted.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Running, with the spinner's step and the shimmer's position from the
    /// owner's clock.
    pub fn running(mut self, step: u32, position: f32) -> Self {
        self.state = State::Running { step, position };
        self
    }

    /// Held on the person's answer: no motion.
    pub fn waiting(mut self) -> Self {
        self.state = State::Waiting;
        self
    }

    /// Done with a failed step: the error tone.
    pub fn failed(mut self, failed: bool) -> Self {
        if failed {
            self.state = State::Failed;
        }
        self
    }

    /// Called on a press on the line with the state asked for: `true` to
    /// open.
    pub fn on_toggle(mut self, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on_toggle));
        self
    }
}

impl RenderOnce for ChainOfThought {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let line = match self.state {
            State::Running { step, position } => {
                TraceLine::new(TraceIcon::Spinner(step), self.title).status(TraceStatus::Running).shimmer(position)
            }
            State::Waiting => TraceLine::new(TraceIcon::Icon(Icon::CircleDot), self.title),
            State::Failed => TraceLine::new(TraceIcon::Icon(Icon::CircleAlert), self.title).status(TraceStatus::Error),
            State::Done => TraceLine::new(TraceIcon::Icon(Icon::CircleCheck), self.title),
        };
        let mut line = line.id(self.id).open(Some(self.open)).maybe_hit_target(self.hit_target);
        if let Some(description) = self.description {
            line = line.description(description);
        }
        if let Some(on_toggle) = self.on_toggle {
            line = line.on_toggle(move |open, window, cx| on_toggle(open, window, cx));
        }
        div().debug_selector(|| "chain-of-thought".into()).w_full().min_w_0().child(line)
    }
}

/// One step of an open chain of thought, inset under its summary.
#[derive(IntoElement)]
pub struct StepInset {
    first: bool,
    last: bool,
    children: Vec<AnyElement>,
}

impl StepInset {
    /// `first` sets it apart from the summary above, `last` from what
    /// follows.
    pub fn new(first: bool, last: bool) -> Self {
        Self { first, last, children: Vec::new() }
    }
}

impl ParentElement for StepInset {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for StepInset {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        // `--spacing(2) - 1px`: the border under the summary icon's middle.
        let indent = window.rem_size() * 0.5 - px(1.);
        // The margins outside the border, so one step's border meets the
        // next's.
        div().w_full().min_w_0().when(self.first, |d| d.pt_2()).when(self.last, |d| d.pb_1()).child(
            div()
                .debug_selector(|| "step-inset".into())
                .ml(indent)
                .border_l_1()
                .border_color(t.border)
                .pl_4()
                .pr_1()
                .min_w_0()
                .children(self.children),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Context, Modifiers, Render, px};

    use super::*;
    use crate::test_support;

    struct Host {
        open: bool,
        asked: Rc<Cell<Option<bool>>>,
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            let host = cx.weak_entity();
            let focus = cx.focus_handle();
            if window.focused(cx).is_none() {
                focus.focus(window, cx);
            }
            div().w(px(400.)).track_focus(&focus).child(
                ChainOfThought::new("steps", "Took 3 steps", self.open).description("+4 \u{2212}1").on_toggle(
                    move |open, _, cx| {
                        asked.set(Some(open));
                        host.update(cx, |host, cx| {
                            host.open = open;
                            cx.notify();
                        })
                        .ok();
                    },
                ),
            )
        }
    }

    /// Task 2.2: a press asks the owner to flip it and moves no focus.
    #[test]
    fn a_press_asks_to_flip_it_and_moves_no_focus() {
        let mut app = test_support::app();
        let asked = Rc::new(Cell::new(None));
        let asked2 = asked.clone();
        let (_, cx) = app.add_window_view(move |_, _| Host { open: false, asked: asked2 });
        cx.run_until_parked();
        let focused = cx.update(|window, cx| window.focused(cx));
        assert!(focused.is_some());
        let line = cx.debug_bounds("trace-line").expect("drawn");
        cx.simulate_click(line.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.get(), Some(true));
        assert_eq!(cx.update(|window, cx| window.focused(cx)), focused, "the focus stays");
        cx.simulate_click(line.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.get(), Some(false));
    }

    struct Insets;

    impl Render for Insets {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let step = |first, last| StepInset::new(first, last).child(div().h(px(20.)).w_full());
            // gpui 0.3 stretches a window's root to the window, so the
            // column sits in a root of its own to keep its content height.
            div().child(
                div()
                    .debug_selector(|| "column".into())
                    .w(px(300.))
                    .flex()
                    .flex_col()
                    .child(step(true, false))
                    .child(step(false, false))
                    .child(step(false, true)),
            )
        }
    }

    /// Task 2.2: three consecutive insets' borders meet into one line: the
    /// column is the three steps, the first's `mt-2` and the last's `mb-1`,
    /// with nothing between them.
    #[test]
    fn consecutive_insets_borders_meet() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Insets);
        cx.run_until_parked();
        let column = cx.debug_bounds("column").expect("drawn");
        // The selector finds the last inset drawn: the third.
        let third = cx.debug_bounds("step-inset").expect("drawn");
        assert_eq!(third.top() - column.top(), px(8. + 2. * 20.), "mt-2 above the first, nothing between");
        assert_eq!(third.size.height, px(20.));
        assert_eq!(column.size.height, px(3. * 20. + 8. + 4.), "and mb-1 under the last");
        assert_eq!(third.left() - column.left(), px(7.), "ml-[calc(--spacing(2)-1px)]");
    }
}
