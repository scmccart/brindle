//! Follows: https://ui.shadcn.com/docs/components/input-group
//!
//! Brindle addition (agents-fast-start): `InputGroupText::warning`, the text in the destructive colour.
//!
//! `InputGroup`: shadcn's input group, one frame around a control and its
//! addons. The frame is `rounded-md border border-input` (`dark:bg-input/30`
//! in a dark set) and shows the ring while its control has focus
//! ([`InputGroup::focused`], the owner's: a frame can't see into its
//! children's focus), its border in the ring colour then. Its parts:
//!
//! - [`InputGroupAddon`]: a row of addons, `block-start` above the control
//!   or `block-end` under it (`px-3`, `pt-3` or `pb-3`, `gap-2`), wrapping
//!   onto more lines when it is full.
//! - [`InputGroupTextarea`]: the text area with no frame of its own
//!   (`border-0 bg-transparent shadow-none`, `py-3 px-3`, `min-h-16`); a
//!   press in its padding focuses it at the end of its text.
//! - [`InputGroupText`]: muted `text-sm` text in an addon.
//! - [`input_group_button`]: an addon's button, ghost `xs` by default (the
//!   owner sets another variant or size).
//!
//! The group and its addons add no accessibility node: the text area is
//! the input node, named by its owner, and an addon's button is a button.

use gpui::{
    AnyElement, App, CursorStyle, Div, Entity, Focusable, InteractiveElement, IntoElement, MouseButton, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::components::{Button, FocusRing};
use crate::primitives::focus_visible::focus_from_pointer;
use crate::style::{ButtonSize, ButtonVariant, focus_ring};
use crate::text_area::TextArea;
use crate::theme::ActiveTheme;

/// An input group's frame.
#[derive(IntoElement, Default)]
pub struct InputGroup {
    focused: bool,
    disabled: bool,
    children: Vec<AnyElement>,
}

impl InputGroup {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether its control has focus: the ring, and the border in the ring
    /// colour.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
}

impl InputGroup {
    /// A disabled group's frame and fill are drawn at half opacity
    /// (`has-disabled:opacity-50`, `has-disabled:bg-input/50`); the owner
    /// dims the control and addons that are disabled, since an addon that
    /// says why (an `InputGroupText`) stays at full opacity.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl ParentElement for InputGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for InputGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let border = if self.focused { t.ring } else { t.input };
        let border = if self.disabled { border.opacity(0.5) } else { border };
        div()
            .debug_selector(|| "input-group".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .rounded(t.radius_md())
            .border_1()
            .border_color(border)
            .when(t.dark, |d| d.bg(t.input.opacity(if self.disabled { 0.5 } else { 0.3 })))
            .children(self.children)
            .focus_ring(self.focused, focus_ring(&t), window)
    }
}

/// Where an addon sits in the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputGroupAlign {
    /// Above the control.
    BlockStart,
    /// Under the control.
    #[default]
    BlockEnd,
}

/// A row of addons above or under the control.
#[derive(IntoElement)]
pub struct InputGroupAddon {
    align: InputGroupAlign,
    selector: &'static str,
    children: Vec<AnyElement>,
}

impl InputGroupAddon {
    pub fn new(align: InputGroupAlign) -> Self {
        let selector = match align {
            InputGroupAlign::BlockStart => "input-group-addon-start",
            InputGroupAlign::BlockEnd => "input-group-addon-end",
        };
        Self { align, selector, children: Vec::new() }
    }
}

impl ParentElement for InputGroupAddon {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for InputGroupAddon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let muted = cx.ui_theme().muted_foreground;
        let selector = self.selector;
        div()
            .debug_selector(move || selector.into())
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .w_full()
            .min_w_0()
            .px_3()
            .map(|d| match self.align {
                InputGroupAlign::BlockStart => d.pt_3(),
                InputGroupAlign::BlockEnd => d.pb_3(),
            })
            .text_size(rems(0.875))
            .text_color(muted)
            .children(self.children)
    }
}

/// Pads `element` and sizes its text as an input group's text area does
/// (`px-3 py-3 text-sm`): what is drawn over an empty one (the prompt
/// input's ghost text) sits where its text would.
pub(super) fn textarea_text(element: Div) -> Div {
    element.px_3().py_3().text_size(rems(0.875))
}

