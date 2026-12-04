//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/plan
//!
//! `Plan`: an agent's plan of its task, a trigger line over the plan's
//! items or text.
//!
//! AI Elements' plan is a card with a collapsible body. Here, as with
//! [`Reasoning`](crate::Reasoning) and [`Tool`](crate::Tool), the owner
//! holds whether it is open and draws the content: the trigger is a chevron
//! that turns over while open, the owner's label, a progress count
//! (`3 of 7`, kept whole) and the current step on one line, cut with an
//! ellipsis. A primary press on the trigger calls `on_toggle` with the
//! state asked for. With `on_dismiss` the line ends in a small ghost `x`,
//! whose press asks the owner to dismiss the plan and doesn't flip it.
//! Open, the children follow the trigger in a box no taller than
//! [`Plan::max_height`], which scrolls within itself. Nothing takes focus:
//! the owner gives the keyboard its own path (actions).
//!
//! [`PlanItem`] is one item of a checklist: a status mark of its own shape
//! (lucide `circle`, `circle-dot`, `circle-check` and `circle-minus`, so
//! status is never colour alone), a high-priority mark (lucide
//! `arrow-up`, in the primary colour) when asked, then the owner's
//! content, muted for a completed or cancelled item.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, Rems, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::components::{accepts_click, trigger_label};
use crate::icon::{Icon, IconElement};
use crate::theme::ActiveTheme;

/// Where a plan's item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}

impl PlanStatus {
    /// The item's mark: a shape of its own for each status.
    pub fn icon(self) -> Icon {
        match self {
            PlanStatus::Pending => Icon::Circle,
            PlanStatus::InProgress => Icon::CircleDot,
            PlanStatus::Completed => Icon::CircleCheck,
            PlanStatus::Cancelled => Icon::CircleMinus,
        }
    }

    /// Whether the item's text is drawn muted: it is done with.
    pub fn muted(self) -> bool {
        match self {
            PlanStatus::Completed | PlanStatus::Cancelled => true,
            PlanStatus::Pending | PlanStatus::InProgress => false,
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
    label: SharedString,
    progress: Option<SharedString>,
    current: Option<SharedString>,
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
            label: "Plan".into(),
            progress: None,
            current: None,
            max_height: rems(12.),
            on_toggle: None,
            on_dismiss: None,
            children: Vec::new(),
        }
    }

    /// The trigger's label ("Plan", or a text plan's title).
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// How far it has got (`3 of 7`), kept whole.
    pub fn progress(mut self, progress: impl Into<SharedString>) -> Self {
        self.progress = Some(progress.into());
        self
    }

    /// The step under way, on one line, cut to fit.
    pub fn current(mut self, current: Option<SharedString>) -> Self {
        self.current = current;
        self
    }

    /// The open content's greatest height: past it, it scrolls (12 rem
    /// unless set).
    pub fn max_height(mut self, max_height: Rems) -> Self {
        self.max_height = max_height;
        self
    }

