//! Follows: https://ui.shadcn.com/docs/components/tabs
//!
//! `TabList` and `TabTrigger`: shadcn's Tabs (Radix's tab list and
//! triggers), with what a window's tab strip adds.
//!
//! A `RenderOnce` builder, controlled by its owner: the owner keeps the
//! triggers and which one is active, passes them in on each render, and is
//! asked through handlers to activate ([`TabActivate`]), close (the index)
//! or move ([`TabMove`]) a trigger. `TabsContent` isn't built: what the
//! active trigger shows is the owner's.
//!
//! Keyboard, as Radix's roving focus with automatic activation: the list is
//! one keyboard stop, focused through the `FocusHandle` the owner gives it,
//! and focus rests on the active trigger, which shows the ring. While it
//! has focus, left and right ask the owner to activate the previous and
//! next enabled trigger, wrapping at the ends, and home or PageUp, end or
//! PageDown the first and last ([`tab_key`], [`tab_target`]); disabled
//! triggers are skipped, and a modified key is left alone. Focus stays on
//! the list, so once the owner activates the trigger it has focus. Enter,
//! space and Escape are left to the owner (a tab strip sends focus back to
//! its terminal on them).
//!
//! Pointer: a primary press on an enabled trigger asks the owner to
//! activate it and goes no further. Unlike Radix it focuses nothing, and no
//! press anywhere on the list moves focus: the owner decides where focus
//! goes (a tab strip focuses the tab's terminal). The additions a tab strip
//! needs, each listed in the crate's README:
//! - a close button (`closable`): a ghost icon button at the trigger's end,
//!   shown on the active trigger and on a hovered one, whose click asks the
//!   owner to close the trigger and doesn't activate it;
//! - a middle press on a closable trigger asks the owner to close it;
//! - with `on_context_menu`, a secondary press on an enabled trigger asks
//!   the owner for its menu ([`TabContextMenu`]) and goes no further;
//! - leading elements (an icon, status and bell dots) and trailing
//!   adornments, and a tooltip on the trigger and on its close button;
//! - a bar along the bottom edge of a trigger ([`TabTrigger::edge_bar`]),
//!   such as a progress bar, which doesn't change its size;
//! - a badge after a trigger's label ([`TabTrigger::badge`]), a label cut
//!   only once the trigger's is down to its first few characters, or an
//!   icon;
//! - a minimum and maximum width ([`TabWidth`]) with the label cut by an
//!   ellipsis;
//! - with `on_move`, a trigger can be dragged onto another, which asks the
//!   owner to move it there; a bar on the side where it will land marks the
//!   target while dragging ([`drop_side`]);
//! - per-trigger colours from the owner ([`TabTrigger::surface`],
//!   [`TabTrigger::text_color`]), drawn whether the trigger is active or
//!   not, its icons and close button in the text colour.
//!
//! The list is always shadcn's default (pill) list: the triggers in one
//! rounded muted rectangle, the active one raised with a shadow.
//!
//! Brindle addition (G32): `TabTrigger::description`, the trigger's accessible description (its mark in words, a step's `answered`), read after its name and drawn nowhere.
//!
//! A disabled trigger is drawn at half opacity and takes no part: no
//! activation, close, drag or drop, and no tooltip.

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement,
    KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, ParentElement, Pixels, Refineable, Render, RenderOnce,
    Orientation, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, div, prelude::FluentBuilder, px,
};

use crate::a11y::{Assistive, Role, Semantic as _, SetPosition, Semantics};
use crate::components::button::Button;
use crate::components::tooltip::{Tooltip, TooltipFor, TooltipHandler, attach};
use crate::components::badge::{Badge, TitleText, title_and_badge};
use crate::components::{DISABLED_OPACITY, EdgeBar, FocusRing};
use crate::icon::{Icon, LEGIBLE_ICON_STROKE};
use crate::primitives::focus_visible::{Modality, modality, set_modality, shows_ring};
use crate::primitives::hit_targets::HitTargetExt;
use crate::primitives::nav::ListNav;
use crate::style::{
    ButtonSize, ButtonVariant, TAB_DRAG_MAX_WIDTH, TAB_LINE_WIDTH, TabColors, TabWidth, tab_drag_style, tab_list_style,
    tab_style,
};
use crate::theme::{ActiveFont, ActiveTheme};

/// The size of an icon in a trigger ([`TabTrigger::leading_icon`]): 14px
/// at the root size, as the trigger's `text-sm` is.
const LEADING_ICON_SIZE: gpui::Rems = gpui::rems(0.875);

/// Where a key moves focus in a tab list: Radix's roving-focus intents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKey {
    Prev,
    Next,
    First,
    Last,
}

/// The intent of a key-down on a focused, horizontal, left-to-right tab
/// list, as Radix's roving focus maps it: left and right, home and PageUp,
/// end and PageDown. Up and down mean nothing in a horizontal list, and a
/// key held with ctrl, alt, shift or the platform key is left alone. A
/// held key repeats.
pub fn tab_key(key: &str, modifiers: Modifiers) -> Option<TabKey> {
    if modifiers.modified() {
        return None;
    }
    Some(match key {
        "left" => TabKey::Prev,
        "right" => TabKey::Next,
        "home" | "pageup" => TabKey::First,
        "end" | "pagedown" => TabKey::Last,
        _ => return None,
    })
}

/// The trigger `key` moves to from `current` (the active one) among
/// `count` triggers, of which `enabled` says which can be reached: the
/// previous or next enabled one, coming round past the ends, or the first
/// or last enabled one. `None` when no trigger is enabled, and when the
/// move ends on `current` itself (it is the only one, or already the
/// first or last): there is nothing to activate.
pub fn tab_target(key: TabKey, current: Option<usize>, count: usize, enabled: impl Fn(usize) -> bool) -> Option<usize> {
    let from = current.filter(|ix| *ix < count);
    let mut nav = ListNav { highlight: from, count, wrap: true };
    let target = match key {
        TabKey::Prev => nav.prev(&enabled),
        TabKey::Next => nav.next(&enabled),
        TabKey::First => nav.first(&enabled),
        TabKey::Last => nav.last(&enabled),
    };
    target.filter(|ix| enabled(*ix) && Some(*ix) != from)
}

/// Which side of the target trigger a dragged one lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropSide {
    Left,
    Right,
}

/// Where the trigger at `from`, dropped on the one at `to`, ends up: moved
/// to `to`'s place, which is after it when it came from the left (the
/// triggers between move left) and before it when it came from the right.
/// `None` for a drop on itself, which moves nothing.
pub fn drop_side(from: usize, to: usize) -> Option<DropSide> {
    match from.cmp(&to) {
        std::cmp::Ordering::Less => Some(DropSide::Right),
        std::cmp::Ordering::Greater => Some(DropSide::Left),
        std::cmp::Ordering::Equal => None,
    }
}

