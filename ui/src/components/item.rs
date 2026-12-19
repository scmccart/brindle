//! Follows: https://ui.shadcn.com/docs/components/item
//!
//! `Item`: shadcn's item, one row of optional media, a title, an optional
//! description and optional actions, in a variant and a size.
//!
//! The variants are `Default` (no border or fill), `Outline` (a rounded
//! border in the border colour) and `Muted` (the muted colour at half
//! strength); the sizes `Default` (`p-4 gap-4`), `Sm` (`py-3 px-4 gap-2.5`)
//! and `Xs` (`py-2 px-3 gap-2`, the queue row's). The media is an icon in a
//! small bordered square on the muted colour (`ItemMedia variant=icon`).
//! The title is `text-sm font-medium`, the description muted `text-sm`
//! under it, wrapping; the owner's children go under them in the content
//! (a detail, say). The actions sit at the row's end, or, given
//! [`Item::footer`], in a footer under the content (`ItemFooter`). The
//! actions are the owner's buttons, each a keyboard stop as the owner
//! makes it; the item itself takes no focus.
//!
//! `ItemGroup`: shadcn's item group, a column of items with the gap its
//! items' size gives (`gap-4`, `gap-2.5` for `sm`, `gap-2` for `xs`).
//!
//! Accessibility: no role (shadcn's Item is a `div`); an owner that makes
//! it an alert or a group says so on its own element (a confirmation).
//!
//! What an item is, and what a group is, is one closed enum each
//! ([`ItemRole`], [`GroupRole`]), so an item can't be an option and a
//! button at once, nor a group a listbox and a list (`types R1`). Both are
//! `Plain` unless the owner sets a role with one of the builders below.
//!
//! Brindle addition (G34): `ItemGroup::listbox`, a group that is a listbox of the owner's name, its items options (`GroupRole::ListBox`).
//! Brindle addition (G34): `Item::option`, an item that is an option of such a group: its node, its place in the set, its selected state and a spoken description (`ItemRole::Option`).
//! Brindle addition (G32): `Item::button`, an item that is one focusable button: the owner's focus handle, a press on enter, space and a primary click, a button node named by the owner (`ItemRole::Button`).
//! Brindle addition (G32): `ItemGroup::list`, a group that is a list, each of its items a list item (`GroupRole::List`).
//!
//! The owner of a listbox draws the selected option in the `Muted` variant
//! and moves the selection with its own keys; the items take no focus. A
//! button item is a keyboard stop of the owner's, as `Button`s are.

use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, MouseButton, Orientation, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics, SetPosition};
use crate::components::{ACTIVATION_KEYS, ClickHandler, FocusRing as _, activates};
use crate::icon::{Icon, IconElement};
use crate::primitives::focus_visible::{focus_from_pointer, modality, shows_ring};
use crate::theme::ActiveTheme;

/// An item's variant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemVariant {
    #[default]
    Default,
    Outline,
    Muted,
}

/// An item's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemSize {
    #[default]
    Default,
    Sm,
    Xs,
}

/// An item's media: an icon in its square, the owner's colour or the
/// foreground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemMedia {
    pub icon: Icon,
    pub color: Option<Hsla>,
}

/// An item as an option of a listbox ([`ItemGroup::listbox`], Brindle
/// addition G34): the element id its node keeps across frames, whether it
/// is the selected option, its place among the `count` options at the
/// 0-based `ix`, and what a screen reader says after its name, when that
/// isn't the item's description (a badge's words, say).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemOption {
    id: ElementId,
    selected: bool,
    ix: usize,
    count: usize,
    spoken: Option<SharedString>,
}

impl ItemOption {
    pub fn new(id: impl Into<ElementId>, selected: bool, ix: usize, count: usize) -> Self {
        Self { id: id.into(), selected, ix, count, spoken: None }
    }

    /// What is said after the name, in place of the item's description.
    pub fn spoken(mut self, description: impl Into<SharedString>) -> Self {
        self.spoken = Some(description.into());
        self
    }
}

