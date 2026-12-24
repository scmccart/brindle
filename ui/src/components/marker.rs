//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/chat (its `Marker`, a line in the conversation)
//!
//! `Marker`: one line of muted, small text in a conversation (the typing
//! indicator, a checkpoint, the start of the history), with an optional
//! spinner before it. [`MarkerVariant::Default`] lays it out at the line's
//! start; [`MarkerVariant::Separator`] centres the text with a border line
//! on each side. The text may shimmer at the owner's position
//! ([`Marker::shimmer`]). It takes no focus.
//!
//! Brindle addition (G4): `Marker::icon`, an icon before the text (a
//! notice's `info`, `triangle-alert` or `circle-alert`).
//! Brindle addition (G4): `Marker::destructive`, the icon and text in the
//! destructive colour (an error notice, a failed fetch).
//! Brindle addition (G4): `Marker::on_press`, the text as a link-style
//! button that asks the owner when pressed and takes no focus (the failed
//! Earlier row's retry).
//! Brindle addition (agents-subagent-spawn-line): `Marker::repeats_a_press`,
//! a pressed marker that is no button of its own for assistive technology,
//! since its press repeats another control's (a subagent's task under its
//! line).
//! Brindle addition (G18): `Marker::truncate`, the text on one line ending
//! in an ellipsis (a relayed text's line, OpenSpec change
//! `agents-ui-reference-gaps`).
//!
//! Accessibility: no node, except a pressable marker, a button named by
//! its text; its spinner is a mark.

use std::rc::Rc;

use gpui::{
    App, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::accepts_click;
use crate::components::shimmer::Shimmer;
use crate::components::spinner::Spinner;
use crate::icon::{Icon, IconElement};
use crate::theme::ActiveTheme;

/// A marker's variant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkerVariant {
    #[default]
    Default,
    Separator,
}

type OnPress = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Marker {
    text: SharedString,
    variant: MarkerVariant,
    icon: Option<Icon>,
    spinner: Option<u32>,
    shimmer: Option<f32>,
    destructive: bool,
    on_press: Option<OnPress>,
    repeats: bool,
    truncate: bool,
    selector: &'static str,
}

impl Marker {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            variant: MarkerVariant::Default,
            icon: None,
            spinner: None,
            shimmer: None,
            destructive: false,
            on_press: None,
            repeats: false,
            truncate: false,
            selector: "marker",
        }
    }

    pub fn variant(mut self, variant: MarkerVariant) -> Self {
        self.variant = variant;
        self
    }

    /// An icon before the text (G4).
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A spinner before the text, at the owner's step.
    pub fn spinner(mut self, step: u32) -> Self {
        self.spinner = Some(step);
        self
    }

    /// The text shimmering at the owner's band position.
    pub fn shimmer(mut self, position: f32) -> Self {
        self.shimmer = Some(position);
        self
    }

    /// The icon and text in the destructive colour (G4).
    pub fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    /// The text as a link-style button, calling this on a primary press
    /// (G4).
    pub fn on_press(mut self, on_press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    /// The press repeats another control's, so for assistive technology
    /// the text is no button of its own; a pointer press still asks.
    pub fn repeats_a_press(mut self) -> Self {
        self.repeats = true;
        self
    }

    /// The text on one line, ending in an ellipsis where it doesn't fit
    /// (G18: a relayed text's line, OpenSpec change
    /// `agents-ui-reference-gaps`).
    pub fn truncate(mut self) -> Self {
        self.truncate = true;
        self
    }

    /// The debug selector the marker is found by.
    pub fn debug_selector(mut self, selector: &'static str) -> Self {
        self.selector = selector;
        self
    }
}

impl RenderOnce for Marker {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let color = if self.destructive { t.destructive } else { t.muted_foreground };
        // A pressable marker is a button named by its text.
        let press_semantics = Semantics::new(Role::Button).name(crate::one_line(self.text.clone()));
        let lead = match (self.spinner, self.icon) {
            (Some(step), _) => Some(Spinner::new().step(step).size(rems(0.875)).color(color).into_any_element()),
            (None, Some(icon)) => Some(IconElement::new(icon).size(rems(0.875)).color(color).into_any_element()),
            (None, None) => None,
        };
        let text = match self.shimmer {
            Some(position) => Shimmer::new(self.text).position(position).into_any_element(),
            None if self.truncate => div().min_w_0().truncate().child(self.text).into_any_element(),
            None => div().whitespace_normal().child(self.text).into_any_element(),
        };
        let selector = self.selector;
        let content = div()
            .debug_selector(|| "marker-content".into())
            .flex()
            .min_w_0()
            .items_center()
            .gap_2()
            .text_size(rems(0.75))
            .text_color(color)
            .children(lead.map(|lead| div().flex_none().child(lead)))
            .child(text);
        let content = match self.on_press {
            // A link-style button: underlined under the pointer, no focus.
            Some(on_press) => content
                .id("marker-press")
                .when(!self.repeats, |d| d.semantics(&press_semantics))
                .cursor_pointer()
                .hover(|s| s.underline())
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |event, window, cx| {
                    if accepts_click(event) {
                        on_press(window, cx);
                    }
                })
                .into_any_element(),
            None => content.into_any_element(),
        };
        let rule = || div().flex_1().h(gpui::px(1.)).bg(t.border);
        div().debug_selector(move || selector.into()).flex().w_full().min_w_0().items_center().gap_2().py_1().map(|d| {
            match self.variant {
                MarkerVariant::Default => d.child(content),
                MarkerVariant::Separator => {
                    d.child(rule()).child(div().flex_none().max_w(gpui::relative(0.8)).child(content)).child(rule())
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Context, Modifiers, Render, px};

    use super::*;
    use crate::test_support;

    struct Host(MarkerVariant, Rc<Cell<u32>>);

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let pressed = self.1.clone();
            div().w(px(400.)).child(
                Marker::new("Earlier messages")
                    .variant(self.0)
                    .icon(Icon::CircleAlert)
                    .destructive(true)
                    .on_press(move |_, _| pressed.set(pressed.get() + 1)),
            )
        }
    }

    /// The spec's "Separator": the text centred with a line on each side;
    /// and "Marker tones": a press asks the owner.
    #[test]
    fn a_separator_centres_its_text_and_a_press_asks() {
        let mut app = test_support::app();
        let pressed = Rc::new(Cell::new(0));
        let shared = pressed.clone();
        let (_, cx) = app.add_window_view(move |_, _| Host(MarkerVariant::Separator, shared));
        cx.run_until_parked();
        let marker = cx.debug_bounds("marker").expect("drawn");
        assert_eq!(marker.size.width, px(400.));
        let content = cx.debug_bounds("marker-content").expect("drawn");
        assert!((content.center().x - marker.center().x).abs() <= px(1.), "{content:?} in {marker:?}");
        cx.simulate_click(marker.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(pressed.get(), 1);
    }
}
