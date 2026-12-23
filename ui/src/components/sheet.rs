//! Follows: https://ui.shadcn.com/docs/components/sheet
//!
//! `Sheet`: shadcn's sheet on side `right`, a modal panel at the end of its
//! owner's area, as tall as it, over an overlay (`bg-black/10`). The panel
//! (`bg-popover`, `border-l`, `shadow-lg`, `w-3/4`, `sm:max-w-sm`) holds the
//! header (`p-4 gap-1.5`: the title `font-medium`, in the owner's code
//! family for a path or a command as `trace-sheet`'s `font-mono` title,
//! [`Sheet::title_font`]; the description muted `text-sm`), the owner's content, which scrolls within (`px-4 pb-4`),
//! the reference's [`SheetFooter`] when the owner gives one (`mt-auto flex
//! flex-col gap-2 p-4`, below the content, which then has no `pb-4` of its
//! own; OpenSpec change `agents-air-background-work`), and a ghost
//! `icon-sm` close button at its top right (`top-3 right-3`: the
//! reference's `top-4 right-4` less the button's own inset).
//!
//! The owner draws it as the last child of the area it covers, which is
//! `relative`, so the sheet's `absolute` box fills it: the owner's area,
//! not the window, as an agent zone's sheet covers its zone alone. A press
//! on the overlay, the close button or escape (the `UiSheet` context's
//! [`Dismiss`], from [`default_bindings`](crate::actions::default_bindings))
//! asks the owner to close it through `on_close`; the sheet changes
//! nothing itself. The owner gives the panel its focus handle and the
//! close button's, keeps Tab among the sheet's stops while it is open (its
//! [`FocusStops`](crate::primitives::focus_scope::FocusStops) are the
//! sheet's alone), moves focus into it on opening and gives focus back on
//! closing to what had it before (the Dialog primitive's contract, kept by
//! the owner since the sheet is drawn in the owner's tree, not a layer).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Rems, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, hsla, prelude::FluentBuilder,
    relative, rems,
};

use crate::actions::Dismiss;
use crate::a11y::Semantic as _;
use crate::components::Button;
use crate::components::dialog::dialog_semantics;
use crate::icon::Icon;
use crate::primitives::focus_visible::focus_from_pointer;
use crate::primitives::hit_targets::HitTargetExt;
use crate::style::{ButtonSize, ButtonVariant};
use crate::theme::ActiveTheme;

type OnClose = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// The sheet's key context: escape is [`Dismiss`] in it.
pub const SHEET_CONTEXT: &str = "UiSheet";

/// The close button's tooltip.
pub const CLOSE_SHEET: &str = "Close";

/// The side of its owner's area a sheet is at (the reference's `side`,
/// of which Brindle draws the two it uses: `top` and `bottom` wait for a
/// use, `types R12`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetSide {
    Left,
    #[default]
    Right,
}

/// What the Sidebar's narrow-window sheet sets on a [`Sheet`]
/// (`sidebar.tsx`'s own classes on `SheetContent`): its width, its
/// surface and text, no padding, no close button, and a title and
/// description that are read but not seen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SidebarLook {
    width: Rems,
    surface: Hsla,
    text: Hsla,
}

/// A sheet.
#[derive(IntoElement)]
pub struct Sheet {
    id: ElementId,
    side: SheetSide,
    sidebar: Option<SidebarLook>,
    title: SharedString,
    title_font: Option<SharedString>,
    description: Option<SharedString>,
    focus: Option<FocusHandle>,
    close_focus: Option<FocusHandle>,
    on_close: Option<OnClose>,
    children: Vec<AnyElement>,
    scrolls_itself: bool,
    close_target: Option<SharedString>,
    footer: Option<SheetFooter>,
}

/// The reference's `SheetFooter`: the sheet's last row, below its content
/// (`mt-auto flex flex-col gap-2 p-4`), holding the owner's buttons.
#[derive(IntoElement, Default)]
pub struct SheetFooter {
    children: Vec<AnyElement>,
}

