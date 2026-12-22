//! Follows: https://ui.shadcn.com/docs/components/sidebar
//!
//! `Sidebar`: shadcn's sidebar (OpenSpec change `ui-sidebar`): the
//! provider, the sidebar and its header, footer, content, separator and
//! input, the trigger and rail that toggle it, and the inset beside it.
//! The groups and menus inside are in [`sidebar_menu`](super::sidebar_menu).
//!
//! The owner holds the state ([`SidebarState`]: expanded or collapsed, and
//! separately whether the narrow-window sheet is open) and hands it to the
//! [`SidebarProvider`] with an `on_change` handler, which each way to toggle
//! the sidebar calls with the new state. What a sidebar draws is one value,
//! [`presentation`], a pure function of the state, the sidebar's
//! [`SidebarCollapsible`] mode and the window's [`WindowWidth`]. The
//! provider makes the state readable to the parts drawn inside it
//! ([`Scope`](crate::primitives::scope::Scope), as React's context); a part
//! drawn outside any provider draws as expanded in a wide window, and its
//! trigger asks nothing.
//!
//! The component binds no key, writes nothing to disk (the reference's
//! `sidebar_state` cookie) and keeps nothing between frames: its owner
//! toggles it from a command of its own with
//! [`SidebarState::toggled`] (`ui-sidebar` decisions 4 and 9).
//!
//! Brindle addition (G-SB1): `SidebarInsetHeader`, the page header the
//! block `sidebar-01` writes in its own markup (a 4rem row padded 1rem with
//! a border under it, holding the trigger, a vertical separator and the
//! owner's children).
//!
//! Brindle addition (G-SB1): `SidebarInsetContent`, that block's page body
//! (`flex flex-1 flex-col gap-4 p-4`), which scrolls.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, CursorStyle, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Pixels, Refineable, RenderOnce, Rems, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    div, prelude::FluentBuilder, px, relative, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::collapsible::Request;
use crate::components::sheet::SheetSide;
use crate::components::tooltip::{Tooltip, TooltipHandler, attach};
use crate::components::{ACTIVATION_KEYS, Button, Separator, Sheet, activates};
use crate::icon::Icon;
use crate::primitives::hit_targets::HitTargetExt;
use crate::primitives::scope::Scope;
use crate::style::{
    ButtonSize, ButtonVariant, SIDEBAR_INPUT_HEIGHT, SIDEBAR_RAIL_LINE, SIDEBAR_SECTION_GAP, SIDEBAR_SECTION_PADDING,
    SIDEBAR_WIDTH, SIDEBAR_WIDTH_ICON, SIDEBAR_WIDTH_MOBILE, sidebar_inset_parts_style, sidebar_inset_style,
    sidebar_rail_style, sidebar_separator_style, sidebar_style, sidebar_width,
};
use crate::text_input::TextInput;
use crate::theme::ActiveTheme;

/// The trigger's and the rail's name, and the trigger's and the rail's
/// tooltip (the reference's `title="Toggle Sidebar"` on the rail, drawn as
/// the Tooltip component).
pub const TOGGLE_SIDEBAR: &str = "Toggle Sidebar";

/// The narrow-window sheet's name (its unseen title) and description.
pub const SIDEBAR_SHEET_TITLE: &str = "Sidebar";
pub const SIDEBAR_SHEET_DESCRIPTION: &str = "Displays the mobile sidebar.";

/// The window width below which a sidebar that can collapse is a sheet
/// (`use-mobile.ts`'s `MOBILE_BREAKPOINT`), in logical pixels: it doesn't
/// move with the text size, as the reference's doesn't.
pub const NARROW_BELOW: Pixels = px(768.);

/// Whether the window is narrow (below [`NARROW_BELOW`]) or wide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowWidth {
    Narrow,
    Wide,
}

/// The window's [`WindowWidth`], from `Window::viewport_size`'s width.
pub fn window_width(width: Pixels) -> WindowWidth {
    if width < NARROW_BELOW { WindowWidth::Narrow } else { WindowWidth::Wide }
}

/// The side of its provider's area a sidebar is on (`side`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarSide {
    #[default]
    Left,
    Right,
}

/// A sidebar's variants (`variant`): the plain panel with a border line,
/// a floating rounded panel, or one beside an inset panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarVariant {
    #[default]
    Sidebar,
    Floating,
    Inset,
}

/// A sidebar's collapsible mode (`collapsible`): off-canvas, to icons, or
/// not at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarCollapsible {
    #[default]
    Offcanvas,
    Icon,
    None,
}

/// How a collapsed sidebar collapses: the collapsible modes that can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collapse {
    Offcanvas,
    Icon,
}

/// The owner's two facts about a sidebar (the reference's `open` and
/// `openMobile`): independent, so two fields and not an enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidebarState {
    /// Expanded, in a wide window (`defaultOpen = true`).
    pub open: bool,
    /// The sheet is open, in a narrow window.
    pub open_mobile: bool,
}

impl Default for SidebarState {
    /// Expanded, with the sheet closed.
    fn default() -> Self {
        Self { open: true, open_mobile: false }
    }
}

impl SidebarState {
    /// What toggling the sidebar leaves: the sheet's state flipped in a
    /// narrow window, else the expanded state (the reference's
    /// `toggleSidebar`).
    pub fn toggled(self, width: WindowWidth) -> Self {
        match width {
            WindowWidth::Narrow => Self { open_mobile: !self.open_mobile, ..self },
            WindowWidth::Wide => Self { open: !self.open, ..self },
        }
    }
}

/// What a sidebar draws: a value no state combination can make
/// contradictory (a sheet collapsed to icons, a non-collapsible sidebar
/// that collapses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarPresentation {
    /// Collapsible none: always drawn expanded, at every width.
    Fixed,
    /// A window that is narrow and a sidebar that can collapse: the
    /// narrow-window sheet.
    Sheet { open: bool },
    Expanded,
    Collapsed(Collapse),
}

/// What a sidebar of `collapsible` mode draws given `state` in a `width`
/// window (the reference's `isMobile`, `state` and `collapsible` together).
pub fn presentation(state: SidebarState, collapsible: SidebarCollapsible, width: WindowWidth) -> SidebarPresentation {
    let collapse = match collapsible {
        SidebarCollapsible::None => return SidebarPresentation::Fixed,
        SidebarCollapsible::Offcanvas => Collapse::Offcanvas,
        SidebarCollapsible::Icon => Collapse::Icon,
    };
    match width {
        WindowWidth::Narrow => SidebarPresentation::Sheet { open: state.open_mobile },
        WindowWidth::Wide if state.open => SidebarPresentation::Expanded,
        WindowWidth::Wide => SidebarPresentation::Collapsed(collapse),
    }
}

impl SidebarPresentation {
    /// Whether the sidebar's menu is drawn, so its controls are Tab stops
    /// of its owner's list: fixed, expanded, collapsed to icons, or the
    /// open sheet. Not off-canvas collapsed, nor a closed sheet.
    pub fn menu_reachable(self) -> bool {
        match self {
            SidebarPresentation::Fixed
            | SidebarPresentation::Expanded
            | SidebarPresentation::Collapsed(Collapse::Icon)
            | SidebarPresentation::Sheet { open: true } => true,
            SidebarPresentation::Collapsed(Collapse::Offcanvas) | SidebarPresentation::Sheet { open: false } => false,
        }
    }

    /// Whether Tab stays among the sidebar's own stops: the open sheet is
    /// modal.
    pub fn traps_focus(self) -> bool {
        self == SidebarPresentation::Sheet { open: true }
    }

    /// Whether the sidebar is collapsed to icons: what hides its labels,
    /// actions, badges and sub-menus.
    pub fn icon_collapsed(self) -> bool {
        self == SidebarPresentation::Collapsed(Collapse::Icon)
    }
}

/// What an owner is asked when the sidebar's state should change.
pub type SidebarChange = Rc<dyn Fn(&SidebarState, &mut Window, &mut App) + 'static>;

/// What the provider's [`Sidebar`] records for the parts that come after it
/// (the inset, which reads its variant: the reference's `peer-data-*`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct SidebarFacts {
    variant: SidebarVariant,
    presentation: SidebarPresentation,
    /// How much room a sidebar on the right takes, which the inset leaves
    /// (the sidebar is out of flow there).
    reserved_right: Rems,
}

impl Default for SidebarFacts {
    fn default() -> Self {
        Self { variant: SidebarVariant::default(), presentation: SidebarPresentation::Expanded, reserved_right: rems(0.) }
    }
}

