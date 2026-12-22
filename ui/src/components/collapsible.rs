//! Follows: https://ui.shadcn.com/docs/components/collapsible
//!
//! `Collapsible`, `CollapsibleTrigger` and `CollapsibleContent`: shadcn's
//! (Radix's) collapsible, a root that is open or closed, a trigger that flips
//! it and content drawn only while it is open. Radix's parts carry no classes
//! of their own and neither do these: they draw nothing but the trigger's
//! focus ring.
//!
//! The owner holds `open` (the reference's `defaultOpen` is the owner's
//! first value) and is asked to flip it through `on_open_change`: a
//! `RenderOnce` builder keeps nothing across frames. The root makes its
//! state readable to the parts inside it ([`Scope`], as React's context), so
//! the trigger and the content sit anywhere inside it, as the Sidebar's
//! examples nest them inside a group label or a menu item. Controls that
//! stand for `asChild` ([`Button::collapsible_trigger`](crate::Button), a
//! sidebar group label, a sidebar menu button) read the same scope.
//!
//! A trigger flips on a primary click and on the key-down of enter or space
//! while it has focus. Accessibility: a button with its expanded state,
//! answering expand and collapse; the content has no node, as Radix's has no
//! role (`aria-controls` has no counterpart).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, Refineable,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::FluentBuilder,
};

use crate::a11y::{Assistive, Role, Semantic, Semantics, expand_request};
use crate::components::{ACTIVATION_KEYS, ClickHandler, DISABLED_OPACITY, FocusRing, activates, inert_press, interaction};
use crate::primitives::focus_visible::{focus_from_pointer, modality, shows_ring};
use crate::primitives::scope::Scope;
use crate::style::focus_ring;
use crate::theme::ActiveTheme;

/// What the owner is asked when the collapsible should open or close.
pub type OnOpenChange = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// What a trigger runs to ask its owner, worked out while it renders.
pub(crate) type Request = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the root makes readable to its parts.
#[derive(Clone)]
pub(crate) struct CollapsibleContext {
    open: bool,
    disabled: bool,
    on_open_change: Option<OnOpenChange>,
}

impl CollapsibleContext {
    /// The nearest collapsible's state, as a trigger reads it while it
    /// renders; `None` outside any.
    pub(crate) fn current() -> Option<Self> {
        Scope::<CollapsibleContext>::current()
    }

    /// Whether the collapsible is open.
    pub(crate) fn open(&self) -> bool {
        self.open
    }

    /// Whether its trigger is inert.
    pub(crate) fn disabled(&self) -> bool {
        self.disabled
    }

    /// What a trigger does for `open` (`None`: whichever flips it), worked
    /// out now so a handler run after the frame needs no scope: asks the
    /// owner for the new state, unless disabled or already in it.
    pub(crate) fn request(&self, wanted: Option<bool>) -> Option<Request> {
        let next = wanted.unwrap_or(!self.open);
        if self.disabled || next == self.open {
            return None;
        }
        let on_open_change = self.on_open_change.clone()?;
        Some(Rc::new(move |window, cx| on_open_change(&next, window, cx)))
    }
}

/// What a press on a collapsible's trigger does: the trigger's own handler
/// first (Radix composes them so), then the flip.
pub(crate) fn with_flip(user: Option<ClickHandler>, flip: Option<Request>) -> Option<ClickHandler> {
    match (user, flip) {
        (None, None) => None,
        (Some(user), None) => Some(user),
        (None, Some(flip)) => Some(Box::new(move |_, window, cx| flip(window, cx))),
        (Some(user), Some(flip)) => Some(Box::new(move |event, window, cx| {
            user(event, window, cx);
            flip(window, cx);
        })),
    }
}

/// Makes `element` answer assistive expand and collapse by asking `context`'s
/// owner, for the state it isn't in.
pub(crate) fn answers_expand<E: Semantic>(mut element: E, context: &CollapsibleContext) -> E {
    let open = context.open;
    for action in [Assistive::Expand, Assistive::Collapse] {
        let request = expand_request(open, action).and_then(|wanted| context.request(Some(wanted)));
        element = element.on_assistive(action, move |window, cx| {
            if let Some(request) = &request {
                request(window, cx);
            }
        });
    }
    element
}