/// The node of an item that is an option: named by its title, described
/// by `spoken` or else its description, selected as the owner says, at its
/// place of `count`.
pub fn item_option_semantics(
    title: Option<&SharedString>,
    description: Option<&SharedString>,
    option: &ItemOption,
) -> Semantics {
    Semantics::new(Role::ListBoxOption)
        .maybe_name(title.cloned())
        .maybe_description(option.spoken.clone().or_else(|| description.cloned()))
        .selected(option.selected)
        .set(SetPosition::of_index(option.ix, option.count))
}

/// The node of a listbox group, named by the owner, its options in a
/// column.
pub fn item_listbox_semantics(name: &SharedString) -> Semantics {
    Semantics::new(Role::ListBox).name(name.clone()).orientation(Orientation::Vertical)
}

/// An item as one focusable button (Brindle addition G32): the element id
/// its node keeps across frames, the name a screen reader says (the item's
/// own text isn't read for it), the owner's focus handle, and what a press
/// runs: a primary click, or enter or space while the item has focus.
pub struct ItemButton {
    id: ElementId,
    name: SharedString,
    focus: FocusHandle,
    on_click: ClickHandler,
}

impl ItemButton {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        focus: &FocusHandle,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), name: name.into(), focus: focus.clone(), on_click: Box::new(on_click) }
    }
}

/// The node of an item that is a button: shadcn's Item rendered as a link
/// (`asChild`) is an interactive element, so a button named by the owner.
pub fn item_button_semantics(name: &SharedString) -> Semantics {
    Semantics::new(Role::Button).name(name.clone())
}

/// The node of an item of a list group: a list item at its place of
/// `count`.
pub fn list_item_semantics(ix: usize, count: usize) -> Semantics {
    Semantics::new(Role::ListItem).set(SetPosition::of_index(ix, count))
}

/// The node of a list group: a vertical list.
pub fn item_list_semantics() -> Semantics {
    Semantics::new(Role::List).orientation(Orientation::Vertical)
}

/// What an item is to assistive technology and the keyboard: one of these,
/// never two.
pub enum ItemRole {
    /// shadcn's `div`: no role, no focus.
    Plain,
    /// An option of a [`GroupRole::ListBox`] group (G34).
    Option(ItemOption),
    /// One focusable button (G32).
    Button(ItemButton),
}

/// What a group of items is to assistive technology.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupRole {
    /// shadcn's `div`: no role.
    Plain,
    /// A listbox named by the owner, its items options (G34).
    ListBox(SharedString),
    /// A list, its items list items (G32).
    List,
}

#[derive(IntoElement)]
pub struct Item {
    variant: ItemVariant,
    size: ItemSize,
    media: Option<ItemMedia>,
    title: Option<SharedString>,
    description: Option<SharedString>,
    background: Option<Hsla>,
    border: Option<Hsla>,
    children: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    footer: bool,
    selector: Option<&'static str>,
    role: ItemRole,
}

impl Item {
    pub fn new() -> Self {
        Self {
            variant: ItemVariant::Default,
            size: ItemSize::Default,
            media: None,
            title: None,
            description: None,
            background: None,
            border: None,
            children: Vec::new(),
            actions: Vec::new(),
            footer: false,
            selector: None,
            role: ItemRole::Plain,
        }
    }

    /// Makes the item an option of an [`ItemGroup::listbox`] (Brindle
    /// addition G34), in place of any role it had.
    pub fn option(mut self, option: ItemOption) -> Self {
        self.role = ItemRole::Option(option);
        self
    }

    /// Makes the item one focusable button (Brindle addition G32), in
    /// place of any role it had.
    pub fn button(mut self, button: ItemButton) -> Self {
        self.role = ItemRole::Button(button);
        self
    }

    pub fn variant(mut self, variant: ItemVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ItemSize) -> Self {
        self.size = size;
        self
    }