/// Where a part is: in a sidebar of this presentation, side and variant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Inside {
    pub(crate) presentation: SidebarPresentation,
    pub(crate) side: SidebarSide,
    /// How far the sidebar's inner edge is from its side of the provider's
    /// area (its column's width: nothing off-canvas collapsed), where the
    /// rail straddles it.
    pub(crate) edge: Rems,
}

/// What the provider makes readable to the parts inside it (the
/// reference's `useSidebar`).
#[derive(Clone)]
pub(crate) struct SidebarContext {
    state: SidebarState,
    width: WindowWidth,
    on_change: Option<SidebarChange>,
    sidebar_width: Rems,
    icon_width: Rems,
    facts: Rc<Cell<SidebarFacts>>,
    /// The narrow-window sheet the [`Sidebar`] built this frame, which the
    /// provider's last child draws (so it is over the inset and under any
    /// modal view).
    sheet: Layer,
    /// The [`SidebarRail`] built this frame, drawn as the provider's last
    /// child too, so it is over the inset beside it (the reference's `z-20`).
    rail: Layer,
    /// Set by the [`Sidebar`] for what it holds.
    pub(crate) inside: Option<Inside>,
}

impl SidebarContext {
    /// The provider's context, or, outside any provider, an expanded
    /// sidebar in a wide window that nothing can toggle.
    pub(crate) fn current() -> Self {
        Scope::<SidebarContext>::current().unwrap_or_else(|| Self {
            state: SidebarState::default(),
            width: WindowWidth::Wide,
            on_change: None,
            sidebar_width: SIDEBAR_WIDTH,
            icon_width: SIDEBAR_WIDTH_ICON,
            facts: Rc::default(),
            sheet: Rc::default(),
            rail: Rc::default(),
            inside: None,
        })
    }

    /// What the sidebar a part is in draws: expanded outside any.
    pub(crate) fn presentation(&self) -> SidebarPresentation {
        self.inside.map_or(SidebarPresentation::Expanded, |inside| inside.presentation)
    }

    /// Whether the window is wide.
    pub(crate) fn is_wide(&self) -> bool {
        self.width == WindowWidth::Wide
    }

    /// What the owner is asked for on a toggle, worked out now so that a
    /// handler run after the frame needs no scope. `None` outside a
    /// provider, or in one without an `on_change`.
    pub(crate) fn toggle(&self) -> Option<Request> {
        let on_change = self.on_change.clone()?;
        let next = self.state.toggled(self.width);
        Some(Rc::new(move |window, cx| on_change(&next, window, cx)))
    }

    /// What the owner is asked for when the sheet closes.
    fn close_sheet(&self) -> Option<Request> {
        let on_change = self.on_change.clone()?;
        let next = SidebarState { open_mobile: false, ..self.state };
        Some(Rc::new(move |window, cx| on_change(&next, window, cx)))
    }
}

/// Whether a sidebar part is drawn: a sidebar collapsed off-canvas shows
/// nothing of its header, content, footer or menu (its rail alone).
pub(crate) fn drawn() -> bool {
    SidebarContext::current().presentation() != SidebarPresentation::Collapsed(Collapse::Offcanvas)
}

