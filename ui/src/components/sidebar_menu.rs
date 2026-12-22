//! Follows: https://ui.shadcn.com/docs/components/sidebar
//!
//! The sidebar's groups and menus (OpenSpec change `ui-sidebar`): the group
//! and its label, action and content, the menu, its items and buttons, their
//! actions, badges and skeletons, and the sub-menu. The sidebar itself, its
//! state and presentation are in [`sidebar`](super::sidebar).
//!
//! Every control here is a Tab stop of its own when its owner gives it a
//! focus handle (`.focus(&handle)`), as a [`Button`](super::Button) is;
//! enter, space and a primary click activate it, and up, down, home and end
//! do nothing on it. A control shows a 2px ring in the sidebar ring colour
//! when focus came from the keyboard, and a disabled one is drawn at half
//! opacity, activates nothing and takes no focus. A part hides itself while
//! its sidebar is collapsed to icons, as the reference's
//! `group-data-[collapsible=icon]:hidden` does, or as the sidebar's
//! header, content and footer do off-canvas.
//!
//! Brindle addition (G-SB2): `SidebarMenuButton`, whose active button reads
//! as selected to assistive technology (AccessKit's selected), which the
//! reference's `data-active` alone doesn't say.
//!
//! Brindle addition (G-SB2): `SidebarMenuSubButton`, whose active button
//! reads as selected, as the menu button does.
//!
//! Brindle addition (G-SB6): `SidebarGroupLabel`, which as a collapsible's
//! trigger (`collapsible_trigger()`) is drawn `text-sm` on the accent under
//! the pointer with a `chevron-down` that becomes `chevron-up` while open,
//! as the reference's example `sidebar-group-collapsible` writes in its own
//! markup.
//!
//! Brindle addition (G-SB6): `SidebarMenuButton`, which as a collapsible's
//! trigger ends in a `chevron-right` that becomes `chevron-down` while open,
//! as the example `sidebar-menu-collapsible` does.

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Rems, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, relative, rems,
};

use crate::a11y::{Role, SetPosition, Semantic as _, Semantics};
use crate::components::collapsible::{CollapsibleContext, answers_expand, with_flip};
use crate::components::sidebar::{SidebarContext, drawn};
use crate::components::tooltip::{Tooltip, TooltipHandler, attach};
use crate::components::{
    ACTIVATION_KEYS, ClickHandler, FocusRing, Skeleton, activates, inert_press, interaction,
};
use crate::icon::Icon;
use crate::primitives::focus_visible::{focus_from_pointer, modality, shows_ring};
use crate::style::{
    SIDEBAR_RING_WIDTH, SidebarActionStyle, SidebarMenuButtonState, sidebar_action_hidden, sidebar_action_reach,
    sidebar_badge_style,
    sidebar_group_action_style, sidebar_group_label_style, sidebar_menu_action_style, sidebar_menu_button_style, sidebar_menu_skeleton_style, sidebar_menu_sub_button_style,
    sidebar_menu_sub_style,
};
use crate::theme::ActiveTheme;

/// A menu button's variants (`variant`): default and outline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMenuButtonVariant {
    #[default]
    Default,
    Outline,
}

/// A menu button's sizes (`size`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMenuButtonSize {
    #[default]
    Default,
    Sm,
    Lg,
}

/// A sub-menu button's sizes (`size`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMenuSubButtonSize {
    Sm,
    #[default]
    Md,
}

/// The width of a menu skeleton's bar, as a share of the row (0.5 to 0.9),
/// from its id: a fixed hash, so the same skeleton keeps its width however
/// often it is drawn. The reference draws a random width once per mount; a
/// `RenderOnce` builder has no mount, so a random width would change on
/// every frame (`ui-sidebar` decision 10).
pub fn skeleton_width(id: &ElementId) -> f32 {
    // FNV-1a over the id's text, which is stable across runs.
    let text = SharedString::from(format!("{id:?}"));
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    // 50% to 89% in whole percents, as `Math.floor(Math.random() * 40) + 50`.
    0.5 + ((hash >> 16) % 40) as f32 / 100.
}

/// The chevron ending a group label that is a collapsible's trigger
/// (`ChevronDownIcon` turned 180 degrees while open, drawn as the icon it
/// ends at, G-SB6): down while closed, up while open.
pub fn group_label_chevron(open: bool) -> Icon {
    if open { Icon::ChevronUp } else { Icon::ChevronDown }
}