    pub fn media(mut self, icon: Icon, color: Option<Hsla>) -> Self {
        self.media = Some(ItemMedia { icon, color });
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The surface and border a component built on it draws (a
    /// confirmation's destructive tone), over the variant's.
    pub(crate) fn surface(mut self, background: Option<Hsla>, border: Option<Hsla>) -> Self {
        self.background = background;
        self.border = border;
        self
    }

    /// An action, at the row's end or in the footer.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// Puts the actions in a footer under the content (`ItemFooter`).
    pub fn footer(mut self, footer: bool) -> Self {
        self.footer = footer;
        self
    }

    /// The debug selector the item's frame is found by in tests.
    pub fn debug_selector(mut self, selector: &'static str) -> Self {
        self.selector = Some(selector);
        self
    }
}

impl Default for Item {
    fn default() -> Self {
        Self::new()
    }
}

impl ParentElement for Item {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// What an item's frame is given, once its role and its text are known.
enum Applied {
    Plain,
    Option(ElementId, Semantics),
    Button(ItemButton),
}

impl RenderOnce for Item {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let applied = match self.role {
            ItemRole::Plain => Applied::Plain,
            ItemRole::Option(option) => Applied::Option(
                option.id.clone(),
                item_option_semantics(self.title.as_ref(), self.description.as_ref(), &option),
            ),
            ItemRole::Button(button) => Applied::Button(button),
        };
        let media = self.media.map(|media| {
            // size-8 border rounded-sm bg-muted, the icon size-4.
            div()
                .debug_selector(|| "item-media".into())
                .flex_none()
                .size(rems(2.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(t.radius_sm())
                .border_1()
                .border_color(t.border)
                .bg(t.muted)
                .child(IconElement::new(media.icon).size(rems(1.)).color(media.color.unwrap_or(t.foreground)))
        });
        let title = self.title.map(|title| {
            div()
                .debug_selector(|| "item-title".into())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.foreground)
                .whitespace_normal()
                .child(title)
        });
        let description = self.description.map(|description| {
            div()
                .debug_selector(|| "item-description".into())
                .text_color(t.muted_foreground)
                .whitespace_normal()
                .child(description)
        });
        let content = div()
            .debug_selector(|| "item-content".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_1()
            .children(title)
            .children(description)
            .children(self.children);
        let actions = (!self.actions.is_empty()).then(|| {
            div()
                .debug_selector(|| "item-actions".into())
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children(self.actions)
        });
        let (inline, below) = if self.footer { (None, actions) } else { (actions, None) };
        let (background, border) = match self.variant {
            ItemVariant::Default => (None, None),
            ItemVariant::Outline => (None, Some(t.border)),
            ItemVariant::Muted => (Some(t.muted.opacity(0.5)), None),
        };
        let (background, border) = (self.background.or(background), self.border.or(border));
        let selector = self.selector;
        let row = div()
            .flex()
            .w_full()
            .min_w_0()
            .items_center()
            .children(media)
            .child(content)
            .when_some(inline, |d, actions| d.child(actions.justify_end()));
        let row = match self.size {
            ItemSize::Default => row.gap_4(),
            ItemSize::Sm => row.gap_2p5(),
            ItemSize::Xs => row.gap_2(),
        };
        let frame = div()
            .when_some(selector, |d, selector| d.debug_selector(move || selector.into()))
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .rounded(t.radius_md())
            .border_1()
            .border_color(border.unwrap_or(gpui::transparent_black()))
            .when_some(background, |d, background| d.bg(background))
            .text_size(rems(0.875))
            .child(row)
            .when_some(below, |d, actions| d.child(actions.pt_2()));
        let frame = match self.size {
            ItemSize::Default => frame.p_4().gap_4(),
            ItemSize::Sm => frame.py_3().px_4().gap_2p5(),
            ItemSize::Xs => frame.py_2().px_3().gap_2(),
        };
        match applied {
            Applied::Plain => frame.into_any_element(),
            Applied::Option(id, semantics) => frame.id(id).semantics(&semantics).into_any_element(),
            Applied::Button(button) => {
                // A link-like row: the accent on hover (`[a]:hover:bg-accent/50`),
                // the ring when the keyboard focuses it, a press that
                // focuses it as a pointer does, and enter and space as a
                // click.
                let focus = button.focus;
                let focused = focus.is_focused(window);
                let ring_shown = shows_ring(focused, modality(window, cx), false);
                let hover = t.accent.opacity(0.5);
                let frame = frame
                    .id(button.id)
                    .semantics(&item_button_semantics(&button.name))
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .track_focus(&focus)
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| focus_from_pointer(&focus, window, cx));
                activates(frame, &ACTIVATION_KEYS, button.on_click).focus_ring(ring_shown, t.ring, window).into_any_element()
            }
        }
    }
}

/// shadcn's `ItemGroup`: the items in a column, `gap-4`, or the gap of the
/// items' `size` (`has-[[data-size=sm]]:gap-2.5`, `xs`: `gap-2`).
#[derive(IntoElement)]
pub struct ItemGroup {
    id: ElementId,
    size: ItemSize,
    role: GroupRole,
    children: Vec<AnyElement>,
}

impl ItemGroup {
    /// `id` gives the group its node, so it is unique among its siblings.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), size: ItemSize::Default, role: GroupRole::Plain, children: Vec::new() }
    }

    /// The size of the group's items, which gives the gap between them.
    pub fn size(mut self, size: ItemSize) -> Self {
        self.size = size;
        self
    }

    /// Makes the group a listbox named `name` whose items are options
    /// ([`Item::option`]); Brindle addition G34. In place of any role it
    /// had.
    pub fn listbox(mut self, name: impl Into<SharedString>) -> Self {
        self.role = GroupRole::ListBox(name.into());
        self
    }

    /// Makes the group a list, each child a list item (Brindle addition
    /// G32), in place of any role it had.
    pub fn list(mut self) -> Self {
        self.role = GroupRole::List;
        self
    }
}

impl ParentElement for ItemGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ItemGroup {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let group = div().id(self.id.clone()).flex().flex_col().w_full().min_w_0();
        let group = match self.size {
            ItemSize::Default => group.gap_4(),
            ItemSize::Sm => group.gap_2p5(),
            ItemSize::Xs => group.gap_2(),
        };
        match &self.role {
            GroupRole::Plain => group.children(self.children),
            GroupRole::ListBox(name) => group.semantics(&item_listbox_semantics(name)).children(self.children),
            GroupRole::List => {
                // Each child is one list item: a node of its own around it,
                // keyed by its place under the group's id.
                let count = self.children.len();
                let id = Arc::new(self.id);
                let items = self.children.into_iter().enumerate().map(|(ix, child)| {
                    div()
                        .id(ElementId::NamedChild(id.clone(), format!("list-item-{ix}").into()))
                        .semantics(&list_item_semantics(ix, count))
                        .w_full()
                        .min_w_0()
                        .child(child)
                });
                group.semantics(&item_list_semantics()).children(items)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, px};

    use super::*;
    use crate::test_support;

    struct Host(bool);

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(500.)).child(
                Item::new()
                    .variant(ItemVariant::Outline)
                    .size(ItemSize::Sm)
                    .media(Icon::ShieldCheck, None)
                    .title("Run cargo test?")
                    .description("The agent asks to run a command.")
                    .footer(self.0)
                    .debug_selector("item")
                    .action(div().debug_selector(|| "reject".into()).w(px(60.)).h(px(24.)))
                    .action(div().debug_selector(|| "allow".into()).w(px(60.)).h(px(24.))),
            )
        }
    }

