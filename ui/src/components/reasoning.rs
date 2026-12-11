//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/reasoning
//!
//! `Reasoning`: AI Elements' reasoning block, a collapsible
//! [`TraceLine`](crate::TraceLine) over an agent's thoughts.
//!
//! While the owner says it is running, the line shows a spinner at the
//! owner's step and `Thinking`, shimmering at the owner's position;
//! otherwise lucide `circle-check` and `Thought`. The owner holds whether it
//! is open and passes it in on each render; a primary press on the line
//! calls `on_toggle` with the state asked for. While closed only the line
//! shows; open, the children follow in a
//! [`TraceContent`](crate::TraceContent).
//!
//! The line takes no focus (AI Elements' trigger is a button): a
//! conversation holds many of them, and the owner gives the keyboard its
//! own path (a toggle action), gap G9.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
    prelude::FluentBuilder,
};

use crate::components::trace::{TraceContent, TraceIcon, TraceLine, TraceStatus};
use crate::icon::Icon;

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

/// The line's title while running.
pub const THINKING: &str = "Thinking";
/// The line's title once done.
pub const THOUGHT: &str = "Thought";

/// A reasoning block. Its children are the content.
#[derive(IntoElement)]
pub struct Reasoning {
    id: ElementId,
    open: bool,
    running: Option<(u32, f32)>,
    on_toggle: Option<OnToggle>,
    children: Vec<AnyElement>,
    line_target: Option<SharedString>,
}

impl Reasoning {
    /// `id` is unique among the blocks of one list; `open` is the owner's.
    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self { id: id.into(), open, running: None, on_toggle: None, children: Vec::new(), line_target: None }
    }

    /// Records the line (the trigger) as a hit target under `name`
    /// (`primitives::hit_targets`, test instrumentation: nothing drawn
    /// changes). Without it, nothing is.
    pub fn hit_target(mut self, name: impl Into<SharedString>) -> Self {
        self.line_target = Some(name.into());
        self
    }

    /// Running, with the spinner's step and the shimmer's position from
    /// the owner's clock.
    pub fn running(mut self, step: u32, position: f32) -> Self {
        self.running = Some((step, position));
        self
    }

    /// Called on a press on the line with the state asked for: `true` to
    /// open.
    pub fn on_toggle(mut self, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on_toggle));
        self
    }
}

impl ParentElement for Reasoning {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Reasoning {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let open = self.open;
        let line = match self.running {
            Some((step, position)) => {
                TraceLine::new(TraceIcon::Spinner(step), THINKING).status(TraceStatus::Running).shimmer(position)
            }
            None => TraceLine::new(TraceIcon::Icon(Icon::CircleCheck), THOUGHT),
        };
        let mut line = line.id(self.id).open(Some(open));
        if let Some(on_toggle) = self.on_toggle {
            line = line.on_toggle(move |open, window, cx| on_toggle(open, window, cx));
        }
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .child(line.maybe_hit_target(self.line_target))
            .when(open, |d| d.child(TraceContent::new().children(self.children)))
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
        content_drawn: Rc<Cell<bool>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            let drawn = self.content_drawn.clone();
            let host = cx.weak_entity();
            div().w(px(300.)).child(
                Reasoning::new("thought", self.open)
                    .on_toggle(move |open, _, cx| {
                        asked.set(Some(open));
                        host.update(cx, |host, cx| {
                            host.open = open;
                            cx.notify();
                        })
                        .ok();
                    })
                    .child(gpui::canvas(|_, _, _| {}, move |_, _, _, _| drawn.set(true)).h(px(10.)).w_full()),
            )
        }
    }

    /// The spec's "Open on press": a press asks the owner to open it, and
    /// once open the content shows below the line; another closes it.
    #[test]
    fn a_press_asks_to_flip_it() {
        let mut app = test_support::app();
        let asked = Rc::new(Cell::new(None));
        let drawn = Rc::new(Cell::new(false));
        let (asked2, drawn2) = (asked.clone(), drawn.clone());
        let (_, cx) =
            app.add_window_view(move |_, _| Host { open: false, asked: asked2, content_drawn: drawn2 });
        cx.run_until_parked();
        assert!(!drawn.get(), "closed, only the line shows");
        let line = cx.debug_bounds("trace-line").expect("drawn");
        cx.simulate_click(line.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.get(), Some(true));
        assert!(drawn.get());
        let content = cx.debug_bounds("trace-content").expect("open");
        assert!(content.top() >= line.bottom());
        cx.simulate_click(line.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.get(), Some(false));
        drawn.set(false);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(!drawn.get());
    }
}
