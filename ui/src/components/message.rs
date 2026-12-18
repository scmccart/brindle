//! Follows: https://ui.shadcn.com/docs/components/message
//!
//! `Message` and `Bubble`: shadcn's message, one turn's content in a
//! bubble, with its actions in a footer under it.
//!
//! A [`Bubble`] is the `muted` or the `ghost` variant ([`BubbleVariant`]).
//! A muted bubble draws its content rounded and padded on the muted
//! colours; a ghost one draws no surface and no padding. A [`Message`]
//! puts the person's turn ([`From::User`]) in a muted bubble at the row's
//! end, as wide as its content up to four fifths of the row, and the other
//! side's ([`From::Assistant`]) in a ghost bubble at the row's start,
//! filling the row. The owner passes the text (or any element) as
//! children; a text keeps its line breaks and wraps long lines.
//!
//! The other side's long message can be drawn as several items of a list
//! (a [`MessageScroller`](crate::components::MessageScroller) re-lays out
//! only the item that changed), each a [`BubblePart`]: a ghost bubble has
//! no edges to draw, and fills its row, so its parts line up whatever each
//! part's text. A person's message is one [`BubblePart::Whole`] bubble
//! whatever its size, so it fits its text as one (a muted bubble's parts
//! would each fit their own, and the bubble would change width at a
//! blank line); a muted bubble's first part still rounds and pads only
//! its top, the last only its bottom, the middle ones neither.
//!
//! Actions (a copy button, say) go in the message's footer, under the
//! bubble of a whole message or its last part, always shown, as the
//! reference's `MessageFooter`/`MessageActions`. They are the owner's
//! buttons; the owner says whether each is a keyboard stop.

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, div, prelude::FluentBuilder, relative, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::theme::{ActiveTheme, Tokens};

/// Whose turn a message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// The person at the keyboard: at the end, in a muted bubble.
    User,
    /// The other side: at the start, in a ghost bubble.
    Assistant,
}

impl From {
    /// The bubble a side's message is drawn in.
    pub fn variant(self) -> BubbleVariant {
        match self {
            From::User => BubbleVariant::Muted,
            From::Assistant => BubbleVariant::Ghost,
        }
    }
}

/// A bubble's variant (the reference's `variant`, the two Brindle uses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BubbleVariant {
    /// Rounded and padded on the muted colours.
    Muted,
    /// No surface and no padding.
    Ghost,
}

/// Which part of a bubble an item draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BubblePart {
    /// The whole bubble.
    #[default]
    Whole,
    First,
    Middle,
    Last,
}

/// Which outer edges a part draws: its rounded corners and padding at the
/// top and at the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BubbleEdges {
    pub top: bool,
    pub bottom: bool,
}

impl BubblePart {
    pub fn edges(self) -> BubbleEdges {
        match self {
            BubblePart::Whole => BubbleEdges { top: true, bottom: true },
            BubblePart::First => BubbleEdges { top: true, bottom: false },
            BubblePart::Middle => BubbleEdges { top: false, bottom: false },
            BubblePart::Last => BubbleEdges { top: false, bottom: true },
        }
    }
}

/// A bubble's colours: the muted surface, or none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BubbleStyle {
    pub background: Option<gpui::Hsla>,
    pub foreground: gpui::Hsla,
}

/// `bg-muted text-foreground` for a muted bubble; a ghost one in the
/// foreground on no surface.
pub fn bubble_style(variant: BubbleVariant, t: &Tokens) -> BubbleStyle {
    match variant {
        BubbleVariant::Muted => BubbleStyle { background: Some(t.muted), foreground: t.foreground },
        BubbleVariant::Ghost => BubbleStyle { background: None, foreground: t.foreground },
    }
}

/// A bubble, or a part of one. Its children are the content.
#[derive(IntoElement)]
pub struct Bubble {
    variant: BubbleVariant,
    part: BubblePart,
    children: Vec<AnyElement>,
}

impl Bubble {
    pub fn new(variant: BubbleVariant) -> Self {
        Self { variant, part: BubblePart::Whole, children: Vec::new() }
    }

    pub fn part(mut self, part: BubblePart) -> Self {
        self.part = part;
        self
    }
}

impl ParentElement for Bubble {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Bubble {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &cx.ui_theme();
        let style = bubble_style(self.variant, t);
        let edges = self.part.edges();
        let radius = t.radius_xl();
        let bubble = div()
            .debug_selector(|| "bubble".into())
            .flex()
            .flex_col()
            .min_w_0()
            .text_size(rems(0.875))
            .text_color(style.foreground)
            .children(self.children);
        match (self.variant, style.background) {
            // Vega: rounded-xl px-3 py-2, its outer edges only.
            (BubbleVariant::Muted, Some(background)) => bubble
                .px_3()
                .when(edges.top, |d| d.pt_2().rounded_t(radius))
                .when(edges.bottom, |d| d.pb_2().rounded_b(radius))
                .bg(background),
            (BubbleVariant::Muted, None) | (BubbleVariant::Ghost, _) => bubble,
        }
    }
}