/// The chevron ending a menu button that is a collapsible's trigger
/// (`ChevronRightIcon` turned 90 degrees while open, G-SB6): right while
/// closed, down while open.
pub fn menu_button_chevron(open: bool) -> Icon {
    if open { Icon::ChevronDown } else { Icon::ChevronRight }
}

/// The item's group, which an action shown on hover reads.
const ITEM_GROUP: &str = "ui-sidebar-menu-item";

/// How far a sub-menu is moved to the right (`translate-x-px`), and its
/// buttons back to the left.
const SUB_MENU_SHIFT: Pixels = px(1.);

/// An action's own group, which its drawn box reads for the pointer over its
/// larger pointer area.
const ACTION_GROUP: &str = "ui-sidebar-action";

/// Makes `element` a control: a Tab stop when it has a focus handle, a press
/// focuses it as a pointer does (no ring), enter, space and a primary click
/// activate it, and a disabled one does none of that. Returns whether its
/// ring shows (focus came from the keyboard).
fn controlled<E: StatefulInteractiveElement + IntoElement>(
    element: E,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> (E, bool) {
    let (focus, on_click) = interaction(disabled, focus, on_click);
    let focused = focus.as_ref().is_some_and(|handle| handle.is_focused(window));
    let ring = shows_ring(focused, modality(window, cx), false);
    let element = element
        .when(disabled, inert_press)
        .when_some(focus, |d, handle| {
            d.track_focus(&handle).on_mouse_down(MouseButton::Left, move |_, window, cx| focus_from_pointer(&handle, window, cx))
        })
        .when_some(on_click, |d, on_click| activates(d, &ACTIVATION_KEYS, on_click));
    (element, ring)
}

/// A group: a column padded 0.5rem holding an optional label, an optional
/// action and its content.
#[derive(IntoElement, Default)]
pub struct SidebarGroup {
    children: Vec<AnyElement>,
}

impl SidebarGroup {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for SidebarGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarGroup {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        if !drawn() {
            return div().into_any_element();
        }
        div().relative().flex().flex_col().flex_none().w_full().min_w_0().p_2().children(self.children).into_any_element()
    }
}

/// A group's label: 2rem tall, `text-xs` in the sidebar foreground at 70%,
/// hidden while the sidebar is collapsed to icons. As a collapsible's
/// trigger ([`SidebarGroupLabel::collapsible_trigger`]) it is `text-sm`,
/// on the accent under the pointer, and ends in a chevron.
#[derive(IntoElement)]
pub struct SidebarGroupLabel {
    label: SharedString,
    collapsible_trigger: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl SidebarGroupLabel {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), collapsible_trigger: false, focus: None, on_click: None }
    }

    /// Makes it the trigger of the nearest [`Collapsible`](super::Collapsible):
    /// activating it asks the collapsible's owner to flip it, and it reads
    /// expanded or collapsed. Brindle addition G-SB6 draws its chevron.
    pub fn collapsible_trigger(mut self) -> Self {
        self.collapsible_trigger = true;
        self
    }

    /// The handle a trigger is focused through.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Runs before a trigger flips its collapsible.
    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }
}

impl RenderOnce for SidebarGroupLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let context = SidebarContext::current();
        if !drawn() || context.presentation().icon_collapsed() {
            return div().into_any_element();
        }
        let t = cx.ui_theme();
        let rest = sidebar_group_label_style(self.collapsible_trigger, false, &t);
        let hover = sidebar_group_label_style(self.collapsible_trigger, true, &t);
        let label = div()
            .debug_selector(|| "ui-sidebar-group-label".into())
            .flex()
            .flex_none()
            .items_center()
            .h(rest.height)
            .px(rest.padding_x)
            .rounded(rest.radius)
            .text_size(rest.text_size)
            .font_weight(rest.font_weight)
            .text_color(rest.foreground);
        if !self.collapsible_trigger {
            return label.child(self.label).into_any_element();
        }
        let collapsible = CollapsibleContext::current();
        let open = collapsible.as_ref().is_some_and(|c| c.open());
        let disabled = collapsible.as_ref().is_some_and(|c| c.disabled());
        let flip = collapsible.as_ref().and_then(|c| c.request(None));
        let semantics = Semantics::new(Role::Button).name(self.label.clone()).expanded(open);
        let id = ElementId::from(SharedString::from(format!("ui-sidebar-group-label-{}", self.label)));
        let label = label
            .id(id)
            .semantics(&semantics)
            .gap(rems(0.5))
            .w_full()
            .when(!disabled, |d| {
                d.cursor_pointer().hover(move |s| {
                    let s = s.text_color(hover.foreground);
                    match hover.background {
                        Some(background) => s.bg(background),
                        None => s,
                    }
                })
            })
            .opacity(if disabled { crate::components::DISABLED_OPACITY } else { 1. })
            .child(div().flex_1().min_w_0().truncate().child(self.label.clone()))
            .child(div().flex_none().child(group_label_chevron(open).size(rems(1.))));
        let (mut label, ring_shown) =
            controlled(label, self.focus, with_flip(self.on_click, flip), disabled, window, cx);
        if let Some(collapsible) = collapsible.filter(|_| !disabled) {
            label = answers_expand(label, &collapsible);
        }
        label.focus_ring_of(SIDEBAR_RING_WIDTH, ring_shown, rest.ring, window).into_any_element()
    }
}

