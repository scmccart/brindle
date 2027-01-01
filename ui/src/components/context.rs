//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/context
//!
//! `ContextUsage`: AI Elements' Context, how full a conversation's context
//! window is. A [`HoverCard`] whose trigger is an outline `sm` button
//! reading the owner's text (`7% context`), and whose card reads `Context`
//! and the counts (`29.8k / 400k`), then a [`Progress`] bar of the share
//! (none when the window has no size). Plain values in
//! ([`ContextValues`]); the owner holds the card's [`HoverCardState`] and
//! passes `open` and a hover callback, as for any [`HoverCard`]. The
//! trigger takes no focus (G9 of `agents-ui-ai-elements`).
//!
//! Brindle addition (G10): `ContextValues::cost`, a `Cost` row ending the card's usage.
//! Brindle addition (G10): `ContextValues::limits`, a section per account limit window (its name, what it reads, a bar).
//! Brindle addition (G10): `ContextValues::warning`, the trigger's text in the owner's warning colour.
//!
//! [`HoverCardState`]: crate::components::HoverCardState

use gpui::{
    App, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
    prelude::FluentBuilder, rems,
};

use crate::components::{Button, HoverCard, Progress};
use crate::style::{ButtonSize, ButtonVariant};
use crate::theme::ActiveTheme;

/// The card's heading.
pub const CONTEXT_TITLE: &str = "Context";

/// The cost row's label.
pub const COST: &str = "Cost";

/// One account limit window, a section of the card (G10).
#[derive(Clone, Debug, PartialEq)]
pub struct ContextLimit {
    /// `5h`, `Week`.
    pub name: SharedString,
    /// `81% · resets 2d`, `limit reached · resets 2h`.
    pub label: SharedString,
    /// Its share used, 0 to 1, for the bar.
    pub share: f32,
    /// Drawn in the warning colour.
    pub warning: bool,
}

/// What a Context shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextValues {
    /// The trigger's text: `7% context`.
    pub trigger: SharedString,
    /// The trigger in the warning colour (G10).
    pub warning: bool,
    /// The card's counts, `29.8k / 400k`; none without a usage.
    pub counts: Option<SharedString>,
    /// The share for the bar, 0 to 1; none for a window of no size.
    pub share: Option<f32>,
    /// The cost row's amount (G10).
    pub cost: Option<SharedString>,
    /// The limit sections (G10).
    pub limits: Vec<ContextLimit>,
}

type OnHover = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;

/// A Context hover card.
#[derive(IntoElement)]
pub struct ContextUsage {
    id: ElementId,
    values: ContextValues,
    open: bool,
    warning: Option<Hsla>,
    on_hover: Option<OnHover>,
}

impl ContextUsage {
    pub fn new(id: impl Into<ElementId>, values: ContextValues) -> Self {
        Self { id: id.into(), values, open: false, warning: None, on_hover: None }
    }

    /// Whether the card shows (the owner's [`HoverCardState`]'s `open`).
    ///
    /// [`HoverCardState`]: crate::components::HoverCardState
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The warning colour (the destructive one without it).
    pub fn warning_color(mut self, color: Hsla) -> Self {
        self.warning = Some(color);
        self
    }

    /// Called as the pointer comes over (`true`) or leaves the trigger or
    /// the card.
    pub fn on_hover(mut self, on_hover: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(on_hover));
        self
    }
}

/// A row of the card: a label and a value at its end, or under the label
/// when the two don't fit the card's fixed width on one line.
fn row(label: impl Into<SharedString>, value: SharedString, color: Hsla) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x_2()
        .child(div().debug_selector(|| "context-row-label".into()).max_w_full().child(label.into()))
        .child(div().debug_selector(|| "context-row-value".into()).max_w_full().text_color(color).child(value))
}