/// The sidebar's provider: the state the owner holds, and what a
/// toggle asks it for. It fills its owner's area as a row, holding the
/// [`Sidebar`] and the [`SidebarInset`].
///
/// Its id is the namespace of its parts' element state (gpui keys the
/// rail's tooltip and the scrolled content by the path of ids), so two
/// sidebars in one window need two ids.
#[derive(IntoElement)]
pub struct SidebarProvider {
    id: ElementId,
    state: SidebarState,
    on_change: Option<SidebarChange>,
    width: Rems,
    width_icon: Rems,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl SidebarProvider {
    pub fn new(id: impl Into<ElementId>, state: SidebarState) -> Self {
        Self {
            id: id.into(),
            state,
            on_change: None,
            width: SIDEBAR_WIDTH,
            width_icon: SIDEBAR_WIDTH_ICON,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// Called with the state a toggle asks for: the trigger, the rail, the
    /// sheet's escape and overlay (the reference's `onOpenChange` and
    /// `setOpenMobile`).
    pub fn on_change(mut self, on_change: impl Fn(&SidebarState, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    /// The sidebar's width, `--sidebar-width`.
    pub fn width(mut self, width: Rems) -> Self {
        self.width = width;
        self
    }

    /// The width collapsed to icons, `--sidebar-width-icon`.
    pub fn width_icon(mut self, width: Rems) -> Self {
        self.width_icon = width;
        self
    }
}

impl ParentElement for SidebarProvider {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for SidebarProvider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SidebarProvider {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let context = SidebarContext {
            state: self.state,
            width: window_width(window.viewport_size().width),
            on_change: self.on_change,
            sidebar_width: self.width,
            icon_width: self.width_icon,
            facts: Rc::default(),
            sheet: Rc::default(),
            rail: Rc::default(),
            inside: None,
        };
        let (rail, sheet) = (LayerSlot(context.rail.clone()), LayerSlot(context.sheet.clone()));
        // `flex w-full`, and as tall as its owner's area (a tab's body
        // sits under the tab strip, so not `min-h-svh`).
        let mut area = div()
            .id(self.id)
            .debug_selector(|| "ui-sidebar-provider".into())
            .relative()
            .flex()
            .size_full()
            .min_h_0()
            .children(self.children)
            .child(rail)
            .child(sheet);
        area.style().refine(&self.style);
        Scope::new(context, area)
    }
}

/// An element a part built for the provider to draw as one of its last
/// children, where tree order puts it over the inset and under any modal
/// view: the rail, then the sheet.
type Layer = Rc<RefCell<Option<AnyElement>>>;

/// A provider's last child: draws what the [`Sidebar`] or its rail put in
/// its [`Layer`] this frame, if anything. Rendered after the sidebar and the
/// inset, as the facts the inset reads are set by the sidebar before it.
#[derive(IntoElement)]
struct LayerSlot(Layer);

impl RenderOnce for LayerSlot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        match self.0.borrow_mut().take() {
            Some(layer) => layer,
            None => div().into_any_element(),
        }
    }
}

/// A sidebar: a column at one side of its provider's area, or, in a
/// narrow window, a sheet from that side. Its parts are the children.
/// Place it before the inset, as the reference does.
#[derive(IntoElement)]
pub struct Sidebar {
    side: SidebarSide,
    variant: SidebarVariant,
    collapsible: SidebarCollapsible,
    sheet_focus: Option<FocusHandle>,
    children: Vec<AnyElement>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self::new()
    }
}

impl Sidebar {
    pub fn new() -> Self {
        Self {
            side: SidebarSide::default(),
            variant: SidebarVariant::default(),
            collapsible: SidebarCollapsible::default(),
            sheet_focus: None,
            children: Vec::new(),
        }
    }

    pub fn side(mut self, side: SidebarSide) -> Self {
        self.side = side;
        self
    }

    pub fn variant(mut self, variant: SidebarVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn collapsible(mut self, collapsible: SidebarCollapsible) -> Self {
        self.collapsible = collapsible;
        self
    }

    /// The handle of the narrow-window sheet's panel, which its owner
    /// focuses when the sheet opens ([`Sheet::focus`]).
    pub fn sheet_focus(mut self, handle: &FocusHandle) -> Self {
        self.sheet_focus = Some(handle.clone());
        self
    }
}

impl ParentElement for Sidebar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Sidebar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let context = SidebarContext::current();
        let presentation = presentation(context.state, self.collapsible, context.width);
        // A non-collapsible sidebar is the reference's plain column: no
        // variant's chrome, and no effect on the inset beside it.
        let variant = if presentation == SidebarPresentation::Fixed { SidebarVariant::Sidebar } else { self.variant };
        let style = sidebar_style(variant, &t);
        let column_width = sidebar_width(presentation, variant, context.sidebar_width, context.icon_width);
        // A sidebar on the right is out of flow (the reference's `fixed`
        // is): the inset beside it leaves its room, a non-collapsible one
        // included, which is drawn at its side.
        let out_of_flow = self.side == SidebarSide::Right;
        context.facts.set(SidebarFacts {
            variant,
            presentation,
            reserved_right: if out_of_flow { column_width.unwrap_or(rems(0.)) } else { rems(0.) },
        });
        let edge = column_width.unwrap_or(rems(0.));
        let inside = SidebarContext { inside: Some(Inside { presentation, side: self.side, edge }), ..context.clone() };
        let body = div().size_full().min_h_0().flex().flex_col().children(self.children);

        match presentation {
            // Nothing at its side: its sheet is closed.
            SidebarPresentation::Sheet { open: false } => div().into_any_element(),
            SidebarPresentation::Sheet { open: true } => {
                let sheet = Sheet::new("ui-sidebar-sheet", SIDEBAR_SHEET_TITLE)
                    .description(SIDEBAR_SHEET_DESCRIPTION)
                    .side(match self.side {
                        SidebarSide::Left => SheetSide::Left,
                        SidebarSide::Right => SheetSide::Right,
                    })
                    .sidebar(SIDEBAR_WIDTH_MOBILE, t.sidebar, t.sidebar_foreground)
                    .when_some(self.sheet_focus.as_ref(), |sheet, handle| sheet.focus(handle))
                    .when_some(context.close_sheet(), |sheet, close| sheet.on_close(move |window, cx| close(window, cx)))
                    .child(Scope::new(inside, body));
                // Not deferred: a deferred draw paints over every modal
                // view, which the app renders last in the window's tree. The
                // provider draws the sheet as its last child, so tree order
                // puts it over the inset beside it and under the modals.
                *context.sheet.borrow_mut() = Some(sheet.into_any_element());
                div().into_any_element()
            }
            SidebarPresentation::Fixed | SidebarPresentation::Expanded | SidebarPresentation::Collapsed(_) => {
                let panel = div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .bg(style.background)
                    .text_color(style.foreground)
                    .when_some(style.radius, |d, radius| d.rounded(radius))
                    .when_some(style.ring, |d, ring| d.border_1().border_color(ring))
                    .when(style.shadow, |d| d.shadow_sm())
                    .child(Scope::new(inside, body));
                let fixed = presentation == SidebarPresentation::Fixed;
                let column = div()
                    .debug_selector(|| "ui-sidebar".into())
                    .flex_none()
                    .h_full()
                    .map(|d| match column_width {
                        Some(width) => d.w(width),
                        None => d.w_0(),
                    })
                    .map(|d| if out_of_flow { d.absolute().top_0().right_0() } else { d.relative() })
                    .text_color(style.foreground)
                    .when_some(style.frame.filter(|_| !fixed), |d, frame| d.p(frame))
                    .when_some(style.area_background.filter(|_| !fixed), |d, area| d.bg(area))
                    .when(fixed, |d| d.bg(style.background))
                    // Nothing of it is drawn off-canvas, so no edge either.
                    .when_some(style.edge_border.filter(|_| !fixed && column_width.is_some()), |d, border| match self.side {
                        SidebarSide::Left => d.border_r_1().border_color(border),
                        SidebarSide::Right => d.border_l_1().border_color(border),
                    });
                // Nothing of a collapsed off-canvas sidebar is drawn but
                // its rail (the parts hide themselves: `drawn`).
                column.child(panel).into_any_element()
            }
        }
    }
}

/// A sidebar's header: a column at its top, `flex flex-col gap-2 p-2`.
#[derive(IntoElement, Default)]
pub struct SidebarHeader {
    children: Vec<AnyElement>,
}

impl SidebarHeader {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for SidebarHeader {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        if !drawn() {
            return div().into_any_element();
        }
        div().flex().flex_none().flex_col().gap(SIDEBAR_SECTION_GAP).p(SIDEBAR_SECTION_PADDING).children(self.children).into_any_element()
    }
}

/// A sidebar's footer: a column at its bottom, `flex flex-col gap-2 p-2`.
#[derive(IntoElement, Default)]
pub struct SidebarFooter {
    children: Vec<AnyElement>,
}

impl SidebarFooter {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for SidebarFooter {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarFooter {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        if !drawn() {
            return div().into_any_element();
        }
        div().flex().flex_none().flex_col().gap(SIDEBAR_SECTION_GAP).p(SIDEBAR_SECTION_PADDING).children(self.children).into_any_element()
    }
}

/// A sidebar's content: fills the height between its header and footer
/// and scrolls with no scroll bar, hiding its overflow while collapsed to
/// icons (`flex min-h-0 flex-1 flex-col gap-2 overflow-auto
/// group-data-[collapsible=icon]:overflow-hidden`).
#[derive(IntoElement, Default)]
pub struct SidebarContent {
    children: Vec<AnyElement>,
}

impl SidebarContent {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for SidebarContent {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarContent {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let presentation = SidebarContext::current().presentation();
        if !drawn() {
            return div().into_any_element();
        }
        let content = div()
            .id("ui-sidebar-content")
            .debug_selector(|| "ui-sidebar-content".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(SIDEBAR_SECTION_GAP)
            .children(self.children);
        match presentation.icon_collapsed() {
            true => content.overflow_hidden().into_any_element(),
            false => content.overflow_y_scroll().into_any_element(),
        }
    }
}

/// A rule across a sidebar, in the sidebar border colour, inset 0.5rem on
/// each side (`mx-2`).
#[derive(IntoElement, Default)]
pub struct SidebarSeparator;

impl SidebarSeparator {
    pub fn new() -> Self {
        Self
    }
}

impl RenderOnce for SidebarSeparator {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !drawn() {
            return div().into_any_element();
        }
        let (color, margin) = sidebar_separator_style(&cx.ui_theme());
        div().debug_selector(|| "ui-sidebar-separator".into()).flex_none().h(px(1.)).mx(margin).bg(color).into_any_element()
    }
}

/// A sidebar's input: an [`Input`](crate::Input) 2rem tall that fills its
/// row, on the background colour (`h-8 w-full bg-background
/// shadow-none`).
#[derive(IntoElement)]
pub struct SidebarInput {
    input: Entity<TextInput>,
}

impl SidebarInput {
    pub fn new(input: &Entity<TextInput>) -> Self {
        Self { input: input.clone() }
    }
}

impl RenderOnce for SidebarInput {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !drawn() {
            return div().into_any_element();
        }
        let t = cx.ui_theme();
        div()
            .debug_selector(|| "ui-sidebar-input".into())
            .w_full()
            .child(crate::Input::new(&self.input).h(SIDEBAR_INPUT_HEIGHT).w_full().bg(t.background))
            .into_any_element()
    }
}

/// The trigger's node: a button named `Toggle Sidebar`.
pub fn sidebar_trigger_semantics() -> Semantics {
    Semantics::new(Role::Button).name(TOGGLE_SIDEBAR)
}

/// The sidebar trigger: a ghost, small icon button showing `panel-left`
/// that toggles its provider's sidebar. `id` is unique among its siblings.
#[derive(IntoElement)]
pub struct SidebarTrigger {
    id: ElementId,
    focus: Option<FocusHandle>,
    hit_name: Option<SharedString>,
    style: StyleRefinement,
}

impl SidebarTrigger {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), focus: None, hit_name: None, style: StyleRefinement::default() }
    }

    /// The handle it is focused through: without one it is no Tab stop.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Records it as a hit target under `name` (`primitives::hit_targets`,
    /// test instrumentation).
    pub fn hit_name(mut self, name: impl Into<SharedString>) -> Self {
        self.hit_name = Some(name.into());
        self
    }
}

impl Styled for SidebarTrigger {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SidebarTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let toggle = SidebarContext::current().toggle();
        let mut button = Button::icon_only(self.id, Icon::PanelLeft, TOGGLE_SIDEBAR)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSm)
            .when_some(self.focus.as_ref(), |button, handle| button.focus(handle))
            .when_some(toggle, |button, toggle| button.on_click(move |_, window, cx| toggle(window, cx)));
        button.style().refine(&self.style);
        button.maybe_hit_target(self.hit_name)
    }
}

/// The rail's pointer: `w-resize` on a left sidebar while it is open and
/// `e-resize` once collapsed, mirrored on the right.
pub fn rail_cursor(side: SidebarSide, presentation: SidebarPresentation) -> CursorStyle {
    let collapsed = matches!(presentation, SidebarPresentation::Collapsed(_));
    match (side, collapsed) {
        (SidebarSide::Left, false) | (SidebarSide::Right, true) => CursorStyle::ResizeLeft,
        (SidebarSide::Left, true) | (SidebarSide::Right, false) => CursorStyle::ResizeRight,
    }
}

/// The rail: a 1rem strip straddling the sidebar's inner edge that toggles
/// the sidebar on a primary click, shows a 2px line under the pointer and
/// takes no keyboard focus. Resting the pointer on it shows a `Toggle
/// Sidebar` tooltip, expanded or collapsed (the reference's native
/// `title`, drawn as [`Tooltip`]); the tooltip has no hitbox, so the
/// rail's presses, pointer and hover line are as without it. Put it among
/// the sidebar's children.
#[derive(IntoElement, Default)]
pub struct SidebarRail {
    hit_name: Option<SharedString>,
}

