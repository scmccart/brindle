//! Follows: https://ui.shadcn.com/docs/components/empty
//!
//! `Empty`: shadcn's empty state, centred in its area: an optional media
//! icon (`EmptyMedia variant="icon"`: a `size-10` `rounded-lg` square on
//! `muted` holding a `size-6` icon), the title (`text-lg font-medium`), an
//! optional description (muted `text-sm/relaxed`), then the owner's
//! content (`EmptyContent`: its buttons, `gap-4 text-sm`). The frame is
//! `gap-4 p-12` with no border (the reference's `border-dashed` draws only
//! with a `border` class the owner adds; an agent zone's choosing screen
//! adds none).
//!
//! Accessibility: no role (shadcn's Empty is a `div`); its actions are
//! buttons.

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, relative,
    rems,
};

use crate::icon::{Icon, IconElement};
use crate::theme::ActiveTheme;

/// An empty state.
#[derive(IntoElement)]
pub struct Empty {
    icon: Option<Icon>,
    title: SharedString,
    description: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl Empty {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { icon: None, title: title.into(), description: None, children: Vec::new() }
    }

    /// The media icon above the title.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }
}

impl ParentElement for Empty {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Empty {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let media = self.icon.map(|icon| {
            div()
                .debug_selector(|| "ui-empty-media".into())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(rems(2.5))
                .rounded(t.radius_lg())
                .bg(t.muted)
                .child(IconElement::new(icon).size(rems(1.5)).color(t.foreground))
        });
        let header = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .max_w(rems(24.))
            .text_center()
            .children(media)
            .child(
                div()
                    .debug_selector(|| "ui-empty-title".into())
                    .text_size(rems(1.125))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(self.title),
            )
            .children(self.description.map(|description| {
                div()
                    .debug_selector(|| "ui-empty-description".into())
                    .text_size(rems(0.875))
                    .line_height(relative(1.625))
                    .text_color(t.muted_foreground)
                    .child(description)
            }));
        div()
            .debug_selector(|| "ui-empty".into())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p(rems(3.))
            .size_full()
            .min_w_0()
            .child(header)
            .child(
                div()
                    .debug_selector(|| "ui-empty-content".into())
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .text_size(rems(0.875))
                    .children(self.children),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, px};

    use super::*;
    use crate::components::Button;
    use crate::test_support;

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(600.)).h(px(400.)).child(
                Empty::new("Choose a conversation")
                    .icon(Icon::FileText)
                    .description("Pick one to go on with, or start a new one.")
                    .child(div().debug_selector(|| "buttons".into()).flex().gap_2().child(Button::new("a", "Conversations")).child(Button::new("b", "New"))),
            )
        }
    }

    /// The spec's "Title and buttons": the media above the title, the
    /// title above its description, the buttons under both, all centred.
    #[test]
    fn the_title_is_above_its_description_and_the_buttons_under_both() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host);
        cx.run_until_parked();
        let mut at = |selector: &'static str| cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} drawn"));
        let (media, title, description, buttons) = (at("ui-empty-media"), at("ui-empty-title"), at("ui-empty-description"), at("buttons"));
        assert!(media.bottom() <= title.top() && title.bottom() <= description.top() && description.bottom() <= buttons.top());
        assert_eq!(media.size.width, px(40.));
        let centre = |b: gpui::Bounds<gpui::Pixels>| (f32::from(b.center().x) - 300.).abs() <= 1.;
        assert!(centre(title) && centre(buttons), "{title:?} {buttons:?}");
    }
}