impl RenderOnce for ContextUsage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let warning = self.warning.unwrap_or(t.destructive);
        let values = self.values;
        let trigger = Button::new("context-trigger", values.trigger.clone())
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .when(values.warning, |button| button.text_color(warning));
        let trigger = div()
            .debug_selector(|| "context-trigger".into())
            // A press on it moves no focus: it is for a pointer.
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            .child(trigger);
        let mut card = HoverCard::new(self.id, trigger);
        if self.open {
            let usage = values.counts.clone().map(|counts| {
                div()
                    .debug_selector(|| "context-usage".into())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(row(CONTEXT_TITLE, counts, t.muted_foreground).font_weight(gpui::FontWeight::MEDIUM))
                    .when_some(values.share, |d, share| d.child(Progress::new("context-share", CONTEXT_TITLE, share)))
            });
            let cost = values.cost.clone().map(|cost| {
                div().debug_selector(|| "context-cost".into()).child(row(COST, cost, t.muted_foreground))
            });
            let limits = values.limits.iter().enumerate().map(|(ix, limit)| {
                let color = if limit.warning { warning } else { t.muted_foreground };
                let selector: SharedString = format!("context-limit-{ix}").into();
                div()
                    .debug_selector(move || selector.to_string())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(row(limit.name.clone(), limit.label.clone(), color))
                    .child(Progress::new(("context-limit", ix), limit.name.clone(), limit.share))
            });
            card = card.open(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_size(rems(0.75))
                    .children(usage)
                    .children(cost)
                    .children(limits),
            );
        }
        if let Some(on_hover) = self.on_hover {
            card = card.on_hover(on_hover);
        }
        card
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, VisualTestContext, px};

    use super::*;
    use crate::test_support;

    fn values() -> ContextValues {
        ContextValues {
            trigger: "7% context".into(),
            warning: false,
            counts: Some("29.8k / 400k".into()),
            share: Some(0.07),
            cost: Some("$0.20".into()),
            limits: vec![ContextLimit { name: "Week".into(), label: "81% · resets 2d".into(), share: 0.81, warning: true }],
        }
    }

    struct Host {
        open: bool,
        values: ContextValues,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .items_end()
                .justify_end()
                .child(ContextUsage::new("context", self.values.clone()).open(self.open))
        }
    }

    fn host(open: bool, values: ContextValues) -> &'static mut VisualTestContext {
        let app = Box::leak(Box::new(test_support::app()));
        let (_, cx) = app.add_window_view(|_, _| Host { open, values });
        cx.run_until_parked();
        cx
    }

    /// "Context usage": the trigger alone while closed; open, the card
    /// above it with the counts, a bar, the cost and each limit.
    #[test]
    fn the_card_shows_the_counts_a_bar_the_cost_and_the_limits() {
        let cx = host(false, values());
        assert!(cx.debug_bounds("context-trigger").is_some());
        assert!(cx.debug_bounds("ui-hover-card").is_none(), "closed");
        let cx = host(true, values());
        let card = cx.debug_bounds("ui-hover-card").expect("the card");
        let trigger = cx.debug_bounds("context-trigger").unwrap();
        assert!(card.bottom() <= trigger.top(), "above the trigger: {card:?} {trigger:?}");
        assert!(cx.debug_bounds("context-usage").is_some());
        assert!(cx.debug_bounds("ui-progress").is_some());
        assert!(cx.debug_bounds("context-cost").is_some());
        assert!(cx.debug_bounds("context-limit-0").is_some());
        assert!(card.size.width >= px(200.));
    }

    /// A limit whose name and value don't fit the card's width on one line
    /// has the value under the name; one that fits keeps them side by side.
    /// Neither runs past the card's padding, however long the name.
    #[test]
    fn a_limit_too_long_for_a_line_has_its_value_under_its_name() {
        let drawn = |name: &str| {
            let limit = ContextLimit { name: name.to_string().into(), label: "2% · resets 6d".into(), share: 0.02, warning: false };
            let cx = host(true, ContextValues { counts: None, cost: None, limits: vec![limit], ..values() });
            let at = |cx: &mut VisualTestContext, selector| cx.debug_bounds(selector).expect(selector);
            let card = at(cx, "ui-hover-card");
            let (label, value) = (at(cx, "context-row-label"), at(cx, "context-row-value"));
            for text in [label, value] {
                assert!(text.left() >= card.left() + px(16.) && text.right() <= card.right() - px(16.), "{name}: {text:?} {card:?}");
            }
            (label, value)
        };
        let (label, value) = drawn("Week");
        assert_eq!(label.top(), value.top());
        assert!(value.left() > label.right());
        for name in ["Gemini Models Week of the account", "Claude and GPT models of the whole organization, Week"] {
            let (label, value) = drawn(name);
            assert!(value.top() >= label.bottom(), "{name}: {label:?} {value:?}");
            assert_eq!(value.left(), label.left());
        }
    }

    /// A window of no size: the counts, no bar.
    #[test]
    fn a_window_of_no_size_has_no_bar() {
        let values = ContextValues { share: None, cost: None, limits: Vec::new(), counts: Some("9.4k".into()), ..values() };
        let cx = host(true, values);
        assert!(cx.debug_bounds("context-usage").is_some());
        assert!(cx.debug_bounds("ui-progress").is_none());
    }
}