/// A group's action: a 1.25rem square icon button at the group's top
/// right, named by its constructor. Hidden while the sidebar is collapsed
/// to icons.
#[derive(IntoElement)]
pub struct SidebarGroupAction {
    id: ElementId,
    icon: Icon,
    name: SharedString,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl SidebarGroupAction {
    pub fn new(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), icon, name: name.into(), focus: None, on_click: None }
    }

    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }
}

impl RenderOnce for SidebarGroupAction {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !drawn() || SidebarContext::current().presentation().icon_collapsed() {
            return div().into_any_element();
        }
        let reach = sidebar_action_reach(SidebarContext::current().is_wide());
        let action = ActionControl {
            id: self.id,
            icon: self.icon,
            name: self.name,
            focus: self.focus,
            on_click: self.on_click,
            style: sidebar_group_action_style(&cx.ui_theme()),
            reach,
            disabled: false,
            hidden: false,
            beside_button: false,
            shields_press: false,
            selector: "ui-sidebar-group-action",
        };
        action.draw(window, cx)
    }
}

/// What a group action and a menu action share: a small icon button at the
/// corner of its group or item, whose pointer area reaches `reach` beyond its
/// box on every side while the window is narrow (`after:-inset-2
/// md:after:hidden`). The control is the larger box, which takes the focus,
/// the press and the node; the smaller box inside it is what is drawn, its
/// hover and its ring.
struct ActionControl {
    id: ElementId,
    icon: Icon,
    name: SharedString,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
    style: SidebarActionStyle,
    reach: Rems,
    disabled: bool,
    /// Drawn at no opacity until its item is hovered or holds focus.
    hidden: bool,
    /// Beside a menu button, whose hover turns its text to the accent's
    /// (`peer-hover/menu-button`, the item's group here).
    beside_button: bool,
    /// The item's button under it never hears a press on it.
    shields_press: bool,
    selector: &'static str,
}

impl ActionControl {
    fn draw(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let Self { id, icon, name, focus, on_click, style, reach, disabled, hidden, beside_button, shields_press, selector } = self;
        let control = div()
            .id(id)
            .group(ACTION_GROUP)
            .semantics(&Semantics::new(Role::Button).name(name))
            .absolute()
            .top(rems(style.top.0 - reach.0))
            .right(rems(style.right.0 - reach.0))
            .flex()
            .items_center()
            .justify_center()
            .size(rems(style.size.0 + 2. * reach.0))
            .when(disabled, |d| d.opacity(crate::components::DISABLED_OPACITY))
            .when(hidden, |d| d.opacity(0.).group_hover(ITEM_GROUP, |s| s.opacity(1.)))
            .when(!disabled, |d| d.cursor_pointer())
            .when(shields_press, |d| d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
        let (control, ring_shown) = controlled(control, focus, on_click, disabled, window, cx);
        let face = div()
            .debug_selector(|| selector.into())
            .flex()
            .items_center()
            .justify_center()
            .size(style.size)
            .rounded(style.radius)
            .text_color(style.foreground)
            .when(beside_button, |d| d.group_hover(ITEM_GROUP, move |s| s.text_color(style.hover_foreground)))
            .when(!disabled, |d| {
                d.group_hover(ACTION_GROUP, move |s| s.bg(style.hover_background).text_color(style.hover_foreground))
            })
            .child(icon.size(style.icon_size))
            .focus_ring_of(SIDEBAR_RING_WIDTH, ring_shown, style.ring, window);
        control.child(face).into_any_element()
    }
}

/// A group's content: `w-full text-sm`.
#[derive(IntoElement, Default)]
pub struct SidebarGroupContent {
    children: Vec<AnyElement>,
}

impl SidebarGroupContent {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for SidebarGroupContent {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarGroupContent {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().w_full().text_size(rems(0.875)).children(self.children)
    }
}

/// A menu: a list of items, 0.25rem apart.
#[derive(IntoElement)]
pub struct SidebarMenu {
    id: ElementId,
    items: Vec<SidebarMenuItem>,
}

impl SidebarMenu {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), items: Vec::new() }
    }

    pub fn item(mut self, item: SidebarMenuItem) -> Self {
        self.items.push(item);
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = SidebarMenuItem>) -> Self {
        self.items.extend(items);
        self
    }
}

