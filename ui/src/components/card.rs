//! Follows: https://ui.shadcn.com/docs/components/card
//!
//! `Card` and `CardHeader`: shadcn's Card, compact, for a titled pane.
//! `CardContent` is shadcn's padded content, for a card holding a form or
//! a preview (an agent's question, `agents-form-elicitation`), and
//! `CardDescription` its muted line, under the title in the header
//! ([`CardHeader::description`]; a host's in the settings dialog's Usage
//! section, `agents-usage-ledger`). `CardFooter` is shadcn's footer row of
//! a card's buttons (a question's `Cancel`, `Back` and `Next`,
//! `agents-question-steps`).
//!
//! A `RenderOnce` builder, like the other components: the owner passes the
//! header, the content and the colours on each render. A card is a
//! bordered, rounded surface (`card_style`) with an optional header (a
//! one-line row of a leading adornment, the title, and an action slot, and
//! under it an optional description) over its content, which fills the
//! rest of the card with no padding of its own.
//! It knows nothing of what it holds: an app drawing a terminal in it
//! passes the terminal's colours ([`Card::colors`]).
//!
//! **Rounded corners over content.** gpui 0.2.2 clips to rectangles only,
//! so a content that paints a square background to its box (a terminal)
//! would show past the rounded border. The card paints, after its
//! children and before its border (gpui draws a box's border after its
//! children), the four pieces outside its rounded edge in the surround
//! colour, the one the card sits on ([`corner_cutouts`]). The content is
//! untouched and needs no clipping. The pieces are paint only: a press on
//! one reaches what is beneath, the content.
//!
//! **Ring.** With `ring(true)` the card draws the focus ring, a 3px band
//! just outside its border that takes no room. The owner decides when (a
//! focused pane, from the keyboard: [`shows_ring`](crate::shows_ring)).
//! Nothing is clipped round the card, so the ring needs room outside it
//! (a gap between cards).
//!
//! Accessibility: no role (shadcn's Card is a `div`); its id is for its
//! state, and its controls are their own nodes.

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, Hsla, InteractiveElement, Interactivity, IntoElement, ParentElement,
    PathBuilder, Pixels, Point, Refineable, RenderOnce, SharedString, Stateful, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, canvas, div, point, prelude::FluentBuilder, px, FontWeight,
};

use crate::components::badge::{Badge, TitleText, title_and_badge};
use crate::components::{EdgeBar, FocusRing};
use crate::style::{CardColors, CardStyle, card_style};
use crate::theme::ActiveTheme;

/// A card's header row: an optional leading adornment (a status dot), the
/// title, cut with an ellipsis when the row is narrow, and an optional
/// action slot at its end, over a border line.
///
/// It is a stateful element, so the owner can give it handlers of its own
/// (a press that focuses the pane, a context menu through
/// `ContextMenuTarget`); the card draws nothing interactive itself.
pub struct CardHeader {
    base: Stateful<Div>,
    leading: Vec<AnyElement>,
    title: SharedString,
    title_muted: bool,
    actions: Vec<AnyElement>,
    edge_bar: Option<EdgeBar>,
    badge: Option<Badge>,
    description: Option<CardDescription>,
}

