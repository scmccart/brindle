//! Gap: G27 of `agents-form-elicitation` (approved by the user 2026-12-12).
//!
//! `ChoicePreview`: shadcn has no choice list with a preview, so this lays
//! out its owner's choice list (a `RadioGroup`, or a checkbox group of
//! `Field`s) and a `Card` side by side, the card holding the owner's
//! preview of one choice (an agent's option preview, drawn with
//! `Response` and its `CodeBlock`s). The owner says which choice's preview
//! shows (the focused one, else the chosen one: a `RadioGroup` tells it
//! where its focus moves, `RadioGroup::on_focus_row`) and whether the area
//! is narrow, when the card goes below the list ([`PreviewPlacement`]).
//! With no preview to show, no card is drawn.
//!
//! Accessibility: no node of its own; the list's controls and the
//! preview's content are their own.

use gpui::{AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Styled, Window, div};

use crate::components::{Card, CardContent};

/// Where a choice preview's card goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewPlacement {
    /// Beside the list, each taking half the width.
    #[default]
    Beside,
    /// Under the list, for a narrow area.
    Below,
}

/// A choice list with its preview's card.
#[derive(IntoElement)]
pub struct ChoicePreview {
    id: ElementId,
    list: AnyElement,
    preview: Option<AnyElement>,
    placement: PreviewPlacement,
}

impl ChoicePreview {
    /// The owner's choice `list`, its card `id`.
    pub fn new(id: impl Into<ElementId>, list: impl IntoElement) -> Self {
        Self { id: id.into(), list: list.into_any_element(), preview: None, placement: PreviewPlacement::Beside }
    }

    /// What the card shows, if anything.
    pub fn preview(mut self, preview: Option<impl IntoElement>) -> Self {
        self.preview = preview.map(IntoElement::into_any_element);
        self
    }

    pub fn placement(mut self, placement: PreviewPlacement) -> Self {
        self.placement = placement;
        self
    }
}

impl RenderOnce for ChoicePreview {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let list = div().debug_selector(|| "choice-preview-list".into()).flex_1().min_w_0().child(self.list);
        let card = self.preview.map(|preview| {
            div()
                .debug_selector(|| "choice-preview-card".into())
                .flex_1()
                .min_w_0()
                .child(Card::new(self.id).child(CardContent::new().child(preview)))
        });
        let frame = div().debug_selector(|| "choice-preview".into()).flex().w_full().min_w_0().gap_4();
        match self.placement {
            PreviewPlacement::Beside => frame.flex_row().items_start(),
            PreviewPlacement::Below => frame.flex_col(),
        }
        .child(list)
        .children(card)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, px};

    use super::*;
    use crate::test_support;

    struct Host {
        placement: PreviewPlacement,
        preview: bool,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let list = div().debug_selector(|| "the-list".into()).h(px(60.));
            let preview = self.preview.then(|| div().debug_selector(|| "the-preview".into()).h(px(40.)));
            div().w(px(600.)).child(ChoicePreview::new("card", list).preview(preview).placement(self.placement))
        }
    }

    /// The spec's "Narrow": the card beside the list, or below it when the
    /// owner says the area is narrow; none with no preview.
    #[test]
    fn the_card_goes_beside_or_below_and_only_with_a_preview() {
        let mut app = test_support::app();
        let (host, cx) = app.add_window_view(|_, _| Host { placement: PreviewPlacement::Beside, preview: true });
        cx.run_until_parked();
        let (list, card) = (cx.debug_bounds("the-list").unwrap(), cx.debug_bounds("choice-preview-card").unwrap());
        assert!(list.right() <= card.left() && list.top() == card.top(), "beside: {list:?} {card:?}");
        assert!(cx.debug_bounds("the-preview").is_some());
        host.update(cx, |host, cx| {
            host.placement = PreviewPlacement::Below;
            cx.notify();
        });
        cx.run_until_parked();
        let (list, card) = (cx.debug_bounds("the-list").unwrap(), cx.debug_bounds("choice-preview-card").unwrap());
        assert!(list.bottom() <= card.top(), "below: {list:?} {card:?}");
        host.update(cx, |host, cx| {
            host.preview = false;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("choice-preview-card").is_none(), "no preview, no card");
    }
}