impl SheetFooter {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for SheetFooter {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SheetFooter {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .debug_selector(|| "ui-sheet-footer".into())
            .mt_auto()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .children(self.children)
    }
}

impl Sheet {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            side: SheetSide::default(),
            sidebar: None,
            title: title.into(),
            title_font: None,
            description: None,
            focus: None,
            close_focus: None,
            on_close: None,
            children: Vec::new(),
            scrolls_itself: false,
            close_target: None,
            footer: None,
        }
    }

    /// The side of its area the sheet is at, `right` unless given.
    pub fn side(mut self, side: SheetSide) -> Self {
        self.side = side;
        self
    }

    /// The Sidebar's narrow-window sheet: `width` wide on `surface` in
    /// `text`, with no padding and no close button, its title and
    /// description unseen (`w-(--sidebar-width) bg-sidebar p-0
    /// text-sidebar-foreground [&>button]:hidden`, `SheetHeader
    /// className="sr-only"`). Its content scrolls itself.
    pub(crate) fn sidebar(mut self, width: Rems, surface: Hsla, text: Hsla) -> Self {
        self.sidebar = Some(SidebarLook { width, surface, text });
        self.scrolls_itself = true;
        self
    }

    /// The sheet's footer, below its content.
    pub fn footer(mut self, footer: SheetFooter) -> Self {
        self.footer = Some(footer);
        self
    }

    /// Records the close button as a hit target under `name`
    /// (`primitives::hit_targets`, test instrumentation: nothing drawn
    /// changes). Without it, nothing is.
    pub fn close_hit_target(mut self, name: impl Into<SharedString>) -> Self {
        self.close_target = Some(name.into());
        self
    }

    /// The family the title is drawn in: the owner's monospace one, for a
    /// path or a command (the reference's `font-mono` title). Without it,
    /// the family around the sheet.
    pub fn title_font(mut self, family: impl Into<SharedString>) -> Self {
        self.title_font = Some(family.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The panel's focus handle, which the owner focuses on opening.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// The close button's focus handle, one of the owner's stops.
    pub fn close_focus(mut self, handle: &FocusHandle) -> Self {
        self.close_focus = Some(handle.clone());
        self
    }

    /// The owner's content fills the body and scrolls itself, the body
    /// not: a `MessageScroller` holding the content, which brings its own
    /// scrollbar and keeps its end in view (OpenSpec change
    /// `agents-ui-reference-gaps`, decision 5).
    pub fn scrolls_itself(mut self) -> Self {
        self.scrolls_itself = true;
        self
    }

    /// Called on escape, a press on the close button or on the overlay.
    pub fn on_close(mut self, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }
}

impl ParentElement for Sheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Sheet {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let sidebar = self.sidebar;
        // Radix's sheet is a dialog, named by its title.
        let semantics = dialog_semantics(&self.title, self.description.as_ref());
        let (on_overlay, on_escape, on_button) = (self.on_close.clone(), self.on_close.clone(), self.on_close);
        let close = Button::icon_only("ui-sheet-close", Icon::X, CLOSE_SHEET)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSm)
            .when_some(self.close_focus.as_ref(), |button, handle| button.focus(handle))
            .when_some(on_button, |button, on_close| button.on_click(move |_, window, cx| on_close(window, cx)));
        let header = div()
            .flex()
            .flex_col()
            .gap(rems(0.375))
            .p_4()
            .pr(rems(3.))
            .child(
                div()
                    .debug_selector(|| "ui-sheet-title".into())
                    .font_weight(FontWeight::MEDIUM)
                    .when_some(self.title_font, |d, family| d.font_family(family))
                    .text_color(t.popover_foreground)
                    .child(self.title),
            )
            .children(self.description.map(|description| {
                div()
                    .debug_selector(|| "ui-sheet-description".into())
                    .text_color(t.muted_foreground)
                    .child(description)
            }));
        let pressed = self.focus.clone();
        let panel = div()
            .id(self.id)
            .semantics(&semantics)
            .debug_selector(|| "ui-sheet".into())
            .key_context(SHEET_CONTEXT)
            .when_some(self.focus.as_ref(), |d, handle| d.track_focus(handle))
            .on_action(move |_: &Dismiss, window, cx| {
                if let Some(on_close) = &on_escape {
                    on_close(window, cx);
                }
            })
            // A press in the panel stays in it: it neither closes the sheet
            // nor reaches what the overlay covers. One no control took
            // focuses the panel (Radix's content is focusable), here since
            // stopping it also keeps it from the panel's tracked focus:
            // focus may be elsewhere in the window while the sheet is open.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if let Some(panel) = &pressed
                    && !window.default_prevented()
                {
                    focus_from_pointer(panel, window, cx);
                }
                cx.stop_propagation();
            })
            .absolute()
            .top_0()
            .h_full()
            .map(|d| match sidebar {
                Some(look) => d.w(look.width),
                None => d.w(relative(0.75)).max_w(rems(24.)),
            })
            // `side-left:border-r`, `side-right:border-l`.
            .map(|d| match self.side {
                SheetSide::Left => d.left_0().border_r_1(),
                SheetSide::Right => d.right_0().border_l_1(),
            })
            .flex()
            .flex_col()
            .gap_4()
            .bg(sidebar.map_or(t.popover, |look| look.surface))
            .border_color(t.border)
            .shadow_lg()
            .text_size(rems(0.875))
            .text_color(sidebar.map_or(t.popover_foreground, |look| look.text))
            .when(sidebar.is_none(), |d| d.child(header))
            .child(
                div()
                    .id("ui-sheet-content")
                    .debug_selector(|| "ui-sheet-content".into())
                    .flex_1()
                    .min_h_0()
                    .map(|d| if self.scrolls_itself { d.flex().flex_col() } else { d.overflow_y_scroll() })
                    .when(sidebar.is_none(), |d| d.px_4().when(self.footer.is_none(), |d| d.pb_4()))
                    .children(self.children),
            )
            .children(self.footer)
            .when(sidebar.is_none(), |d| {
                d.child(
                    div()
                        .debug_selector(|| "ui-sheet-close".into())
                        .absolute()
                        .top_3()
                        .right_3()
                        .child(close)
                        .maybe_hit_target(self.close_target),
                )
            });
        div()
            .debug_selector(|| "ui-sheet-overlay".into())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(hsla(0., 0., 0., 0.1))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if let Some(on_close) = &on_overlay {
                    on_close(window, cx);
                }
            })
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Context, FocusHandle, Modifiers, Render, point, px};

    use super::*;
    use crate::test_support;

    struct Host {
        open: bool,
        footer: bool,
        side: SheetSide,
        panel: FocusHandle,
        close: FocusHandle,
        closed: Rc<Cell<u32>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let closed = self.closed.clone();
            let footer = self.footer;
            let side = self.side;
            div().relative().w(px(800.)).h(px(400.)).when(self.open, |d| {
                d.child(
                    Sheet::new("sheet", "cargo test")
                        .side(side)
                        .description("3 bytes")
                        .focus(&self.panel)
                        .close_focus(&self.close)
                        .on_close(move |_, _| closed.set(closed.get() + 1))
                        .child(div().debug_selector(|| "body".into()).child("ok"))
                        .when(footer, |sheet| {
                            sheet.footer(
                                SheetFooter::new().child(
                                    div().debug_selector(|| "stop".into()).child(
                                        Button::new("stop", "Stop").variant(ButtonVariant::Outline).size(ButtonSize::Sm),
                                    ),
                                ),
                            )
                        }),
                )
            })
        }
    }

    fn host(cx: &mut gpui::TestAppContext) -> (gpui::Entity<Host>, &mut gpui::VisualTestContext, Rc<Cell<u32>>) {
        host_with(cx, false)
    }

    fn host_with(
        cx: &mut gpui::TestAppContext,
        footer: bool,
    ) -> (gpui::Entity<Host>, &mut gpui::VisualTestContext, Rc<Cell<u32>>) {
        host_on(cx, footer, SheetSide::Right)
    }

    fn host_on(
        cx: &mut gpui::TestAppContext,
        footer: bool,
        side: SheetSide,
    ) -> (gpui::Entity<Host>, &mut gpui::VisualTestContext, Rc<Cell<u32>>) {
        let closed = Rc::new(Cell::new(0));
        let shared = closed.clone();
        let (host, vcx) = cx.add_window_view(move |_, cx| Host {
            open: true,
            footer,
            side,
            panel: cx.focus_handle(),
            close: cx.focus_handle(),
            closed: shared,
        });
        (host, vcx, closed)
    }

    /// The reference's `SheetFooter` (OpenSpec change
    /// `agents-air-background-work`, task 6.1): at the panel's bottom,
    /// below the content, inset by its `p-4`.
    #[test]
    fn a_footer_is_the_sheets_last_row() {
        let mut app = test_support::app();
        let (_, cx, _) = host_with(&mut app, true);
        cx.run_until_parked();
        let (sheet, body, footer, stop) = (
            cx.debug_bounds("ui-sheet").expect("drawn"),
            cx.debug_bounds("body").expect("drawn"),
            cx.debug_bounds("ui-sheet-footer").expect("drawn"),
            cx.debug_bounds("stop").expect("drawn"),
        );
        assert!(body.bottom() <= footer.top(), "below the content");
        assert_eq!(footer.bottom(), sheet.bottom(), "the panel's last row");
        assert_eq!(stop.bottom() + px(16.), footer.bottom(), "p-4");
        assert_eq!(stop.left() - px(16.), footer.left(), "p-4");
        let (_, cx, _) = host(&mut app);
        cx.run_until_parked();
        assert!(cx.debug_bounds("ui-sheet-footer").is_none(), "none unless given");
    }

    /// The spec's "Sheets": at the end side, as tall as its area, three
    /// quarters of it up to 24rem; the title above the description above
    /// the content.
    #[test]
    fn a_sheet_is_at_the_end_side_as_tall_as_its_area() {
        let mut app = test_support::app();
        let (_, cx, _) = host(&mut app);
        cx.run_until_parked();
        let sheet = cx.debug_bounds("ui-sheet").expect("drawn");
        assert_eq!((sheet.right(), sheet.top(), sheet.size.height), (px(800.), px(0.), px(400.)));
        assert_eq!(sheet.size.width, px(24. * 16.), "max-w-sm");
        let (title, description, body) = (
            cx.debug_bounds("ui-sheet-title").expect("drawn"),
            cx.debug_bounds("ui-sheet-description").expect("drawn"),
            cx.debug_bounds("body").expect("drawn"),
        );
        assert!(title.bottom() <= description.top() && description.bottom() <= body.top());
    }

    /// A press in the panel that no control takes focuses the panel when
    /// focus was elsewhere (another part of the window), so the keys after
    /// it are the sheet's; it closes nothing.
    #[test]
    fn a_press_in_the_panel_takes_focus_from_elsewhere() {
        let mut app = test_support::app();
        let (host, cx, closed) = host(&mut app);
        let panel = cx.update(|window, cx| {
            window.blur(cx);
            host.read(cx).panel.clone()
        });
        cx.run_until_parked();
        assert!(!cx.update(|window, _| panel.is_focused(window)));
        let body = cx.debug_bounds("body").expect("drawn");
        cx.simulate_click(body.center(), Modifiers::none());
        assert!(cx.update(|window, _| panel.is_focused(window)), "the press focused the panel");
        assert_eq!(closed.get(), 0);
    }

    /// The spec's "A sheet at the start side": on the left, the panel is at
    /// its area's left edge with its border on its right, and escape still
    /// asks the owner to close it.
    #[test]
    fn a_left_sheet_is_at_the_start_side_and_escape_closes_it() {
        let mut app = test_support::app();
        let (left, cx, closed) = host_on(&mut app, false, SheetSide::Left);
        let panel = cx.update(|_, cx| left.read(cx).panel.clone());
        cx.update(|window, cx| window.focus(&panel, cx));
        cx.run_until_parked();
        let sheet = cx.debug_bounds("ui-sheet").expect("drawn");
        assert_eq!((sheet.left(), sheet.top(), sheet.size.height), (px(0.), px(0.), px(400.)));
        assert_eq!(sheet.size.width, px(24. * 16.), "as wide as on the right");
        cx.simulate_keystrokes("escape");
        assert_eq!(closed.get(), 1);
        // The right one is still at the right edge.
        let (_, cx, _) = host(&mut app);
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("ui-sheet").expect("drawn").right(), px(800.));
    }

    /// The Sidebar's sheet: its own width, no title, description or close
    /// button drawn, but still the dialog the owner names.
    #[test]
    fn the_sidebars_sheet_draws_no_header_and_no_close_button() {
        struct Sidebar;
        impl Render for Sidebar {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let t = cx.ui_theme();
                div().relative().w(px(800.)).h(px(400.)).child(
                    Sheet::new("sheet", "Sidebar")
                        .description("Displays the mobile sidebar.")
                        .side(SheetSide::Left)
                        .sidebar(rems(18.), t.sidebar, t.sidebar_foreground)
                        .child(div().debug_selector(|| "body".into()).size_full().child("menu")),
                )
            }
        }
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Sidebar);
        cx.run_until_parked();
        let sheet = cx.debug_bounds("ui-sheet").expect("drawn");
        assert_eq!((sheet.left(), sheet.size.width), (px(0.), px(18. * 16.)));
        for gone in ["ui-sheet-title", "ui-sheet-description", "ui-sheet-close"] {
            assert!(cx.debug_bounds(gone).is_none(), "{gone}");
        }
        let body = cx.debug_bounds("body").expect("drawn");
        assert_eq!((body.left(), body.top()), (sheet.left(), sheet.top()), "no padding");
    }

    /// The spec's "Escape closes": escape in the panel, the close button and
    /// a press on the overlay each ask the owner; a press in the panel
    /// doesn't.
    #[test]
    fn escape_the_close_button_and_the_overlay_ask_the_owner() {
        let mut app = test_support::app();
        app.update(|cx| cx.bind_keys(crate::actions::default_bindings()));
        let (host, cx, closed) = host(&mut app);
        let panel = cx.update(|_, cx| host.read(cx).panel.clone());
        cx.update(|window, cx| window.focus(&panel, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        assert_eq!(closed.get(), 1);
        let body = cx.debug_bounds("body").expect("drawn");
        cx.simulate_click(body.center(), Modifiers::none());
        assert_eq!(closed.get(), 1, "a press in the panel");
        let close = cx.debug_bounds("ui-sheet-close").expect("drawn");
        cx.simulate_click(close.center(), Modifiers::none());
        assert_eq!(closed.get(), 2);
        cx.simulate_click(point(px(10.), px(10.)), Modifiers::none());
        assert_eq!(closed.get(), 3, "a press on the overlay");
    }
}