impl CardHeader {
    /// A header with no title. `id` keys its handlers.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            base: div().id(id),
            leading: Vec::new(),
            title: SharedString::default(),
            title_muted: false,
            actions: Vec::new(),
            edge_bar: None,
            badge: None,
            description: None,
        }
    }

    /// shadcn's `CardDescription` under the title row, wrapping; the header
    /// grows to hold it.
    pub fn description(mut self, description: CardDescription) -> Self {
        self.description = Some(description);
        self
    }

    /// A badge right after the title, cut only once the title is down to
    /// its first [`TITLE_KEEPS`](crate::TITLE_KEEPS) characters, as on a
    /// tab trigger ([`Badge`]); the header keeps its height.
    pub fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
        self
    }

    /// Something before the title: a status dot, an icon. It keeps its size
    /// when the title is cut.
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading.push(element.into_any_element());
        self
    }

    /// The title, in the card's text colour, on one line cut with an
    /// ellipsis at the room left (`min_w_0().truncate()`).
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// Draws the title in the card's muted colour instead (an inactive
    /// pane's).
    pub fn title_muted(mut self, muted: bool) -> Self {
        self.title_muted = muted;
        self
    }

    /// Something at the header's end, in the card's muted colour: icon
    /// buttons. Each call adds one, in order.
    pub fn action(mut self, element: impl IntoElement) -> Self {
        self.actions.push(element.into_any_element());
        self
    }

    /// A bar along the header's bottom edge (a progress bar); the header
    /// keeps its height ([`EdgeBar`]).
    pub fn edge_bar(mut self, bar: EdgeBar) -> Self {
        self.edge_bar = Some(bar);
        self
    }

    /// The header row in style `s`.
    fn build(self, s: &CardStyle, window: &mut Window, cx: &App) -> Stateful<Div> {
        let Self { mut base, leading, title, title_muted, actions, edge_bar, badge, description } = self;
        let text = TitleText { size: s.text_size, weight: FontWeight::NORMAL };
        let (title, badge) = title_and_badge(title, badge, text, window, cx);
        // The owner's refinements (a cursor), applied over the header's own.
        let owner = std::mem::take(base.style());
        let mut row: Vec<AnyElement> = leading;
        row.push(title.debug_selector(|| "card-title".into()).into_any_element());
        row.extend(badge);
        if !actions.is_empty() {
            // At the end, whether the title fills the row or (beside a
            // badge) only its own width.
            row.push(
                div().flex().flex_none().ml_auto().items_center().gap_0p5().text_color(s.muted).children(actions).into_any_element(),
            );
        }
        let header = match description {
            // The one compact row.
            None => base.flex().items_center().h(s.header_height).gap(s.header_gap).children(row),
            // The row, then the description under it (shadcn's header
            // grid's second row), as far from the end as the row's start
            // is from the start, and as far from the line below.
            Some(description) => base
                .flex()
                .flex_col()
                .child(div().flex().flex_none().items_center().h(s.header_height).gap(s.header_gap).children(row))
                .child(
                    div()
                        .pr(s.header_padding_left - s.header_padding_right)
                        .pb(s.header_padding_left)
                        .child(description.element(s.muted)),
                ),
        };
        let mut header = header
            .flex_none()
            .pl(s.header_padding_left)
            .pr(s.header_padding_right)
            .border_b(s.border_width)
            .border_color(s.border)
            .text_size(s.text_size)
            .text_color(if title_muted { s.muted } else { s.text })
            // Over the bottom edge, above the border line; the header's
            // bottom corners are square.
            .when_some(edge_bar, |d, bar| d.relative().child(bar.element(px(0.))));
        header.style().refine(&owner);
        header
    }
}

impl InteractiveElement for CardHeader {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

/// The owner's refinements (a cursor, say) win over the header's own.
impl Styled for CardHeader {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl StatefulInteractiveElement for CardHeader {}

type BoundsHandler = Box<dyn Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static>;

/// A card. Build it with [`Card::new`], give it a header, content and
/// colours, refine its layout through `Styled` (`size_full`, `flex_1`),
/// and render it.
#[derive(IntoElement)]
pub struct Card {
    id: ElementId,
    header: Option<CardHeader>,
    content: Vec<AnyElement>,
    colors: CardColors,
    ring: bool,
    on_header_bounds: Option<BoundsHandler>,
    style: StyleRefinement,
}

impl Card {
    /// A card with no header and no content. `id` names it among its
    /// siblings.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            header: None,
            content: Vec::new(),
            colors: CardColors::default(),
            ring: false,
            on_header_bounds: None,
            style: StyleRefinement::default(),
        }
    }

    /// The header row. Without one the content fills the whole card inside
    /// its border.
    pub fn header(mut self, header: CardHeader) -> Self {
        self.header = Some(header);
        self
    }

    /// Content, below the header. It fills the rest of the card, with no
    /// padding of its own.
    pub fn child(mut self, element: impl IntoElement) -> Self {
        self.content.push(element.into_any_element());
        self
    }

