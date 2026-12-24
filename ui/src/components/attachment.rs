//! Follows: https://ui.shadcn.com/docs/components/attachment
//!
//! `Attachment`: shadcn's attachment, a file shown as a rounded, bordered
//! box: media (an icon in a small square on `muted`, or a picture covering
//! that square), a title cut with an ellipsis, an optional muted
//! description, and the owner's actions at its end. [`AttachmentState`]:
//! `Done`, `Uploading` (its title shimmers at the owner's position, the
//! owner stepping it as for any shimmer) or `Error` (its border and
//! description in the destructive colour). [`AttachmentSize::Sm`] is the
//! small size (`text-xs`, a `size-6` square). An action is the owner's
//! button, which asks the owner; the attachment itself takes no focus,
//! and a press on it ([`Attachment::on_press`]) asks the owner too.
//!
//! Brindle addition (G37): `AttachmentSize::Inline`, an attachment within a
//! line of text, below the reference's smallest size (`xs`): its icon with no
//! square around it, and its title, in a `rounded-sm` bordered box no taller
//! than its line and as wide as its title, cut at the width it is given (an
//! inline token in a text area's text, which is one too).

use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, prelude::FluentBuilder, px, relative, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::{Shimmer, one_line};
use crate::icon::{Icon, IconElement};
use crate::theme::ActiveTheme;

/// An attachment's state (shadcn's `state`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AttachmentState {
    #[default]
    Done,
    /// On its way: the title shimmers ([`Attachment::shimmer`]).
    Uploading,
    Error,
}

/// An attachment's size (shadcn's `size`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AttachmentSize {
    #[default]
    Default,
    Sm,
    /// Within a line of text (G37): the icon and the title alone; it draws
    /// no picture.
    Inline,
}

type OnPress = Box<dyn Fn(&mut Window, &mut App) + 'static>;

/// An attachment.
#[derive(IntoElement)]
pub struct Attachment {
    id: ElementId,
    icon: Icon,
    picture: Option<Arc<gpui::Image>>,
    title: SharedString,
    description: Option<SharedString>,
    state: AttachmentState,
    position: f32,
    size: AttachmentSize,
    actions: Vec<AnyElement>,
    on_press: Option<OnPress>,
}

impl Attachment {
    /// An attachment titled `title`, its media `icon`.
    pub fn new(id: impl Into<ElementId>, icon: Icon, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            picture: None,
            title: title.into(),
            description: None,
            state: AttachmentState::Done,
            position: 0.,
            size: AttachmentSize::Default,
            actions: Vec::new(),
            on_press: None,
        }
    }

    /// A picture covering the media square, the icon showing while it
    /// can't be drawn.
    pub fn picture(mut self, picture: Option<Arc<gpui::Image>>) -> Self {
        self.picture = picture;
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn state(mut self, state: AttachmentState) -> Self {
        self.state = state;
        self
    }

    /// Where an uploading title's shimmer is (0 to 1), the owner stepping
    /// it.
    pub fn shimmer(mut self, position: f32) -> Self {
        self.position = position;
        self
    }

    pub fn size(mut self, size: AttachmentSize) -> Self {
        self.size = size;
        self
    }

    /// An action at its end: the owner's button.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// A primary press on the attachment (not on an action) asks the owner.
    pub fn on_press(mut self, on_press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Box::new(on_press));
        self
    }
}

/// An attachment's node: a group named by its title, its description (a
/// size, an error) the group's, holding its actions (remove).
pub fn attachment_semantics(title: &SharedString, description: Option<&SharedString>) -> Semantics {
    Semantics::new(Role::Group).name(title.clone()).maybe_description(description.cloned())
}