    /// Called on a primary press on the trigger, with the state asked for:
    /// `true` to open.
    pub fn on_toggle(mut self, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on_toggle));
        self
    }

    /// Ends the trigger line in a dismiss mark, which calls this on a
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let (muted, foreground, hover) = (t.muted_foreground, t.foreground, t.accent);
        let open = self.open;
        let on_toggle = self.on_toggle;
        let dismiss = self.on_dismiss.map(|on_dismiss| {
            div()
                .id(ElementId::NamedChild(
                    Box::new(self.id.clone()),
                    "dismiss".into(),
                ))
                .debug_selector(|| "plan-dismiss".into())
                .flex_none()
                .p_0p5()
                .rounded(t.radius_sm())
                .cursor_pointer()
                .text_color(muted)
                .hover(move |s| s.bg(hover).text_color(foreground))
                .child(IconElement::new(Icon::X).size(rems(0.875)))
                // The click is the mark's alone: stopped here, it never
                // reaches the trigger under it, which doesn't flip. The
                // press itself goes on, so an owner's press rule still
                // runs.
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    if accepts_click(event) {
                        on_dismiss(window, cx);
                    }
                })
        });
        // flex items-center gap-2 text-sm; the count text-xs, kept whole.
        let trigger = div()
            .id(self.id.clone())
            .debug_selector(|| "plan-trigger".into())
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .min_w_0()
            .text_size(rems(0.875))
            .text_color(foreground)
            .when(on_toggle.is_some(), |d| d.cursor_pointer())
            .child(
                div()
                    .debug_selector(|| "plan-chevron".into())
                    .flex_none()
                    .text_color(muted)
                    .child(
                        IconElement::new(Icon::ChevronDown)
                            .size(rems(1.))
                            .turn(if open { 0.5 } else { 0. }),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "plan-label".into())
                    .flex_none()
                    .max_w(rems(16.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(crate::one_line(self.label)),
            )
            .when_some(self.progress, |d, progress| {
                d.child(
                    div()
                        .debug_selector(|| "plan-progress".into())
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(rems(0.75))
                        .text_color(muted)
                        .child(progress),
                )
            })
            .child(
                trigger_label(self.current.unwrap_or_default())
                    .debug_selector(|| "plan-current".into())
                    .text_color(muted),
            )
            .when_some(dismiss, |d, dismiss| d.child(dismiss))
            .when_some(on_toggle, |d, on_toggle| {
                d.on_click(move |event, window, cx| {
                    if accepts_click(event) {
                        on_toggle(!open, window, cx);
                    }
                })
            });
        let content_id = ElementId::NamedChild(Box::new(self.id), "content".into());
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .child(trigger)
            .when(open, |d| {
                d.child(
                    div()
                        .id(content_id)
                        .debug_selector(|| "plan-content".into())
                        .mt_1()
                        .pl_6()
                        .max_h(self.max_height)
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_size(rems(0.875))
                        .children(self.children),
                )
            })
    }
}

/// One item of a checklist plan. Its children are its content.
#[derive(IntoElement)]
pub struct PlanItem {
    status: PlanStatus,
    high: bool,
    children: Vec<AnyElement>,
}