/// One message: a [`Bubble`] aligned to its side, and its footer of
/// actions under it. The person's bubble is as wide as its content, up to
/// four fifths of the row; the other side's fills the row, so every part
/// of a message drawn in parts has the same width and start.
#[derive(IntoElement)]
pub struct Message {
    id: ElementId,
    from: From,
    part: BubblePart,
    children: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    author: Option<SharedString>,
    spoken: Option<SharedString>,
}

/// The author a message is named by unless its owner names one: `You`
/// for the person, `Assistant` for the other side.
pub fn default_author(from: From) -> &'static str {
    match from {
        From::User => "You",
        From::Assistant => "Assistant",
    }
}

/// A message's node: an article named by its author, its plain text one
/// synthetic label child ([`Message::spoken`]).
pub fn message_semantics(author: &SharedString) -> Semantics {
    Semantics::new(Role::Article).name(author.clone())
}

impl Message {
    /// `id` is unique among the messages of one list.
    pub fn new(id: impl Into<ElementId>, from: From) -> Self {
        Self {
            id: id.into(),
            from,
            part: BubblePart::Whole,
            children: Vec::new(),
            actions: Vec::new(),
            author: None,
            spoken: None,
        }
    }

    /// Who wrote it, as assistive technology names the message (the
    /// agent's name); [`default_author`] otherwise.
    pub fn author(mut self, author: impl Into<SharedString>) -> Self {
        self.author = Some(author.into());
        self
    }

    /// The message's plain text, read as one label under its node. The
    /// owner gives it only while the window's tree is active
    /// (`window.is_a11y_active()`), so a frame without assistive
    /// technology builds no text. A message drawn in parts carries its
    /// node, and the whole text, on its first part.
    pub fn spoken(mut self, text: Option<SharedString>) -> Self {
        self.spoken = text;
        self
    }

    /// A message of plain text.
    pub fn text(id: impl Into<ElementId>, from: From, text: impl Into<SharedString>) -> Self {
        Self::new(id, from).child(text.into())
    }

    pub fn part(mut self, part: BubblePart) -> Self {
        self.part = part;
        self
    }

    /// An action in the footer under the bubble (of a whole message or its
    /// last part).
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl ParentElement for Message {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Message {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let edges = self.part.edges();
        let user = self.from == From::User;
        let footer = (edges.bottom && !self.actions.is_empty()).then(|| {
            div()
                .debug_selector(|| "message-footer".into())
                .flex()
                .items_center()
                .gap_1()
                .pt_1()
                .when(user, |d| d.justify_end())
                .children(self.actions)
        });
        // The row: is-user justify-end, is-assistant justify-start; py-2
        // between messages, none between the parts of one.
        let author = self.author.unwrap_or_else(|| default_author(self.from).into());
        let spoken = self.spoken;
        div()
            .id(self.id)
            .when(edges.top, |d| d.semantics(&message_semantics(&author)).text_child(spoken))
            .flex()
            .w_full()
            .when(user, |d| d.justify_end())
            .when(edges.top, |d| d.pt_2())
            .when(edges.bottom, |d| d.pb_2())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .map(|d| if user { d.max_w(relative(0.8)).items_end() } else { d.w_full() })
                    .child(Bubble::new(self.from.variant()).part(self.part).children(self.children))
                    .children(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, TestAppContext, px};

    use super::*;
    use crate::theme::Tokens;
    use crate::test_support;

    #[test]
    fn parts_draw_only_their_outer_edges() {
        assert_eq!(BubblePart::Whole.edges(), BubbleEdges { top: true, bottom: true });
        assert_eq!(BubblePart::First.edges(), BubbleEdges { top: true, bottom: false });
        assert_eq!(BubblePart::Middle.edges(), BubbleEdges { top: false, bottom: false });
        assert_eq!(BubblePart::Last.edges(), BubbleEdges { top: false, bottom: true });
    }

    #[test]
    fn the_person_is_muted_and_the_agent_on_no_surface() {
        let t = Tokens::neutral_dark();
        assert_eq!(From::User.variant(), BubbleVariant::Muted);
        assert_eq!(From::Assistant.variant(), BubbleVariant::Ghost);
        assert_eq!(
            bubble_style(BubbleVariant::Muted, &t),
            BubbleStyle { background: Some(t.muted), foreground: t.foreground }
        );
        assert_eq!(bubble_style(BubbleVariant::Ghost, &t).background, None);
    }

    /// The row width the width rule's tests use, and what a muted bubble's
    /// text gets of it: px-4 on each side.
    const ROW: f32 = 600.;

    /// Messages in a `ROW`-wide column, each child's text under its
    /// selector.
    struct Rows(Vec<(&'static str, From, BubblePart, &'static str)>, bool);

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let with_action = self.1;
            div().w(px(ROW)).flex().flex_col().children(self.0.iter().enumerate().map(
                move |(ix, &(selector, from, part, text))| {
                    Message::new(("m", ix), from)
                        .part(part)
                        .child(div().debug_selector(move || selector.into()).child(text))
                        .when(with_action, |m| m.action(div().debug_selector(|| "action".into()).size(px(12.))))
                },
            ))
        }
    }