/// The side of the trigger at `to` that the dragged trigger, `dragged` by
/// its id, lands on, with `triggers` the list's trigger ids as it was last
/// rendered: [`drop_side`] from where the dragged trigger is now, which
/// may not be where its drag began. `None` for a drop on itself, and for a
/// trigger the list no longer has.
pub fn drop_target(triggers: &[ElementId], dragged: &ElementId, to: usize) -> Option<DropSide> {
    let from = triggers.iter().position(|id| id == dragged)?;
    drop_side(from, to)
}

/// The owner is asked to make the trigger at `index` the active one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabActivate {
    pub index: usize,
    /// How the user asked: a primary press (`Pointer`), or an arrow, home
    /// or end while the list had focus (`Keyboard`). A tab strip focuses
    /// the tab's content after a press and leaves focus on the list after
    /// a key.
    pub by: Modality,
}

/// The owner is asked to move the trigger whose id is `from` to the place
/// of the trigger at `to`, the index of the trigger it was dropped on as
/// the list was last rendered. The dragged trigger is named by its id,
/// since triggers may have moved since its drag began; the owner finds it
/// among its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabMove {
    pub from: ElementId,
    pub to: usize,
}

/// The owner is asked for the menu of the trigger at `index`, by a
/// secondary press or by assistive technology ([`TabMenuVia`]).
#[derive(Clone, Debug)]
pub struct TabContextMenu {
    pub index: usize,
    pub via: TabMenuVia,
}

/// How a trigger's menu was asked for.
#[derive(Clone, Debug)]
pub enum TabMenuVia {
    /// A secondary press, for a [`ContextMenu`] opened on it
    /// ([`ContextMenu::open_on_press`]), whose release ends the gesture.
    ///
    /// [`ContextMenu`]: crate::components::context_menu::ContextMenu
    /// [`ContextMenu::open_on_press`]: crate::components::context_menu::ContextMenu::open_on_press
    Press(MouseDownEvent),
    /// An assistive technology's context-menu request
    /// ([`Assistive::ShowContextMenu`]): the trigger's bounds as last laid
    /// out, in window coordinates, for a menu anchored below it.
    Assistive(Bounds<Pixels>),
}

/// The name of a trigger's close button: `Close <label>`, since the
/// button shows only an `x`.
pub fn close_name(label: &str) -> SharedString {
    format!("Close {label}").into()
}

/// The list's node: Radix's `tablist`, horizontal, named by the owner.
pub fn tab_list_semantics(name: Option<SharedString>) -> Semantics {
    Semantics::new(Role::TabList).maybe_name(name).orientation(Orientation::Horizontal)
}

/// A trigger's node: Radix's `tab`, named by its label, selected while
/// active, at its place among `count` triggers; `description` is the
/// owner's (a tab's status).
pub fn tab_semantics(label: &SharedString, description: Option<SharedString>, active: bool, ix: usize, count: usize) -> Semantics {
    Semantics::new(Role::Tab)
        .name(label.clone())
        .maybe_description(description)
        .selected(active)
        .set(SetPosition::of_index(ix, count))
}

/// A part of a tab list the owner can name as a hit target
/// ([`TabList::hit_targets`]): a trigger's face, or its close button, by
/// the trigger's place in the list from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabPart {
    Face(usize),
    Close(usize),
}

/// What a press of `button` on a trigger asks of its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerPress {
    Activate,
    Close,
    ContextMenu,
}

/// Whether a trigger can be closed: it has a close button and closes on a
/// middle press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closes {
    Yes,
    No,
}

impl Closes {
    /// A trigger closes when the list asks its owner to close triggers
    /// (`has_handler`, its `on_close`), the trigger is `closable`, and it
    /// isn't `disabled`.
    pub fn new(has_handler: bool, closable: bool, disabled: bool) -> Self {
        if has_handler && closable && !disabled { Closes::Yes } else { Closes::No }
    }
}

/// What a press of `button` on a trigger does: a primary press activates
/// an enabled trigger, a middle press closes one that [`Closes`], and a
/// secondary press asks for an enabled trigger's menu when the list has
/// `on_context_menu` (`has_menu`). `None`: the press bubbles on, as on a
/// disabled trigger.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "foreign enum: gpui::MouseButton, of which three buttons act"
)]
pub fn trigger_press(button: MouseButton, disabled: bool, closes: Closes, has_menu: bool) -> Option<TriggerPress> {
    match button {
        MouseButton::Left if !disabled => Some(TriggerPress::Activate),
        MouseButton::Middle if closes == Closes::Yes => Some(TriggerPress::Close),
        MouseButton::Right if !disabled && has_menu => Some(TriggerPress::ContextMenu),
        _ => None,
    }
}

/// What a dragged trigger carries, and its preview while dragging: the
/// trigger's label in a small panel. Drops are taken only by triggers of
/// the list it came from.
#[derive(Clone, Debug)]
pub struct DraggedTab {
    /// The list's element id.
    pub list: ElementId,
    /// The dragged trigger's own id, which finds it wherever it is now.
    pub trigger: ElementId,
    pub label: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = tab_drag_style(&cx.ui_theme());
        div()
            .max_w(TAB_DRAG_MAX_WIDTH)
            .px(gpui::rems(0.75))
            .py(gpui::rems(0.25))
            .rounded(style.radius)
            .border_1()
            .border_color(style.border)
            .bg(style.background)
            .text_color(style.foreground)
            .text_size(gpui::rems(0.875))
            // A root of its own: it doesn't inherit the app's family.
            .font_family(cx.ui_font())
            // gpui lays the dragged view out at its min-content size: the
            // unwrapped label sizes it, up to the maximum, where it is cut.
            .child(div().flex_1().min_w_0().truncate().child(one_line(self.label.clone())))
    }
}

/// One trigger of a [`TabList`]. It renders only inside the list.
pub struct TabTrigger {
    id: ElementId,
    label: SharedString,
    leading: Vec<AnyElement>,
    adornments: Vec<AnyElement>,
    disabled: bool,
    closable: bool,
    colors: TabColors,
    tooltip: Option<TooltipHandler>,
    close_tooltip: Option<TooltipHandler>,
    edge_bar: Option<EdgeBar>,
    badge: Option<Badge>,
    description: Option<SharedString>,
}

