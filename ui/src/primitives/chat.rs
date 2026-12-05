//! A chat area's surface and insets, for an owner that composes the parts
//! (AI Elements' Conversation over its PromptInput) and sets no colour,
//! size, border, radius or padding of its own (`design R5`).
//!
//! [`ChatSurface`] is the area's root: the active set's background and
//! foreground, the owner's font family, and its text size as the rem for
//! everything inside (components are sized in rems), so a chat follows its
//! own text size rather than the chrome's. It is a `div` otherwise: the
//! owner adds its key context, listeners and children to it.
//!
//! [`chat_inset`] gives each band of the area its padding ([`ChatInset`]),
//! and [`drop_frame`] the frame round a prompt input that shows the ring
//! while something of type `T` is dragged over it.

use gpui::{
    AnyElement, App, Div, Element, ElementId, GlobalElementId, InspectorElementId, InteractiveElement, Interactivity,
    IntoElement, LayoutId, ParentElement, Pixels, SharedString, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder,
};

use crate::theme::ActiveTheme;

/// A band of a chat area, each with the padding the area lays it out with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatInset {
    /// A banner or note above the conversation (`px-3 pt-2`).
    Notice,
    /// The column under the conversation holding the plans, the alert, the
    /// login row and the prompt input (`px-3 pt-1 pb-3`, `gap-2`).
    Dock,
    /// A conversation item, padded above or below when it is a message's
    /// outer edge (`px-3`, `pt-1`, `pb-1`).
    Item { top: bool, bottom: bool },
    /// A marker row between items, such as the earlier messages' separator
    /// (`px-3 py-1`).
    Marker,
    /// The working row at the conversation's end (`px-3`).
    Working,
    /// A message part set apart from the one above it.
    Part(PartSpace),
}

/// How far a message part sits under the part above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartSpace {
    /// Flush: the first part, or one continuing a block.
    None,
    /// As a list's items or a table's rows are (`pt-1`).
    Item,
    /// As a response's blocks are (`pt-3`).
    Block,
}

/// A `div` padded for `inset`.
pub fn chat_inset(inset: ChatInset) -> Div {
    let d = div();
    match inset {
        ChatInset::Notice => d.flex_none().px_3().pt_2(),
        ChatInset::Dock => d.flex_none().flex().flex_col().gap_2().px_3().pt_1().pb_3(),
        ChatInset::Item { top, bottom } => d.w_full().px_3().when(top, |d| d.pt_1()).when(bottom, |d| d.pb_1()),
        ChatInset::Marker => d.px_3().py_1(),
        ChatInset::Working => d.px_3(),
        ChatInset::Part(PartSpace::None) => d,
        ChatInset::Part(PartSpace::Item) => d.pt_1(),
        ChatInset::Part(PartSpace::Block) => d.pt_3(),
    }
}

/// The frame round a prompt input: a transparent border at the input's
/// radius, drawn in the ring colour while something of type `T` (files
/// from another program) is dragged over it.
pub fn drop_frame<T: 'static>(cx: &App) -> Div {
    let t = cx.ui_theme();
    let ring = t.ring;
    div()
        .rounded(t.radius_md())
        .border_1()
        .border_color(gpui::transparent_black())
        .drag_over::<T>(move |style, _, _, _| style.border_color(ring))
}

/// A chat area's root. Build it with [`ChatSurface::new`].
pub struct ChatSurface {
    size: Pixels,
    family: SharedString,
    base: Div,
}

impl ChatSurface {
    /// A surface whose text is `size` (also the rem inside) in `family`,
    /// on the active set's background and foreground (read when the owner
    /// renders, inside any token scope round it).
    pub fn new(size: Pixels, family: impl Into<SharedString>, cx: &App) -> Self {
        let t = cx.ui_theme();
        Self { size, family: family.into(), base: div().bg(t.background).text_color(t.foreground) }
    }
}

impl ParentElement for ChatSurface {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(elements);
    }
}

impl Styled for ChatSurface {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for ChatSurface {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl IntoElement for ChatSurface {
    type Element = RemScope;

    fn into_element(self) -> RemScope {
        let Self { size, family, base } = self;
        RemScope::new(size, base.text_size(size).font_family(family))
    }
}

/// Lays out, prepaints and paints its child with the rem as `size`, so the
/// components inside, sized in rems, follow it.
pub struct RemScope {
    size: Pixels,
    child: AnyElement,
}

impl RemScope {
    /// `child` with the rem as `size`.
    pub fn new(size: Pixels, child: impl IntoElement) -> Self {
        Self { size, child: child.into_any_element() }
    }
}

impl IntoElement for RemScope {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for RemScope {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = &mut self.child;
        (window.with_rem_size(Some(self.size), |window| child.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: gpui::Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        window.with_rem_size(Some(self.size), |window| child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: gpui::Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        window.with_rem_size(Some(self.size), |window| child.paint(window, cx));
    }
}
