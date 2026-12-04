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

use gpui::{
    AnyElement, App, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::icon::{Icon, IconElement};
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
        }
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

impl RenderOnce for Item {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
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
                .child(
                    IconElement::new(media.icon)
                        .size(rems(1.))
                        .color(media.color.unwrap_or(t.foreground)),
                )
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
        let (inline, below) = if self.footer {
            (None, actions)
        } else {
            (actions, None)
        };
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
            .when_some(selector, |d, selector| {
                d.debug_selector(move || selector.into())
            })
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
        match self.size {
            ItemSize::Default => frame.p_4().gap_4(),
            ItemSize::Sm => frame.py_3().px_4().gap_2p5(),
            ItemSize::Xs => frame.py_2().px_3().gap_2(),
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
                    .action(
                        div()
                            .debug_selector(|| "reject".into())
                            .w(px(60.))
                            .h(px(24.)),
                    )
                    .action(
                        div()
                            .debug_selector(|| "allow".into())
                            .w(px(60.))
                            .h(px(24.)),
                    ),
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
