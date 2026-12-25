//! Follows: https://ui.shadcn.com/docs/components/breadcrumb
//!
//! `Breadcrumb`: shadcn's breadcrumb, the trail of where the person is, a
//! list of items with a `chevron-right` separator between each pair. An
//! item is the current page (the foreground colour, nothing to press), a
//! link to an earlier one (muted, the foreground under the pointer; a press
//! asks the owner and takes no focus, since an app has no `href`), or an
//! ellipsis standing for items left out (`BreadcrumbEllipsis`).
//!
//! The list draws the separators itself, one between each pair, which is
//! what every shadcn example does by hand; its gap is `gap-1.5` at every
//! width, since `sm:gap-2.5` is a viewport breakpoint and a zone isn't a
//! viewport. It wraps as the reference's does. A tooltip goes over a page
//! item with `Breadcrumb::tooltip` (G41), not over the trail.
//!
//! Brindle addition (G26): `Breadcrumb::badge`, a [`Badge`] after an
//! item's text, inside its `BreadcrumbItem`, which shadcn's Breadcrumb has
//! no part for: an agent zone marks the conversation on its trail that
//! waits for an answer with a destructive `waiting` badge (OpenSpec change
//! `agents-air-background-work`, approved 2026-12-13).
//!
//! Brindle addition (G26): `Breadcrumb::after`, any element after an item's
//! text, inside its `BreadcrumbItem` (shadcn's is an `li` holding any
//! children), the slot of `Breadcrumb::badge` widened from a badge by
//! `agents-git-in-breadcrumb`.
//!
//! Brindle addition (G26): `BreadcrumbItem::Slot`, an item with no text of
//! its own, for an element alone. An agent zone puts its git badges in both,
//! after the directory.
//!
//! Brindle addition (G41): `BreadcrumbItem::Menu`, an item that is a
//! [`DropdownMenu`] the owner holds, its trigger a button and a stop of the
//! page; `Breadcrumb::one_line`, the list as one row that never wraps, its
//! text items cut with an ellipsis; and `Breadcrumb::cap`, a text item's
//! greatest width, for an owner that measured the room (OpenSpec change
//! `agents-breadcrumb-menus`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::{Badge, DropdownMenu};
use crate::components::{TooltipFor as _, accepts_click};
use crate::icon::{Icon, IconElement};
use crate::theme::{ActiveFont, ActiveTheme};

type OnPress = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// One item of a trail.
#[derive(Clone)]
pub enum BreadcrumbItem {
    /// The current page (`BreadcrumbPage`).
    Page(SharedString),
    /// An earlier page (`BreadcrumbLink`): its text and what a press asks.
    Link(SharedString, OnPress),
    /// Items left out (`BreadcrumbEllipsis`).
    Ellipsis,
    /// Brindle addition (G41): a dropdown the owner holds, as an item.
    Menu(Entity<DropdownMenu>),
    /// Brindle addition (G26): an item with no content of its own, holding
    /// only what [`Breadcrumb::after`] gives it.
    Slot,
}

impl BreadcrumbItem {
    pub fn page(text: impl Into<SharedString>) -> Self {
        Self::Page(text.into())
    }

    pub fn link(text: impl Into<SharedString>, on_press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self::Link(text.into(), Rc::new(on_press))
    }
}

/// A trail of items, the separators between them drawn by the list.
#[derive(IntoElement)]
pub struct Breadcrumb {
    id: ElementId,
    items: Vec<BreadcrumbItem>,
    /// The badges after items' texts (G26), by the item's place in
    /// `items`.
    badges: Vec<(usize, Badge)>,
    /// The owner's elements after items' texts (G26), by the item's place.
    after: Vec<(usize, AnyElement)>,
    /// The list as one row that never wraps (G41).
    one_line: bool,
    /// A text item's greatest width (G41), by the item's place.
    caps: Vec<(usize, Pixels)>,
    /// A tooltip over a text item (G41), by the item's place.
    tooltips: Vec<(usize, SharedString)>,
}

/// The space the list puts between two items: the gap, the separator's
/// chevron and the gap (the list's `gap-1.5` and the chevron's 0.875rem).
/// For an owner fitting items in a row.
pub fn join_width(window: &Window) -> Pixels {
    let rem = window.rem_size();
    rem * 0.375 * 2. + rem * 0.875
}