impl TabTrigger {
    /// What assistive technology reads after the trigger's name: a tab's
    /// status, say. Nothing is drawn for it.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// [`TabTrigger::description`], when there is one.
    pub fn maybe_description(mut self, description: Option<impl Into<SharedString>>) -> Self {
        self.description = description.map(Into::into);
        self
    }

    /// A trigger showing `label`. `id` is its element id, unique in the
    /// list and kept by the trigger when it moves (the tab's own id, not
    /// its index), since gpui keys a trigger's hover, press and drag by it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            leading: Vec::new(),
            adornments: Vec::new(),
            disabled: false,
            closable: false,
            colors: TabColors::default(),
            tooltip: None,
            close_tooltip: None,
            edge_bar: None,
            badge: None,
            description: None,
        }
    }

    /// A badge right after the label, before the adornments. The label is
    /// cut first, down to its first [`TITLE_KEEPS`](crate::TITLE_KEEPS)
    /// characters, and then a label badge (an icon badge keeps its size;
    /// [`Badge`]); the face keeps its height.
    pub fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
        self
    }

    /// Something before the label: an icon, drawn in the trigger's text
    /// colour, or a status or bell dot. Leading elements keep their size
    /// when the label is cut.
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading.push(element.into_any_element());
        self
    }

    /// An icon before the label, at the trigger's own size
    /// ([`LEADING_ICON_SIZE`]) and in its text colour, as shadcn's trigger
    /// sizes the svg it holds: the owner names the icon, not its size.
    pub fn leading_icon(self, icon: Icon) -> Self {
        self.leading(icon.size(LEADING_ICON_SIZE))
    }

    /// Something after the label and its badge, before the close button.
    /// Adornments keep their size when the label is cut.
    pub fn adornment(mut self, element: impl IntoElement) -> Self {
        self.adornments.push(element.into_any_element());
        self
    }

    /// A bar along the bottom edge of the face (a progress bar), inside its
    /// rounded corners; the face keeps its size ([`EdgeBar`]).
    pub fn edge_bar(mut self, bar: EdgeBar) -> Self {
        self.edge_bar = Some(bar);
        self
    }

    /// A disabled trigger is drawn muted, is skipped by the keys and takes
    /// no press, drag or drop.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A closable trigger has a close button and closes on a middle press,
    /// both through the list's `on_close`.
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    /// The surface the trigger is drawn on, active or not (a terminal's
    /// background), instead of the pill's own.
    pub fn surface(mut self, color: impl Into<Hsla>) -> Self {
        self.colors.surface = Some(color.into());
        self
    }

    /// The text colour, instead of the pill's, which the trigger's icons
    /// and close button take too: at full opacity when the trigger is
    /// active or hovered, at 60% otherwise.
    pub fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.colors.text = Some(color.into());
        self
    }

    /// The close button's tooltip, worked out when it is shown (a shortcut
    /// from the keymap then).
    pub fn close_tooltip(mut self, build: impl Fn(&mut Window, &mut App) -> Tooltip + 'static) -> Self {
        self.close_tooltip = Some(Box::new(build));
        self
    }

    pub fn label(&self) -> &SharedString {
        &self.label
    }
}

/// The trigger's tooltip shows only while it is enabled.
impl TooltipFor for TabTrigger {
    fn tooltip_with(mut self, build: impl Fn(&mut Window, &mut App) -> Tooltip + 'static) -> Self {
        self.tooltip = Some(Box::new(build));
        self
    }
}

type ActivateHandler = Rc<dyn Fn(&TabActivate, &mut Window, &mut App) + 'static>;
type CloseHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;
type MoveHandler = Rc<dyn Fn(&TabMove, &mut Window, &mut App) + 'static>;
type MenuHandler = Rc<dyn Fn(&TabContextMenu, &mut Window, &mut App) + 'static>;
type BoundsHandler = Box<dyn Fn(&[Bounds<Pixels>], &mut Window, &mut App) + 'static>;
type PartNamer = Rc<dyn Fn(TabPart) -> SharedString + 'static>;

/// A tab list. Build it with [`TabList::new`], give it its triggers, the
/// active index and the handlers, refine its layout through `Styled`, and
/// render it.
#[derive(IntoElement)]
pub struct TabList {
    id: ElementId,
    active: Option<usize>,
    triggers: Vec<TabTrigger>,
    focus: Option<FocusHandle>,
    width: Option<TabWidth>,
    on_activate: Option<ActivateHandler>,
    on_close: Option<CloseHandler>,
    on_move: Option<MoveHandler>,
    on_context_menu: Option<MenuHandler>,
    on_bounds: Option<BoundsHandler>,
    hit_targets: Option<PartNamer>,
    name: Option<SharedString>,
    style: StyleRefinement,
}

