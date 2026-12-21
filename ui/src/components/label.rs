//! Follows: https://ui.shadcn.com/docs/components/label
//!
//! `Label`: shadcn's Label (`apps/v4/registry/bases/radix/ui/label.tsx`,
//! Vega's `cn-label`): `flex items-center gap-2 text-sm leading-none
//! font-medium select-none`, drawn beside the control it names, the way
//! shadcn's Switch demo does (`<Switch id/><Label htmlFor>…</Label>` in a
//! `flex items-center gap-2` row).
//!
//! Radix's label forwards a click to the control its `htmlFor` names. gpui
//! has no `htmlFor`, so the owner routes it: `.on_click(…)` is called for a
//! primary click, and the owner runs what the control's own click runs (and
//! focuses it). A disabled label (the control's `peer-disabled` and
//! `group-data-[disabled=true]`) is drawn at half opacity with the
//! not-allowed cursor and asks nothing ([`label_style`]).
//!
//! Accessibility: no node of its own. The control carries the name (gpui
//! has no `aria-labelledby`), and the label's click is a pointer
//! convenience: assistive technology acts on the control.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, CursorStyle, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, relative, rems,
};

use crate::components::DISABLED_OPACITY;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A label's resolved look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelStyle {
    /// `opacity-50` while disabled.
    pub opacity: Option<f32>,
    /// `cursor-not-allowed` while disabled.
    pub cursor: Option<CursorStyle>,
    /// Whether a click is passed to the owner.
    pub clickable: bool,
}

/// shadcn's `peer-disabled:cursor-not-allowed peer-disabled:opacity-50`.
pub fn label_style(disabled: bool, has_handler: bool) -> LabelStyle {
    LabelStyle {
        opacity: disabled.then_some(DISABLED_OPACITY),
        cursor: disabled.then_some(CursorStyle::OperationNotAllowed),
        clickable: has_handler && !disabled,
    }
}

/// A control's label. `id` is the element id gpui tracks the click by,
/// unique among the controls of one parent.
#[derive(IntoElement)]
pub struct Label {
    id: ElementId,
    text: SharedString,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Label {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), text: text.into(), disabled: false, on_click: None }
    }

    /// A disabled label is drawn muted and asks nothing: set it with the
    /// control's `disabled`.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called on a primary click, for the owner to run the control's click.
    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(on_click));
        self
    }
}

impl RenderOnce for Label {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let style = label_style(self.disabled, self.on_click.is_some());
        let on_click = self.on_click.filter(|_| style.clickable);
        div()
            .id(self.id)
            .debug_selector(|| "label".into())
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .text_size(rems(0.875))
            .line_height(relative(1.))
            .font_weight(FontWeight::MEDIUM)
            .when_some(style.opacity, |d, opacity| d.opacity(opacity))
            .when_some(style.cursor, |d, cursor| d.cursor(cursor))
            .when_some(on_click, |d, on_click| d.on_click(move |event, window, cx| on_click(event, window, cx)))
            .child(self.text)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Context, Modifiers, Render};

    use super::*;
    use crate::test_support;

    #[test]
    fn disabled_is_half_opacity_not_allowed_and_asks_nothing() {
        assert_eq!(label_style(false, true), LabelStyle { opacity: None, cursor: None, clickable: true });
        assert_eq!(
            label_style(true, true),
            LabelStyle { opacity: Some(0.5), cursor: Some(CursorStyle::OperationNotAllowed), clickable: false }
        );
        assert!(!label_style(false, false).clickable, "no handler, nothing to ask");
    }

    struct Host {
        disabled: bool,
        clicks: Rc<Cell<u32>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.clicks.clone();
            div().child(Label::new("airplane", "Airplane Mode").disabled(self.disabled).on_click(move |_, _, _| {
                clicks.set(clicks.get() + 1);
            }))
        }
    }

    fn clicked(disabled: bool) -> u32 {
        let mut app = test_support::app();
        let clicks = Rc::new(Cell::new(0));
        let held = clicks.clone();
        let (_, cx) = app.add_window_view(move |_, _| Host { disabled, clicks: held });
        cx.run_until_parked();
        let label = cx.debug_bounds("label").expect("drawn");
        cx.simulate_click(label.center(), Modifiers::none());
        cx.run_until_parked();
        clicks.get()
    }

    #[test]
    fn a_click_asks_the_owner_and_a_disabled_label_asks_nothing() {
        assert_eq!(clicked(false), 1);
        assert_eq!(clicked(true), 0);
    }
}