/// How wide `text` is as a text item of a trail (the list's `text-sm` in the
/// chrome's font). Measured with the text system: for `prepaint`, never
/// `render`.
pub fn text_width(text: impl Into<SharedString>, window: &mut Window, cx: &App) -> Pixels {
    let text: SharedString = text.into();
    let run = gpui::TextRun {
        len: text.len(),
        font: gpui::font(cx.ui_font()),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let size = rems(0.875).to_pixels(window.rem_size());
    window.text_system().shape_line(text, size, &[run], None).width
}

impl Breadcrumb {
    /// A trail of `items`; `id` gives it its node, so it is unique among
    /// its siblings.
    pub fn new(id: impl Into<ElementId>, items: impl IntoIterator<Item = BreadcrumbItem>) -> Self {
        Self {
            id: id.into(),
            items: items.into_iter().collect(),
            badges: Vec::new(),
            after: Vec::new(),
            one_line: false,
            caps: Vec::new(),
            tooltips: Vec::new(),
        }
    }

    /// Brindle addition (G41): a tooltip reading `text` over the page item
    /// at `item` alone, not over the trail (its menu buttons have their
    /// own meaning). An agent zone gives its directory's full path.
    pub fn tooltip(mut self, item: usize, text: impl Into<SharedString>) -> Self {
        self.tooltips.push((item, text.into()));
        self
    }

    /// Brindle addition (G41): the list as one row that never wraps; a
    /// text item that doesn't fit is cut with an ellipsis.
    pub fn one_line(mut self) -> Self {
        self.one_line = true;
        self
    }

    /// Brindle addition (G41): the item at `item` is at most `width` wide
    /// (a text item, cut with an ellipsis).
    pub fn cap(mut self, item: usize, width: Pixels) -> Self {
        self.caps.push((item, width));
        self
    }

    /// Brindle addition (G26): `element` after the text of the item at
    /// `item`, inside it, a gap from the text as a badge is (after the
    /// item's `badge`, if it has one).
    pub fn after(mut self, item: usize, element: impl IntoElement) -> Self {
        self.after.push((item, element.into_any_element()));
        self
    }

    /// Brindle addition (G26): `badge` after the text of the item at
    /// `item` in the trail's items.
    pub fn badge(mut self, item: usize, badge: Badge) -> Self {
        self.badges.push((item, badge));
        self
    }
}

/// shadcn's `<nav aria-label="breadcrumb">`.
pub const BREADCRUMB: &str = "breadcrumb";

/// The trail's node: a navigation named `breadcrumb`.
pub fn breadcrumb_semantics() -> Semantics {
    Semantics::new(Role::Navigation).name(BREADCRUMB)
}

/// An earlier page's node: a link named by its text.
pub fn breadcrumb_link_semantics(text: &SharedString) -> Semantics {
    Semantics::new(Role::Link).name(text.clone())
}

impl RenderOnce for Breadcrumb {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let (muted, foreground) = (t.muted_foreground, t.foreground);
        let mut children = Vec::with_capacity(self.items.len() * 2);
        let mut badges = self.badges;
        let mut after = self.after;
        for (ix, item) in self.items.into_iter().enumerate() {
            let badge = badges.iter().position(|(at, _)| *at == ix).map(|at| badges.swap_remove(at).1);
            if ix > 0 {
                let selector = format!("breadcrumb-separator-{}", ix - 1);
                children.push(
                    div()
                        .debug_selector(move || selector.clone())
                        .flex()
                        .items_center()
                        .child(IconElement::new(Icon::ChevronRight).size(rems(0.875)))
                        .into_any_element(),
                );
            }
            let selector = format!("breadcrumb-item-{ix}");
            // `inline-flex items-center gap-1.5`.
            let cell = div().debug_selector(move || selector.clone()).flex().items_center().gap_1p5().min_w_0();
            let cap = self.caps.iter().find(|(at, _)| *at == ix).map(|(_, width)| *width);
            let content: Option<AnyElement> = match item {
                // An item's text is one line with an ellipsis, not shadcn's
                // `wrap-break-word` (user, 2026-12-09): GPUI keeps one text
                // layout per element, and wrapping `min-w-0` text measured
                // at no width in some hosts keeps those lines, a letter a
                // line in a right-sized box. Unwrapped text has one layout.
                BreadcrumbItem::Page(text) => {
                    let page = div()
                        .min_w_0()
                        .truncate()
                        .when_some(cap, |d, width| d.max_w(width))
                        .text_color(foreground)
                        .child(text);
                    match self.tooltips.iter().find(|(at, _)| *at == ix) {
                        Some((_, tip)) => Some(page.id(("breadcrumb-page", ix)).tooltip_for(tip.clone(), None).into_any_element()),
                        None => Some(page.into_any_element()),
                    }
                }
                BreadcrumbItem::Menu(menu) => Some(div().flex_none().child(menu).into_any_element()),
                BreadcrumbItem::Slot => None,
                BreadcrumbItem::Link(text, on_press) => Some(div()
                    .id(("breadcrumb-link", ix))
                    .semantics(&breadcrumb_link_semantics(&text))
                    .min_w_0()
                    .truncate()
                    .when_some(cap, |d, width| d.max_w(width))
                    .cursor_pointer()
                    .hover(move |s| s.text_color(foreground))
                    // A press asks the owner and takes no focus.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |event, window, cx| {
                        if accepts_click(event) {
                            on_press(window, cx);
                        }
                    })
                    .child(text)
                    .into_any_element()),
                BreadcrumbItem::Ellipsis => Some(
                    div()
                        .size(rems(1.25))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(IconElement::new(Icon::Ellipsis).size(rems(1.)))
                        .into_any_element(),
                ),
            };
            let trailing = after.iter().position(|(at, _)| *at == ix).map(|at| after.swap_remove(at).1);
            let badge = badge.map(|badge| {
                let selector = format!("breadcrumb-badge-{ix}");
                div().debug_selector(move || selector.clone()).flex().flex_none().child(badge)
            });
            children.push(cell.children(content).children(badge).children(trailing).into_any_element());
        }
        // `Breadcrumb` is a `nav`, a block around the list: GPUI's flex
        // column sizes a flex-wrap row of `min-w-0` items placed straight in
        // it at their min-content, squeezing every item to a letter a line.
        // `BreadcrumbList`: `flex flex-wrap items-center gap-1.5 text-sm
        // text-muted-foreground`, whole items wrapping onto lines.
        let list = div()
            .flex()
            .when(!self.one_line, |d| d.flex_wrap())
            .when(self.one_line, |d| d.flex_nowrap().overflow_hidden())
            .items_center()
            .gap_1p5()
            .min_w_0()
            .text_size(rems(0.875))
            .text_color(muted)
            .children(children);
        div()
            .id(self.id)
            .semantics(&breadcrumb_semantics())
            .debug_selector(|| "breadcrumb".into())
            .min_w_0()
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Context, FocusHandle, Modifiers, Render, px};

    use super::*;
    use crate::test_support;

    struct Host {
        root: FocusHandle,
        elsewhere: FocusHandle,
        items: fn(Rc<Cell<u32>>) -> Vec<BreadcrumbItem>,
        pressed: Rc<Cell<u32>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            // The root tracks focus, as an app's view does: a press nothing
            // prevents would focus it.
            div()
                .track_focus(&self.root)
                .w(px(400.))
                .flex()
                .flex_col()
                .child(div().track_focus(&self.elsewhere).h(px(20.)))
                .child(Breadcrumb::new("trail", (self.items)(self.pressed.clone())))
        }
    }

    fn host(items: fn(Rc<Cell<u32>>) -> Vec<BreadcrumbItem>, pressed: Rc<Cell<u32>>) -> impl FnOnce(&mut Window, &mut Context<Host>) -> Host {
        move |_, cx| Host { root: cx.focus_handle(), elsewhere: cx.focus_handle(), items, pressed }
    }

    /// A trail of the current page alone draws one item and no separator.
    #[test]
    fn a_page_alone_has_no_separator() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(host(|_| vec![BreadcrumbItem::page("~/src/api")], Rc::default()));
        cx.run_until_parked();
        assert!(cx.debug_bounds("breadcrumb-item-0").is_some(), "the page");
        assert!(cx.debug_bounds("breadcrumb-item-1").is_none(), "one item");
        assert!(cx.debug_bounds("breadcrumb-separator-0").is_none(), "no separator");
    }

    /// Three items draw two separators, each between its pair, and a link's
    /// press asks the owner and leaves focus where it was.
    #[test]
    fn separators_go_between_items_and_a_link_asks_without_focus() {
        let mut app = test_support::app();
        let pressed = Rc::new(Cell::new(0));
        let items = |pressed: Rc<Cell<u32>>| {
            vec![
                BreadcrumbItem::link("~/src/api", move |_, _| pressed.set(pressed.get() + 1)),
                BreadcrumbItem::Ellipsis,
                BreadcrumbItem::page("code-reviewer"),
            ]
        };
        let (view, cx) = app.add_window_view(host(items, pressed.clone()));
        let elsewhere = cx.update(|_, cx| view.read(cx).elsewhere.clone());
        cx.update(|window, cx| window.focus(&elsewhere, cx));
        cx.run_until_parked();
        let bounds = |cx: &mut gpui::VisualTestContext, name: &'static str| cx.debug_bounds(name).unwrap_or_else(|| panic!("{name}"));
        let (first, second, third) =
            (bounds(cx, "breadcrumb-item-0"), bounds(cx, "breadcrumb-item-1"), bounds(cx, "breadcrumb-item-2"));
        let (a, b) = (bounds(cx, "breadcrumb-separator-0"), bounds(cx, "breadcrumb-separator-1"));
        assert!(cx.debug_bounds("breadcrumb-separator-2").is_none(), "two separators");
        assert!(first.right() <= a.left() && a.right() <= second.left(), "{first:?} {a:?} {second:?}");
        assert!(second.right() <= b.left() && b.right() <= third.left(), "{second:?} {b:?} {third:?}");
        cx.simulate_click(first.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(pressed.get(), 1);
        assert!(cx.update(|window, _| elsewhere.is_focused(window)), "the press moved focus");
    }

    struct Followed {
        slot: bool,
    }

    impl Render for Followed {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let first = if self.slot { BreadcrumbItem::Slot } else { BreadcrumbItem::page("~/src/api") };
            let row = div().debug_selector(|| "after".into()).w(px(50.)).h(px(16.));
            div().w(px(400.)).child(Breadcrumb::new("trail", [first, BreadcrumbItem::page("Main conversation")]).after(0, row))
        }
    }

    /// An element given with `after` sits after its item's text, inside the
    /// item and before the next separator, a gap from the text.
    #[test]
    fn an_element_follows_its_items_text() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Followed { slot: false });
        cx.run_until_parked();
        let bounds = |cx: &mut gpui::VisualTestContext, name: &'static str| cx.debug_bounds(name).unwrap_or_else(|| panic!("{name}"));
        let (item, after, separator) = (bounds(cx, "breadcrumb-item-0"), bounds(cx, "after"), bounds(cx, "breadcrumb-separator-0"));
        assert!(item.left() < after.left() && after.right() <= item.right(), "{item:?} {after:?}");
        assert!(after.right() <= separator.left(), "{after:?} {separator:?}");
        assert!(after.left() - item.left() > px(30.), "after the text: {item:?} {after:?}");
    }

    /// A slot holds only its element: no text, so no gap before it, and the
    /// item is as wide as the element.
    #[test]
    fn a_slot_holds_only_its_element() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Followed { slot: true });
        cx.run_until_parked();
        let item = cx.debug_bounds("breadcrumb-item-0").expect("the slot");
        let after = cx.debug_bounds("after").expect("the element");
        assert_eq!((item.left(), item.size.width), (after.left(), after.size.width), "{item:?} {after:?}");
        assert!(cx.debug_bounds("breadcrumb-separator-0").is_some(), "a separator follows the slot");
    }

    struct Badged;

    impl Render for Badged {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let items = [BreadcrumbItem::link("api", |_, _| {}), BreadcrumbItem::link("explore", |_, _| {}), BreadcrumbItem::page("tally")];
            div().w(px(400.)).child(Breadcrumb::new("trail", items).badge(1, Badge::destructive("waiting")))
        }
    }

    /// G26 (OpenSpec change `agents-air-background-work`): a badge sits
    /// after its item's text, inside the item, before the next separator;
    /// the other items have none.
    #[test]
    fn a_badge_follows_its_items_text() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Badged);
        cx.run_until_parked();
        let bounds = |cx: &mut gpui::VisualTestContext, name: &'static str| cx.debug_bounds(name).unwrap_or_else(|| panic!("{name}"));
        let (item, badge, separator) =
            (bounds(cx, "breadcrumb-item-1"), bounds(cx, "breadcrumb-badge-1"), bounds(cx, "breadcrumb-separator-1"));
        assert!(item.left() < badge.left() && badge.right() <= item.right(), "{item:?} {badge:?}");
        assert!(badge.right() <= separator.left());
        assert!(cx.debug_bounds("breadcrumb-badge-0").is_none() && cx.debug_bounds("breadcrumb-badge-2").is_none());
    }
}