impl TabList {
    /// The list's accessible name (`Tabs` for a window's tab strip).
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// A list with no triggers. `id` names it among its siblings, and
    /// tells its drags from another list's.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            active: None,
            triggers: Vec::new(),
            focus: None,
            width: None,
            on_activate: None,
            on_close: None,
            on_move: None,
            on_context_menu: None,
            on_bounds: None,
            hit_targets: None,
            name: None,
            style: StyleRefinement::default(),
        }
    }

    /// Names each trigger's face and close button as hit targets
    /// (`primitives::hit_targets`, test instrumentation: nothing drawn
    /// changes). A close button is recorded only while it is shown.
    /// Without it, no part is recorded.
    pub fn hit_targets(mut self, name: impl Fn(TabPart) -> SharedString + 'static) -> Self {
        self.hit_targets = Some(Rc::new(name));
        self
    }

    /// The index of the active trigger.
    pub fn active(mut self, index: usize) -> Self {
        self.active = Some(index);
        self
    }

    pub fn child(mut self, trigger: TabTrigger) -> Self {
        self.triggers.push(trigger);
        self
    }

    pub fn children(mut self, triggers: impl IntoIterator<Item = TabTrigger>) -> Self {
        self.triggers.extend(triggers);
        self
    }

    /// The handle the list is focused through: one keyboard stop, its
    /// focus resting on the active trigger. Without one the list takes no
    /// keys.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Each trigger's width limits. Without them a trigger is as wide as
    /// its content.
    pub fn trigger_width(mut self, width: TabWidth) -> Self {
        self.width = Some(width);
        self
    }

    /// Asked to activate a trigger: on a primary press on it, and on the
    /// keys while the list has focus.
    pub fn on_activate(mut self, handler: impl Fn(&TabActivate, &mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    /// Asked to close a closable trigger, by its index: on a click on its
    /// close button and on a middle press on it.
    pub fn on_close(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Makes the enabled triggers draggable onto each other, and asks to
    /// move one when it is dropped on another.
    pub fn on_move(mut self, handler: impl Fn(&TabMove, &mut Window, &mut App) + 'static) -> Self {
        self.on_move = Some(Rc::new(handler));
        self
    }

    /// Asked for a trigger's menu, on a secondary press on an enabled
    /// trigger ([`TabContextMenu`]). The press goes no further and moves
    /// focus nowhere, so an ancestor's own secondary press (a window menu)
    /// doesn't run; the owner opens the menu, typically a [`ContextMenu`]
    /// with `open_on_press`, and decides whether to activate the trigger
    /// first. Without a handler a secondary press bubbles on.
    ///
    /// [`ContextMenu`]: crate::components::context_menu::ContextMenu
    pub fn on_context_menu(mut self, handler: impl Fn(&TabContextMenu, &mut Window, &mut App) + 'static) -> Self {
        self.on_context_menu = Some(Rc::new(handler));
        self
    }

    /// Told where each trigger was laid out, in window coordinates and in
    /// trigger order, on every frame (during prepaint, so it must not
    /// notify): for placing something beside a trigger, a menu say.
    pub fn on_trigger_bounds(mut self, handler: impl Fn(&[Bounds<Pixels>], &mut Window, &mut App) + 'static) -> Self {
        self.on_bounds = Some(Box::new(handler));
        self
    }
}

impl Styled for TabList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What every trigger of one list shares while it renders.
struct ListContext {
    id: ElementId,
    /// Every trigger's id, in order: where a dragged trigger is now.
    triggers: Rc<[ElementId]>,
    active: Option<usize>,
    ring_shown: bool,
    width: Option<TabWidth>,
    primary: Hsla,
    on_activate: Option<ActivateHandler>,
    on_close: Option<CloseHandler>,
    on_move: Option<MoveHandler>,
    on_context_menu: Option<MenuHandler>,
    hit_targets: Option<PartNamer>,
    /// The number of triggers.
    count: usize,
    /// Each trigger's bounds as last laid out, for a menu asked for by
    /// assistive technology.
    bounds: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
}

impl ListContext {
    /// The owner's name for `part`, if it names the list's parts.
    fn name(&self, part: TabPart) -> Option<SharedString> {
        self.hit_targets.as_ref().map(|name| name(part))
    }
}

/// The group a trigger's close button looks to for the hover that shows it.
const TRIGGER_GROUP: &str = "brindle-ui-tab-trigger";

impl RenderOnce for TabList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.ui_theme();
        let list_style = tab_list_style(&tokens);
        let count = self.triggers.len();
        let active = self.active.filter(|ix| *ix < count);
        let focused = self.focus.as_ref().is_some_and(|handle| handle.is_focused(window));
        let context = ListContext {
            id: self.id.clone(),
            triggers: self.triggers.iter().map(|trigger| trigger.id.clone()).collect(),
            active,
            ring_shown: shows_ring(focused, modality(window, cx), false),
            width: self.width,
            primary: tokens.primary,
            on_activate: self.on_activate.clone(),
            on_close: self.on_close,
            on_move: self.on_move,
            on_context_menu: self.on_context_menu,
            hit_targets: self.hit_targets,
            count,
            bounds: Rc::default(),
        };
        let bounds = context.bounds.clone();
        let on_bounds = self.on_bounds;
        let enabled: Rc<[bool]> = self.triggers.iter().map(|trigger| !trigger.disabled).collect();
        let triggers: Vec<AnyElement> = self
            .triggers
            .into_iter()
            .enumerate()
            .map(|(ix, trigger)| render_trigger(trigger, ix, &context, window, cx))
            .collect();
        let on_activate = self.on_activate;
        let mut list = div()
            .flex()
            .flex_none()
            .pt(list_style.padding.top)
            .pr(list_style.padding.right)
            .pb(list_style.padding.bottom)
            .pl(list_style.padding.left)
            .rounded(list_style.radius)
            .items_center()
            .h(list_style.height)
            .bg(list_style.background)
            .on_children_prepainted(move |laid_out, window, cx| {
                if let Some(on_bounds) = &on_bounds {
                    on_bounds(&laid_out, window, cx);
                }
                *bounds.borrow_mut() = laid_out;
            })
            .id(self.id)
            .semantics(&tab_list_semantics(self.name))
            // A press anywhere on the list (its gaps and padding included)
            // moves focus nowhere: not to the list, which tracks focus, nor
            // to an ancestor that does. It still bubbles, so empty space in
            // a tab strip keeps acting as the title bar.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .when_some(self.focus, |d, handle| {
                d.track_focus(&handle).on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let Some(key) = tab_key(&event.keystroke.key, event.keystroke.modifiers) else { return };
                    // The observer that records keyboard input doesn't run
                    // for a stopped key.
                    set_modality(window, Modality::Keyboard, cx);
                    cx.stop_propagation();
                    let target = tab_target(key, active, enabled.len(), |ix| enabled[ix]);
                    if let (Some(index), Some(on_activate)) = (target, on_activate.as_ref()) {
                        on_activate(&TabActivate { index, by: Modality::Keyboard }, window, cx);
                    }
                })
            })
            .children(triggers);
        // The owner's layout refinements win over the component's.
        list.style().refine(&self.style);
        list
    }
}