impl RenderOnce for SidebarMenu {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        if !drawn() {
            return div().into_any_element();
        }
        let len = self.items.len();
        div()
            .id(self.id)
            .semantics(&Semantics::new(Role::List))
            .debug_selector(|| "ui-sidebar-menu".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .gap(rems(0.25))
            .children(self.items.into_iter().enumerate().map(|(ix, item)| item.at(SetPosition::of_index(ix, len))))
            .into_any_element()
    }
}

/// A menu's item: holds a button, and optionally its action, its badge and
/// a sub-menu (as children).
#[derive(IntoElement)]
pub struct SidebarMenuItem {
    id: ElementId,
    place: Option<SetPosition>,
    button: Option<SidebarMenuButton>,
    action: Option<SidebarMenuAction>,
    badge: Option<SidebarMenuBadge>,
    contains: Vec<FocusHandle>,
    children: Vec<AnyElement>,
}

impl SidebarMenuItem {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), place: None, button: None, action: None, badge: None, contains: Vec::new(), children: Vec::new() }
    }

    pub fn button(mut self, button: SidebarMenuButton) -> Self {
        self.button = Some(button);
        self
    }

    /// The item's action, drawn over the end of its button.
    pub fn action(mut self, action: SidebarMenuAction) -> Self {
        self.action = Some(action);
        self
    }

    /// The item's badge, at its end.
    pub fn badge(mut self, badge: SidebarMenuBadge) -> Self {
        self.badge = Some(badge);
        self
    }

    /// A handle inside the item whose focus keeps an action shown on hover
    /// shown (`group-focus-within/menu-item:opacity-100`): its button's.
    pub fn focus_within(mut self, handle: &FocusHandle) -> Self {
        self.contains.push(handle.clone());
        self
    }

    /// Its place among its menu's items, which the menu gives.
    fn at(mut self, place: Option<SetPosition>) -> Self {
        self.place = place;
        self
    }
}

impl ParentElement for SidebarMenuItem {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarMenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // `group-has-data-[sidebar=menu-action]/menu-item:pr-8`: room for an
        // action only, as the reference's; a badge sits over the label's end.
        let has_end = self.action.is_some();
        let (size, active) = self.button.as_ref().map_or((SidebarMenuButtonSize::default(), false), |b| (b.size, b.active));
        let focused_within = self
            .contains
            .iter()
            .chain(self.action.as_ref().and_then(|action| action.focus.as_ref()))
            .any(|handle| handle.contains_focused(window, cx));
        let semantics = Semantics::new(Role::ListItem).set(self.place);
        div()
            .id(self.id)
            .semantics(&semantics)
            .group(ITEM_GROUP)
            .relative()
            .w_full()
            .min_w_0()
            .children(self.button.map(|button| button.with_end(has_end)))
            .children(self.action.map(|action| action.beside(size, active, focused_within)))
            .children(self.badge.map(|badge| badge.beside(size, active)))
            .children(self.children)
    }
}

/// A menu button: an icon and a label cut with an ellipsis, in a size and a
/// variant, active or not. Its tooltip shows only while the sidebar is
/// collapsed to icons in a wide window.
#[derive(IntoElement)]
pub struct SidebarMenuButton {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    active: bool,
    variant: SidebarMenuButtonVariant,
    size: SidebarMenuButtonSize,
    expanded: Option<bool>,
    disabled: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
    tooltip: Option<SharedString>,
    collapsible_trigger: bool,
    has_end: bool,
    hit_name: Option<SharedString>,
}