impl SidebarRail {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records it as a hit target under `name` (test instrumentation).
    pub fn hit_name(mut self, name: impl Into<SharedString>) -> Self {
        self.hit_name = Some(name.into());
        self
    }
}

impl RenderOnce for SidebarRail {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let context = SidebarContext::current();
        // No rail in the sheet, nor outside a sidebar.
        let Some(Inside { presentation, side, edge }) = context.inside else {
            return div().into_any_element();
        };
        if matches!(presentation, SidebarPresentation::Sheet { .. }) {
            return div().into_any_element();
        }
        let t = cx.ui_theme();
        let style = sidebar_rail_style(presentation, &t);
        let toggle = context.toggle();
        let off_canvas = presentation == SidebarPresentation::Collapsed(Collapse::Offcanvas);
        // `after:start-1/2 after:w-[2px]`, at the strip's far end beside a
        // collapsed off-canvas sidebar (`after:left-full`).
        let line = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(SIDEBAR_RAIL_LINE)
            .map(|d| match (off_canvas, side) {
                (true, SidebarSide::Left) => d.left(relative(1.)),
                (true, SidebarSide::Right) => d.right(relative(1.)),
                (false, _) => d.left(relative(0.5)).ml(-SIDEBAR_RAIL_LINE / 2.),
            })
            .group_hover("ui-sidebar-rail", |s| s.bg(style.hover_line));
        let rail = div()
            .id("ui-sidebar-rail")
            .group("ui-sidebar-rail")
            .debug_selector(|| "ui-sidebar-rail".into())
            .semantics(&sidebar_trigger_semantics())
            .absolute()
            .top_0()
            .bottom_0()
            .w(style.width)
            // `-right-4` and `-translate-x-1/2`, so it straddles the
            // sidebar's inner edge, `edge` from the side of the provider's
            // area (the provider draws it, over the inset: `z-20`).
            .map(|d| match side {
                SidebarSide::Left => d.left(rems(edge.0 - 0.5)),
                SidebarSide::Right => d.right(rems(edge.0 - 0.5)),
            })
            .cursor(rail_cursor(side, presentation))
            .when_some(style.hover_strip, |d, strip| d.hover(move |s| s.bg(strip)))
            .child(line);
        // The reference's `title="Toggle Sidebar"`, as the Tooltip component.
        // It adds no node: the rail's is already named `Toggle Sidebar`.
        let tooltip: TooltipHandler = Box::new(|_, _| Tooltip::new(TOGGLE_SIDEBAR));
        let rail = attach(rail, Some(tooltip), cx.scoped_theme());
        let rail = match toggle {
            Some(toggle) => activates(rail, &ACTIVATION_KEYS, Box::new(move |_: &ClickEvent, window, cx| toggle(window, cx))),
            None => rail,
        };
        // Drawn by the provider after the inset, which is opaque and would
        // paint over the rail's line and hover strip beside it.
        *context.rail.borrow_mut() = Some(rail.maybe_hit_target(self.hit_name).into_any_element());
        div().into_any_element()
    }
}

/// The inset's node: the page's main region, named by the owner when the
/// page has a name to give it (the `aria-label` the reference's `<main>`
/// takes through its props).
pub fn sidebar_inset_semantics(name: Option<&SharedString>) -> Semantics {
    Semantics::new(Role::Main).maybe_name(name.cloned())
}

/// The inset: the page beside the sidebar, filling the rest of the
/// provider's area on the background colour. In the inset variant, while
/// the window is wide, it is a rounded, shadowed panel with a 0.5rem margin.
#[derive(IntoElement, Default)]
pub struct SidebarInset {
    name: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl SidebarInset {
    pub fn new() -> Self {
        Self::default()
    }

    /// The region's name, for a page whose content has one (the settings
    /// tab's shown section).
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }
}

impl ParentElement for SidebarInset {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarInset {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let context = SidebarContext::current();
        let facts = context.facts.get();
        let collapsed = matches!(facts.presentation, SidebarPresentation::Collapsed(_));
        let style = sidebar_inset_style(facts.variant, context.width, collapsed, &t);
        let inset = div()
            .id("ui-sidebar-inset")
            .semantics(&sidebar_inset_semantics(self.name.as_ref()))
            .debug_selector(|| "ui-sidebar-inset".into())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .bg(style.background)
            .children(self.children);
        let area = div().flex().flex_1().min_w_0().min_h_0().mr(facts.reserved_right);
        match style.frame {
            Some(frame) => area
                .bg(frame.area)
                .pt(frame.margin.top)
                .pr(frame.margin.right)
                .pb(frame.margin.bottom)
                .pl(frame.margin.left)
                .child(inset.rounded(frame.radius).when(frame.shadow, |d| d.shadow_sm()).overflow_hidden()),
            None => area.child(inset),
        }
    }
}

/// Brindle addition (G-SB1): `SidebarInsetHeader`, the page header the
/// reference's block `sidebar-01` writes in its own markup: a 4rem-tall
/// row padded 1rem at its sides with a border line under it, holding the
/// sidebar trigger, a vertical separator and its owner's children.
#[derive(IntoElement, Default)]
pub struct SidebarInsetHeader {
    trigger_focus: Option<FocusHandle>,
    trigger_name: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl SidebarInsetHeader {
    pub fn new() -> Self {
        Self::default()
    }

    /// The handle the trigger is focused through.
    pub fn trigger_focus(mut self, handle: &FocusHandle) -> Self {
        self.trigger_focus = Some(handle.clone());
        self
    }

    /// Records the trigger as a hit target under `name` (test
    /// instrumentation).
    pub fn trigger_hit_name(mut self, name: impl Into<SharedString>) -> Self {
        self.trigger_name = Some(name.into());
        self
    }
}

impl ParentElement for SidebarInsetHeader {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarInsetHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = sidebar_inset_parts_style(&cx.ui_theme());
        let trigger = SidebarTrigger::new("ui-sidebar-inset-trigger")
            .when_some(self.trigger_focus.as_ref(), |trigger, handle| trigger.focus(handle))
            .when_some(self.trigger_name, |trigger, name| trigger.hit_name(name))
            .ml(style.trigger_margin_left);
        div()
            .debug_selector(|| "ui-sidebar-inset-header".into())
            .flex()
            .flex_none()
            .items_center()
            .gap(style.header_gap)
            .h(style.header_height)
            .px(style.header_padding_x)
            .border_b_1()
            .border_color(style.header_border)
            .child(trigger)
            .child(Separator::vertical().mr(style.separator_margin_right).h(style.separator_height))
            .children(self.children)
    }
}

/// Brindle addition (G-SB1): `SidebarInsetContent`, the page body under the
/// header (`flex flex-1 flex-col gap-4 p-4`), which scrolls.
#[derive(IntoElement, Default)]
pub struct SidebarInsetContent {
    children: Vec<AnyElement>,
}

impl SidebarInsetContent {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for SidebarInsetContent {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarInsetContent {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = sidebar_inset_parts_style(&cx.ui_theme());
        div()
            .id("ui-sidebar-inset-content")
            .debug_selector(|| "ui-sidebar-inset-content".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(style.content_gap)
            .p(style.content_padding)
            .overflow_y_scroll()
            .children(self.children)
    }
}

#[cfg(test)]
mod view_tests {
    use std::cell::RefCell;
    use std::time::Duration;

    use gpui::{Context, Focusable, Modifiers, Render, TestAppContext, VisualTestContext, point, px, size};

    use super::*;
    use crate::components::{
        Collapsible, CollapsibleContent, SidebarGroup, SidebarGroupAction, SidebarGroupContent, SidebarGroupLabel, SidebarMenu,
        SidebarMenuAction, SidebarMenuBadge, SidebarMenuButton, SidebarMenuItem, SidebarMenuSkeleton,
    };
    use crate::primitives::focus_scope::{FocusScope, FocusStops};
    use crate::test_support;

    /// A window of a sidebar and its inset, with what the owner holds.
    struct Page {
        state: SidebarState,
        mode: SidebarCollapsible,
        side: SidebarSide,
        variant: SidebarVariant,
        asked: Rc<RefCell<Vec<SidebarState>>>,
        pressed: Rc<RefCell<Vec<&'static str>>>,
        buttons: [FocusHandle; 3],
        action: FocusHandle,
        group_action: FocusHandle,
        /// How many more skeleton rows the menu holds.
        extra: usize,
        trigger: FocusHandle,
        sheet: FocusHandle,
        group_open: bool,
        disabled: bool,
        skeleton_ids: [&'static str; 2],
    }