/// The text area of an input group, with no frame of its own.
#[derive(IntoElement)]
pub struct InputGroupTextarea {
    area: Entity<TextArea>,
}

impl InputGroupTextarea {
    pub fn new(area: &Entity<TextArea>) -> Self {
        Self { area: area.clone() }
    }
}

impl RenderOnce for InputGroupTextarea {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let handle = self.area.read(cx).focus_handle(cx);
        let area = self.area.clone();
        textarea_text(div())
            .debug_selector(|| "input-group-textarea".into())
            .flex()
            .items_start()
            .min_h(rems(4.))
            .w_full()
            .min_w_0()
            .text_color(t.foreground)
            .cursor(CursorStyle::IBeam)
            // A press on the text is the area's (it stops there); one
            // around it focuses the area at the text's end.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focus_from_pointer(&handle, window, cx);
                area.update(cx, |area, cx| area.move_to_end(cx));
            })
            .child(self.area)
    }
}

/// Muted text in an addon.
#[derive(IntoElement)]
pub struct InputGroupText {
    text: SharedString,
    selector: &'static str,
    warning: bool,
}

impl InputGroupText {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), selector: "input-group-text", warning: false }
    }

    /// Brindle addition: a warning, in the destructive colour.
    pub fn warning(mut self, warning: bool) -> Self {
        self.warning = warning;
        self
    }

    /// The debug selector it is found by in tests.
    pub fn debug_selector(mut self, selector: &'static str) -> Self {
        self.selector = selector;
        self
    }
}

impl RenderOnce for InputGroupText {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let selector = self.selector;
        let t = cx.ui_theme();
        let color = if self.warning { t.destructive } else { t.muted_foreground };
        // Grows from a zero basis into the row's room, so it fills the row
        // beside the addon's other items and wraps at the row's width.
        div()
            .debug_selector(move || selector.into())
            .flex_1()
            .min_w_0()
            .text_size(rems(0.875))
            .text_color(color)
            .child(self.text)
    }
}

/// An addon's button: ghost `xs`.
pub fn input_group_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id, label).variant(ButtonVariant::Ghost).size(ButtonSize::Xs)
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, Context, Render, Window, px};

    use super::*;
    use crate::test_support;

    struct Host {
        area: Entity<TextArea>,
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let focused = self.area.read(cx).focus_handle(cx).is_focused(window);
            div().w(px(300.)).p(px(10.)).child(
                InputGroup::new()
                    .focused(focused)
                    .child(InputGroupAddon::new(InputGroupAlign::BlockStart).child("top"))
                    .child(InputGroupTextarea::new(&self.area))
                    .child(
                        InputGroupAddon::new(InputGroupAlign::BlockEnd)
                            .child(InputGroupText::new("why"))
                            .child(input_group_button("go", "Go")),
                    ),
            )
        }
    }

    /// The spec's "Input groups": the addons above and under the text
    /// area, inside one frame.
    #[test]
    fn the_addons_sit_above_and_under_the_control_in_one_frame() {
        let mut app = test_support::app();
        let (host, cx) = app.add_window_view(|_, cx| Host { area: cx.new(|cx| TextArea::new("hello", cx)) });
        cx.run_until_parked();
        let frame = cx.debug_bounds("input-group").expect("drawn");
        let (start, area, end) = (
            cx.debug_bounds("input-group-addon-start").unwrap(),
            cx.debug_bounds("input-group-textarea").unwrap(),
            cx.debug_bounds("input-group-addon-end").unwrap(),
        );
        assert!(start.bottom() <= area.top() && area.bottom() <= end.top(), "{start:?} {area:?} {end:?}");
        for part in [start, area, end] {
            assert!(frame.contains(&part.origin), "{part:?} in {frame:?}");
        }
        assert!(cx.debug_bounds("input-group-text").is_some());
        // A press in the text area's padding focuses it.
        let area_entity = host.read_with(cx, |host, _| host.area.clone());
        cx.simulate_click(area.bottom_right() - gpui::point(px(4.), px(4.)), gpui::Modifiers::none());
        assert!(cx.update(|window, cx| area_entity.read(cx).is_focused(window)));
    }
}