impl SidebarMenuButton {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            active: false,
            variant: SidebarMenuButtonVariant::default(),
            size: SidebarMenuButtonSize::default(),
            expanded: None,
            disabled: false,
            focus: None,
            on_click: None,
            tooltip: None,
            collapsible_trigger: false,
            has_end: false,
            hit_name: None,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The reference's `isActive`.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn variant(mut self, variant: SidebarMenuButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: SidebarMenuButtonSize) -> Self {
        self.size = size;
        self
    }

    /// Whether what this button opens is expanded, for a dropdown's or a
    /// collapsible's trigger (the `aria-expanded` and `data-open` Radix sets).
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// Half opacity, no activation and no focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }

    /// Shown at the pointer after a pause while the sidebar is collapsed
    /// to icons in a wide window, and never otherwise.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Makes it the trigger of the nearest [`Collapsible`](super::Collapsible)
    /// (the reference's `CollapsibleTrigger asChild`): activating it asks the
    /// collapsible's owner to flip it, and it reads expanded or collapsed.
    /// Brindle addition G-SB6 ends it in a chevron.
    pub fn collapsible_trigger(mut self) -> Self {
        self.collapsible_trigger = true;
        self
    }

    /// Records it as a hit target under `name` (test instrumentation).
    pub fn hit_name(mut self, name: impl Into<SharedString>) -> Self {
        self.hit_name = Some(name.into());
        self
    }

    /// Leaves room at its end for its item's action or badge.
    fn with_end(mut self, has_end: bool) -> Self {
        self.has_end = has_end;
        self
    }
}

/// A menu button's node: a button named by its label, selected while
/// active (Brindle addition G-SB2), and expanded or collapsed when it opens
/// something.
pub fn sidebar_menu_button_semantics(label: &SharedString, active: bool, expanded: Option<bool>) -> Semantics {
    let semantics = Semantics::new(Role::Button).name(label.clone());
    let semantics = if active { semantics.selected(true) } else { semantics };
    match expanded {
        Some(expanded) => semantics.expanded(expanded),
        None => semantics,
    }
}

impl RenderOnce for SidebarMenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !drawn() {
            return div().into_any_element();
        }
        let t = cx.ui_theme();
        let context = SidebarContext::current();
        let collapsed = context.presentation().icon_collapsed();
        let collapsible = self.collapsible_trigger.then(CollapsibleContext::current).flatten();
        let disabled = self.disabled || collapsible.as_ref().is_some_and(|c| c.disabled());
        let open = collapsible.as_ref().map(|c| c.open());
        let state = SidebarMenuButtonState {
            active: self.active,
            hovered: false,
            icon_collapsed: collapsed,
            has_end: self.has_end,
            disabled,
        };
        let rest = sidebar_menu_button_style(self.variant, self.size, state, &t);
        let hover = sidebar_menu_button_style(self.variant, self.size, SidebarMenuButtonState { hovered: true, ..state }, &t);
        let semantics = sidebar_menu_button_semantics(&self.label, self.active, open.or(self.expanded));
        let flip = collapsible.as_ref().and_then(|c| c.request(None));
        let tooltip: Option<TooltipHandler> = self
            .tooltip
            .filter(|_| collapsed && context.is_wide() && !disabled)
            .map(|text| -> TooltipHandler { Box::new(move |_, _| Tooltip::new(text.clone())) });
        let button = div()
            .id(self.id)
            .semantics(&semantics)
            .debug_selector(|| "ui-sidebar-menu-button".into())
            .flex()
            .flex_none()
            .items_center()
            // The reference's `overflow-hidden` is left off: the ring is a child
            // outside the button's box here (not a box-shadow), which the
            // button's own overflow would clip to its corners; the label
            // truncates itself.
            .gap(rest.gap)
            .h(rest.height)
            .map(|d| match rest.width {
                Some(width) => d.w(width),
                None => d.w_full(),
            })
            .pl(rest.padding)
            .pr(rest.padding_end)
            .rounded(rest.radius)
            .text_size(rest.text_size)
            .font_weight(rest.font_weight)
            .text_color(rest.foreground)
            .opacity(rest.opacity)
            .when_some(rest.background, |d, background| d.bg(background))
            .when_some(rest.border, |d, border| d.border_1().border_color(border))
            .when(!disabled, |d| {
                d.cursor_pointer().hover(move |s| {
                    let mut s = s.text_color(hover.foreground);
                    if let Some(background) = hover.background {
                        s = s.bg(background);
                    }
                    if let Some(border) = hover.border {
                        s = s.border_color(border);
                    }
                    s
                })
            })
            .children(self.icon.map(|icon| div().flex_none().child(icon.size(rest.icon_size))))
            .when(rest.shows_label, |d| {
                d.child(div().debug_selector(|| "ui-sidebar-menu-button-label".into()).min_w_0().truncate().child(self.label.clone()))
            })
            // Brindle addition G-SB6: a collapsible's trigger ends in its chevron.
            .when(rest.shows_label && open.is_some(), |d| {
                let chevron = menu_button_chevron(open == Some(true));
                d.child(div().flex_none().ml_auto().child(chevron.size(rest.icon_size)))
            });
        let button = attach(button, tooltip, cx.scoped_theme());
        let (mut button, ring_shown) = controlled(button, self.focus, with_flip(self.on_click, flip), disabled, window, cx);
        if let Some(collapsible) = collapsible.filter(|_| !disabled) {
            button = answers_expand(button, &collapsible);
        }
        let button = button.focus_ring_of(SIDEBAR_RING_WIDTH, ring_shown, rest.ring, window);
        crate::primitives::hit_targets::HitTargetExt::maybe_hit_target(button, self.hit_name)
    }
}