    /// The spec's "An outline item": the title and description beside the
    /// media, the actions at the row's end, all inside one frame.
    #[test]
    fn an_outline_item_lays_its_parts_out_in_one_row() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host(false));
        cx.run_until_parked();
        let mut bounds = |name| cx.debug_bounds(name).expect(name);
        let (frame, media, title, description, reject, allow) = (
            bounds("item"),
            bounds("item-media"),
            bounds("item-title"),
            bounds("item-description"),
            bounds("reject"),
            bounds("allow"),
        );
        assert!(media.right() <= title.left() && title.bottom() <= description.top());
        assert!(description.right() <= reject.left() && reject.right() <= allow.left());
        assert!(frame.left() < media.left() && allow.right() < frame.right());
        assert!(frame.top() < media.top() && media.bottom() < frame.bottom());
    }

    /// G34: an option is named by its title, takes its description from the
    /// item unless the owner speaks another, is selected as the owner says
    /// and sits at its place of the count; the group is a named, vertical
    /// listbox.
    #[test]
    fn an_option_reads_its_title_place_and_selection_and_the_group_a_listbox() {
        let (title, description): (SharedString, SharedString) = ("A8".into(), "ssh:A8".into());
        let option = ItemOption::new("o", true, 1, 3);
        let s = item_option_semantics(Some(&title), Some(&description), &option);
        assert_eq!((s.role, s.name.as_deref(), s.state.selected), (Role::ListBoxOption, Some("A8"), Some(true)));
        assert_eq!(s.set, SetPosition::new(2, 3));
        assert_eq!(s.description.as_deref(), Some("ssh:A8"), "the item's description");
        let s = item_option_semantics(Some(&title), Some(&description), &option.clone().spoken("ssh:A8, used by 2 profiles"));
        assert_eq!(s.description.as_deref(), Some("ssh:A8, used by 2 profiles"), "the owner's words");
        let s = item_option_semantics(None, None, &ItemOption::new("o", false, 0, 1));
        assert_eq!((s.name, s.description, s.state.selected), (None, None, Some(false)));
        let group = item_listbox_semantics(&"Remotes".into());
        assert_eq!((group.role, group.name.as_deref(), group.orientation), (Role::ListBox, Some("Remotes"), Some(Orientation::Vertical)));
    }

    struct Group(ItemSize);

    impl Render for Group {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).child(
                ItemGroup::new("group").size(self.0).listbox("Remotes").children(
                    ["a", "b"].map(|name| {
                        div().debug_selector(move || format!("row-{name}")).child(
                            Item::new()
                                .size(self.0)
                                .title(name)
                                .option(ItemOption::new(format!("option-{name}"), name == "a", 0, 2)),
                        )
                    }),
                ),
            )
        }
    }

    /// The group stacks its items with the gap its size gives: 0.625rem
    /// for `sm`, 0.5rem for `xs`, 1rem by default (16px rems).
    #[test]
    fn an_item_group_stacks_its_items_with_the_gap_of_their_size() {
        for (size, gap) in [(ItemSize::Default, 16.), (ItemSize::Sm, 10.), (ItemSize::Xs, 8.)] {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(|_, _| Group(size));
            cx.run_until_parked();
            let (a, b) = (cx.debug_bounds("row-a").expect("a"), cx.debug_bounds("row-b").expect("b"));
            assert_eq!(f32::from(b.top() - a.bottom()), gap, "{size:?}");
        }
    }

    /// G32: an item has one role and a group has one, the builder set last
    /// winning; G34's builders set their arms.
    #[test]
    fn an_item_and_a_group_each_hold_one_role() {
        let focus = |cx: &mut gpui::App| cx.focus_handle();
        let mut app = test_support::app();
        app.update(|cx| {
            let handle = focus(cx);
            let item = Item::new();
            assert!(matches!(item.role, ItemRole::Plain));
            let item = item.option(ItemOption::new("o", false, 0, 1));
            assert!(matches!(item.role, ItemRole::Option(_)));
            let item = item.button(ItemButton::new("b", "Name: Ada", &handle, |_, _, _| {}));
            assert!(matches!(item.role, ItemRole::Button(_)), "a button in place of the option");
            let item = item.option(ItemOption::new("o", false, 0, 1));
            assert!(matches!(item.role, ItemRole::Option(_)), "an option in place of the button");

            let group = ItemGroup::new("g");
            assert_eq!(group.role, GroupRole::Plain);
            let group = group.listbox("Remotes");
            assert_eq!(group.role, GroupRole::ListBox("Remotes".into()));
            let group = group.list();
            assert_eq!(group.role, GroupRole::List, "a list in place of the listbox");
            assert_eq!(group.listbox("Remotes").role, GroupRole::ListBox("Remotes".into()));
        });
        assert_eq!((item_button_semantics(&"Name: Ada".into()).role, item_list_semantics().role), (Role::Button, Role::List));
        let s = list_item_semantics(1, 3);
        assert_eq!((s.role, s.set), (Role::ListItem, SetPosition::new(2, 3)));
    }

    struct Rows {
        focus: Vec<gpui::FocusHandle>,
        presses: std::rc::Rc<std::cell::RefCell<Vec<usize>>>,
    }

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let names = ["row-0", "row-1", "row-2"];
            div().w(px(400.)).child(ItemGroup::new("rows").size(ItemSize::Sm).list().children((0..3).map(|ix| {
                let presses = self.presses.clone();
                Item::new()
                    .size(ItemSize::Sm)
                    .title(format!("Row {ix}"))
                    .description("an answer")
                    .debug_selector(names[ix])
                    .button(ItemButton::new(("row", ix), format!("Row {ix}: an answer"), &self.focus[ix], move |_, _, _| {
                        presses.borrow_mut().push(ix);
                    }))
            })))
        }
    }

    /// G32: a button item is a keyboard stop; enter, space and a primary
    /// click each press it once, and tab reaches each row in turn.
    #[test]
    fn a_button_item_presses_once_on_enter_space_and_a_click_and_is_a_tab_stop() {
        use gpui::Modifiers;
        let mut app = test_support::app();
        let presses = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let (rows, cx) = app.add_window_view(|_, cx| Rows {
            focus: (0..3).map(|_| cx.focus_handle().tab_stop(true)).collect(),
            presses: presses.clone(),
        });
        cx.run_until_parked();
        let focus = rows.read_with(cx, |rows, _| rows.focus.clone());
        cx.update(|window, cx| window.focus(&focus[1], cx));
        cx.simulate_keystrokes("enter");
        assert_eq!(*presses.borrow(), [1], "enter presses once");
        cx.simulate_keystrokes("space");
        assert_eq!(*presses.borrow(), [1, 1], "space presses once");
        let second = cx.debug_bounds("row-2").expect("drawn");
        cx.simulate_click(second.center(), Modifiers::none());
        assert_eq!(*presses.borrow(), [1, 1, 2], "a primary click presses once");
        assert!(cx.update(|window, _| focus[2].is_focused(window)), "a press focuses the row");

        cx.update(|window, cx| window.focus(&focus[0], cx));
        cx.update(|window, cx| window.focus_next(cx));
        assert!(cx.update(|window, _| focus[1].is_focused(window)), "tab reaches the next row");
        cx.update(|window, cx| window.focus_next(cx));
        assert!(cx.update(|window, _| focus[2].is_focused(window)));
        cx.update(|window, cx| window.focus_prev(cx));
        assert!(cx.update(|window, _| focus[1].is_focused(window)), "shift-tab goes back");
        assert_eq!(*presses.borrow(), [1, 1, 2], "moving presses nothing");
    }

    /// With a footer, the actions go under the content.
    #[test]
    fn a_footer_puts_the_actions_under_the_content() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host(true));
        cx.run_until_parked();
        let description = cx.debug_bounds("item-description").expect("drawn");
        let reject = cx.debug_bounds("reject").expect("drawn");
        assert!(reject.top() >= description.bottom());
    }
}
