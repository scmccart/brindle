//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/plan
//!
//! `Plan`: an agent's plan of its task, a collapsible
//! [`TraceLine`](crate::TraceLine) over the plan's steps or text.
//!
//! The line is lucide `route`, the owner's title (`Plan: Run the tests`,
//! `Plan`, a Markdown plan's title) on one line cut with an ellipsis, and a
//! progress count (`3 of 7 done`) as its description, kept whole. The owner
//! holds whether it is open; a primary press on the line calls `on_toggle`
//! with the state asked for. With `on_dismiss` a small ghost `x` button sits
//! beside the line, outside the part a press flips: its press asks the
//! owner to dismiss the plan and flips nothing. Open, the children follow in
//! a [`TraceContent`](crate::TraceContent) no taller than
//! [`Plan::max_height`], which scrolls within itself. Nothing takes focus
//! (gap G9): the owner gives the keyboard its own path (actions).
//!
//! [`PlanItem`] is one step of a checklist, a trace line of its own:
//! `circle-check` when completed, `circle-dot` and running while in
//! progress, `circle` and pending otherwise, then the owner's content.
//!
//! Brindle addition (G14): `PlanStatus::Cancelled`, a cancelled step drawn
//! with `circle-minus`, its text struck through at pending's strength.
//! Brindle addition (G14): `PlanItem::high`, a high-priority step's
//! `arrow-up` icon as its description.
//!
//! Accessibility: the line is a collapsible's button, the open content a
//! list named by the title, and a step the owner names
//! ([`PlanItem::spoken`]) a list item with its status as description.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, Rems, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::Button;
use crate::components::tooltip::TooltipFor;
use crate::components::trace::{TraceContent, TraceIcon, TraceLine, TraceStatus, trace_colors};
use crate::icon::{Icon, IconElement};
use crate::style::{ButtonSize, ButtonVariant};
use crate::theme::ActiveTheme;

/// The dismiss button's tooltip.
pub const DISMISS_PLAN: &str = "Dismiss plan";

/// Where a plan's step is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}

impl PlanStatus {
    /// The step's icon: a shape of its own for each status.
    pub fn icon(self) -> Icon {
        match self {
            PlanStatus::Pending => Icon::Circle,
            PlanStatus::InProgress => Icon::CircleDot,
            PlanStatus::Completed => Icon::CircleCheck,
            PlanStatus::Cancelled => Icon::CircleMinus,
        }
    }

    /// The step's trace status: running while in progress, pending while
    /// pending or cancelled.
    pub fn trace(self) -> TraceStatus {
        match self {
            PlanStatus::InProgress => TraceStatus::Running,
            PlanStatus::Pending | PlanStatus::Cancelled => TraceStatus::Pending,
            PlanStatus::Completed => TraceStatus::Plain,
        }
    }

    /// Whether the step's text is struck through.
    pub fn struck(self) -> bool {
        match self {
            PlanStatus::Cancelled => true,
            PlanStatus::Pending | PlanStatus::InProgress | PlanStatus::Completed => false,
        }
    }
}

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;
type OnDismiss = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// A plan block. Its children are the open content.
#[derive(IntoElement)]
pub struct Plan {
    id: ElementId,
    open: bool,
    title: SharedString,
    progress: Option<SharedString>,
    max_height: Rems,
    on_toggle: Option<OnToggle>,
    on_dismiss: Option<OnDismiss>,
    children: Vec<AnyElement>,
}

impl Plan {
    /// `id` is unique among the blocks of one window; `open` is the
    /// owner's.
    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self {
            id: id.into(),
            open,
            title: "Plan".into(),
            progress: None,
            max_height: rems(12.),
            on_toggle: None,
            on_dismiss: None,
            children: Vec::new(),
        }
    }

    /// The line's title (`Plan: Run the tests`), cut to fit.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// How far it has got (`3 of 7 done`), kept whole.
    pub fn progress(mut self, progress: impl Into<SharedString>) -> Self {
        self.progress = Some(progress.into());
        self
    }

    /// The open content's greatest height: past it, it scrolls (12 rem
    /// unless set).
    pub fn max_height(mut self, max_height: Rems) -> Self {
        self.max_height = max_height;
        self
    }

    /// Called on a primary press on the line, with the state asked for:
    /// `true` to open.
    pub fn on_toggle(mut self, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on_toggle));
        self
    }

    /// Puts a dismiss button beside the line, which calls this on a
    /// primary press.
    pub fn on_dismiss(mut self, on_dismiss: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(on_dismiss));
        self
    }
}