/// The root: open or closed as its owner holds it. A column holding the
/// owner's children.
#[derive(IntoElement)]
pub struct Collapsible {
    id: ElementId,
    open: bool,
    disabled: bool,
    on_open_change: Option<OnOpenChange>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Collapsible {
    /// `open` as the owner holds it; `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self { id: id.into(), open, disabled: false, on_open_change: None, children: Vec::new(), style: StyleRefinement::default() }
    }

    /// Called with the state a trigger asks for.
    pub fn on_open_change(mut self, on_open_change: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(on_open_change));
        self
    }

    /// A disabled collapsible's triggers are drawn at half opacity, ask
    /// nothing and take no focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl ParentElement for Collapsible {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Collapsible {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Collapsible {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let context = CollapsibleContext { open: self.open, disabled: self.disabled, on_open_change: self.on_open_change };
        let mut root = div().id(self.id).flex().flex_col().children(self.children);
        root.style().refine(&self.style);
        Scope::new(context, root)
    }
}

/// A trigger's node: a button naming what it opens, reading `expanded`.
pub fn collapsible_trigger_semantics(name: &SharedString, open: bool) -> Semantics {
    Semantics::new(Role::Button).name(name.clone()).expanded(open)
}

/// The trigger: a button around the owner's children that flips its
/// collapsible. It draws nothing of its own but the focus ring, takes the
/// owner's focus handle, and is named by its constructor, since its
/// content may be an icon.
#[derive(IntoElement)]
pub struct CollapsibleTrigger {
    id: ElementId,
    name: SharedString,
    focus: Option<FocusHandle>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl CollapsibleTrigger {
    /// `id` is unique among its siblings; `name` is what assistive
    /// technology calls it.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), name: name.into(), focus: None, children: Vec::new(), style: StyleRefinement::default() }
    }

    /// The handle it is focused through: without one it is no Tab stop and
    /// enter and space can't reach it.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }
}

impl ParentElement for CollapsibleTrigger {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for CollapsibleTrigger {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CollapsibleTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let context = CollapsibleContext::current();
        let (open, disabled) = context.as_ref().map_or((false, false), |context| (context.open, context.disabled));
        let flip = context.as_ref().and_then(|context| context.request(None));
        let semantics = collapsible_trigger_semantics(&self.name, open);
        let on_click: Option<ClickHandler> = flip.map(|flip| -> ClickHandler { Box::new(move |_, window, cx| flip(window, cx)) });
        let (focus, on_click) = interaction(disabled, self.focus, on_click);
        let focused = focus.as_ref().is_some_and(|handle| handle.is_focused(window));
        let ring_shown = shows_ring(focused, modality(window, cx), false);
        let ring = focus_ring(&cx.ui_theme());
        let mut trigger = div()
            .id(self.id)
            .semantics(&semantics)
            .debug_selector(|| "ui-collapsible-trigger".into())
            .when(disabled, |d| inert_press(d.opacity(DISABLED_OPACITY)))
            .when_some(focus, |d, handle| {
                d.track_focus(&handle).on_mouse_down(MouseButton::Left, move |_, window, cx| focus_from_pointer(&handle, window, cx))
            })
            .when_some(on_click, |d, on_click| activates(d, &ACTIVATION_KEYS, on_click))
            .children(self.children);
        // Expand and collapse, which ask only for a state the collapsible
        // isn't in.
        if let Some(context) = context.filter(|_| !disabled) {
            trigger = answers_expand(trigger, &context);
        }
        trigger.style().refine(&self.style);
        trigger.focus_ring(ring_shown, ring, window)
    }
}