/// A menu action: a 1.25rem square icon button at its item's end, over the
/// end of the item's button (which leaves room for it), named by its
/// constructor. A press on it doesn't activate the button. Hidden while the
/// sidebar is collapsed to icons.
#[derive(IntoElement)]
pub struct SidebarMenuAction {
    id: ElementId,
    icon: Icon,
    name: SharedString,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
    show_on_hover: bool,
    disabled: bool,
    size: SidebarMenuButtonSize,
    active: bool,
    focused_within: bool,
}

impl SidebarMenuAction {
    pub fn new(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            name: name.into(),
            focus: None,
            on_click: None,
            show_on_hover: false,
            disabled: false,
            size: SidebarMenuButtonSize::default(),
            active: false,
            focused_within: false,
        }
    }

    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }

    /// Shown only while the pointer is over its item or focus is in it
    /// (the reference's `showOnHover`).
    pub fn show_on_hover(mut self, show_on_hover: bool) -> Self {
        self.show_on_hover = show_on_hover;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What its item says of its button.
    fn beside(mut self, size: SidebarMenuButtonSize, active: bool, focused_within: bool) -> Self {
        (self.size, self.active, self.focused_within) = (size, active, focused_within);
        self
    }
}

impl RenderOnce for SidebarMenuAction {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !drawn() || SidebarContext::current().presentation().icon_collapsed() {
            return div().into_any_element();
        }
        let wide = SidebarContext::current().is_wide();
        // `md:opacity-0`: shown on hover only in a wide window; a narrow
        // one has no hover to show it with, so it is always shown.
        let hidden = sidebar_action_hidden(self.show_on_hover, self.focused_within, wide);
        let action = ActionControl {
            id: self.id,
            icon: self.icon,
            name: self.name,
            focus: self.focus,
            on_click: self.on_click,
            style: sidebar_menu_action_style(self.size, self.active, &cx.ui_theme()),
            reach: sidebar_action_reach(wide),
            disabled: self.disabled,
            hidden,
            beside_button: true,
            shields_press: true,
            selector: "ui-sidebar-menu-action",
        };
        action.draw(window, cx)
    }
}

/// A menu badge: a 1.25rem-tall `text-xs` count at its item's end, taking
/// no pointer events. Hidden while the sidebar is collapsed to icons.
#[derive(IntoElement)]
pub struct SidebarMenuBadge {
    text: SharedString,
    size: SidebarMenuButtonSize,
    active: bool,
}

impl SidebarMenuBadge {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), size: SidebarMenuButtonSize::default(), active: false }
    }

    /// What its item says of its button.
    fn beside(mut self, size: SidebarMenuButtonSize, active: bool) -> Self {
        (self.size, self.active) = (size, active);
        self
    }
}