impl PlanItem {
    pub fn new(status: PlanStatus) -> Self {
        Self {
            status,
            high: false,
            children: Vec::new(),
        }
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
        let text = if self.status.muted() {
            t.muted_foreground
        } else {
            t.foreground
        };
        let mark = match self.status {
            PlanStatus::InProgress => t.foreground,
            PlanStatus::Pending | PlanStatus::Completed | PlanStatus::Cancelled => {
                t.muted_foreground
            }
        };
        div()
            .flex()
            .items_start()
            .gap_2()
            .w_full()
            .min_w_0()
            .text_color(text)
            .child(
                div()
                    .debug_selector(|| "plan-item-mark".into())
                    .flex_none()
                    .pt_0p5()
                    .child(self.status.icon().size(rems(1.)).color(mark)),
            )
            .when(self.high, |d| {
                d.child(
                    div()
                        .debug_selector(|| "plan-item-high".into())
                        .flex_none()
                        .pt_0p5()
                        .child(Icon::ArrowUp.size(rems(0.875)).color(t.primary)),
                )
            })
            .child(div().flex_1().min_w_0().children(self.children))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{AppContext, Context, Modifiers, Pixels, Render, px};

    use super::*;
    use crate::test_support;

    #[test]
    fn each_status_has_its_own_mark_and_the_finished_ones_are_muted() {
        let all = [
            PlanStatus::Pending,
            PlanStatus::InProgress,
            PlanStatus::Completed,
            PlanStatus::Cancelled,
        ];
        let marks = all.map(PlanStatus::icon);
        for (at, mark) in marks.iter().enumerate() {
            assert!(!marks[at + 1..].contains(mark), "{mark:?} twice");
            // Different shapes, not one shape in other colours.
            assert!(
                marks[at + 1..]
                    .iter()
                    .all(|other| other.strokes() != mark.strokes())
            );
        }
        assert_eq!(all.map(PlanStatus::muted), [false, false, true, true]);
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
                .progress("3 of 7")
                .current(Some(
                    "Run the whole test suite of the workspace, then the e2e cases".into(),
                ))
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
                    PlanItem::new(PlanStatus::Pending)
                        .high(n == 0)
                        .child(div().h(px(20.)).child(format!("step {n}")))
                }));
            let plan = if self.dismissible {
                plan.on_dismiss(move |_, _| dismissed.set(dismissed.get() + 1))
            } else {
                plan
            };
            div().w(self.width).child(plan)
        }
    }

    /// The spec's "Open on press": a press asks the owner, and once open
    /// the content shows below the trigger.
    #[test]
    fn a_press_on_the_trigger_asks_the_owner_to_flip_it() {
        let mut app = test_support::app();
        let (view, cx) = app.add_window_view(|_, _| Host::new(false, 400.));
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("plan-content").is_none(),
            "closed, only the trigger"
        );
        let current = cx.debug_bounds("plan-current").expect("drawn");
        cx.simulate_click(current.center(), Modifiers::none());
        cx.run_until_parked();
        let asked = cx.read_entity(&view, |host, _| host.asked.get());
        assert_eq!(asked, Some(true));
        let trigger = cx.debug_bounds("plan-trigger").expect("drawn");
        let content = cx.debug_bounds("plan-content").expect("open");
        assert!(content.top() >= trigger.bottom());
        assert!(
            cx.debug_bounds("plan-item-high").is_some(),
            "the first item is high priority"
        );
    }

    /// The spec's "Dismiss doesn't open" and "No mark".
    #[test]
    fn the_dismiss_mark_asks_to_dismiss_and_doesnt_flip() {
        let mut app = test_support::app();
        let (view, cx) = app.add_window_view(|_, _| Host::new(false, 400.));
        cx.run_until_parked();
        let mark = cx.debug_bounds("plan-dismiss").expect("drawn");
        let trigger = cx.debug_bounds("plan-trigger").expect("drawn");
        assert!(mark.right() <= trigger.right());
        cx.simulate_click(mark.center(), Modifiers::none());
        cx.run_until_parked();
        let (asked, dismissed) =
            cx.read_entity(&view, |host, _| (host.asked.get(), host.dismissed.get()));
        assert_eq!((asked, dismissed), (None, 1));

        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host {
            dismissible: false,
            ..Host::new(false, 400.)
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("plan-dismiss").is_none());
    }

    /// The spec's "A long current step": cut, and the count whole.
    #[test]
    fn a_long_current_step_is_cut_and_the_count_kept_whole() {
        let measure = |width: f32| {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(move |_, _| Host::new(false, width));
            cx.run_until_parked();
            let mut bounds = |name| cx.debug_bounds(name).expect("drawn");
            (
                bounds("plan-progress"),
                bounds("plan-current"),
                bounds("plan-dismiss"),
            )
        };
        let (wide_count, wide_current, _) = measure(1200.);
        let (count, current, dismiss) = measure(300.);
        assert_eq!(count.size, wide_count.size, "the count stays whole");
        assert!(
            current.size.width < wide_current.size.width,
            "{current:?} {wide_current:?}"
        );
        assert_eq!(current.size.height, wide_current.size.height, "one line");
        assert!(count.right() <= current.left() && current.right() <= dismiss.left());
        assert!(dismiss.right() <= px(300.));
    }

    /// The spec's open content no taller than the owner's height: 60 items
    /// scroll within the block.
    #[test]
    fn open_content_is_no_taller_than_its_height() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host {
            items: 60,
            ..Host::new(true, 400.)
        });
        cx.run_until_parked();
        let content = cx.debug_bounds("plan-content").expect("open");
        assert!(content.size.height <= px(6. * 16.) + px(0.5), "{content:?}");
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host {
            items: 1,
            ..Host::new(true, 400.)
        });
        cx.run_until_parked();
        let short = cx.debug_bounds("plan-content").expect("open");
        assert!(
            short.size.height < content.size.height,
            "a short plan is as tall as its items"
        );
    }
}