/// The content: its children while the collapsible is open, nothing (no
/// room, no stops) while it is closed.
#[derive(IntoElement, Default)]
pub struct CollapsibleContent {
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl CollapsibleContent {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for CollapsibleContent {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for CollapsibleContent {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CollapsibleContent {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // Outside any collapsible there is nothing to close it.
        if !CollapsibleContext::current().is_none_or(|context| context.open) {
            return div().into_any_element();
        }
        let mut content = div().debug_selector(|| "ui-collapsible-content".into()).children(self.children);
        content.style().refine(&self.style);
        content.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Context, Focusable, Modifiers, Render, TestAppContext, VisualTestContext, px};

    use super::*;
    use crate::test_support;
    use crate::components::Button;

    struct Host {
        open: bool,
        disabled: bool,
        asked: Rc<RefCell<Vec<bool>>>,
        focus: FocusHandle,
    }

    impl Focusable for Host {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            div().size_full().child(
                Collapsible::new("files", self.open)
                    .disabled(self.disabled)
                    .on_open_change(move |open, _, _| asked.borrow_mut().push(*open))
                    .child(CollapsibleTrigger::new("trigger", "Files").focus(&self.focus).child("Files"))
                    .child(CollapsibleContent::new().child("Cargo.toml")),
            )
        }
    }

    fn open(cx: &mut TestAppContext, open: bool, disabled: bool) -> (gpui::Entity<Host>, &mut VisualTestContext) {
        let (host, vcx) = cx.add_window_view(|_, cx| Host { open, disabled, asked: Rc::default(), focus: cx.focus_handle() });
        vcx.run_until_parked();
        (host, vcx)
    }

    /// The spec's "Collapsible": the content is drawn only while open, and
    /// the trigger asks the owner for the other state on a click, enter and
    /// space, without changing anything itself.
    #[test]
    fn the_trigger_asks_for_the_other_state_and_the_content_follows_the_owner() {
        let mut app = test_support::app();
        let (host, cx) = open(&mut app, false, false);
        assert!(cx.debug_bounds("ui-collapsible-content").is_none(), "closed draws no content");
        let focus = cx.update(|_, cx| host.read(cx).focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.simulate_keystrokes("enter space");
        let at = cx.debug_bounds("ui-collapsible-trigger").expect("drawn").center();
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(*cx.update(|_, cx| host.read(cx).asked.borrow().clone()), [true, true, true]);
        assert!(cx.debug_bounds("ui-collapsible-content").is_none(), "the owner's state didn't change");
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.open = true;
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("ui-collapsible-content").is_some());
        cx.simulate_keystrokes("enter");
        assert_eq!(host_last(&host, cx), Some(false), "an open one asks to close");
    }

    fn host_last(host: &gpui::Entity<Host>, cx: &mut VisualTestContext) -> Option<bool> {
        cx.update(|_, cx| host.read(cx).asked.borrow().last().copied())
    }

    /// A disabled collapsible asks nothing, takes no focus and is drawn at
    /// half opacity.
    #[test]
    fn a_disabled_trigger_asks_nothing_and_takes_no_focus() {
        let mut app = test_support::app();
        let (host, cx) = open(&mut app, false, true);
        let focus = cx.update(|_, cx| host.read(cx).focus.clone());
        let at = cx.debug_bounds("ui-collapsible-trigger").expect("drawn").center();
        cx.simulate_click(at, Modifiers::none());
        cx.simulate_keystrokes("enter space");
        assert!(cx.update(|_, cx| host.read(cx).asked.borrow().is_empty()));
        assert!(!cx.update(|window, _| focus.is_focused(window)), "a press focused a disabled trigger");
    }

    /// A button, a sidebar group label and a sidebar menu button each act as
    /// the nearest collapsible's trigger: a click runs the control's own
    /// handler and then asks for the other state, and a disabled collapsible
    /// leaves each inert.
    #[test]
    fn a_button_a_group_label_and_a_menu_button_can_be_the_trigger() {
        use crate::components::{Sidebar, SidebarGroupLabel, SidebarMenuButton, SidebarProvider, SidebarState};

        struct Triggers {
            disabled: bool,
            order: Rc<RefCell<Vec<&'static str>>>,
        }
        impl Render for Triggers {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (own, asked) = (self.order.clone(), self.order.clone());
                let (own_two, own_three) = (self.order.clone(), self.order.clone());
                div().size_full().child(
                    SidebarProvider::new("sidebar", SidebarState::default()).child(
                        Sidebar::new().child(
                            Collapsible::new("all", false)
                                .disabled(self.disabled)
                                .on_open_change(move |_, _, _| asked.borrow_mut().push("asked"))
                                .child(
                                    div().debug_selector(|| "button".into()).child(
                                        Button::new("button", "Button")
                                            .collapsible_trigger()
                                            .on_click(move |_, _, _| own.borrow_mut().push("button")),
                                    ),
                                )
                                .child(
                                    div().debug_selector(|| "label".into()).child(
                                        SidebarGroupLabel::new("Label")
                                            .collapsible_trigger()
                                            .on_click(move |_, _, _| own_two.borrow_mut().push("label")),
                                    ),
                                )
                                .child(
                                    div().debug_selector(|| "menu".into()).child(
                                        SidebarMenuButton::new("menu", "Menu")
                                            .collapsible_trigger()
                                            .on_click(move |_, _, _| own_three.borrow_mut().push("menu")),
                                    ),
                                ),
                        ),
                    ),
                )
            }
        }

        let click_all = |disabled: bool| {
            let mut app = test_support::app();
            let order = Rc::new(RefCell::new(Vec::new()));
            let shared = order.clone();
            let (_, cx) = app.add_window_view(move |_, _| Triggers { disabled, order: shared });
            cx.run_until_parked();
            for name in ["button", "label", "menu"] {
                let at = cx.debug_bounds(name).expect("drawn").center();
                cx.simulate_click(at, Modifiers::none());
            }
            order.take()
        };
        assert_eq!(click_all(false), ["button", "asked", "label", "asked", "menu", "asked"]);
        assert_eq!(click_all(true), Vec::<&str>::new());
    }

    /// Closed content holds no Tab stop: a focusable control in it is not in
    /// the window's tab order until the collapsible opens.
    #[test]
    fn closed_content_holds_no_tab_stop() {
        struct Stops {
            open: bool,
            before: FocusHandle,
            inside: FocusHandle,
        }
        impl Render for Stops {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().size_full().track_focus(&self.before).child(
                    Collapsible::new("files", self.open).child(CollapsibleContent::new().child(
                        Button::new("inside", "Inside").focus(&self.inside),
                    )),
                )
            }
        }
        for (open, expected) in [(false, "before"), (true, "inside")] {
            let mut app = test_support::app();
            let (stops, cx) = app.add_window_view(|_, cx| Stops {
                open,
                before: cx.focus_handle().tab_stop(true),
                inside: cx.focus_handle().tab_stop(true),
            });
            cx.run_until_parked();
            let (before, inside) = cx.update(|_, cx| (stops.read(cx).before.clone(), stops.read(cx).inside.clone()));
            cx.update(|window, cx| {
                window.focus(&before, cx);
                window.focus_next(cx);
            });
            let landed = cx.update(|window, _| if inside.is_focused(window) { "inside" } else { "before" });
            assert_eq!(landed, expected, "tab with the content {}", if open { "open" } else { "closed" });
        }
    }