    pub fn children(mut self, elements: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.content.extend(elements.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// The card's own colours; those left `None` come from the tokens.
    pub fn colors(mut self, colors: CardColors) -> Self {
        self.colors = colors;
        self
    }

    /// Draws the focus ring just outside the border.
    pub fn ring(mut self, shown: bool) -> Self {
        self.ring = shown;
        self
    }

    /// Told where the header was laid out, in window coordinates, on every
    /// frame it is drawn (during prepaint, so it must not notify): for
    /// placing a menu below it, say.
    pub fn on_header_bounds(mut self, handler: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_header_bounds = Some(Box::new(handler));
        self
    }
}

impl Styled for Card {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = card_style(&cx.ui_theme()).with_colors(self.colors);
        let radius = s.radius.to_pixels(window.rem_size());
        let border = s.border_width;
        let surround = s.surround;
        let has_header = self.header.is_some();
        let on_header_bounds = self.on_header_bounds.filter(|_| has_header);
        let content = div().relative().flex_1().w_full().min_w_0().min_h_0().overflow_hidden().children(self.content);
        // Last, so it paints above the content; the border is painted after
        // every child, above it.
        let cutouts = canvas(|_, _, _| {}, move |bounds, (), window, _| paint_cutouts(bounds, radius, border, surround, window))
            .absolute()
            .top(-border)
            .right(-border)
            .bottom(-border)
            .left(-border);
        let mut card = div()
            .when_some(on_header_bounds, |d, on_bounds| {
                d.on_children_prepainted(move |bounds, window, cx| {
                    if let Some(header) = bounds.first() {
                        on_bounds(*header, window, cx);
                    }
                })
            })
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .bg(s.surface)
            .text_color(s.text)
            .border(border)
            .border_color(s.border)
            .rounded(radius)
            .when_some(self.header, |d, header| d.child(header.build(&s, window, cx)))
            .child(content)
            .child(cutouts);
        // The owner's layout refinements win over the component's.
        card.style().refine(&self.style);
        card.focus_ring(self.ring, s.ring, window)
    }
}

/// shadcn's `CardContent`: a card's content with the card's padding
/// (`px-6`, and the card's own `py-6`, which this card leaves to its
/// content), its parts a column `gap-6` apart.
#[derive(IntoElement, Default)]
pub struct CardContent {
    children: Vec<AnyElement>,
}

impl CardContent {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for CardContent {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for CardContent {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .debug_selector(|| "card-content".into())
            .flex()
            .flex_col()
            .gap_6()
            .p_6()
            .w_full()
            .min_w_0()
            .children(self.children)
    }
}

/// shadcn's `CardFooter` (`flex items-center`): a row of a card's buttons
/// and notes, the owner's at its start and, grouped apart from them, the
/// ones at its end (as shadcn's examples push a confirming button).
/// Without `px-6`, which this card's content already gives: the owner puts
/// the footer in the content, under the card's other parts.
#[derive(IntoElement, Default)]
pub struct CardFooter {
    start: Vec<AnyElement>,
    end: Vec<AnyElement>,
}

impl CardFooter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Something at the row's end, after the others (a confirming button).
    pub fn end(mut self, element: impl IntoElement) -> Self {
        self.end.push(element.into_any_element());
        self
    }
}

impl ParentElement for CardFooter {
    /// Children go at the row's start, in order.
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.start.extend(elements);
    }
}

impl RenderOnce for CardFooter {
    /// The end group comes first in the tree and is drawn first from the
    /// right (`flex-row-reverse`, `justify-between`), so a screen reader
    /// reaches the confirming buttons before the start's, which is the
    /// order the keyboard takes them in (a Cancel drawn first is the last
    /// stop).
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .debug_selector(|| "card-footer".into())
            .flex()
            .flex_row_reverse()
            .flex_wrap()
            .justify_between()
            .items_center()
            .gap_2()
            .w_full()
            .min_w_0()
            .child(div().flex().items_center().gap_2().children(self.end))
            .child(div().flex().flex_wrap().items_center().gap_2().children(self.start))
    }
}

/// shadcn's `CardDescription` (`cn-card-description`: muted `text-sm`),
/// wrapping. As in shadcn's anatomy it sits in the header under the title
/// ([`CardHeader::description`]), so it is no element of its own.
pub struct CardDescription(SharedString);

impl CardDescription {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(text.into())
    }

    /// The description in the card's muted colour.
    fn element(self, muted: Hsla) -> Div {
        div().debug_selector(|| "card-description".into()).w_full().min_w_0().text_sm().text_color(muted).child(self.0)
    }
}