    fn draw(
        rows: Vec<(&'static str, From, BubblePart, &'static str)>,
        action: bool,
    ) -> &'static mut gpui::VisualTestContext {
        let mut app: TestAppContext = test_support::app();
        let (_, cx) = app.add_window_view(move |_, _| Rows(rows, action));
        let cx: &'static mut gpui::VisualTestContext = Box::leak(Box::new(cx.clone()));
        cx.run_until_parked();
        cx
    }

    /// The spec's "Parts of different lengths": both parts of an agent's
    /// message start at the row's start and are as wide as the row.
    #[test]
    fn an_agents_parts_line_up_at_the_rows_width() {
        let long = "a paragraph much wider than the row it sits in, which has to wrap inside the bubble \
                    rather than widen it, and goes on for a good while longer than that";
        let cx = draw(
            vec![
                ("short", From::Assistant, BubblePart::First, "short"),
                ("long", From::Assistant, BubblePart::Last, long),
            ],
            false,
        );
        let short = cx.debug_bounds("short").expect("drawn");
        let long = cx.debug_bounds("long").expect("drawn");
        assert_eq!((short.left(), short.size.width), (px(0.), px(ROW)), "{short:?}");
        assert_eq!((short.left(), short.right()), (long.left(), long.right()));
        assert!(long.size.height > short.size.height, "the paragraph wraps: {long:?}");
    }

    /// The spec's "The other side fills the row", "The person's bubble
    /// fits its text" and "Muted at the end"/"Ghost fills the row".
    #[test]
    fn the_agent_fills_the_row_and_the_person_fits_the_text() {
        let cx = draw(
            vec![("agent", From::Assistant, BubblePart::Whole, "ok"), ("user", From::User, BubblePart::Whole, "ok")],
            false,
        );
        let agent = cx.debug_bounds("agent").expect("drawn");
        let user = cx.debug_bounds("user").expect("drawn");
        assert_eq!((agent.left(), agent.size.width), (px(0.), px(ROW)), "no padding: {agent:?}");
        assert!(user.size.width < px(ROW / 2.), "{user:?}");
        assert_eq!(user.right(), px(ROW - 12.), "inside px-3: {user:?}");
    }

    /// `agents-user-bubble-one-part` 2.1: the person's one whole bubble
    /// holding a paragraph wider than the row, a blank line and `ok` is as
    /// wide as the bubble goes, four fifths of the row (480 px of 600),
    /// and ends where a short message's does, at the row's end.
    #[test]
    fn a_long_message_of_the_person_is_one_bubble_four_fifths_wide() {
        let long = "a paragraph much wider than the row it sits in, which has to wrap inside the bubble \
                    rather than widen it, and goes on for a good while longer than that, past one row of \
                    text and onto the next, with room to spare for the blank line below it\n\nok";
        let cx = draw(
            vec![("long", From::User, BubblePart::Whole, long), ("short", From::User, BubblePart::Whole, "ok")],
            false,
        );
        let long = cx.debug_bounds("long").expect("drawn");
        let short = cx.debug_bounds("short").expect("drawn");
        assert_eq!(long.right(), short.right(), "ends at the row's end: {long:?} {short:?}");
        let bubble = long.size.width + px(24.);
        assert_eq!(bubble, px(ROW * 0.8), "the bubble is four fifths of the row: {long:?}");
        assert!(long.size.height > short.size.height * 4., "the text wraps and keeps its blank line: {long:?}");
    }

    /// The spec's "Actions in the footer": shown under the content with
    /// the pointer elsewhere.
    #[test]
    fn actions_show_in_the_footer_always() {
        let cx = draw(vec![("agent", From::Assistant, BubblePart::Whole, "hello")], true);
        let agent = cx.debug_bounds("agent").expect("drawn");
        let action = cx.debug_bounds("action").expect("always drawn");
        assert!(action.top() >= agent.bottom());
    }
}