    /// An expand request (an assistive action's path) asks the owner to open
    /// a closed collapsible and a collapse request to close an open one; one
    /// for the state it is already in asks nothing.
    #[test]
    fn expand_and_collapse_requests_ask_for_the_state_they_name() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, false, false);
        let asked = Rc::new(RefCell::new(Vec::new()));
        let record: OnOpenChange = {
            let asked = asked.clone();
            Rc::new(move |open: &bool, _: &mut Window, _: &mut App| asked.borrow_mut().push(*open))
        };
        for (open, wanted, expected) in
            [(false, true, vec![true]), (true, false, vec![false]), (true, true, vec![]), (false, false, vec![])]
        {
            let context = CollapsibleContext { open, disabled: false, on_open_change: Some(record.clone()) };
            if let Some(request) = context.request(Some(wanted)) {
                cx.update(|window, cx| request(window, cx));
            }
            assert_eq!(asked.take(), expected, "open {open}, asked for {wanted}");
        }
    }

    /// The trigger draws nothing of its own: it is as large as what it
    /// holds, as a Radix trigger `asChild` is.
    #[test]
    fn the_trigger_takes_the_room_of_its_children() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, true, false);
        let trigger = cx.debug_bounds("ui-collapsible-trigger").expect("drawn");
        assert!(trigger.size.height < px(40.) && trigger.size.width > px(0.));
    }
}
