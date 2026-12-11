//! Follows: https://ui.shadcn.com/docs/components/field
//!
//! `FieldError`: shadcn's Field error, a line of text in the destructive
//! colour at the `sm` size (Vega's `cn-field-error`), wrapping. The rest
//! of Field (the label, the description, the groups) isn't built: no owner
//! needs it yet.
//!
//! Accessibility: no node; the owner names the field's control by its
//! label (gpui has no `aria-labelledby`).

use gpui::{App, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, rems};

use crate::theme::ActiveTheme;

/// The error under a field (or a row that asks something): what went wrong.
#[derive(IntoElement)]
pub struct FieldError {
    text: SharedString,
}

impl FieldError {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for FieldError {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        div()
            .debug_selector(|| "field-error".into())
            .text_size(rems(0.875))
            .text_color(t.destructive)
            .whitespace_normal()
            .child(self.text)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, px};

    use super::*;
    use crate::test_support;

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(120.)).child(FieldError::new("the browser login timed out after a while"))
        }
    }

    /// A long error wraps inside its width rather than running past it.
    #[test]
    fn a_long_error_wraps() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host);
        cx.run_until_parked();
        let error = cx.debug_bounds("field-error").expect("the error shows");
        assert!(error.size.width <= px(120.), "{error:?}");
        assert!(error.size.height > px(30.), "more than one line: {error:?}");
    }
}
