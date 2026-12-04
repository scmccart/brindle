//! Follows: https://ui.shadcn.com/docs/components/code-block
//!
//! `CodeBlock`: AI Elements' code block, a block of code in the owner's
//! monospace family with its label and a copy button above it.
//!
//! The frame is a rounded border. Its header sits on the surface around it
//! (a bubble's card, say): the label, when there is one, in the muted
//! foreground on one line (cut with an ellipsis when it doesn't fit, never
//! wrapped), and a ghost `copy` button at the end, which keeps its size. Under the header the
//! code is drawn on the muted surface in the foreground colour and the
//! owner's family, keeping its line breaks and spaces; long lines wrap.
//! There is no highlighting.
//!
//! The copy button is drawn always (not on hover) and is pointer-only: it
//! takes no keyboard focus, and a press on it leaves focus where it was. It
//! gives the owner the code's text through `on_copy`; the component never
//! writes the clipboard. The owner gives the keyboard its own path (an
//! action that copies the last code block, say).

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::components::response::Code;
use crate::components::tooltip::TooltipFor;
use crate::components::{Button, trigger_label};
use crate::icon::Icon;
use crate::style::{ButtonSize, ButtonVariant};
use crate::theme::ActiveTheme;

/// What the owner is given when the copy button is pressed: the code.
pub(crate) type OnCopy = Rc<dyn Fn(SharedString, &mut Window, &mut App) + 'static>;

/// The copy button's tooltip.
pub const COPY_CODE: &str = "Copy code";

/// A code block.
#[derive(IntoElement)]
pub struct CodeBlock {
    id: ElementId,
    code: Code,
    font: Option<SharedString>,
    on_copy: Option<OnCopy>,
    joined: (bool, bool),
}

impl CodeBlock {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>, code: Code) -> Self {
        Self {
            id: id.into(),
            code,
            font: None,
            on_copy: None,
            joined: (false, false),
        }
    }

    /// Whether the block continues another above it and below it, as a
    /// long output drawn a run of lines at a time: a block joined above has
    /// no header, and a joined edge no rounding, border or padding, so the
    /// blocks read as one frame.
    pub fn joined(mut self, above: bool, below: bool) -> Self {
        self.joined = (above, below);
        self
    }

    /// The family the code is drawn in: the owner's monospace one. Without
    /// it, the family around the block.
    pub fn font(mut self, family: impl Into<SharedString>) -> Self {
        self.font = Some(family.into());
        self
    }

    /// Called with the code's text on a press on the copy button.
    pub fn on_copy(
        mut self,
        on_copy: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_copy = Some(Rc::new(on_copy));
        self
    }

    /// The same, for a response passing its owner's handler on.
    pub(crate) fn on_copy_shared(mut self, on_copy: Option<OnCopy>) -> Self {
        self.on_copy = on_copy;
        self
    }
}