/// One corner's piece outside a rounded border: the corner's square less a
/// quarter disc, as a closed path from the box's corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerCutout {
    /// The box's corner, then along the horizontal edge to where the
    /// rounding starts, then towards the disc's centre to the arc's start.
    pub corner: Point<Pixels>,
    pub along_edge: Point<Pixels>,
    pub arc_from: Point<Pixels>,
    /// The arc's end, on the line from the vertical edge's rounding start
    /// towards the disc's centre; the path then goes to that start and back
    /// to the corner.
    pub arc_to: Point<Pixels>,
    pub down_edge: Point<Pixels>,
    pub arc_radius: Pixels,
    /// The SVG sweep flag for the arc from `arc_from` to `arc_to`.
    pub sweep: bool,
}

/// The four pieces outside a box of `bounds` with corners of `radius`
/// and a border `border` wide, clockwise from the top left.
///
/// The radius is clamped to half the shorter side, as gpui clamps a
/// quad's. Each piece's arc runs through the middle of the border band
/// (radius less half the border), so the border drawn over it hides the
/// arc's anti-aliased edge and no seam shows between the two. Without a
/// radius there is nothing to cut.
pub fn corner_cutouts(bounds: Bounds<Pixels>, radius: Pixels, border: Pixels) -> Vec<CornerCutout> {
    let radius = radius.min(bounds.size.width / 2.).min(bounds.size.height / 2.);
    if radius <= px(0.) {
        return Vec::new();
    }
    let arc_radius = (radius - border / 2.).max(px(0.));
    let corners = [
        (bounds.origin, 1., 1.),
        (bounds.top_right(), -1., 1.),
        (bounds.bottom_right(), -1., -1.),
        (bounds.bottom_left(), 1., -1.),
    ];
    corners
        .into_iter()
        .map(|(corner, dx, dy): (Point<Pixels>, f32, f32)| {
            let at = |x: Pixels, y: Pixels| point(corner.x + x * dx, corner.y + y * dy);
            CornerCutout {
                corner,
                along_edge: at(radius, px(0.)),
                arc_from: at(radius, radius - arc_radius),
                arc_to: at(radius - arc_radius, radius),
                down_edge: at(px(0.), radius),
                arc_radius,
                // Towards the corner, which turns the other way on screen
                // in a mirrored corner.
                sweep: dx * dy < 0.,
            }
        })
        .collect()
}