impl ParentElement for Plan {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Plan {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let open = self.open;
        let list_name = crate::one_line(self.title.clone());
        let mut line = TraceLine::new(TraceIcon::Icon(Icon::Route), self.title).id(self.id.clone()).open(Some(open));
        if let Some(progress) = self.progress {
            line = line.description(progress);
        }
        if let Some(on_toggle) = self.on_toggle {
            line = line.on_toggle(move |open, window, cx| on_toggle(open, window, cx));
        }
        if let Some(on_dismiss) = self.on_dismiss {
            let button = Button::icon_only(ElementId::NamedChild(Arc::new(self.id.clone()), "dismiss".into()), Icon::X, DISMISS_PLAN)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconXs)
                .tooltip_for(DISMISS_PLAN, None)
                .on_click(move |_, window, cx| on_dismiss(window, cx));
            // Takes no focus, and nothing around it may either.
            line = line.action(
                div()
                    .debug_selector(|| "plan-dismiss".into())
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .child(button),
            );
        }
        let content_id = ElementId::NamedChild(Arc::new(self.id), "content".into());
        div().flex().flex_col().w_full().min_w_0().child(line).when(open, |d| {
            d.child(
                div()
                    .id(content_id)
                    // The steps' list, named by the plan's title.
                    .semantics(&Semantics::new(Role::List).name(list_name))
                    .debug_selector(|| "plan-content".into())
                    .max_h(self.max_height)
                    .overflow_y_scroll()
                    .child(TraceContent::new().children(self.children)),
            )
        })
    }
}

/// One step of a checklist plan. Its children are its content.
#[derive(IntoElement)]
pub struct PlanItem {
    status: PlanStatus,
    high: bool,
    children: Vec<AnyElement>,
    /// Its node's id and name ([`PlanItem::spoken`]).
    node: Option<(ElementId, SharedString)>,
}

/// What a step's status reads as, its item's description.
pub fn plan_status_word(status: PlanStatus) -> &'static str {
    match status {
        PlanStatus::Pending => "pending",
        PlanStatus::InProgress => "in progress",
        PlanStatus::Completed => "completed",
        PlanStatus::Cancelled => "cancelled",
    }
}

/// A named step's node: a list item named by its text, its status the
/// description.
pub fn plan_item_semantics(name: &SharedString, status: PlanStatus, high: bool) -> Semantics {
    let word = plan_status_word(status);
    let description = if high { format!("{word}, high priority") } else { word.to_string() };
    Semantics::new(Role::ListItem).name(name.clone()).description(description)
}

impl PlanItem {
    pub fn new(status: PlanStatus) -> Self {
        Self { status, high: false, children: Vec::new(), node: None }
    }

    /// Makes the step a list item node for assistive technology, `id`
    /// unique among the plan's steps, named by `text` (its content as
    /// plain text). Without it the step is drawn and adds no node.
    pub fn spoken(mut self, id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        self.node = Some((id.into(), text.into()));
        self
    }

    /// Marks it high priority.
    pub fn high(mut self, high: bool) -> Self {
        self.high = high;
        self
    }
}