/// One trigger, as the list draws it at `ix`.
fn render_trigger(trigger: TabTrigger, ix: usize, list: &ListContext, window: &mut Window, cx: &mut App) -> AnyElement {
    let tokens = cx.ui_theme();
    let is_active = list.active == Some(ix);
    let style = tab_style(is_active, trigger.colors, &tokens);
    let disabled = trigger.disabled;
    let ring_shown = list.ring_shown && is_active;
    let on_activate = list.on_activate.clone().filter(|_| !disabled);
    let closes = Closes::new(list.on_close.is_some(), trigger.closable, disabled);
    let on_close = match closes {
        Closes::Yes => list.on_close.clone(),
        Closes::No => None,
    };
    let on_move = list.on_move.clone().filter(|_| !disabled);
    let on_context_menu = list.on_context_menu.clone().filter(|_| !disabled);

    let text = TitleText { size: style.text_size, weight: style.font_weight };
    let (label, badge) = title_and_badge(trigger.label.clone(), trigger.badge, text, window, cx);
    let close = on_close.clone().map(|on_close| {
        // An `IconXs` button (it fits the 30px face) with a 16px icon at a
        // legible stroke. It shows only while the trigger is active or
        // hovered, when the trigger's text is at full opacity, so it is in
        // that colour: the hover foreground (the active one's foreground).
        let button = Button::icon_only("close", Icon::X, close_name(&trigger.label))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconXs)
            .icon_size(gpui::rems(1.))
            .icon_min_stroke(LEGIBLE_ICON_STROKE)
            .text_color(style.hover_foreground)
            .on_click(move |_, window, cx| on_close(&ix, window, cx));
        let button = match trigger.close_tooltip {
            Some(build) => button.tooltip_with(build),
            None => button,
        };
        div()
            .flex()
            .flex_none()
            // Shown on the active trigger and on a hovered one; hidden, it
            // keeps its room and takes no press (the trigger gets it).
            .when(!is_active, |d| d.invisible().group_hover(TRIGGER_GROUP, |s| s.visible()))
            // The press stops here: it doesn't activate the trigger or
            // start a drag, and moves focus nowhere (the button has no
            // handle, and the list around it tracks focus).
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            // Inside the hidden wrapper, so it is recorded only while shown.
            .child(button.maybe_hit_target(list.name(TabPart::Close(ix))))
    });

    let id = trigger.id.clone();
    // The active trigger is where the list's focus rests, so it is the
    // focused list's active descendant.
    let semantics = tab_semantics(&trigger.label, trigger.description.clone(), is_active, ix, list.count).active_descendant(is_active);
    let assistive_activate = on_activate.clone();
    let assistive_menu = on_context_menu.clone();
    let laid_out = list.bounds.clone();
    let mut element = div()
        .id(trigger.id)
        .semantics(&semantics)
        // Assistive technology's click activates the trigger as the keys
        // do (focus stays where it is), and its context-menu request asks
        // for the menu below the trigger.
        .when_some(assistive_activate, |d, on_activate| {
            d.on_assistive(Assistive::Click, move |window, cx| {
                set_modality(window, Modality::Keyboard, cx);
                on_activate(&TabActivate { index: ix, by: Modality::Keyboard }, window, cx);
            })
        })
        .when_some(assistive_menu, |d, on_context_menu| {
            d.on_assistive(Assistive::ShowContextMenu, move |window, cx| {
                let Some(bounds) = laid_out.borrow().get(ix).copied() else { return };
                set_modality(window, Modality::Keyboard, cx);
                on_context_menu(&TabContextMenu { index: ix, via: TabMenuVia::Assistive(bounds) }, window, cx);
            })
        })
        .group(TRIGGER_GROUP)
        .relative()
        .flex()
        .items_center()
        .gap(style.gap)
        .pl(style.padding_left)
        .pr(match closes {
            Closes::Yes => style.padding_right_with_close,
            Closes::No => style.padding_right,
        })
        .text_size(style.text_size)
        .font_weight(style.font_weight)
        .whitespace_nowrap()
        .text_color(style.foreground)
        .h_full()
        .when_some(list.width, |d, width| d.flex_shrink_1().min_w(width.min()).max_w(width.max()))
        .when(list.width.is_none(), |d| d.flex_none())
        .when_some(style.background, |d, background| d.bg(background))
        .when_some(style.border, |d, border| d.border_1().border_color(border))
        .when(ring_shown, |d| d.when_some(style.focus_border, |d, border| d.border_color(border)))
        .when(style.shadow, |d| d.shadow_sm())
        .when(disabled, |d| d.opacity(DISABLED_OPACITY))
        .when(!disabled && !is_active, |d| {
            let (hover_background, hover_foreground) = (style.hover_background, style.hover_foreground);
            d.hover(move |mut s| {
                s = s.text_color(hover_foreground);
                if let Some(background) = hover_background {
                    s = s.bg(background);
                }
                s
            })
        })
        .on_any_mouse_down(move |event: &MouseDownEvent, window, cx| {
            // No press on a trigger moves focus; the owner decides.
            window.prevent_default();
            match trigger_press(event.button, disabled, closes, on_context_menu.is_some()) {
                Some(TriggerPress::Activate) => {
                    // It goes no further: a tab strip's own press (a window
                    // move) mustn't start under a tab.
                    cx.stop_propagation();
                    set_modality(window, Modality::Pointer, cx);
                    if let Some(on_activate) = &on_activate {
                        on_activate(&TabActivate { index: ix, by: Modality::Pointer }, window, cx);
                    }
                }
                Some(TriggerPress::Close) => {
                    if let Some(on_close) = &on_close {
                        cx.stop_propagation();
                        on_close(&ix, window, cx);
                    }
                }
                Some(TriggerPress::ContextMenu) => {
                    // It goes no further: a tab strip's own secondary press
                    // (the window menu) mustn't open under a tab.
                    cx.stop_propagation();
                    set_modality(window, Modality::Pointer, cx);
                    if let Some(on_context_menu) = &on_context_menu {
                        on_context_menu(&TabContextMenu { index: ix, via: TabMenuVia::Press(event.clone()) }, window, cx);
                    }
                }
                None => {}
            }
        })
        .children(trigger.leading)
        .child(label)
        .children(badge)
        .children(trigger.adornments)
        .children(close)
        .children(trigger.edge_bar.map(|bar| bar.element(style.radius)));
    element = element.rounded(style.radius);
    if let Some(on_move) = on_move {
        let value = DraggedTab { list: list.id.clone(), trigger: id.clone(), label: trigger.label };
        let (over_list, drop_list, primary) = (list.id.clone(), list.id.clone(), list.primary);
        let triggers = list.triggers.clone();
        element = element
            .on_drag(value, |value, _, _, cx| cx.new(|_| value.clone()))
            .drag_over::<DraggedTab>(move |style, dragged, _, _| {
                if dragged.list != over_list {
                    return style;
                }
                drop_bar(style, drop_target(&triggers, &dragged.trigger, ix), primary)
            })
            .can_drop(move |value, _, _| {
                value
                    .downcast_ref::<DraggedTab>()
                    .is_some_and(|dragged| dragged.list == drop_list && dragged.trigger != id)
            })
            .on_drop(move |dragged: &DraggedTab, window, cx| {
                on_move(&TabMove { from: dragged.trigger.clone(), to: ix }, window, cx);
            });
    }
    let element = attach(element, trigger.tooltip.filter(|_| !disabled), cx.scoped_theme());
    element.focus_ring(ring_shown, style.ring, window).maybe_hit_target(list.name(TabPart::Face(ix)))
}

/// The drag-over style that marks where a dropped trigger lands: a primary
/// bar on that side, and no other border meanwhile.
fn drop_bar(mut style: StyleRefinement, side: Option<DropSide>, color: Hsla) -> StyleRefinement {
    let Some(side) = side else { return style };
    let (left, right) = match side {
        DropSide::Left => (TAB_LINE_WIDTH, px(0.)),
        DropSide::Right => (px(0.), TAB_LINE_WIDTH),
    };
    let widths = &mut style.border_widths;
    widths.top = Some(px(0.).into());
    widths.bottom = Some(px(0.).into());
    widths.left = Some(left.into());
    widths.right = Some(right.into());
    style.border_color = Some(color);
    style
}