/// Fills the [`corner_cutouts`] of `bounds` in `color`.
fn paint_cutouts(bounds: Bounds<Pixels>, radius: Pixels, border: Pixels, color: Hsla, window: &mut Window) {
    let cutouts = corner_cutouts(bounds, radius, border);
    if cutouts.is_empty() || color.is_transparent() {
        return;
    }
    let mut path = PathBuilder::fill();
    for cut in cutouts {
        path.move_to(cut.corner);
        path.line_to(cut.along_edge);
        path.line_to(cut.arc_from);
        path.arc_to(point(cut.arc_radius, cut.arc_radius), px(0.), false, cut.sweep, cut.arc_to);
        path.line_to(cut.down_edge);
        path.close();
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) }
    }

    /// Each corner's piece starts at the box's corner, runs `radius` along
    /// the horizontal edge and down the vertical one, and its arc lies in
    /// the middle of the border, curving towards the corner.
    #[test]
    fn cutouts_cover_each_corner_outside_the_rounded_edge() {
        let b = bounds(10., 20., 200., 100.);
        let cuts = corner_cutouts(b, px(10.), px(1.));
        assert_eq!(cuts.len(), 4);
        let top_left = cuts[0];
        assert_eq!(top_left.corner, point(px(10.), px(20.)));
        assert_eq!(top_left.along_edge, point(px(20.), px(20.)));
        assert_eq!(top_left.arc_from, point(px(20.), px(20.5)));
        assert_eq!(top_left.arc_to, point(px(10.5), px(30.)));
        assert_eq!(top_left.down_edge, point(px(10.), px(30.)));
        assert_eq!(top_left.arc_radius, px(9.5));
        assert!(!top_left.sweep);
        let bottom_right = cuts[2];
        assert_eq!(bottom_right.corner, point(px(210.), px(120.)));
        assert_eq!(bottom_right.along_edge, point(px(200.), px(120.)));
        assert_eq!(bottom_right.arc_from, point(px(200.), px(119.5)));
        assert_eq!(bottom_right.arc_to, point(px(209.5), px(110.)));
        assert!(!bottom_right.sweep);
        // The mirrored corners turn the other way.
        assert_eq!(cuts[1].corner, b.top_right());
        assert_eq!(cuts[3].corner, b.bottom_left());
        assert!(cuts[1].sweep && cuts[3].sweep);
        // Every point stays inside the box and inside its corner's square.
        for cut in &cuts {
            for p in [cut.corner, cut.along_edge, cut.arc_from, cut.arc_to, cut.down_edge] {
                assert!(b.contains(&p) || p.x == b.right() || p.y == b.bottom(), "{p:?} outside {b:?}");
                assert!((p.x - cut.corner.x).abs() <= px(10.) && (p.y - cut.corner.y).abs() <= px(10.), "{p:?}");
            }
            // The arc's ends lie straight above and beside the quarter
            // disc's centre, its radius away.
            let centre = point(cut.along_edge.x, cut.down_edge.y);
            for end in [cut.arc_from, cut.arc_to] {
                let (dx, dy) = ((end.x - centre.x).abs(), (end.y - centre.y).abs());
                assert_eq!(dx.max(dy), px(9.5), "{end:?} isn't on the arc round {centre:?}");
                assert_eq!(dx.min(dy), px(0.), "{end:?} isn't on the arc round {centre:?}");
            }
        }
    }

    struct Footer;

    impl gpui::Render for Footer {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let part = |name: &'static str| div().debug_selector(move || name.into()).w(px(60.)).h(px(24.));
            div().w(px(400.)).child(
                CardFooter::new().child(part("cancel")).child(part("note")).end(part("back")).end(part("next")),
            )
        }
    }

    /// The footer's start is at the row's left in order, its end group at
    /// the right in order, and the end group comes first in the tree so
    /// assistive technology reads the confirming buttons before the start's.
    #[test]
    fn a_footer_puts_its_start_left_and_its_end_group_right() {
        let mut app = crate::test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Footer);
        cx.run_until_parked();
        let mut at = |name: &'static str| cx.debug_bounds(name).unwrap_or_else(|| panic!("{name}"));
        let (cancel, note, back, next) = (at("cancel"), at("note"), at("back"), at("next"));
        assert!(cancel.left() < note.left() && note.right() <= back.left(), "start first, in order");
        assert!(back.right() <= next.left(), "the end group in order");
        assert!(next.right() > px(300.) && cancel.left() < px(10.), "{cancel:?} {next:?}");
    }

    /// A radius larger than half the shorter side is clamped, as gpui
    /// clamps a quad's; no radius cuts nothing; no border puts the arc on
    /// the edge.
    #[test]
    fn cutouts_clamp_the_radius_and_need_one() {
        let b = bounds(0., 0., 12., 40.);
        let cuts = corner_cutouts(b, px(20.), px(1.));
        assert_eq!(cuts[0].along_edge, point(px(6.), px(0.)));
        assert_eq!(cuts[0].arc_radius, px(5.5));
        assert!(corner_cutouts(b, px(0.), px(1.)).is_empty());
        assert_eq!(corner_cutouts(b, px(4.), px(0.))[0].arc_radius, px(4.));
        // A border wider than twice the radius leaves a square piece.
        assert_eq!(corner_cutouts(b, px(1.), px(4.))[0].arc_radius, px(0.));
    }

    /// A header with a title and an action, in a row `width` wide.
    struct Header {
        title: &'static str,
        width: f32,
    }

    impl gpui::Render for Header {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let action = div().debug_selector(|| "card-action".into()).w(px(24.)).h(px(24.));
            let header = CardHeader::new("header").debug_selector(|| "card-header".into()).title(self.title).action(action);
            div().w(px(self.width)).child(Card::new("card").header(header))
        }
    }

    /// The title's, the header's and the action's bounds, in that order.
    type Laid = [Bounds<Pixels>; 3];

    fn laid(cx: &mut gpui::VisualTestContext) -> Laid {
        ["card-title", "card-header", "card-action"].map(|selector| cx.debug_bounds(selector).expect("drawn"))
    }

    fn drawn_first(title: &'static str, width: f32) -> Laid {
        let mut app = crate::test_support::app();
        let (_, cx) = app.add_window_view(move |_, _| Header { title, width });
        laid(cx)
    }

    fn redraw(view: &gpui::Entity<Header>, cx: &mut gpui::VisualTestContext, width: f32) -> Laid {
        cx.update(|_, cx| {
            view.update(cx, |header, cx| {
                header.width = width;
                cx.notify();
            })
        });
        cx.run_until_parked();
        laid(cx)
    }

    const TITLE: &str = "a zone title much too long for a narrow header, so it has to be cut";

    /// The spec's "A label in a row that narrows": drawn 600px and then
    /// 160px wide, the title is one line inside the header, the action
    /// whole at the end, as had the header been drawn 160px wide first;
    /// and back at 600px, as at first.
    #[test]
    fn a_title_in_a_header_that_narrows_is_cut_inside_it() {
        let mut app = crate::test_support::app();
        let (view, cx) = app.add_window_view(|_, _| Header { title: TITLE, width: 600. });
        let wide = laid(cx);
        let narrow = redraw(&view, cx, 160.);
        let [title, header, action] = narrow;
        assert!(title.size.height < header.size.height, "one line: {title:?} in {header:?}");
        assert!(title.right() <= action.left(), "{title:?} before {action:?}");
        assert_eq!(action.size.width, px(24.), "{action:?}");
        assert!(action.right() <= header.right(), "{action:?} in {header:?}");
        assert_eq!(narrow, drawn_first(TITLE, 160.));
        assert_eq!(redraw(&view, cx, 600.), wide);
    }

    /// A header with a title, an action, and a description.
    struct Described;

    impl gpui::Render for Described {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let action = div().debug_selector(|| "card-action".into()).w(px(24.)).h(px(24.));
            let header = CardHeader::new("header")
                .debug_selector(|| "card-header".into())
                .title("Host")
                .action(action)
                .description(CardDescription::new("A description long enough to wrap onto more than one line here."));
            div().w(px(200.)).child(Card::new("card").header(header).child(div().debug_selector(|| "card-body".into()).h(px(10.))))
        }
    }

    /// As in shadcn's anatomy, the description is in the header, under the
    /// title row (which keeps its height) and before the content; it wraps
    /// and the header grows to hold it.
    #[test]
    fn a_description_is_in_the_header_under_the_title() {
        let mut app = crate::test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Described);
        let [title, header, action] = laid(cx);
        let description = cx.debug_bounds("card-description").expect("drawn");
        let body = cx.debug_bounds("card-body").expect("drawn");
        assert!(header.contains(&description.origin) && description.bottom() <= header.bottom(), "{description:?} in {header:?}");
        assert!(description.top() >= title.bottom() && description.top() >= action.bottom(), "{description:?} under {title:?}");
        assert!(body.top() >= header.bottom(), "{body:?} after {header:?}");
        assert!(header.size.height > crate::CARD_HEADER_HEIGHT + description.size.height / 2., "{header:?} grew");
        assert!(description.size.height > title.size.height * 1.5, "wraps: {description:?}");
        assert_eq!(description.left(), title.left(), "starts where the title does");
    }

    /// Cut at 160px, whole at 600px.
    const MEDIUM: &str = "a zone title of medium length";

    /// The spec's "A label in a row that widens": drawn 160px wide, its
    /// title cut, and then 600px wide, the title is laid out as had the
    /// header been drawn 600px wide first.
    #[test]
    fn a_title_in_a_header_that_widens_is_laid_out_whole() {
        let mut app = crate::test_support::app();
        let (view, cx) = app.add_window_view(|_, _| Header { title: MEDIUM, width: 160. });
        assert_eq!(laid(cx), drawn_first(MEDIUM, 160.));
        let wide = redraw(&view, cx, 600.);
        assert_eq!(wide, drawn_first(MEDIUM, 600.));
        let [title, _, action] = wide;
        assert!(title.right() <= action.left(), "{title:?} before {action:?}");
    }
}