impl ParentElement for PlanItem {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for PlanItem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let colors = trace_colors(self.status.trace(), &t);
        let (status, high) = (self.status, self.high);
        // A trace line whose title is the owner's content (rich text), so
        // it is laid out here: the same gap, sizes and colours.
        let step = div()
            .flex()
            .items_start()
            .gap_2()
            .py_1()
            .w_full()
            .min_w_0()
            .text_size(rems(0.875))
            .text_color(colors.title)
            .opacity(colors.opacity)
            .child(
                div()
                    .debug_selector(|| "plan-item-mark".into())
                    .flex_none()
                    .pt_0p5()
                    .child(IconElement::new(self.status.icon()).size(rems(1.)).color(colors.icon)),
            )
            .child(div().flex_1().min_w_0().when(self.status.struck(), |d| d.line_through()).children(self.children))
            .when(self.high, |d| {
                d.child(
                    div()
                        .debug_selector(|| "plan-item-high".into())
                        .flex_none()
                        .pt_0p5()
                        .child(IconElement::new(Icon::ArrowUp).size(rems(0.875)).color(colors.description)),
                )
            });
        match self.node {
            Some((id, name)) => step.id(id).semantics(&plan_item_semantics(&name, status, high)).into_any_element(),
            None => step.into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{AppContext, Context, Modifiers, Pixels, Render, px};

    use super::*;
    use crate::test_support;

    /// A named step is a list item with its status, and a high one says
    /// so.
    #[test]
    fn a_step_reads_its_status() {
        let s = plan_item_semantics(&"Run the tests".into(), PlanStatus::InProgress, true);
        assert_eq!((s.role, s.name.as_deref()), (Role::ListItem, Some("Run the tests")));
        assert_eq!(s.description.as_deref(), Some("in progress, high priority"));
        assert_eq!(plan_item_semantics(&"x".into(), PlanStatus::Completed, false).description.as_deref(), Some("completed"));
    }

    #[test]
    fn each_status_has_its_own_shape_and_trace_status() {
        let all = [PlanStatus::Pending, PlanStatus::InProgress, PlanStatus::Completed, PlanStatus::Cancelled];
        let marks = all.map(PlanStatus::icon);
        for (at, mark) in marks.iter().enumerate() {
            assert!(marks[at + 1..].iter().all(|other| other.strokes() != mark.strokes()), "{mark:?}");
        }
        assert_eq!(
            all.map(PlanStatus::trace),
            [TraceStatus::Pending, TraceStatus::Running, TraceStatus::Plain, TraceStatus::Pending]
        );
        assert_eq!(all.map(PlanStatus::struck), [false, false, false, true]);
    }

    struct Host {
        open: bool,
        width: Pixels,
        dismissible: bool,
        items: usize,
        asked: Rc<Cell<Option<bool>>>,
        dismissed: Rc<Cell<u32>>,
    }

    impl Host {
        fn new(open: bool, width: f32) -> Self {
            Self {
                open,
                width: px(width),
                dismissible: true,
                items: 3,
                asked: Rc::default(),
                dismissed: Rc::default(),
            }
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (asked, dismissed) = (self.asked.clone(), self.dismissed.clone());
            let host = cx.weak_entity();
            let plan = Plan::new("plan", self.open)
                .title("Plan: Run the whole test suite of the workspace, then the e2e cases")
                .progress("3 of 7 done")
                .max_height(rems(6.))
                .on_toggle(move |open, _, cx| {
                    asked.set(Some(open));
                    host.update(cx, |host, cx| {
                        host.open = open;
                        cx.notify();
                    })
                    .ok();
                })
                .children((0..self.items).map(|n| {
                    PlanItem::new(PlanStatus::Pending).high(n == 0).child(div().h(px(20.)).child(format!("step {n}")))
                }));
            let plan = if self.dismissible { plan.on_dismiss(move |_, _| dismissed.set(dismissed.get() + 1)) } else { plan };
            div().w(self.width).child(plan)
        }
    }

    /// The spec's "Open on press": a press asks the owner, and once open
    /// the content shows below the line.
    #[test]
    fn a_press_on_the_line_asks_the_owner_to_flip_it() {
        let mut app = test_support::app();
        let (view, cx) = app.add_window_view(|_, _| Host::new(false, 400.));
        cx.run_until_parked();
        assert!(cx.debug_bounds("plan-content").is_none(), "closed, only the line");
        let title = cx.debug_bounds("trace-title").expect("drawn");
        cx.simulate_click(title.center(), Modifiers::none());
        cx.run_until_parked();
        let asked = cx.read_entity(&view, |host, _| host.asked.get());
        assert_eq!(asked, Some(true));
        let line = cx.debug_bounds("trace-line").expect("drawn");
        let content = cx.debug_bounds("plan-content").expect("open");
        assert!(content.top() >= line.bottom());
        assert!(cx.debug_bounds("plan-item-high").is_some(), "the first step is high priority");
    }

    /// The spec's "Dismiss doesn't open" and "No mark".
    #[test]
    fn the_dismiss_button_asks_to_dismiss_and_doesnt_flip() {
        let mut app = test_support::app();
        let (view, cx) = app.add_window_view(|_, _| Host::new(false, 400.));
        cx.run_until_parked();
        let mark = cx.debug_bounds("plan-dismiss").expect("drawn");
        let line = cx.debug_bounds("trace-line").expect("drawn");
        assert!(line.right() <= mark.left(), "beside the line, outside it");
        cx.simulate_click(mark.center(), Modifiers::none());
        cx.run_until_parked();
        let (asked, dismissed) = cx.read_entity(&view, |host, _| (host.asked.get(), host.dismissed.get()));
        assert_eq!((asked, dismissed), (None, 1));

        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host { dismissible: false, ..Host::new(false, 400.) });
        cx.run_until_parked();
        assert!(cx.debug_bounds("plan-dismiss").is_none());
    }

    /// The spec's "A long current step": cut, and the count whole.
    #[test]
    fn a_long_title_is_cut_and_the_count_kept_whole() {
        let measure = |width: f32| {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(move |_, _| Host::new(false, width));
            cx.run_until_parked();
            let mut bounds = |name| cx.debug_bounds(name).expect("drawn");
            (bounds("trace-description"), bounds("trace-title"), bounds("plan-dismiss"))
        };
        let (wide_count, wide_title, _) = measure(1200.);
        let (count, title, dismiss) = measure(300.);
        assert_eq!(count.size, wide_count.size, "the count stays whole");
        assert!(title.size.width < wide_title.size.width, "{title:?} {wide_title:?}");
        assert_eq!(title.size.height, wide_title.size.height, "one line");
        assert!(title.right() <= count.left() && count.right() <= dismiss.left());
        assert!(dismiss.right() <= px(300.));
    }

    /// Open content no taller than the owner's height: 60 steps scroll
    /// within the block.
    #[test]
    fn open_content_is_no_taller_than_its_height() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host { items: 60, ..Host::new(true, 400.) });
        cx.run_until_parked();
        let content = cx.debug_bounds("plan-content").expect("open");
        assert!(content.size.height <= px(6. * 16.) + px(0.5), "{content:?}");
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host { items: 1, ..Host::new(true, 400.) });
        cx.run_until_parked();
        let short = cx.debug_bounds("plan-content").expect("open");
        assert!(short.size.height < content.size.height, "a short plan is as tall as its steps");
    }
}