impl RenderOnce for CodeBlock {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        // Pointers: the copy text is built only on a press.
        let (label, shown) = (self.code.label().cloned(), self.code.shown().clone());
        let code = self.code;
        let copy = Button::icon_only("copy", Icon::Copy)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconXs)
            .tooltip_for(COPY_CODE, None)
            .when_some(self.on_copy, |button, on_copy| {
                button.on_click(move |_, window, cx| on_copy(code.copy_text().into(), window, cx))
            });
        // The button takes no focus, and nothing around it may either: a
        // press would focus the nearest ancestor that tracks focus.
        let copy = div()
            .debug_selector(|| "code-block-copy".into())
            .flex_none()
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(copy);
        let (above, below) = self.joined;
        let radius = t.radius_md();
        let header = (!above).then(|| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .pl_3()
                .pr_1()
                .py_1()
                // One line, cut with an ellipsis when it doesn't fit beside
                // the button: its width comes from the row, never from its
                // own measure, which gpui 0.2.2 can keep from a narrower pass
                // (the wrapping text pitfall).
                .child(
                    trigger_label(label.unwrap_or_default())
                        .debug_selector(|| "code-block-label".into())
                        .text_size(rems(0.75))
                        .text_color(t.muted_foreground),
                )
                .child(copy)
        });
        div()
            .id(self.id)
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .border_l_1()
            .border_r_1()
            .border_color(t.border)
            .when(!above, |d| d.border_t_1().rounded_t(radius))
            .when(!below, |d| d.border_b_1().rounded_b(radius))
            .overflow_hidden()
            .children(header)
            .child(
                div()
                    .debug_selector(|| "code-block-code".into())
                    .px_3()
                    .when(!above, |d| d.pt_2())
                    .when(!below, |d| d.pb_2())
                    .bg(t.muted)
                    .text_color(t.foreground)
                    .when_some(self.font, |d, family| d.font_family(family))
                    .child(shown),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Bounds, Context, FocusHandle, Modifiers, Pixels, Render, px};

    use super::*;
    use crate::test_support;

    #[test]
    fn code_shows_its_text_without_the_last_line_break_and_copies_it_whole() {
        for (text, shown) in [
            ("fn main() {}\n", "fn main() {}"),
            ("a\n\n", "a\n"),
            ("unclosed", "unclosed"),
            ("", ""),
        ] {
            let code = Code::new(Some("rust".into()), text.to_string());
            assert_eq!(code.shown().as_ref(), shown, "{text:?}");
            assert_eq!(code.copy_text(), text, "{text:?}");
            assert_eq!(code.label().map(|label| label.as_ref()), Some("rust"));
        }
        assert_eq!(Code::new(None, "x\n".into()).label(), None);
    }

    struct Joined;

    impl Render for Joined {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let code = |text: &str| Code::new(Some("cargo test".into()), text.to_string());
            div()
                .w(px(400.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .debug_selector(|| "first".into())
                        .child(CodeBlock::new("a", code("1\n2\n")).joined(false, true)),
                )
                .child(
                    div()
                        .debug_selector(|| "second".into())
                        .child(CodeBlock::new("b", code("3\n4\n")).joined(true, false)),
                )
        }
    }

    /// A block joined above has no header: the second run of a long output
    /// is its lines alone, right under the first's.
    #[test]
    fn a_block_joined_above_has_no_header() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Joined);
        cx.run_until_parked();
        let (first, second) = (
            cx.debug_bounds("first").expect("drawn"),
            cx.debug_bounds("second").expect("drawn"),
        );
        assert_eq!(first.bottom(), second.top());
        // The same two lines, less the header's height.
        let label = cx
            .debug_bounds("code-block-label")
            .expect("the first block's header");
        assert!(label.bottom() <= second.top());
        assert!(
            second.size.height + label.size.height <= first.size.height,
            "{first:?} {second:?}"
        );
    }

    struct Host {
        root: FocusHandle,
        elsewhere: FocusHandle,
        copied: Rc<RefCell<Vec<SharedString>>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let copied = self.copied.clone();
            // The root tracks focus, as an app's view does: a press nothing
            // prevents would focus it.
            div()
                .track_focus(&self.root)
                .w(px(400.))
                .flex()
                .flex_col()
                .child(div().track_focus(&self.elsewhere).h(px(20.)))
                .child(
                    CodeBlock::new(
                        "code",
                        Code::new(Some("rust".into()), "fn main() {}\n".into()),
                    )
                    .font("Mono")
                    .on_copy(move |text, _, _| copied.borrow_mut().push(text)),
                )
        }
    }

    /// The spec's "Copy button": a press reports the block's text, the
    /// last line break included, and focus stays where it was.
    #[test]
    fn a_press_on_copy_reports_the_text_and_keeps_focus() {
        let mut app = test_support::app();
        let copied = Rc::new(RefCell::new(Vec::new()));
        let held = copied.clone();
        let (host, cx) = app.add_window_view(move |_, cx| Host {
            root: cx.focus_handle(),
            elsewhere: cx.focus_handle(),
            copied: held,
        });
        let elsewhere = cx.update(|_, cx| host.read(cx).elsewhere.clone());
        cx.update(|window, _| window.focus(&elsewhere));
        cx.run_until_parked();
        let button = cx.debug_bounds("code-block-copy").expect("drawn");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            copied.borrow().as_slice(),
            &[SharedString::from("fn main() {}\n")]
        );
        assert!(
            cx.update(|window, _| elsewhere.is_focused(window)),
            "the press moved focus"
        );
        // The code sits under the header, inside the frame.
        let code = cx.debug_bounds("code-block-code").expect("drawn");
        assert!(code.top() >= button.bottom(), "{code:?} {button:?}");
    }

    /// A code block labelled `label` in an agent's message, in a 600px
    /// column, as an agent zone draws one, and a line of the label's size
    /// to measure one line by.
    struct InMessage {
        label: &'static str,
    }

    impl Render for InMessage {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let code = Code::new(Some(self.label.into()), "x".into());
            let response = crate::components::Response::new(
                "r",
                [std::sync::Arc::new(crate::components::RichBlock::Code(
                    code,
                ))],
            )
            .code_font("Mono");
            div()
                .w(px(600.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .debug_selector(|| "one-line".into())
                        .text_size(rems(0.75))
                        .child("x"),
                )
                .child(
                    div().px_3().w_full().child(
                        crate::components::Message::new(
                            "m",
                            crate::components::MessageFrom::Assistant,
                        )
                        .child(response),
                    ),
                )
        }
    }

    fn label_in_message(
        label: &'static str,
    ) -> (
        Bounds<Pixels>,
        Bounds<Pixels>,
        Bounds<Pixels>,
        Bounds<Pixels>,
    ) {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(move |_, _| InMessage { label });
        cx.run_until_parked();
        let mut bounds = |selector: &'static str| {
            cx.debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} drawn"))
        };
        (
            bounds("one-line"),
            bounds("code-block-label"),
            bounds("code-block-copy"),
            bounds("code-block-code"),
        )
    }

    /// The spec's "A short label inside a message": `rust` is one line, at
    /// least as wide as its text (0.6em a character in gpui's test text
    /// system).
    #[test]
    fn a_short_label_is_one_line_in_a_message() {
        let (line, label, copy, code) = label_in_message("rust");
        assert_eq!(label.size.height, line.size.height, "{label:?}");
        assert!(label.size.width >= px(4. * 0.6 * 12. - 0.5), "{label:?}");
        assert!(
            copy.left() >= label.right() && copy.right() <= code.right(),
            "{copy:?} beside {label:?} in {code:?}"
        );
    }

    /// The spec's "A label too long for its row": one line, cut, and the
    /// copy button whole (IconXs, 1.5rem) inside the block.
    #[test]
    fn a_label_too_long_is_one_line_and_the_copy_button_stays_whole() {
        let long = "a-language-label-that-is-much-longer-than-the-row-it-sits-in-so-it-has-to-give-way-to-the-button";
        let (line, label, copy, code) = label_in_message(long);
        assert_eq!(label.size.height, line.size.height, "{label:?}");
        assert_eq!(copy.size.width, px(24.), "{copy:?}");
        assert!(
            copy.left() >= label.right() && copy.right() <= code.right(),
            "{copy:?} beside {label:?} in {code:?}"
        );
    }
}