impl RenderOnce for SidebarMenuBadge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !drawn() || SidebarContext::current().presentation().icon_collapsed() {
            return div().into_any_element();
        }
        let style = sidebar_badge_style(self.size, self.active, &cx.ui_theme());
        div()
            .debug_selector(|| "ui-sidebar-menu-badge".into())
            .absolute()
            .top(style.top)
            .right(style.right)
            .flex()
            .items_center()
            .justify_center()
            .h(style.height)
            .min_w(style.min_width)
            .px(style.padding_x)
            .rounded(style.radius)
            .text_size(style.text_size)
            .font_weight(style.font_weight)
            .text_color(style.foreground)
            // `peer-hover/menu-button:text-sidebar-accent-foreground`.
            .group_hover(ITEM_GROUP, move |s| s.text_color(style.hover_foreground))
            .child(self.text)
            .into_any_element()
    }
}

/// A menu skeleton: a 2rem-tall row holding an optional 1rem square
/// skeleton and a 1rem-tall bar between 50% and 90% of the row's width,
/// fixed for its id.
#[derive(IntoElement)]
pub struct SidebarMenuSkeleton {
    id: ElementId,
    show_icon: bool,
    pulse: Option<u32>,
}

impl SidebarMenuSkeleton {
    /// `id` keeps the bar's width the same each time it is drawn.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), show_icon: false, pulse: None }
    }

    pub fn show_icon(mut self, show_icon: bool) -> Self {
        self.show_icon = show_icon;
        self
    }

    /// The step of the skeletons' pulse ([`Skeleton::pulse`]).
    pub fn pulse(mut self, step: u32) -> Self {
        self.pulse = Some(step);
        self
    }
}

impl RenderOnce for SidebarMenuSkeleton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = sidebar_menu_skeleton_style(&cx.ui_theme());
        let skeleton = |skeleton: Skeleton| match self.pulse {
            Some(step) => skeleton.pulse(step),
            None => skeleton,
        };
        div()
            .debug_selector(|| "ui-sidebar-menu-skeleton".into())
            .flex()
            .flex_none()
            .items_center()
            .h(style.height)
            .gap(style.gap)
            .px(style.padding_x)
            .rounded(style.radius)
            .when(self.show_icon, |d| {
                d.child(skeleton(Skeleton::new().size(style.icon_size).rounded(style.radius)))
            })
            .child(
                skeleton(Skeleton::new())
                    .h(style.bar_height)
                    .flex_1()
                    .max_w(relative(skeleton_width(&self.id))),
            )
    }
}

/// A sub-menu: a list of items under a menu button, indented 0.875rem behind
/// a border line. Hidden, with its items, while the sidebar is collapsed to
/// icons.
#[derive(IntoElement)]
pub struct SidebarMenuSub {
    id: ElementId,
    items: Vec<SidebarMenuSubItem>,
}

impl SidebarMenuSub {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), items: Vec::new() }
    }

    pub fn item(mut self, item: SidebarMenuSubItem) -> Self {
        self.items.push(item);
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = SidebarMenuSubItem>) -> Self {
        self.items.extend(items);
        self
    }
}

impl RenderOnce for SidebarMenuSub {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !drawn() || SidebarContext::current().presentation().icon_collapsed() {
            return div().into_any_element();
        }
        let style = sidebar_menu_sub_style(&cx.ui_theme());
        let len = self.items.len();
        div()
            .id(self.id)
            .semantics(&Semantics::new(Role::List))
            .debug_selector(|| "ui-sidebar-menu-sub".into())
            // `translate-x-px`, which each button's `-translate-x-px`
            // undoes, so the border line sits 1px to the right of the
            // buttons' left edge.
            .relative()
            .left(SUB_MENU_SHIFT)
            .flex()
            .flex_col()
            .min_w_0()
            .mx(style.margin_x)
            .px(style.padding_x)
            .py(style.padding_y)
            .gap(style.gap)
            .border_l_1()
            .border_color(style.border)
            .children(self.items.into_iter().enumerate().map(|(ix, item)| item.at(SetPosition::of_index(ix, len))))
            .into_any_element()
    }
}

/// A sub-menu's item: holds a sub-menu button.
#[derive(IntoElement)]
pub struct SidebarMenuSubItem {
    id: ElementId,
    place: Option<SetPosition>,
    children: Vec<AnyElement>,
}

impl SidebarMenuSubItem {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), place: None, children: Vec::new() }
    }

    fn at(mut self, place: Option<SetPosition>) -> Self {
        self.place = place;
        self
    }
}