/// `text` as one line: each run of line breaks (`\r`, `\n`, or both) a
/// single space. A text with none comes back as it is, without a copy.
///
/// gpui breaks a line at every `\n` even with `whitespace_nowrap`, and cuts
/// a clamped text at its width times its line count over the whole string,
/// line breaks ignored (OpenSpec change `agents-zone-review-fixes`): a
/// label of several lines was as tall as all of them, and showed a row's
/// width of characters spread over them.
pub fn one_line(text: SharedString) -> SharedString {
    let is_break = |c: char| c == '\n' || c == '\r';
    if !text.contains(is_break) {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut in_break = false;
    for c in text.chars() {
        if is_break(c) {
            if !in_break {
                out.push(' ');
            }
            in_break = true;
        } else {
            out.push(c);
            in_break = false;
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: fn(usize) -> bool = |_| true;

    /// Three closable triggers, the second active, their parts named or
    /// not; what the list was asked, and where it laid its triggers out.
    struct Named {
        named: bool,
        asked: Rc<std::cell::RefCell<Vec<String>>>,
        faces: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    }

    impl Render for Named {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::primitives::hit_targets::clear_hit_targets(window, cx);
            let (activated, closed, faces) = (self.asked.clone(), self.asked.clone(), self.faces.clone());
            let list = TabList::new("tabs")
                .active(1)
                .children((0..3usize).map(|ix| TabTrigger::new(("tab", ix), format!("Tab {ix}")).closable(true)))
                .on_activate(move |event, _, _| activated.borrow_mut().push(format!("activate {}", event.index)))
                .on_close(move |ix, _, _| closed.borrow_mut().push(format!("close {ix}")))
                .on_trigger_bounds(move |bounds, _, _| *faces.borrow_mut() = bounds.to_vec());
            let list = if self.named {
                list.hit_targets(|part| match part {
                    TabPart::Face(ix) => format!("tab:{ix}").into(),
                    TabPart::Close(ix) => format!("tab-close:{ix}").into(),
                })
            } else {
                list
            };
            div().w(px(600.)).child(list)
        }
    }

    /// The spec's "Unnamed parts", and each face and the shown close button
    /// recorded under the owner's names where a press reaches them.
    #[test]
    fn the_owner_names_each_face_and_the_shown_close_button() {
        use crate::primitives::hit_targets::{HitRecord, enable_hit_targets, hit_targets};
        let asked: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
        let faces: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>> = Rc::default();
        for named in [false, true] {
            let mut app = crate::test_support::app();
            app.update(enable_hit_targets);
            let (held, laid) = (asked.clone(), faces.clone());
            let (_, cx) = app.add_window_view(move |_, _| Named { named, asked: held, faces: laid });
            cx.run_until_parked();
            let records: Vec<HitRecord> = cx.update(|window, cx| hit_targets(window, cx));
            if named {
                check_named(records, &asked, &faces, cx);
            } else {
                assert!(records.is_empty(), "{records:?}");
            }
        }
    }

    fn check_named(
        records: Vec<crate::primitives::hit_targets::HitRecord>,
        asked: &std::cell::RefCell<Vec<String>>,
        faces: &std::cell::RefCell<Vec<Bounds<Pixels>>>,
        cx: &mut gpui::VisualTestContext,
    ) {
        let names: Vec<&str> = records.iter().map(|r| r.name.as_ref()).collect();
        // The hidden close buttons of the inactive triggers aren't drawn.
        assert_eq!(names.iter().filter(|n| n.starts_with("tab-close:")).copied().collect::<Vec<_>>(), ["tab-close:1"]);
        let faces = faces.borrow().clone();
        for (ix, face) in faces.iter().enumerate() {
            let record = records.iter().find(|r| r.name.as_ref() == format!("tab:{ix}")).expect("recorded");
            assert_eq!(record.bounds, *face);
        }
        let at = |name: &str| records.iter().find(|r| r.name.as_ref() == name).expect("recorded").bounds.center();
        cx.simulate_click(at("tab:2"), Modifiers::none());
        cx.simulate_click(at("tab-close:1"), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.borrow().as_slice(), ["activate 2", "close 1"]);
    }

    #[test]
    fn one_line_turns_each_run_of_line_breaks_into_one_space_and_keeps_a_text_without_one() {
        let read = |text: &'static str| one_line(SharedString::from(text)).to_string();
        assert_eq!(read("a\nb"), "a b");
        assert_eq!(read("a\r\nb\n\n\nc\rd"), "a b c d");
        assert_eq!(read("\nlead and trail\n"), " lead and trail ");
        let plain = SharedString::from(String::from("a label with no line breaks in it"));
        // Longer than SmolStr's 23 inline bytes, so a clone shares its heap text.
        let kept = one_line(plain.clone());
        assert!(std::ptr::eq(kept.as_ref().as_ptr(), plain.as_ref().as_ptr()), "not copied");
    }

    #[test]
    fn keys_map_as_radixs_roving_focus() {
        let none = Modifiers::default();
        for (key, expected) in [
            ("left", Some(TabKey::Prev)),
            ("right", Some(TabKey::Next)),
            ("home", Some(TabKey::First)),
            ("pageup", Some(TabKey::First)),
            ("end", Some(TabKey::Last)),
            ("pagedown", Some(TabKey::Last)),
            // A horizontal list: up and down mean nothing.
            ("up", None),
            ("down", None),
            // Left to the owner.
            ("enter", None),
            ("space", None),
            ("escape", None),
            ("tab", None),
            ("a", None),
        ] {
            assert_eq!(tab_key(key, none), expected, "{key}");
        }
        for modifiers in [Modifiers::shift(), Modifiers::control(), Modifiers::alt(), Modifiers { platform: true, ..none }] {
            assert_eq!(tab_key("right", modifiers), None, "{modifiers:?}");
            assert_eq!(tab_key("home", modifiers), None, "{modifiers:?}");
        }
    }

    /// The spec's scenarios: right from the second of four activates the
    /// third; right on the last comes round to the first; a disabled next
    /// trigger is skipped.
    #[test]
    fn arrows_move_over_enabled_triggers_and_wrap() {
        assert_eq!(tab_target(TabKey::Next, Some(1), 4, ALL), Some(2));
        assert_eq!(tab_target(TabKey::Next, Some(3), 4, ALL), Some(0));
        assert_eq!(tab_target(TabKey::Prev, Some(0), 4, ALL), Some(3));
        assert_eq!(tab_target(TabKey::Prev, Some(2), 4, ALL), Some(1));
        let third_disabled = |ix| ix != 2;
        assert_eq!(tab_target(TabKey::Next, Some(1), 4, third_disabled), Some(3));
        assert_eq!(tab_target(TabKey::Prev, Some(3), 4, third_disabled), Some(1));
        // Round the end, past a disabled first trigger.
        assert_eq!(tab_target(TabKey::Next, Some(3), 4, |ix| ix != 0), Some(1));
    }

    #[test]
    fn home_and_end_go_to_the_enabled_ends() {
        assert_eq!(tab_target(TabKey::First, Some(2), 4, ALL), Some(0));
        assert_eq!(tab_target(TabKey::Last, Some(1), 4, ALL), Some(3));
        let ends_disabled = |ix| ix != 0 && ix != 3;
        assert_eq!(tab_target(TabKey::First, Some(2), 4, ends_disabled), Some(1));
        assert_eq!(tab_target(TabKey::Last, Some(1), 4, ends_disabled), Some(2));
    }

    /// b41 #6: a move that ends on the active trigger has no target, so the
    /// list asks nothing of its owner.
    #[test]
    fn nowhere_to_go() {
        // The only enabled trigger: nothing to activate.
        assert_eq!(tab_target(TabKey::Next, Some(1), 3, |ix| ix == 1), None);
        assert_eq!(tab_target(TabKey::Prev, Some(1), 3, |ix| ix == 1), None);
        // Home on the first, end on the last.
        assert_eq!(tab_target(TabKey::First, Some(0), 3, ALL), None);
        assert_eq!(tab_target(TabKey::Last, Some(2), 3, ALL), None);
        assert_eq!(tab_target(TabKey::First, Some(1), 3, |ix| ix != 0), None);
        // A single trigger.
        assert_eq!(tab_target(TabKey::Next, Some(0), 1, ALL), None);
        // None enabled, or none at all.
        assert_eq!(tab_target(TabKey::Next, Some(1), 3, |_| false), None);
        assert_eq!(tab_target(TabKey::First, None, 0, ALL), None);
        // No active trigger (or one out of range): next goes to the first,
        // previous to the last.
        assert_eq!(tab_target(TabKey::Next, None, 3, ALL), Some(0));
        assert_eq!(tab_target(TabKey::Prev, Some(7), 3, ALL), Some(2));
        // A disabled active trigger is left like any other.
        assert_eq!(tab_target(TabKey::Next, Some(1), 3, |ix| ix != 1), Some(2));
    }

    /// The spec's scenario: the first trigger dropped on the third lands in
    /// the third place, after it, so the bar is on its right.
    #[test]
    fn a_dropped_trigger_lands_on_the_side_it_came_past() {
        assert_eq!(drop_side(0, 2), Some(DropSide::Right));
        assert_eq!(drop_side(3, 1), Some(DropSide::Left));
        assert_eq!(drop_side(2, 2), None);
        let bar = drop_bar(StyleRefinement::default(), Some(DropSide::Right), gpui::red());
        assert_eq!(bar.border_widths.right, Some(TAB_LINE_WIDTH.into()));
        assert_eq!(bar.border_widths.left, Some(px(0.).into()));
        assert_eq!(bar.border_color, Some(gpui::red()));
        assert_eq!(drop_bar(StyleRefinement::default(), None, gpui::red()), StyleRefinement::default());
    }

    /// What a key on a focused list does, the way gpui gets there: none of
    /// the list's keys may be taken by the crate's bindings around it (a
    /// bound key never reaches the list's `on_key_down`).
    #[test]
    fn list_keys_reach_the_list() {
        use crate::actions::default_bindings;
        use gpui::{KeyContext, Keymap, Keystroke};
        let keymap = Keymap::new(default_bindings());
        for contexts in [&[][..], &["UiFocusScope"], &["UiLayer", "UiFocusScope"]] {
            let contexts: Vec<KeyContext> = contexts.iter().map(|c| KeyContext::parse(c).unwrap()).collect();
            for key in ["left", "right", "home", "end", "pageup", "pagedown"] {
                let press = Keystroke { modifiers: Modifiers::default(), key: key.into(), key_char: None };
                let (bindings, pending) = keymap.bindings_for_input(&[press], &contexts);
                assert!(!pending && bindings.is_empty(), "{key} is bound around the list in {contexts:?}");
                assert!(tab_key(key, Modifiers::default()).is_some());
            }
        }
    }

    /// What each button does on a trigger: primary activates an enabled
    /// one, middle closes a closable one, secondary asks for the menu of an
    /// enabled one when the owner has `on_context_menu`, and anything else
    /// (a disabled trigger's press, a secondary press with no handler, the
    /// navigation buttons) bubbles on.
    #[test]
    fn presses_by_button() {
        use Closes::{No, Yes};
        use MouseButton::*;
        assert_eq!(trigger_press(Left, false, No, false), Some(TriggerPress::Activate));
        assert_eq!(trigger_press(Left, true, No, true), None);
        assert_eq!(trigger_press(Middle, false, Yes, true), Some(TriggerPress::Close));
        assert_eq!(trigger_press(Middle, false, No, true), None);
        assert_eq!(trigger_press(Right, false, Yes, true), Some(TriggerPress::ContextMenu));
        assert_eq!(trigger_press(Right, false, Yes, false), None);
        assert_eq!(trigger_press(Right, true, No, true), None);
        assert_eq!(trigger_press(Navigate(gpui::NavigationDirection::Back), false, Yes, true), None);
    }

    /// b41 #6: a trigger closes only when the list has a close handler,
    /// the trigger is closable, and it is enabled.
    #[test]
    fn what_closes() {
        for (has_handler, closable, disabled, closes) in [
            (true, true, false, Closes::Yes),
            (true, true, true, Closes::No),
            (true, false, false, Closes::No),
            (false, true, false, Closes::No),
            (false, false, true, Closes::No),
        ] {
            assert_eq!(Closes::new(has_handler, closable, disabled), closes, "{has_handler} {closable} {disabled}");
        }
        // A disabled trigger never closes, so a middle press on it bubbles.
        assert_eq!(trigger_press(MouseButton::Middle, true, Closes::new(true, true, true), true), None);
    }

    /// b41 #1: the dragged trigger is found by its id where it is now, not
    /// where its drag began, and the bar goes on the side it came past.
    #[test]
    fn a_drop_finds_the_dragged_trigger_by_id() {
        let id = |n: usize| ElementId::from(("tab", n));
        // Tabs 10, 11, 12, 13; tab 12 is dragged.
        let before: Vec<ElementId> = [10, 11, 12, 13].into_iter().map(id).collect();
        assert_eq!(drop_target(&before, &id(12), 0), Some(DropSide::Left));
        assert_eq!(drop_target(&before, &id(12), 3), Some(DropSide::Right));
        assert_eq!(drop_target(&before, &id(12), 2), None);
        // Tab 10 closed during the drag: tab 12 is now second, so a drop on
        // the trigger at 2 (tab 13) lands on its right, and on the one at 1
        // is a drop on itself.
        let after: Vec<ElementId> = [11, 12, 13].into_iter().map(id).collect();
        assert_eq!(drop_target(&after, &id(12), 2), Some(DropSide::Right));
        assert_eq!(drop_target(&after, &id(12), 1), None);
        assert_eq!(drop_target(&after, &id(12), 0), Some(DropSide::Left));
        // A dragged trigger the list no longer has lands nowhere.
        assert_eq!(drop_target(&after, &id(10), 0), None);
    }

    #[test]
    fn a_trigger_is_a_tab_at_its_place_and_its_close_button_names_it() {
        let label = SharedString::from("build");
        let s = tab_semantics(&label, Some("bell".into()), false, 1, 3);
        assert_eq!((s.role, s.name.as_deref(), s.description.as_deref()), (Role::Tab, Some("build"), Some("bell")));
        assert_eq!(s.state.selected, Some(false));
        assert_eq!(s.set, SetPosition::new(2, 3));
        assert_eq!(tab_semantics(&label, None, true, 0, 1).state.selected, Some(true));
        assert_eq!(close_name("build").as_ref(), "Close build");
        let list = tab_list_semantics(Some("Tabs".into()));
        assert_eq!((list.role, list.name.as_deref(), list.orientation), (Role::TabList, Some("Tabs"), Some(Orientation::Horizontal)));
    }

    #[test]
    fn the_list_keeps_its_menu_handler() {
        let list = TabList::new("tabs").child(TabTrigger::new(("tab", 0usize), "bash"));
        assert!(list.on_context_menu.is_none());
        let list = list.on_context_menu(|_, _, _| {});
        assert!(list.on_context_menu.is_some());
    }

    /// A list of triggers between 5rem and 15rem wide, the first labelled
    /// `label`, in a row with room for more; where it laid them out.
    struct Long {
        label: &'static str,
        faces: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    }

    impl Render for Long {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let faces = self.faces.clone();
            let list = TabList::new("tabs")
                .trigger_width(crate::style::TabWidth::new(gpui::rems(5.), gpui::rems(15.)))
                .child(TabTrigger::new(("tab", 0usize), self.label))
                .child(TabTrigger::new(("tab", 1usize), "bash"))
                .on_trigger_bounds(move |bounds, _, _| *faces.borrow_mut() = bounds.to_vec());
            div().w(px(1200.)).child(list)
        }
    }

    /// The spec's "Label longer than the maximum" and "Another long
    /// label": a trigger whose label is too long is exactly its maximum
    /// width (15rem, 240px), whatever the label, and a short label's
    /// trigger is narrower.
    #[test]
    fn a_trigger_with_a_long_label_is_exactly_its_maximum_width() {
        let faces: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>> = Rc::default();
        let mut app = crate::test_support::app();
        let laid = faces.clone();
        let (view, cx) = app.add_window_view(move |_, _| Long {
            label: "a tab title much longer than any trigger could show whole",
            faces: laid,
        });
        cx.run_until_parked();
        let width = |faces: &std::cell::RefCell<Vec<Bounds<Pixels>>>, ix: usize| faces.borrow()[ix].size.width;
        assert_eq!(width(&faces, 0), px(240.));
        assert!(width(&faces, 1) < px(240.), "{:?}", faces.borrow());
        cx.update(|_, cx| {
            view.update(cx, |long, cx| {
                long.label = "another-long-label-with-no-spaces-in-it-at-all-000";
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert_eq!(width(&faces, 0), px(240.));
    }

    /// Three triggers: one with a leading icon, one with a blank leading
    /// element of the icon's size, and one with neither.
    struct Marked {
        faces: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    }

    impl Render for Marked {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let faces = self.faces.clone();
            let blank = div().w(LEADING_ICON_SIZE).h(LEADING_ICON_SIZE);
            let list = TabList::new("tabs")
                .child(TabTrigger::new(("tab", 0usize), "Name").leading_icon(Icon::Check))
                .child(TabTrigger::new(("tab", 1usize), "Name").leading(blank))
                .child(TabTrigger::new(("tab", 2usize), "Name"))
                .on_trigger_bounds(move |bounds, _, _| *faces.borrow_mut() = bounds.to_vec());
            div().w(px(600.)).child(list)
        }
    }

    /// A leading icon is drawn at the trigger's icon size, so it widens
    /// the trigger as a blank element of that size does, and the owner
    /// sets no size (`design R5`).
    #[test]
    fn a_leading_icon_is_the_triggers_icon_size() {
        let faces: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>> = Rc::default();
        let mut app = crate::test_support::app();
        let laid = faces.clone();
        let (_, cx) = app.add_window_view(move |_, _| Marked { faces: laid });
        cx.run_until_parked();
        let widths: Vec<Pixels> = faces.borrow().iter().map(|face| face.size.width).collect();
        assert_eq!(widths[0], widths[1], "{widths:?}");
        assert!(widths[0] > widths[2], "{widths:?}");
        assert_eq!(LEADING_ICON_SIZE, gpui::rems(0.875));
    }

    #[test]
    fn a_trigger_starts_enabled_unclosable_and_without_colours() {
        let trigger = TabTrigger::new(("tab", 7usize), "bash");
        assert!(!trigger.disabled && !trigger.closable);
        assert_eq!(trigger.colors, TabColors::default());
        assert!(trigger.tooltip.is_none() && trigger.close_tooltip.is_none());
        let trigger = trigger
            .surface(gpui::rgb(0x1a1b26))
            .text_color(gpui::rgb(0xc0caf5))
            .closable(true)
            .tooltip_for("bash", None)
            .close_tooltip(|_, _| Tooltip::new("Close tab"));
        assert_eq!(trigger.colors.surface, Some(gpui::rgb(0x1a1b26).into()));
        assert!(trigger.closable && trigger.tooltip.is_some() && trigger.close_tooltip.is_some());
        let list = TabList::new("tabs").child(trigger).active(0);
        assert_eq!((list.active, list.triggers.len()), (Some(0), 1));
    }
}