    impl Focusable for Page {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.trigger.clone()
        }
    }

    impl FocusStops for Page {
        fn stops(&self, _: &App) -> Vec<FocusHandle> {
            let mut stops = vec![self.trigger.clone()];
            for (ix, handle) in self.buttons.iter().enumerate() {
                if !(self.disabled && ix == 1) {
                    stops.push(handle.clone());
                }
            }
            stops
        }
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (asked, pressed) = (self.asked.clone(), self.pressed.clone());
            let record = |name: &'static str| {
                let pressed = pressed.clone();
                move |_: &ClickEvent, _: &mut Window, _: &mut App| pressed.borrow_mut().push(name)
            };
            let [one, two, three] = self.buttons.clone();
            let menu = SidebarMenu::new("menu")
                .item(
                    SidebarMenuItem::new("one")
                        .focus_within(&one)
                        .button(
                            SidebarMenuButton::new("one-button", "Sessions")
                                .icon(Icon::Check)
                                .active(true)
                                .tooltip("Sessions")
                                .focus(&one)
                                .on_click(record("one")),
                        )
                        .action(
                            SidebarMenuAction::new("one-action", Icon::X, "Close sessions")
                                .show_on_hover(true)
                                .focus(&self.action)
                                .on_click(record("action")),
                        ),
                )
                .item(SidebarMenuItem::new("two").button(
                    SidebarMenuButton::new("two-button", "Tabs")
                        .disabled(self.disabled)
                        .tooltip("Tabs")
                        .focus(&two)
                        .on_click(record("two")),
                ))
                .item(
                    SidebarMenuItem::new("three")
                        .button(
                            SidebarMenuButton::new("three-button", "Settings")
                                .tooltip("Settings")
                                .focus(&three)
                                .on_click(record("three")),
                        )
                        .badge(SidebarMenuBadge::new("24")),
                )
                .item(SidebarMenuItem::new("skeleton-one").child(SidebarMenuSkeleton::new(self.skeleton_ids[0])))
                .item(SidebarMenuItem::new("skeleton-two").child(SidebarMenuSkeleton::new(self.skeleton_ids[1]).show_icon(true)));
            let menu = (0..self.extra).fold(menu, |menu, ix| {
                menu.item(SidebarMenuItem::new(format!("extra-{ix}")).child(SidebarMenuSkeleton::new(format!("extra-{ix}"))))
            });
            let group = SidebarGroup::new()
                .child(SidebarGroupLabel::new("Workspace"))
                .child(
                    SidebarGroupAction::new("group-action", Icon::Check, "Add")
                        .focus(&self.group_action)
                        .on_click(record("group-action")),
                )
                .child(SidebarGroupContent::new().child(menu));
            let open = self.group_open;
            let this = cx.entity();
            FocusScope::new(&this).size_full().child(
                SidebarProvider::new("sidebar", self.state)
                    .on_change(move |next, _, _| asked.borrow_mut().push(*next))
                    .child(
                        Sidebar::new()
                            .side(self.side)
                            .variant(self.variant)
                            .collapsible(self.mode)
                            .sheet_focus(&self.sheet)
                            .child(SidebarHeader::new().child("Header"))
                            .child(SidebarSeparator::new())
                            .child(SidebarContent::new().child(group))
                            .child(SidebarFooter::new().child("Footer"))
                            .child(SidebarRail::new()),
                    )
                    .child(
                        SidebarInset::new()
                            .child(SidebarInsetHeader::new().trigger_focus(&self.trigger).child("Page"))
                            .child(SidebarInsetContent::new().child(
                                Collapsible::new("group", open).child(CollapsibleContent::new().child("More")),
                            )),
                    ),
            )
        }
    }

    fn open(cx: &mut TestAppContext, configure: impl FnOnce(&mut Page)) -> (gpui::Entity<Page>, &mut VisualTestContext) {
        let (page, vcx) = cx.add_window_view(|_, cx| {
            let mut page = Page {
                state: SidebarState::default(),
                mode: SidebarCollapsible::Offcanvas,
                side: SidebarSide::Left,
                variant: SidebarVariant::Sidebar,
                asked: Rc::default(),
                pressed: Rc::default(),
                buttons: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
                action: cx.focus_handle(),
                group_action: cx.focus_handle(),
                extra: 0,
                trigger: cx.focus_handle(),
                sheet: cx.focus_handle(),
                group_open: false,
                disabled: false,
                skeleton_ids: ["a", "b"],
            };
            configure(&mut page);
            page
        });
        vcx.run_until_parked();
        (page, vcx)
    }

    fn collapsed_to(mode: SidebarCollapsible) -> impl FnOnce(&mut Page) {
        move |page| {
            page.mode = mode;
            page.state.open = false;
        }
    }

