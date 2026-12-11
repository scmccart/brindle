//! The layout proof for OpenSpec change `ui-truncate-labels`: plain
//! truncation (`min_w_0().truncate()`) cuts a one-line label at the width
//! its row gives it, and a wrapping text with a bare `min_w_0()` wraps at
//! its row's width, in each layout gpui 0.2.2 needed a workaround for
//! (`trigger_label`'s invisible copy, the "Ellipsis pitfall" and the
//! "Wrapping text pitfall").
//!
//! Each label is a `StyledText` under exactly the style chain its site
//! uses, so a test reads back what was shaped (`TextLayout::wrapped_text`,
//! ellipsis included) as well as the box (`debug_bounds`): bounds alone
//! can't tell a cut text from one clipped by `overflow_hidden`. A `div`'s
//! string child is measured the same way, so the chain, not the child
//! type, is what is proved. gpui's test text system advances every glyph
//! 0.6em, so at 10px each character, the ellipsis included, is 6px wide;
//! kerning and real fonts are the gallery's `--check` to show.

use gpui::{
    AnyElement, AvailableSpace, Bounds, Context, Entity, InteractiveElement, IntoElement, ParentElement, Pixels,
    Render, SharedString, Styled, StyledText, TestAppContext, TextLayout, VisualTestContext, Window, canvas, div, point,
    px, size,
};

use crate::components::one_line;
use crate::test_support;

/// The text size: a glyph is 0.6 of it in the test text system.
const TEXT: f32 = 10.;
/// One glyph's advance at [`TEXT`].
const GLYPH: f32 = 6.;
/// The line height every probe sets.
const LINE: f32 = 14.;
/// The fixed box beside a label (an `IconXs` button).
const BUTTON: f32 = 24.;

/// 60 characters, 360px: too long for every row here but the widest.
const LONG: &str = "a-label-that-is-much-longer-than-the-row-it-is-laid-out-in-0";
/// 45 characters, 270px: another text too long for a trigger.
const OTHER_LONG: &str = "another-label-too-long-for-its-trigger-000000";

/// Lays out the probe's row at a width around the label it is given.
type Row = fn(StyledText, Pixels) -> AnyElement;

/// A view drawing one row, its label `text` shaped by a `StyledText` whose
/// layout it keeps, so a test reads what the last frame shaped.
struct Probe {
    row: Row,
    text: SharedString,
    width: Pixels,
    layout: Option<TextLayout>,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = StyledText::new(one_line(self.text.clone()));
        self.layout = Some(text.layout().clone());
        div().size_full().text_size(px(TEXT)).line_height(px(LINE)).child((self.row)(text, self.width))
    }
}

/// What a frame laid out and shaped: the label's box (`label`), the width
/// of the text as shaped (its widest line before soft wraps: a one-line
/// label's own width, which its box doesn't show, the text element filling
/// its parent), and the text as shaped, a soft wrap as `\n`.
#[derive(Debug, PartialEq)]
struct Shaped {
    label: Bounds<Pixels>,
    width: Pixels,
    text: String,
}

fn shaped_width(layout: &TextLayout) -> Pixels {
    layout.line_layouts().iter().map(|line| line.unwrapped_layout.width).fold(px(0.), Pixels::max)
}

impl Shaped {
    fn lines(&self) -> usize {
        self.text.lines().count()
    }

    fn is_cut(&self) -> bool {
        self.text.ends_with('…')
    }
}

fn open<'a>(app: &'a mut TestAppContext, row: Row, text: &str, width: f32) -> (Entity<Probe>, &'a mut VisualTestContext) {
    let text = SharedString::from(text.to_owned());
    let (view, cx) = app.add_window_view(move |_, _| Probe { row, text, width: px(width), layout: None });
    cx.run_until_parked();
    (view, cx)
}

fn read(view: &Entity<Probe>, cx: &mut VisualTestContext) -> Shaped {
    let layout = view.read_with(cx, |probe, _| probe.layout.clone().expect("rendered"));
    Shaped { label: bounds(cx, "label"), width: shaped_width(&layout), text: layout.wrapped_text() }
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} drawn"))
}