impl ParentElement for SidebarMenuSubItem {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarMenuSubItem {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id(self.id)
            .semantics(&Semantics::new(Role::ListItem).set(self.place))
            .relative()
            .w_full()
            .min_w_0()
            .children(self.children)
    }
}

/// A sub-menu button: a link (the reference's `<a>`) 1.75rem tall in sizes
/// md (`text-sm`) and sm (`text-xs`), active or not as its owner says.
/// Hidden, with its sub-menu, while the sidebar is collapsed to icons. A
/// press asks its owner (an app has no `href`).
#[derive(IntoElement)]
pub struct SidebarMenuSubButton {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    size: SidebarMenuSubButtonSize,
    active: bool,
    disabled: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl SidebarMenuSubButton {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            size: SidebarMenuSubButtonSize::default(),
            active: false,
            disabled: false,
            focus: None,
            on_click: None,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn size(mut self, size: SidebarMenuSubButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }
}

/// A sub-menu button's node: a link named by its label, selected while
/// active (Brindle addition G-SB2).
pub fn sidebar_menu_sub_button_semantics(label: &SharedString, active: bool) -> Semantics {
    let semantics = Semantics::new(Role::Link).name(label.clone());
    if active { semantics.selected(true) } else { semantics }
}

impl RenderOnce for SidebarMenuSubButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !drawn() || SidebarContext::current().presentation().icon_collapsed() {
            return div().into_any_element();
        }
        let t = cx.ui_theme();
        let rest = sidebar_menu_sub_button_style(self.size, self.active, false, self.disabled, &t);
        let hover = sidebar_menu_sub_button_style(self.size, self.active, true, self.disabled, &t);
        let button = div()
            .id(self.id)
            .semantics(&sidebar_menu_sub_button_semantics(&self.label, self.active))
            .debug_selector(|| "ui-sidebar-menu-sub-button".into())
            // `-translate-x-px`: back from the sub-menu's own shift.
            .relative()
            .left(-SUB_MENU_SHIFT)
            .flex()
            .items_center()
            .min_w_0()
            // No `overflow-hidden`: it would clip the ring (see the menu button).
            .gap(rest.gap)
            .h(rest.height)
            .px(rest.padding_x)
            .rounded(rest.radius)
            .text_size(rest.text_size)
            .text_color(rest.foreground)
            .font_weight(FontWeight::NORMAL)
            .opacity(rest.opacity)
            .when_some(rest.background, |d, background| d.bg(background))
            .when(!self.disabled, |d| {
                d.cursor_pointer().hover(move |s| {
                    let s = s.text_color(hover.foreground);
                    match hover.background {
                        Some(background) => s.bg(background),
                        None => s,
                    }
                })
            })
            .children(self.icon.map(|icon| div().flex_none().text_color(rest.icon_color).child(icon.size(rest.icon_size))))
            .child(div().min_w_0().truncate().child(self.label));
        let (button, ring_shown) = controlled(button, self.focus, self.on_click, self.disabled, window, cx);
        button.focus_ring_of(SIDEBAR_RING_WIDTH, ring_shown, rest.ring, window).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The spec's "Group label chevron": the label's chevron points down
    /// closed and up open, the menu button's right closed and down open.
    #[test]
    fn the_collapsible_triggers_chevrons_follow_the_open_state() {
        assert_eq!((group_label_chevron(false), group_label_chevron(true)), (Icon::ChevronDown, Icon::ChevronUp));
        assert_eq!((menu_button_chevron(false), menu_button_chevron(true)), (Icon::ChevronRight, Icon::ChevronDown));
    }

    /// A skeleton's bar is between 50% and 90% of its row, and the same
    /// for the same id.
    #[test]
    fn a_skeleton_width_is_between_half_and_nine_tenths_and_stable() {
        let mut distinct = std::collections::BTreeSet::new();
        for n in 0..200 {
            let id = ElementId::from(SharedString::from(format!("skeleton-{n}")));
            let width = skeleton_width(&id);
            assert!((0.5..=0.9).contains(&width), "{id:?}: {width}");
            assert_eq!(width, skeleton_width(&id), "{id:?}");
            distinct.insert((width * 100.).round() as u32);
        }
        assert!(distinct.len() > 10, "widths vary with the id: {distinct:?}");
        assert_eq!(skeleton_width(&"a".into()), skeleton_width(&"a".into()));
    }
}