impl RenderOnce for Attachment {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let (square, text, icon_size) = match self.size {
            AttachmentSize::Default => (rems(2.), rems(0.875), rems(1.)),
            AttachmentSize::Sm => (rems(1.5), rems(0.75), rems(0.875)),
            // The icon's own square, a step below `xs`'s `size-3.5`.
            AttachmentSize::Inline => (rems(0.75), rems(0.75), rems(0.75)),
        };
        let inline = self.size == AttachmentSize::Inline;
        let error = matches!(self.state, AttachmentState::Error);
        let semantics = attachment_semantics(&self.title, self.description.as_ref());
        let icon = self.icon;
        let muted = t.muted_foreground;
        let media = div()
            .debug_selector(|| "attachment-media".into())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(square)
            .when(!inline, |d| d.rounded(t.radius_md()).bg(t.muted))
            .overflow_hidden()
            .child(match self.picture.filter(|_| !inline) {
                Some(picture) => gpui::img(picture)
                    .debug_selector(|| "attachment-picture".into())
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .with_fallback(move || IconElement::new(icon).size(icon_size).color(muted).into_any_element())
                    .with_loading(move || IconElement::new(icon).size(icon_size).color(muted).into_any_element())
                    .into_any_element(),
                None => IconElement::new(icon).size(icon_size).color(muted).into_any_element(),
            });
        let title = match self.state {
            AttachmentState::Uploading => div()
                .debug_selector(|| "attachment-shimmer".into())
                .min_w_0()
                .child(Shimmer::new(self.title).position(self.position))
                .into_any_element(),
            AttachmentState::Done | AttachmentState::Error => {
                div()
                    .debug_selector(|| "attachment-title".into())
                    .flex_1()
                    // As wide as its text, when nothing else sets a width.
                    .when(inline, |d| d.flex_initial())
                    .min_w_0()
                    .truncate()
                    .text_color(t.foreground)
                    .child(one_line(self.title))
                    .into_any_element()
            }
        };
        let description = self.description.map(|description| {
            div()
                .debug_selector(|| "attachment-description".into())
                .flex_none()
                .whitespace_nowrap()
                .text_color(if error { t.destructive } else { muted })
                .child(description)
        });
        let on_press = self.on_press;
        div()
            .id(self.id)
            .semantics(&semantics)
            .debug_selector(|| "attachment".into())
            .flex()
            .items_center()
            .min_w_0()
            .map(|d| match self.size {
                AttachmentSize::Default | AttachmentSize::Sm => {
                    d.gap_2().max_w(rems(16.)).p_1().pr_2().rounded(t.radius_lg())
                }
                // A pixel clear of the text on each side, and under the
                // line's height, so two rows of them stay apart.
                AttachmentSize::Inline => d
                    .gap_1()
                    .max_w_full()
                    .h(rems(1.25))
                    .max_h_full()
                    .overflow_hidden()
                    .mx(px(1.))
                    .px_1()
                    .line_height(relative(1.25))
                    .rounded(t.radius_sm()),
            })
            .border_1()
            .border_color(if error { t.destructive } else { t.border })
            .text_size(text)
            .when_some(on_press, |d, on_press| {
                d.cursor_pointer().on_click(move |event, window, cx| {
                    if event.standard_click() {
                        on_press(window, cx);
                    }
                })
            })
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(media)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .flex_1()
                    .when(inline, |d| d.flex_initial())
                    .child(title)
                    .children(description),
            )
            .children(self.actions)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{Context, Modifiers, Render};

    use super::*;
    use crate::components::Button;
    use crate::style::{ButtonSize, ButtonVariant};
    use crate::test_support;

    struct Host {
        state: AttachmentState,
        removed: Rc<Cell<usize>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let removed = self.removed.clone();
            div().w(px(300.)).child(
                Attachment::new("a", Icon::Image, "shot.png").description("PNG · 2 KiB").state(self.state).action(
                    div().debug_selector(|| "attachment-remove".into()).child(
                        Button::icon_only("remove", Icon::X, "Remove")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconXs)
                            .on_click(move |_, _, _| removed.set(removed.get() + 1)),
                    ),
                ),
            )
        }
    }

    /// The spec's "Attachments": uploading shimmers its title; a press on
    /// remove asks the owner; error draws the description destructive.
    #[test]
    fn uploading_shimmers_and_remove_asks_the_owner() {
        let mut app = test_support::app();
        let removed = Rc::new(Cell::new(0));
        let (_, cx) = app.add_window_view({
            let removed = removed.clone();
            move |_, _| Host { state: AttachmentState::Uploading, removed }
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("attachment-shimmer").is_some(), "the title shimmers");
        let media = cx.debug_bounds("attachment-media").expect("drawn");
        assert_eq!(media.size.width, media.size.height, "a square");
        let remove = cx.debug_bounds("attachment-remove").expect("drawn");
        cx.simulate_click(remove.center(), Modifiers::none());
        assert_eq!(removed.get(), 1, "the owner is asked");
    }

    #[test]
    fn done_shows_its_title() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host { state: AttachmentState::Done, removed: Rc::default() });
        cx.run_until_parked();
        assert!(cx.debug_bounds("attachment-title").is_some());
        assert!(cx.debug_bounds("attachment-description").is_some());
    }

    /// A done attachment titled `title`, 300px wide.
    struct Titled(&'static str);

    impl Render for Titled {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(300.)).child(Attachment::new("a", Icon::Image, self.0).description("PNG · 2 KiB"))
        }
    }

    /// The title's and the attachment's bounds.
    fn titled(title: &'static str) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(move |_, _| Titled(title));
        cx.run_until_parked();
        (cx.debug_bounds("attachment-title").expect("drawn"), cx.debug_bounds("attachment").expect("drawn"))
    }

    /// An inline attachment titled `title` in a line `line` high and `width`
    /// wide, as a text area lays out its tokens.
    struct Line {
        title: &'static str,
        width: f32,
        line: f32,
    }

    impl Render for Line {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().items_center().w(px(self.width)).h(px(self.line)).child(
                Attachment::new("a", Icon::FileText, self.title).size(AttachmentSize::Inline),
            )
        }
    }

    /// OpenSpec change `agents-prompt-paste-attachment`, the spec's "Inline
    /// attachment tokens": an icon and a title in a box as wide as they are,
    /// never past its line or taller than it, the title cut.
    #[test]
    fn an_inline_attachment_stays_within_its_line() {
        let drawn = |title, width, line| {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(move |_, _| Line { title, width, line });
            cx.run_until_parked();
            ["attachment", "attachment-media", "attachment-title"].map(|part| cx.debug_bounds(part).expect("drawn"))
        };
        let [whole, icon, title] = drawn("log", 300., 24.);
        // 1.25rem high in its line; no square around the icon.
        assert_eq!((whole.size.height, icon.size), (px(20.), gpui::size(px(12.), px(12.))));
        assert!(whole.size.width < px(60.) && whole.contains(&title.origin) && title.right() < whole.right());
        assert!(whole.top() >= px(0.) && whole.bottom() <= px(24.), "{whole:?}");
        let [short, ..] = drawn("log", 300., 10.);
        assert_eq!(short.size.height, px(10.));
        let [cut, _, title] = drawn("a title far longer than the line it is in", 100., 24.);
        assert!(cut.right() <= px(100.) && title.right() <= cut.right(), "{title:?} in {cut:?}");
    }

    /// OpenSpec change `ui-truncate-labels` 2.3: a title holding line
    /// breaks, too long for the attachment, is one line high and cut
    /// inside it.
    #[test]
    fn a_title_of_several_lines_is_one_line_high_and_cut_inside_the_attachment() {
        let (one, _) = titled("shot.png");
        let (many, attachment) =
            titled("a screenshot of the whole window\nwith a name of several lines\nthat is far too long.png");
        assert_eq!(many.size.height, one.size.height, "{many:?}");
        assert!(attachment.contains(&many.origin) && many.right() <= attachment.right(), "{many:?} in {attachment:?}");
    }
}