/// The next frame, with the row at `width` and its label `text`.
fn redraw(view: &Entity<Probe>, cx: &mut VisualTestContext, text: &str, width: f32) {
    let text = SharedString::from(text.to_owned());
    cx.update(|_, cx| {
        view.update(cx, |probe, cx| {
            probe.text = text;
            probe.width = px(width);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// `row` drawn first at `width` in a window of its own.
fn fresh(row: Row, text: &str, width: f32) -> Shaped {
    let mut app = test_support::app();
    let (view, cx) = open(&mut app, row, text, width);
    read(&view, cx)
}

fn button() -> gpui::Div {
    div().debug_selector(|| "button".into()).flex_none().w(px(BUTTON)).h(px(LINE))
}

/// A label filling its row beside a fixed button: the code block header,
/// the prompt input's suggestion rows, select and menu rows.
fn beside_button(text: StyledText, width: Pixels) -> AnyElement {
    div()
        .flex()
        .w(width)
        .child(div().debug_selector(|| "label".into()).flex_1().min_w_0().truncate().child(text))
        .child(button())
        .into_any_element()
}

#[test]
fn a_truncated_label_beside_a_fixed_button_is_cut_at_the_room_left() {
    let mut app = test_support::app();
    let (view, cx) = open(&mut app, beside_button, LONG, 200.);
    let shaped = read(&view, cx);
    let button = bounds(cx, "button");
    assert_eq!(shaped.label.right(), button.left(), "{shaped:?} {button:?}");
    assert_eq!(shaped.label.size.width, px(200. - BUTTON), "{shaped:?}");
    assert_eq!(shaped.label.size.height, px(LINE), "{shaped:?}");
    assert!(shaped.is_cut() && shaped.lines() == 1, "{shaped:?}");
    assert!(shaped.width <= shaped.label.size.width, "{shaped:?}");
    // Cut near the room's end, not at a width measured elsewhere: gpui's
    // line wrapper keeps a glyph's slack before the ellipsis (at 176px it
    // shows 27 glyphs and the ellipsis, 168px).
    assert!(shaped.width > shaped.label.size.width - px(2. * GLYPH), "{shaped:?}");
}

#[test]
fn a_truncated_label_that_fits_is_whole() {
    let mut app = test_support::app();
    let (view, cx) = open(&mut app, beside_button, "rust", 200.);
    let shaped = read(&view, cx);
    assert_eq!(shaped.text, "rust");
    assert_eq!(shaped.width, px(4. * GLYPH), "{shaped:?}");
}

#[test]
fn a_label_is_cut_again_at_each_frames_width() {
    let mut app = test_support::app();
    let (view, cx) = open(&mut app, beside_button, LONG, 600.);
    let wide = read(&view, cx);
    assert_eq!(wide.text, LONG, "whole at 600px");
    assert_eq!(wide, fresh(beside_button, LONG, 600.));
    redraw(&view, cx, LONG, 160.);
    let narrow = read(&view, cx);
    assert!(narrow.is_cut() && narrow.label.size.width == px(160. - BUTTON), "{narrow:?}");
    assert_eq!(narrow, fresh(beside_button, LONG, 160.));
    redraw(&view, cx, LONG, 600.);
    assert_eq!(read(&view, cx), wide);
}

/// The tab trigger's and card header's title before a badge
/// (`title_and_badge`): the title starts at the width of what it keeps,
/// grows up to its whole width, and gives way to the badge (shrinking a
/// thousand times as fast) only past what it keeps. An action follows at
/// the row's end.
const TITLE: &str = "tab-title-that-is-long";
const BADGE: &str = "badge";
const KEPT: f32 = 9. * GLYPH;
const WHOLE: f32 = 22. * GLYPH + 1.;
const BADGE_WIDTH: f32 = 5. * GLYPH + 4.;

fn title_and_badge(text: StyledText, width: Pixels) -> AnyElement {
    let mut badge = div();
    badge.style().flex_shrink = Some(1000.);
    div()
        .flex()
        .w(width)
        .child(
            div()
                .debug_selector(|| "label".into())
                .flex_1()
                .min_w_0()
                .truncate()
                .flex_basis(px(KEPT))
                .max_w(px(WHOLE))
                .child(text),
        )
        .child(
            badge
                .debug_selector(|| "badge".into())
                .flex()
                .min_w_0()
                .overflow_hidden()
                .px(px(2.))
                .child(div().flex_1().min_w_0().truncate().child(BADGE)),
        )
        .child(button().ml_auto())
        .into_any_element()
}

#[test]
fn a_label_with_a_basis_grows_to_its_whole_width_and_shrinks_before_its_basis_last() {
    let mut app = test_support::app();
    let (view, cx) = open(&mut app, title_and_badge, TITLE, 600.);
    let wide = read(&view, cx);
    let badge = bounds(cx, "badge");
    assert_eq!(wide.text, TITLE, "whole: {wide:?}");
    assert_eq!(wide.label.size.width, px(WHOLE), "{wide:?}");
    assert_eq!(badge.left(), wide.label.right(), "the badge right after the title");
    assert_eq!(badge.size.width, px(BADGE_WIDTH), "{badge:?}");

    // Room for the badge and more than the title keeps: the title is cut
    // at the room left, the badge whole after it.
    redraw(&view, cx, TITLE, 150.);
    let between = read(&view, cx);
    let badge = bounds(cx, "badge");
    assert!(between.is_cut() && between.lines() == 1, "{between:?}");
    assert_eq!(between.label.size.width, px(150. - BUTTON - BADGE_WIDTH), "{between:?}");
    assert!(between.width <= between.label.size.width, "{between:?}");
    assert_eq!(badge.size.width, px(BADGE_WIDTH), "{badge:?}");
    assert_eq!(between, fresh(title_and_badge, TITLE, 150.));

    // Less room than both bases: the badge gives way, the title stays
    // (within a pixel) at what it keeps.
    redraw(&view, cx, TITLE, 100.);
    let narrow = read(&view, cx);
    let badge = bounds(cx, "badge");
    assert!(narrow.label.size.width > px(KEPT - 1.), "{narrow:?}");
    assert!(badge.size.width < px(BADGE_WIDTH), "{badge:?}");
    assert!(narrow.is_cut() && narrow.lines() == 1, "{narrow:?}");
    assert!(bounds(cx, "button").right() <= px(100.), "the action inside the row");
}

/// A tab trigger in a list with room for more: a padded flex box between
/// a minimum and maximum width holding the label.
fn trigger(text: StyledText, width: Pixels) -> AnyElement {
    div()
        .flex()
        .w(width)
        .child(
            div()
                .debug_selector(|| "trigger".into())
                .flex()
                .items_center()
                .px(px(12.))
                .whitespace_nowrap()
                .flex_shrink_1()
                .min_w(px(80.))
                .max_w(px(240.))
                .child(div().debug_selector(|| "label".into()).flex_1().min_w_0().truncate().child(text)),
        )
        .into_any_element()
}

#[test]
fn a_trigger_with_a_long_label_is_exactly_its_maximum_width() {
    let mut app = test_support::app();
    let (view, cx) = open(&mut app, trigger, LONG, 600.);
    let long = read(&view, cx);
    assert_eq!(bounds(cx, "trigger").size.width, px(240.));
    assert_eq!(long.label.size.width, px(240. - 24.), "{long:?}");
    assert!(long.is_cut() && long.lines() == 1, "{long:?}");
    redraw(&view, cx, OTHER_LONG, 600.);
    let other = read(&view, cx);
    assert_eq!(bounds(cx, "trigger").size.width, px(240.));
    assert!(other.is_cut() && other.lines() == 1, "{other:?}");
    redraw(&view, cx, "bash", 600.);
    assert_eq!(bounds(cx, "trigger").size.width, px(80.), "a short label: the minimum");
    assert_eq!(read(&view, cx).text, "bash");
}

/// The dragged tab's preview: gpui lays a dragged view out at its
/// min-content size, under a maximum width.
fn min_content(text: &str) -> (Bounds<Pixels>, Shaped) {
    let mut app = test_support::app();
    let (_, cx) = app.add_window_view(|_, _| gpui::Empty);
    let styled = StyledText::new(one_line(SharedString::from(text.to_owned())));
    let layout = styled.layout().clone();
    let laid_out = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
    let recorded = laid_out.clone();
    let space = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
    cx.draw(point(px(0.), px(0.)), space, move |_, _| {
        div()
            .relative()
            .max_w(px(240.))
            .px(px(12.))
            .text_size(px(TEXT))
            .line_height(px(LINE))
            .child(div().flex_1().min_w_0().truncate().child(styled))
            .child(canvas(move |bounds, _, _| recorded.set(bounds), |_, _, _, _| {}).absolute().size_full())
    });
    let text = Shaped { label: layout.bounds(), width: shaped_width(&layout), text: layout.wrapped_text() };
    (laid_out.get(), text)
}

#[test]
fn a_view_laid_out_at_min_content_shows_its_label_on_one_line_up_to_its_maximum() {
    let (short, bash) = min_content("bash");
    assert_eq!(bash.text, "bash");
    assert_eq!(short.size.width, px(4. * GLYPH + 24.), "{short:?}");
    assert_eq!(short.size.height, px(LINE), "{short:?}");

    let (long, cut) = min_content(LONG);
    assert_eq!(long.size.width, px(240.), "{long:?}");
    assert_eq!(long.size.height, px(LINE), "{long:?}");
    assert!(cut.is_cut() && cut.lines() == 1, "{cut:?}");
    assert!(cut.width <= px(240. - 24.), "{cut:?}");
}

/// A label that hugs its text and shrinks when short of room: no grow, a
/// bare `min_w_0()` (`Marker::truncate`, breadcrumb items).
fn hugging(text: StyledText, width: Pixels) -> AnyElement {
    div()
        .flex()
        .w(width)
        .child(div().debug_selector(|| "label".into()).min_w_0().truncate().child(text))
        .child(button())
        .into_any_element()
}

#[test]
fn a_bare_min_w_0_label_hugs_its_text_and_is_cut_when_short_of_room() {
    let short = fresh(hugging, "rust", 200.);
    assert_eq!(short.text, "rust");
    assert_eq!(short.label.size.width, px(4. * GLYPH), "{short:?}");

    let mut app = test_support::app();
    let (view, cx) = open(&mut app, hugging, LONG, 200.);
    let long = read(&view, cx);
    assert_eq!(long.label.size.width, px(200. - BUTTON), "{long:?}");
    assert_eq!(long.label.right(), bounds(cx, "button").left());
    assert!(long.is_cut() && long.lines() == 1, "{long:?}");
}

/// The code block header's shape in a message: a column sized to fit
/// (`items_start`) holding a row of a lead, a wrapping text with a bare
/// `min_w_0()` and an automatic basis, and the copy button. The row hugs
/// its content.
fn wrapping(text: StyledText, width: Pixels) -> AnyElement {
    wrapping_in(text, width, false)
}

/// The same with the row `w_full()`: it takes the column's width.
fn wrapping_filled(text: StyledText, width: Pixels) -> AnyElement {
    wrapping_in(text, width, true)
}

fn wrapping_in(text: StyledText, width: Pixels, filled: bool) -> AnyElement {
    let row = div().flex().items_center();
    div()
        .debug_selector(|| "column".into())
        .flex()
        .flex_col()
        .items_start()
        .w(width)
        .child(
            if filled { row.w_full() } else { row }
                .child(div().flex_none().w(px(16.)).h(px(LINE)))
                .child(div().debug_selector(|| "label".into()).min_w_0().whitespace_normal().child(text))
                .child(button()),
        )
        .into_any_element()
}

/// 132 characters in words, 792px: wraps in both columns.
const WORDS: &str = "a long label made of many words that will not fit on one line in the row beside its button so it has to wrap at the width of the row";

/// A short text in the hugging row is one line as wide as itself (gpui
/// 0.2.2 measured `rust` 0px wide here, one letter a line). A text too
/// long for the column wraps at the row's width once the row has one,
/// `w_full()` in the `items_start` column: the column's rule stays. The
/// hugging row isn't given the column's width: with `WORDS` at 600px it
/// was laid out 832px wide, its text 792px on one line (its max-content
/// width), past the column's end. That is the layout's sizing of a flex
/// item aligned to the start, not the text measure (a fixed 792px box with
/// `min_w_0()` in its place overflows the same way); in a row of a block
/// parent, or stretched in a column, the same text wraps at 560px.
#[test]
fn a_wrapping_text_with_a_bare_min_w_0_wraps_at_its_rows_width() {
    let rust = fresh(wrapping, "rust", 600.);
    assert_eq!(rust.text, "rust");
    assert_eq!(rust.label.size.width, px(4. * GLYPH), "one line as wide as its text: {rust:?}");
    assert_eq!(rust.label.size.height, px(LINE), "{rust:?}");

    let mut app = test_support::app();
    let (view, cx) = open(&mut app, wrapping_filled, WORDS, 600.);
    let wide = read(&view, cx);
    let column = bounds(cx, "column");
    assert_eq!(wide.label.size.width, px(600. - 16. - BUTTON), "the row's width: {wide:?}");
    assert!(wide.lines() >= 2, "{wide:?}");
    assert!(wide.text.lines().all(|line| line.trim().chars().count() > 1), "no line a single letter: {wide:?}");
    assert!(bounds(cx, "button").right() <= column.right(), "the button inside the column");
    assert_eq!(wide, fresh(wrapping_filled, WORDS, 600.));

    redraw(&view, cx, WORDS, 240.);
    let narrow = read(&view, cx);
    assert!(narrow.lines() > wide.lines(), "{narrow:?}");
    assert!(narrow.text.lines().all(|line| line.trim().chars().count() > 1), "{narrow:?}");
    assert_eq!(narrow, fresh(wrapping_filled, WORDS, 240.));
}

/// The shimmer's line: it fills its box and is cut on one line.
fn shimmer(text: StyledText, width: Pixels) -> AnyElement {
    div()
        .flex()
        .w(width)
        .child(div().debug_selector(|| "label".into()).w_full().min_w_0().truncate().child(text))
        .into_any_element()
}

#[test]
fn a_shimmer_is_one_line_cut_at_its_width() {
    let shaped = fresh(shimmer, LONG, 160.);
    assert_eq!(shaped.label.size, gpui::size(px(160.), px(LINE)), "{shaped:?}");
    assert!(shaped.is_cut() && shaped.lines() == 1, "{shaped:?}");
    assert!(shaped.width <= px(160.), "{shaped:?}");
}