    /// The spec's "Sidebar looks": a wide window's sidebar is 16rem, its
    /// header above its content above its footer, the inset beside it.
    #[test]
    fn a_wide_sidebar_is_sixteen_rem_with_its_parts_in_order() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |_| {});
        let sidebar = cx.debug_bounds("ui-sidebar").expect("drawn");
        assert_eq!((sidebar.left(), sidebar.top(), sidebar.size.width), (px(0.), px(0.), px(256.)));
        let (content, inset) = (cx.debug_bounds("ui-sidebar-content").expect("drawn"), cx.debug_bounds("ui-sidebar-inset").expect("drawn"));
        assert!(content.top() > px(0.) && content.bottom() < sidebar.bottom(), "between the header and the footer");
        assert_eq!(inset.left(), sidebar.right(), "the inset fills what is left");
        assert_eq!(cx.debug_bounds("ui-sidebar-menu-button").expect("drawn").size.height, px(32.));
        assert!(cx.debug_bounds("ui-sidebar-menu-badge").is_some() && cx.debug_bounds("ui-sidebar-menu-action").is_some());
    }

    /// Collapsed to icons, a sidebar is 3rem wide and its buttons 2rem
    /// squares; labels, actions, badges and the group's label are gone.
    #[test]
    fn a_sidebar_collapsed_to_icons_is_three_rem() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, collapsed_to(SidebarCollapsible::Icon));
        assert_eq!(cx.debug_bounds("ui-sidebar").expect("drawn").size.width, px(48.));
        assert_eq!(cx.debug_bounds("ui-sidebar-menu-button").expect("drawn").size.width, px(32.));
        for gone in ["ui-sidebar-menu-action", "ui-sidebar-menu-badge", "ui-sidebar-group-label", "ui-sidebar-group-action"] {
            assert!(cx.debug_bounds(gone).is_none(), "{gone} is drawn collapsed to icons");
        }
        assert!(cx.debug_bounds("ui-sidebar-menu-skeleton").is_some(), "a skeleton stays");
    }

    /// Collapsed off-canvas, a sidebar draws no header, content, footer or
    /// button, only its rail, and takes no room.
    #[test]
    fn an_offcanvas_collapsed_sidebar_draws_only_its_rail() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, collapsed_to(SidebarCollapsible::Offcanvas));
        for gone in ["ui-sidebar-menu-button", "ui-sidebar-content", "ui-sidebar-separator", "ui-sidebar-menu"] {
            assert!(cx.debug_bounds(gone).is_none(), "{gone} is drawn collapsed off-canvas");
        }
        assert!(cx.debug_bounds("ui-sidebar-rail").is_some());
        assert_eq!(cx.debug_bounds("ui-sidebar").expect("drawn").size.width, px(0.));
        assert_eq!(cx.debug_bounds("ui-sidebar-inset").expect("drawn").left(), px(0.));
    }

    /// A collapsible none sidebar ignores the state: it stays open.
    #[test]
    fn a_non_collapsible_sidebar_stays_open() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, collapsed_to(SidebarCollapsible::None));
        assert_eq!(cx.debug_bounds("ui-sidebar").expect("drawn").size.width, px(256.));
        assert!(cx.debug_bounds("ui-sidebar-menu-button").is_some());
    }

    /// A non-collapsible sidebar is a plain column (the reference draws
    /// `collapsible="none"` with no variant's chrome and no effect on the
    /// inset): a floating one has no frame round it, an inset one leaves
    /// the page unframed, and a right one is at the right edge with the
    /// inset leaving its room.
    #[test]
    fn a_non_collapsible_sidebar_is_a_plain_column_at_its_side() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |page| {
            page.mode = SidebarCollapsible::None;
            page.variant = SidebarVariant::Floating;
        });
        assert_eq!(cx.debug_bounds("ui-sidebar").expect("drawn").size.width, px(256.), "floating: no frame");

        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |page| {
            page.mode = SidebarCollapsible::None;
            page.variant = SidebarVariant::Inset;
        });
        let inset = cx.debug_bounds("ui-sidebar-inset").expect("drawn");
        assert_eq!((inset.top(), inset.left()), (px(0.), px(256.)), "inset: the page is not framed");

        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |page| {
            page.mode = SidebarCollapsible::None;
            page.side = SidebarSide::Right;
        });
        let window = cx.update(|window, _| window.viewport_size());
        let (sidebar, inset) = (cx.debug_bounds("ui-sidebar").expect("drawn"), cx.debug_bounds("ui-sidebar-inset").expect("drawn"));
        assert_eq!((sidebar.right(), sidebar.size.width), (window.width, px(256.)), "drawn at its side");
        assert_eq!((inset.left(), inset.right()), (px(0.), window.width - px(256.)));
    }

    /// A sidebar on the right is at the right edge, the inset leaving its
    /// room.
    #[test]
    fn a_right_sidebar_is_at_the_right_edge() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |page| page.side = SidebarSide::Right);
        let window = cx.update(|window, _| window.viewport_size());
        let (sidebar, inset) = (cx.debug_bounds("ui-sidebar").expect("drawn"), cx.debug_bounds("ui-sidebar-inset").expect("drawn"));
        assert_eq!((sidebar.right(), sidebar.size.width), (window.width, px(256.)));
        assert_eq!((inset.left(), inset.right()), (px(0.), window.width - px(256.)));
    }

    /// The inset variant: a rounded panel with a margin; the other
    /// variants fill their area.
    #[test]
    fn the_inset_variant_leaves_a_margin_around_the_page() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |page| page.variant = SidebarVariant::Inset);
        let (sidebar, inset) = (cx.debug_bounds("ui-sidebar").expect("drawn"), cx.debug_bounds("ui-sidebar-inset").expect("drawn"));
        assert_eq!(inset.top(), px(8.), "m-2");
        assert!(inset.left() >= sidebar.right());
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |_| {});
        assert_eq!(cx.debug_bounds("ui-sidebar-inset").expect("drawn").top(), px(0.));
    }

    /// The spec's "Narrow window": closed, no sidebar and no sheet; open, a
    /// sheet 18rem wide, and escape asks the owner to close it.
    #[test]
    fn a_narrow_window_has_a_sheet_that_escape_closes() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        cx.simulate_resize(size(px(500.), px(400.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("ui-sidebar").is_none() && cx.debug_bounds("ui-sheet").is_none(), "closed");
        cx.update(|_, cx| page.update(cx, |page, cx| {
            page.state.open_mobile = true;
            cx.notify();
        }));
        cx.run_until_parked();
        let sheet_focus = cx.update(|_, cx| page.read(cx).sheet.clone());
        cx.update(|window, cx| window.focus(&sheet_focus, cx));
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("ui-sheet").expect("drawn").size.width, px(288.));
        assert!(cx.debug_bounds("ui-sidebar-menu-button").is_some(), "its menu is in the sheet");
        cx.simulate_keystrokes("escape");
        let asked = cx.update(|_, cx| page.read(cx).asked.borrow().clone());
        assert_eq!(asked, vec![SidebarState { open: true, open_mobile: false }]);
    }

    /// The trigger asks for the toggled state on a click and on space or
    /// enter while focused; the owner holds it, so nothing changes by itself.
    #[test]
    fn the_trigger_asks_for_the_toggled_state() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        let trigger = cx.update(|_, cx| page.read(cx).trigger.clone());
        cx.update(|window, cx| window.focus(&trigger, cx));
        cx.simulate_keystrokes("space");
        cx.simulate_keystrokes("enter");
        let closed = SidebarState { open: false, open_mobile: false };
        let asked = cx.update(|_, cx| page.read(cx).asked.borrow().clone());
        assert_eq!(asked, vec![closed, closed]);
        assert_eq!(cx.debug_bounds("ui-sidebar").expect("drawn").size.width, px(256.), "the owner's state is unchanged");
        let at = cx.debug_bounds("ui-sidebar-inset-header").expect("drawn").origin + point(px(24.), px(32.));
        cx.simulate_click(at, Modifiers::none());
        let asked = cx.update(|_, cx| page.read(cx).asked.borrow().len());
        assert_eq!(asked, 3);
    }

    /// Control-b asks nothing of the provider: no key binding is the
    /// provider's, even with a menu button focused.
    #[test]
    fn control_b_asks_nothing() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        let button = cx.update(|_, cx| page.read(cx).buttons[0].clone());
        cx.update(|window, cx| window.focus(&button, cx));
        cx.simulate_keystrokes("ctrl-b");
        assert!(cx.update(|_, cx| page.read(cx).asked.borrow().is_empty()));
    }

    /// The rail's press asks the owner for the toggled state: to collapse
    /// an expanded sidebar, and, pressed off-canvas collapsed, to bring it
    /// back.
    #[test]
    fn the_rail_asks_for_the_toggled_state_by_a_press() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        let rail = cx.debug_bounds("ui-sidebar-rail").expect("drawn");
        cx.simulate_click(rail.center(), Modifiers::none());
        let asked = cx.update(|_, cx| page.read(cx).asked.borrow().clone());
        assert_eq!(asked, vec![SidebarState { open: false, open_mobile: false }], "expanded: asks to collapse");

        let mut app = test_support::app();
        let (page, cx) = open(&mut app, collapsed_to(SidebarCollapsible::Offcanvas));
        let rail = cx.debug_bounds("ui-sidebar-rail").expect("drawn");
        cx.simulate_click(rail.center(), Modifiers::none());
        let asked = cx.update(|_, cx| page.read(cx).asked.borrow().clone());
        assert_eq!(asked, vec![SidebarState { open: true, open_mobile: false }], "collapsed: asks to expand");
    }

    /// Resting the pointer on the rail shows the `Toggle Sidebar` tooltip,
    /// expanded and collapsed alike; the tooltip takes none of the rail's
    /// presses (a press hides it and still asks the owner to toggle).
    #[test]
    fn the_rail_shows_a_tooltip_without_taking_its_presses() {
        let rest_on_rail = |cx: &mut VisualTestContext| {
            let rail = cx.debug_bounds("ui-sidebar-rail").expect("drawn");
            // Inside the window even for the off-canvas rail, half of it left of the edge.
            let at = point(rail.right() - px(4.), rail.center().y);
            cx.simulate_mouse_move(point(px(900.), px(300.)), None, Modifiers::none());
            cx.run_until_parked();
            cx.simulate_mouse_move(at, None, Modifiers::none());
            cx.executor().advance_clock(Duration::from_millis(800));
            cx.run_until_parked();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            at
        };
        // The mode it is collapsed to, or none while expanded.
        let cases = [
            ("expanded", None),
            ("collapsed off-canvas", Some(SidebarCollapsible::Offcanvas)),
            ("collapsed to icons", Some(SidebarCollapsible::Icon)),
        ];
        for (name, collapsed) in cases {
            let toggled = SidebarState { open: collapsed.is_some(), open_mobile: false };
            let mut app = test_support::app();
            let (page, cx) = open(&mut app, move |page| {
                if let Some(mode) = collapsed {
                    collapsed_to(mode)(page);
                }
            });
            let at = rest_on_rail(cx);
            assert!(cx.debug_bounds("tooltip").is_some(), "{name}: resting on the rail shows the tooltip");
            cx.simulate_click(at, Modifiers::none());
            cx.run_until_parked();
            let asked = cx.update(|_, cx| page.read(cx).asked.borrow().clone());
            assert_eq!(asked, vec![toggled], "{name}: a press under the tooltip still asks to toggle");
        }
    }

    /// Two sidebars in one window (as the gallery's page has) keep their
    /// parts' state apart, each under its provider's id: resting on either
    /// rail shows its tooltip, which the other rail, away from the pointer,
    /// would cancel if they shared one element state.
    #[test]
    fn each_of_two_sidebars_rails_shows_its_tooltip() {
        struct Two;
        impl Render for Two {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let provider = |id: &'static str| {
                    SidebarProvider::new(id, SidebarState::default())
                        .child(Sidebar::new().child(SidebarRail::new()))
                        .child(SidebarInset::new())
                };
                div()
                    .size_full()
                    .flex()
                    .child(div().debug_selector(|| "first".into()).w(px(500.)).h_full().child(provider("one")))
                    .child(div().debug_selector(|| "second".into()).w(px(500.)).h_full().child(provider("two")))
            }
        }
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Two);
        cx.run_until_parked();
        for name in ["first", "second"] {
            let area = cx.debug_bounds(name).expect("drawn");
            cx.simulate_mouse_move(point(area.left() + px(100.), area.center().y), None, Modifiers::none());
            cx.run_until_parked();
            assert!(cx.debug_bounds("tooltip").is_none(), "{name}: no tooltip before the pointer is on the rail");
            // The rail is centred on the sidebar's 16rem edge.
            cx.simulate_mouse_move(point(area.left() + px(256.), area.center().y), None, Modifiers::none());
            cx.executor().advance_clock(Duration::from_millis(800));
            cx.run_until_parked();
            assert!(cx.debug_bounds("tooltip").is_some(), "{name}: resting on its rail shows the tooltip");
        }
    }

    /// The rail is a 1rem strip straddling the sidebar's inner edge, drawn
    /// by the provider over the inset beside it: at the edge of whatever
    /// the sidebar draws, on either side.
    #[test]
    fn the_rail_straddles_the_sidebars_inner_edge() {
        let strip = |cx: &mut VisualTestContext| cx.debug_bounds("ui-sidebar-rail").expect("drawn");
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |_| {});
        let rail = strip(cx);
        assert_eq!((rail.left(), rail.size.width), (px(248.), px(16.)), "expanded, left");
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, collapsed_to(SidebarCollapsible::Offcanvas));
        assert_eq!(strip(cx).left(), px(-8.), "collapsed off-canvas, left");
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, collapsed_to(SidebarCollapsible::Icon));
        assert_eq!(strip(cx).left(), px(40.), "collapsed to icons, left");
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |page| page.side = SidebarSide::Right);
        let window = cx.update(|window, _| window.viewport_size());
        assert_eq!(strip(cx).right(), window.width - px(248.), "expanded, right");
    }

    /// Tab walks the trigger and the enabled buttons without activating
    /// any; enter and space activate the focused one; down does nothing.
    #[test]
    fn buttons_are_tab_stops_that_enter_and_space_activate() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        let focused = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                let handles = page.read(cx).buttons.clone();
                handles.iter().position(|handle| handle.is_focused(window))
            })
        };
        let trigger = cx.update(|_, cx| page.read(cx).trigger.clone());
        cx.update(|window, cx| window.focus(&trigger, cx));
        for expected in [0, 1, 2] {
            cx.simulate_keystrokes("tab");
            assert_eq!(focused(cx), Some(expected));
        }
        assert!(cx.update(|_, cx| page.read(cx).pressed.borrow().is_empty()), "tabbing activated nothing");
        cx.simulate_keystrokes("down");
        assert_eq!(focused(cx), Some(2), "down does nothing");
        cx.simulate_keystrokes("enter space");
        assert_eq!(*cx.update(|_, cx| page.read(cx).pressed.borrow().clone()), ["three", "three"]);
    }

    /// A group's action is a stop of its own that asks its owner on enter
    /// and space and on a press.
    #[test]
    fn a_group_action_is_a_stop_that_asks_its_owner() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        let action = cx.update(|_, cx| page.read(cx).group_action.clone());
        cx.update(|window, cx| window.focus(&action, cx));
        cx.simulate_keystrokes("enter space");
        let at = cx.debug_bounds("ui-sidebar-group-action").expect("drawn").center();
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(
            *cx.update(|_, cx| page.read(cx).pressed.borrow().clone()),
            ["group-action", "group-action", "group-action"]
        );
    }

    /// The content scrolls between the header and the footer: with more
    /// rows than fit it keeps its place, the footer stays at the bottom and
    /// the content is shorter than its rows.
    #[test]
    fn content_scrolls_between_the_header_and_the_footer() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |page| page.extra = 60);
        let (sidebar, content) =
            (cx.debug_bounds("ui-sidebar").expect("drawn"), cx.debug_bounds("ui-sidebar-content").expect("drawn"));
        assert!(content.size.height < px(60. * 32.), "the content holds its height: {:?}", content.size.height);
        assert!(content.bottom() < sidebar.bottom(), "the footer is under it");
    }

    /// The spec's "Header over content": the inset's header is a 4rem row
    /// over the content, which fills the rest.
    #[test]
    fn the_inset_header_is_a_row_over_the_content() {
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |_| {});
        let (header, content) = (
            cx.debug_bounds("ui-sidebar-inset-header").expect("drawn"),
            cx.debug_bounds("ui-sidebar-inset-content").expect("drawn"),
        );
        assert_eq!(header.size.height, px(64.));
        assert_eq!(content.top(), header.bottom(), "the content starts under the header");
        let inset = cx.debug_bounds("ui-sidebar-inset").expect("drawn");
        assert_eq!((header.left(), content.left()), (inset.left(), inset.left()));
        assert_eq!(content.bottom(), inset.bottom(), "and fills the rest");
    }

    /// A disabled button takes no focus and activates nothing.
    #[test]
    fn a_disabled_button_takes_no_focus() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |page| page.disabled = true);
        let trigger = cx.update(|_, cx| page.read(cx).trigger.clone());
        cx.update(|window, cx| window.focus(&trigger, cx));
        cx.simulate_keystrokes("tab tab");
        let second = cx.update(|window, cx| page.read(cx).buttons[1].is_focused(window));
        let third = cx.update(|window, cx| page.read(cx).buttons[2].is_focused(window));
        assert!(!second && third, "tab skipped the disabled button");
        let two = cx.update(|_, cx| page.read(cx).pressed.borrow().clone());
        assert!(two.is_empty());
    }

    /// An action's press runs the action, not its item's button.
    #[test]
    fn pressing_an_action_does_not_activate_its_button() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        let at = cx.debug_bounds("ui-sidebar-menu-action").expect("drawn").center();
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(*cx.update(|_, cx| page.read(cx).pressed.borrow().clone()), ["action"]);
    }

    /// While the window is narrow an action's pointer area reaches 0.5rem
    /// past its box (`after:-inset-2 md:after:hidden`), and a press there
    /// is the action's, not its button's; a wide window has no such reach.
    #[test]
    fn a_narrow_windows_action_reaches_beyond_its_box() {
        let beside = |cx: &mut VisualTestContext| {
            let action = cx.debug_bounds("ui-sidebar-menu-action").expect("drawn");
            assert_eq!(action.size, size(px(20.), px(20.)), "the box drawn is 1.25rem");
            point(action.left() - px(6.), action.center().y)
        };
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        cx.simulate_resize(size(px(500.), px(400.)));
        cx.update(|_, cx| page.update(cx, |page, cx| {
            page.state.open_mobile = true;
            cx.notify();
        }));
        cx.run_until_parked();
        let at = beside(cx);
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(*cx.update(|_, cx| page.read(cx).pressed.borrow().clone()), ["action"], "narrow");

        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        let at = beside(cx);
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(*cx.update(|_, cx| page.read(cx).pressed.borrow().clone()), ["one"], "wide");
    }

    /// An item's button leaves room (`pr-8`) for an action, as the reference
    /// does (`group-has-data-[sidebar=menu-action]/menu-item:pr-8`), and none
    /// for a badge, which sits over the label's end.
    #[test]
    fn a_button_leaves_room_for_an_action_and_none_for_a_badge() {
        struct Row {
            action: bool,
            badge: bool,
        }
        impl Render for Row {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let item = SidebarMenuItem::new("item")
                    .button(SidebarMenuButton::new("button", "A label far too long to fit in the width of a sidebar column"))
                    .when(self.action, |item| item.action(SidebarMenuAction::new("action", Icon::X, "Close")))
                    .when(self.badge, |item| item.badge(SidebarMenuBadge::new("24")));
                SidebarProvider::new("sidebar", SidebarState::default())
                    .child(Sidebar::new().child(SidebarContent::new().child(SidebarMenu::new("menu").item(item))))
            }
        }
        let room = |row: Row| {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(|_, _| row);
            cx.run_until_parked();
            let button = cx.debug_bounds("ui-sidebar-menu-button").expect("drawn");
            let label = cx.debug_bounds("ui-sidebar-menu-button-label").expect("drawn");
            button.right() - label.right()
        };
        assert_eq!(room(Row { action: true, badge: false }), px(32.), "an action: pr-8");
        assert_eq!(room(Row { action: false, badge: true }), px(8.), "a badge: p-2 alone");
        assert_eq!(room(Row { action: false, badge: false }), px(8.), "neither");
    }

    /// An action shown on hover is hidden until the pointer is over its
    /// item (or focus is in it) in a wide window, and shown in a narrow
    /// one (`md:opacity-0`).
    #[test]
    fn an_action_shown_on_hover_is_hidden_only_while_wide() {
        use crate::style::sidebar_action_hidden;
        assert!(sidebar_action_hidden(true, false, true), "wide, at rest");
        assert!(!sidebar_action_hidden(true, true, true), "wide, focus in its item");
        assert!(!sidebar_action_hidden(true, false, false), "narrow, at rest");
        assert!(!sidebar_action_hidden(false, false, true), "not shown on hover");
    }

    /// A skeleton's bar keeps its width across frames.
    #[test]
    fn skeletons_keep_their_width_across_frames() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        let before = cx.debug_bounds("ui-skeleton").expect("drawn").size.width;
        cx.update(|_, cx| page.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("ui-skeleton").expect("drawn").size.width, before);
    }

    /// A menu button's tooltip shows only while the sidebar is collapsed to
    /// icons in a wide window.
    #[test]
    fn a_menu_buttons_tooltip_shows_only_collapsed_to_icons() {
        let rest_on_button = |cx: &mut VisualTestContext| {
            let at = cx.debug_bounds("ui-sidebar-menu-button").expect("drawn").center();
            cx.simulate_mouse_move(point(px(900.), px(300.)), None, Modifiers::none());
            cx.run_until_parked();
            cx.simulate_mouse_move(at, None, Modifiers::none());
            cx.executor().advance_clock(Duration::from_millis(800));
            cx.run_until_parked();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        };
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, collapsed_to(SidebarCollapsible::Icon));
        rest_on_button(cx);
        assert!(cx.debug_bounds("tooltip").is_some(), "collapsed to icons shows it");
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, |_| {});
        rest_on_button(cx);
        assert!(cx.debug_bounds("tooltip").is_none(), "expanded shows none");
        // Nor in a narrow window, collapsed or not.
        let mut app = test_support::app();
        let (_, cx) = open(&mut app, collapsed_to(SidebarCollapsible::Icon));
        cx.simulate_resize(size(px(500.), px(400.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("ui-sidebar-menu-button").is_none(), "a narrow window has no column");
    }

    /// The collapsible's content is drawn only while open, and a
    /// collapsible group's label asks the owner for the flipped state.
    #[test]
    fn collapsible_content_is_drawn_only_while_open() {
        let mut app = test_support::app();
        let (page, cx) = open(&mut app, |_| {});
        cx.update(|_, cx| page.update(cx, |page, cx| {
            page.group_open = true;
            cx.notify();
        }));
        cx.run_until_parked();
        assert!(cx.debug_bounds("ui-collapsible-content").is_some());
        cx.update(|_, cx| page.update(cx, |page, cx| {
            page.group_open = false;
            cx.notify();
        }));
        cx.run_until_parked();
        assert!(cx.debug_bounds("ui-collapsible-content").is_none());
    }

    /// The rail's pointer is the resize cursor of the side it is on,
    /// reversing once collapsed.
    #[test]
    fn the_rail_shows_the_resize_cursor_of_its_side() {
        let open = SidebarPresentation::Expanded;
        let collapsed = SidebarPresentation::Collapsed(Collapse::Offcanvas);
        assert_eq!(rail_cursor(SidebarSide::Left, open), CursorStyle::ResizeLeft);
        assert_eq!(rail_cursor(SidebarSide::Left, collapsed), CursorStyle::ResizeRight);
        assert_eq!(rail_cursor(SidebarSide::Right, open), CursorStyle::ResizeRight);
        assert_eq!(rail_cursor(SidebarSide::Right, collapsed), CursorStyle::ResizeLeft);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: [SidebarCollapsible; 3] = [SidebarCollapsible::Offcanvas, SidebarCollapsible::Icon, SidebarCollapsible::None];
    const WIDTHS: [WindowWidth; 2] = [WindowWidth::Narrow, WindowWidth::Wide];

    fn state(open: bool, open_mobile: bool) -> SidebarState {
        SidebarState { open, open_mobile }
    }

    #[test]
    fn a_sidebar_starts_expanded_with_its_sheet_closed() {
        assert_eq!(SidebarState::default(), state(true, false));
    }

    /// The reference's `useIsMobile`: narrow below 768px, wide from it.
    #[test]
    fn narrow_is_below_768_pixels() {
        assert_eq!(window_width(px(767.)), WindowWidth::Narrow);
        assert_eq!(window_width(px(767.9)), WindowWidth::Narrow);
        assert_eq!(window_width(px(768.)), WindowWidth::Wide);
        assert_eq!(window_width(px(1200.)), WindowWidth::Wide);
        assert_eq!(window_width(px(0.)), WindowWidth::Narrow);
    }

    /// Every collapsible mode, width and state.
    #[test]
    fn the_presentation_follows_the_mode_the_width_and_the_state() {
        for open in [true, false] {
            for open_mobile in [true, false] {
                let s = state(open, open_mobile);
                for width in WIDTHS {
                    // None is drawn expanded at every width and state.
                    assert_eq!(presentation(s, SidebarCollapsible::None, width), SidebarPresentation::Fixed);
                }
                // Narrow: the sheet, by the sheet's own state.
                for mode in [SidebarCollapsible::Offcanvas, SidebarCollapsible::Icon] {
                    assert_eq!(presentation(s, mode, WindowWidth::Narrow), SidebarPresentation::Sheet { open: open_mobile });
                }
                // Wide: expanded or collapsed as the mode collapses.
                let wide = |mode| presentation(s, mode, WindowWidth::Wide);
                if open {
                    assert_eq!(wide(SidebarCollapsible::Offcanvas), SidebarPresentation::Expanded);
                    assert_eq!(wide(SidebarCollapsible::Icon), SidebarPresentation::Expanded);
                } else {
                    assert_eq!(wide(SidebarCollapsible::Offcanvas), SidebarPresentation::Collapsed(Collapse::Offcanvas));
                    assert_eq!(wide(SidebarCollapsible::Icon), SidebarPresentation::Collapsed(Collapse::Icon));
                }
            }
        }
        assert_eq!(SidebarCollapsible::default(), SidebarCollapsible::Offcanvas);
    }

    /// A trigger in a narrow window flips the sheet and leaves the expanded
    /// state; in a wide one the reverse; twice is no change.
    #[test]
    fn toggling_changes_the_sheet_when_narrow_and_the_expanded_state_when_wide() {
        let start = SidebarState::default();
        assert_eq!(start.toggled(WindowWidth::Wide), state(false, false));
        assert_eq!(start.toggled(WindowWidth::Narrow), state(true, true));
        for width in WIDTHS {
            assert_eq!(start.toggled(width).toggled(width), start);
        }
        assert_eq!(state(false, true).toggled(WindowWidth::Wide), state(true, true));
        assert_eq!(state(false, true).toggled(WindowWidth::Narrow), state(false, false));
    }

    /// The menu is reachable (and, for the open sheet, traps Tab) as an
    /// owner's stop list needs.
    #[test]
    fn the_menu_is_reachable_unless_it_is_not_drawn() {
        let cases = [
            (SidebarPresentation::Fixed, true, false),
            (SidebarPresentation::Expanded, true, false),
            (SidebarPresentation::Collapsed(Collapse::Icon), true, false),
            (SidebarPresentation::Collapsed(Collapse::Offcanvas), false, false),
            (SidebarPresentation::Sheet { open: true }, true, true),
            (SidebarPresentation::Sheet { open: false }, false, false),
        ];
        for (presentation, reachable, traps) in cases {
            assert_eq!(presentation.menu_reachable(), reachable, "{presentation:?}");
            assert_eq!(presentation.traps_focus(), traps, "{presentation:?}");
        }
        assert!(SidebarPresentation::Collapsed(Collapse::Icon).icon_collapsed());
        assert!(!SidebarPresentation::Collapsed(Collapse::Offcanvas).icon_collapsed());
        assert!(!SidebarPresentation::Expanded.icon_collapsed());
        // Every mode and width gives a presentation with a defined reachability.
        for mode in MODES {
            for width in WIDTHS {
                let _ = presentation(SidebarState::default(), mode, width).menu_reachable();
            }
        }
    }
}
