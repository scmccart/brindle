//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/message (the Message pattern's text, which a browser selects natively), with the Attachment of https://ui.shadcn.com/docs/components/attachment inline in it
//!
//! Selectable text with chips in it (OpenSpec change
//! `agents-prompt-paste-attachment`, decision 7, gap G37): [`ChipText`] draws
//! one text that holds a [`TOKEN_CHAR`] where a chip stands, each chip the
//! compact `Inline` [`Attachment`](crate::components::Attachment) that a
//! text area draws for its tokens, and tells its owner of presses on the text
//! and on a chip. It is [`SelectableText`](super::selectable::SelectableText)
//! for a text gpui's own layout can't hold: a chip is an inline box with a
//! width of its own, so the rows are those of `token_rows`, which the text
//! area's are, and a selection is drawn from the rows' stops as the text
//! area's is. The n-th [`TOKEN_CHAR`] is the n-th chip.
//!
//! As [`SelectableText`](super::selectable::SelectableText) does, it keeps no
//! selection: its owner names the range. While it paints it records itself
//! in its owner's [`SelectionFrame`](super::selectable::SelectionFrame), so a
//! drag across it, and across the texts around it, finds its bytes; a chip is
//! three bytes of the text, never split.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, CursorStyle, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    SharedString, Style, TextAlign, TextRun, Window, fill, point, px, size,
};

use crate::primitives::hit_targets::{hit_targets_enabled, record_hit_target};
use crate::primitives::selectable::{ChipProbe, OnPress, Probe, Record, SelectionFrame, TextPress, SELECTION_OPACITY};
use crate::text_area::x_in_row;
use crate::text_input::{TOKEN_CHAR, WrapMap};
use crate::theme::ActiveTheme;
use crate::token_rows::{LaidLine, Piece, chip_box, lay_out, wrap_map};

type OnChip = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// One text with chips in it. See the module doc.
pub struct ChipText {
    id: ElementId,
    index: usize,
    text: SharedString,
    chips: Vec<SharedString>,
    selected: Option<Range<usize>>,
    on_press: Option<OnPress>,
    on_chip: Option<OnChip>,
    record: Option<Record>,
    hit_name: Option<SharedString>,
    chip_names: Vec<SharedString>,
}

impl ChipText {
    /// `text`, as its owner's text `index`, with a chip labelled by `chips[n]`
    /// at its n-th [`TOKEN_CHAR`]. `id` is unique among its siblings. A chip
    /// with no character, or a character with no label, is drawn as nothing.
    pub fn new(id: impl Into<ElementId>, index: usize, text: impl Into<SharedString>, chips: Vec<SharedString>) -> Self {
        Self {
            id: id.into(),
            index,
            text: text.into(),
            chips,
            selected: None,
            on_press: None,
            on_chip: None,
            record: None,
            hit_name: None,
            chip_names: Vec::new(),
        }
    }

    /// The bytes drawn selected; clamped to the text.
    pub fn selected(mut self, range: Option<Range<usize>>) -> Self {
        self.selected = range;
        self
    }

    /// Called on a primary press on the text (a chip's too, which goes on
    /// to [`ChipText::on_chip`] at its release).
    pub fn on_press(mut self, on_press: impl Fn(&TextPress, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    /// Called with the chip's number when a press that went down on a chip
    /// is released on the same one.
    pub fn on_chip(mut self, on_chip: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_chip = Some(Rc::new(on_chip));
        self
    }

    /// Records the text in `frame` under `key` each time it paints.
    pub fn frame<K: Clone + PartialEq + 'static>(mut self, frame: &SelectionFrame<K>, key: K) -> Self {
        self.record = Some(frame.recorder(key));
        self
    }

    /// Records the whole text under `name` while hit targets are recorded
    /// (test instrumentation).
    pub fn hit_target(mut self, name: Option<SharedString>) -> Self {
        self.hit_name = name;
        self
    }

    /// Records each chip under its name while hit targets are recorded.
    pub fn chip_targets(mut self, names: Vec<SharedString>) -> Self {
        self.chip_names = names;
        self
    }

    /// The chip `ix`, as an element `height` high, `width` wide when it is
    /// given.
    fn chip(&self, ix: usize, height: Pixels, width: Option<Pixels>) -> AnyElement {
        let label = self.chips.get(ix).cloned().unwrap_or_default();
        let id = ElementId::NamedChild(Arc::new(self.id.clone()), format!("chip-{ix}").into());
        chip_box(id, label, height, width).into_any_element()
    }

    /// The text's runs: its owner's text style over all of it.
    fn runs(&self, window: &Window) -> Vec<TextRun> {
        let style = window.text_style();
        vec![TextRun {
            len: self.text.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }]
    }
}

/// What a chip text's element remembers across frames: the chip a press went
/// down on.
#[derive(Default)]
struct PressState {
    pressed: Rc<Cell<Option<usize>>>,
}

/// What a chip text drew: its rows, its chips, and where each chip is.
pub struct Prepainted {
    lines: Vec<(LaidLine, Pixels)>,
    chips: Vec<AnyElement>,
    /// Each chip's number and bounds, for the pointer.
    boxes: Rc<Vec<(usize, Bounds<Pixels>)>>,
    selection: Vec<PaintQuad>,
    probe: Rc<ChipProbe>,
    hitbox: Hitbox,
}

/// The width the rows take: the widest one, or the room they wrap in once
/// any wraps.
fn used_width(lines: &[LaidLine], room: Option<Pixels>) -> Pixels {
    let end = |piece: &Piece| match piece {
        Piece::Text { x, line } => *x + line.width(),
        Piece::Token { x, width, .. } => *x + *width,
    };
    lines
        .iter()
        .map(|line| match line {
            LaidLine::Text(line) if line.wrap_boundaries().is_empty() => line.unwrapped_layout.width,
            LaidLine::Text(line) => room.unwrap_or(line.unwrapped_layout.width),
            LaidLine::Tokens(_, rows) if rows.len() > 1 => room.unwrap_or_else(|| rows.iter().filter_map(|row| row.pieces.last()).map(end).fold(px(0.), Pixels::max)),
            LaidLine::Tokens(_, rows) => rows.iter().filter_map(|row| row.pieces.last()).map(end).fold(px(0.), Pixels::max),
        })
        .fold(px(0.), Pixels::max)
}

impl Element for ChipText {
    /// Each chip's natural width.
    type RequestLayoutState = Vec<Pixels>;
    type PrepaintState = Prepainted;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Vec<Pixels>) {
        let (text, runs) = (self.text.clone(), self.runs(window));
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let held = self.text.matches(TOKEN_CHAR).count();
        let natural = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let widths: Vec<Pixels> = (0..held).map(|ix| self.chip(ix, line_height, None).layout_as_root(natural, window, cx).width.ceil()).collect();
        let measured = widths.clone();
        let layout = window.request_measured_layout(Style::default(), move |known, available, window, _| {
            let room = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
            });
            let lines = lay_out(&text, &runs, &measured, font_size, room, window);
            let rows: usize = lines.iter().map(LaidLine::rows).sum();
            size(known.width.unwrap_or_else(|| used_width(&lines, room)), line_height * rows.max(1) as f32)
        });
        (layout, widths)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        widths: &mut Vec<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Prepainted {
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let runs = self.runs(window);
        let shaped = lay_out(&self.text, &runs, widths, font_size, Some(bounds.size.width), window);
        let wrap = wrap_map(&shaped);
        let mut lines = Vec::with_capacity(shaped.len());
        let mut row = 0;
        for line in shaped {
            let rows = line.rows();
            lines.push((line, bounds.top() + line_height * row as f32));
            row += rows;
        }

        // Each chip where its row has it.
        let mut placed = Vec::new();
        for (line, top) in &lines {
            let LaidLine::Tokens(_, rows) = line else { continue };
            for (ix, row) in rows.iter().enumerate() {
                let top = *top + line_height * ix as f32;
                for piece in &row.pieces {
                    if let Piece::Token { x, ix, width } = piece {
                        placed.push((*ix, Bounds::new(point(bounds.left() + *x, top), size(*width, line_height))));
                    }
                }
            }
        }
        let chips = window.with_content_mask(Some(ContentMask { bounds }), |window| {
            placed
                .iter()
                .map(|(ix, at)| {
                    let mut chip = self.chip(*ix, line_height, Some(at.size.width));
                    chip.prepaint_as_root(at.origin, at.size.into(), window, cx);
                    chip
                })
                .collect()
        });

        let selection = self.selection_quads(&wrap, bounds, line_height, cx);
        let probe = Rc::new(ChipProbe { wrap, origin: bounds.origin, line_height, len: self.text.len() });
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        Prepainted { lines, chips, boxes: Rc::new(placed), selection, probe, hitbox }
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Vec<Pixels>,
        prepainted: &mut Prepainted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(global_id) = global_id else { return };
        let line_height = window.line_height();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in prepainted.selection.drain(..) {
                window.paint_quad(quad);
            }
            for (line, top) in &prepainted.lines {
                match line {
                    LaidLine::Text(line) => {
                        line.paint(point(bounds.left(), *top), line_height, TextAlign::Left, None, window, cx).ok();
                    }
                    LaidLine::Tokens(_, rows) => {
                        for (ix, row) in rows.iter().enumerate() {
                            let top = *top + line_height * ix as f32;
                            for piece in &row.pieces {
                                if let Piece::Text { x, line } = piece {
                                    line.paint(point(bounds.left() + *x, top), line_height, TextAlign::Left, None, window, cx).ok();
                                }
                            }
                        }
                    }
                }
            }
            for chip in &mut prepainted.chips {
                chip.paint(window, cx);
            }
        });
        window.with_element_state::<PressState, _>(global_id, |state, window| {
            let state = state.unwrap_or_default();
            self.listen(prepainted, &state, window);
            self.record_targets(prepainted, bounds, window, cx);
            ((), state)
        });
    }
}

/// Where a selection of `range` is drawn: each row it crosses, with the x
/// it starts and ends at, from the row's start. A selected line break shows
/// as a sliver past its row.
fn selection_spans(wrap: &WrapMap, range: Range<usize>) -> Vec<(usize, f32, f32)> {
    if range.start >= range.end {
        return Vec::new();
    }
    wrap.rows()
        .iter()
        .enumerate()
        .filter(|(_, row)| row.start <= range.end && range.start <= row.end)
        .map(|(ix, row)| {
            let from = x_in_row(row, range.start.max(row.start));
            let to = x_in_row(row, range.end.min(row.end));
            (ix, from, if range.end > row.end && !row.wraps { to + 4. } else { to })
        })
        .collect()
}

impl ChipText {
    /// A quad per row the selection crosses, from the rows' stops.
    fn selection_quads(&self, wrap: &WrapMap, bounds: Bounds<Pixels>, line_height: Pixels, cx: &App) -> Vec<PaintQuad> {
        let Some(range) = self.selected.clone() else { return Vec::new() };
        let color = cx.ui_theme().foreground.opacity(SELECTION_OPACITY);
        selection_spans(wrap, range)
            .into_iter()
            .map(|(ix, from, to)| {
                let top = bounds.top() + line_height * ix as f32;
                fill(
                    Bounds::from_corners(point(bounds.left() + px(from), top), point(bounds.left() + px(to), top + line_height)),
                    color,
                )
            })
            .collect()
    }

    /// The chip under `at`, if one is.
    fn chip_at(boxes: &[(usize, Bounds<Pixels>)], at: Point<Pixels>) -> Option<usize> {
        boxes.iter().find(|(_, bounds)| bounds.contains(&at)).map(|(ix, _)| *ix)
    }

    fn listen(&self, prepainted: &Prepainted, state: &PressState, window: &mut Window) {
        let hitbox = &prepainted.hitbox;
        let over = Self::chip_at(&prepainted.boxes, window.mouse_position()).filter(|_| self.on_chip.is_some());
        if over.is_some() {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        } else if self.on_press.is_some() {
            window.set_cursor_style(CursorStyle::IBeam, hitbox);
        }

        // A primary press: a chip's is the chip's at its release; the text's
        // is the owner's, a chip's included.
        {
            let (hitbox, probe, boxes, pressed) = (hitbox.clone(), prepainted.probe.clone(), prepainted.boxes.clone(), state.pressed.clone());
            let (on_press, takes_chips, index) = (self.on_press.clone(), self.on_chip.is_some(), self.index);
            let text = self.text.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                    return;
                }
                if takes_chips && let Some(chip) = Self::chip_at(&boxes, event.position) {
                    pressed.set(Some(chip));
                    window.refresh();
                }
                if let Some(on_press) = &on_press {
                    let offset = crate::primitives::text_selection::floor_char(&text, probe.offset_at(event.position));
                    let press = TextPress { text: index, offset, clicks: event.click_count, shift: event.modifiers.shift };
                    on_press(&press, window, cx);
                }
            });
        }

        // The release of a chip's press: on the same chip, it acts.
        if state.pressed.get().is_some() {
            let (hitbox, boxes, pressed) = (hitbox.clone(), prepainted.boxes.clone(), state.pressed.clone());
            let on_chip = self.on_chip.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                    return;
                }
                let Some(down) = pressed.take() else { return };
                let up = hitbox.is_hovered(window).then(|| Self::chip_at(&boxes, event.position)).flatten();
                if up == Some(down)
                    && let Some(on_chip) = &on_chip
                {
                    on_chip(down, window, cx);
                }
                window.refresh();
            });
        }
    }

    fn record_targets(&self, prepainted: &Prepainted, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if let Some(record) = &self.record {
            let mask = window.content_mask().bounds;
            record(bounds.intersect(&mask), bounds, Probe::Chips(prepainted.probe.clone()));
        }
        if !hit_targets_enabled(cx) {
            return;
        }
        if let Some(name) = &self.hit_name {
            record_hit_target(name, bounds, window, cx);
        }
        for (ix, at) in prepainted.boxes.iter() {
            if let Some(name) = self.chip_names.get(*ix) {
                record_hit_target(name, *at, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Context, Entity, InteractiveElement, IntoElement, Modifiers, ParentElement, Render, Styled, VisualTestContext, div};

    use super::*;
    use crate::primitives::selectable::SelectionFrame;
    use crate::test_support;

    /// A text with two chips, `look at ` and ` and fix ` around them, at
    /// 200 pixels wide: what its owner was told.
    struct Host {
        text: SharedString,
        selected: Option<Range<usize>>,
        frame: SelectionFrame<usize>,
        presses: Rc<RefCell<Vec<TextPress>>>,
        chips: Rc<RefCell<Vec<usize>>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.frame.clear();
            let (presses, chips) = (self.presses.clone(), self.chips.clone());
            let text = ChipText::new(
                "chips",
                0,
                self.text.clone(),
                vec!["pasted text · 21 KiB".into(), "a.rs".into()],
            )
            .selected(self.selected.clone())
            .frame(&self.frame, 0)
            .on_press(move |press, _, _| presses.borrow_mut().push(*press))
            .on_chip(move |chip, _, _| chips.borrow_mut().push(chip))
            .chip_targets(vec!["chip-0".into(), "chip-1".into()])
            .hit_target(Some("text".into()));
            div().w(px(400.)).text_size(px(10.)).line_height(px(14.)).child(div().debug_selector(|| "text".into()).child(text))
        }
    }

    fn open(text: String, selected: Option<Range<usize>>) -> (Entity<Host>, &'static mut VisualTestContext) {
        let app: &'static mut gpui::TestAppContext = Box::leak(Box::new(test_support::app()));
        let (host, cx) = app.add_window_view(move |_, cx| {
            crate::primitives::enable_hit_targets(cx);
            Host {
                text: text.into(),
                selected,
                frame: SelectionFrame::new(),
                presses: Rc::default(),
                chips: Rc::default(),
            }
        });
        cx.run_until_parked();
        (host, cx)
    }

    fn spoken() -> String {
        format!("look at {TOKEN_CHAR} and {TOKEN_CHAR} fix it")
    }

    /// The chips are drawn where their characters are, in order, on the
    /// text's row.
    #[test]
    fn each_chip_is_drawn_at_its_place_in_order() {
        let (_host, cx) = open(spoken(), None);
        let text = cx.debug_bounds("text").expect("drawn");
        let boxes = cx.update(|window, cx| crate::primitives::hit_targets(window, cx));
        let find = |name: &str| boxes.iter().find(|record| record.name.as_ref() == name).map(|record| record.bounds).expect(name);
        let (first, second) = (find("chip-0"), find("chip-1"));
        assert!(first.left() > text.left() && first.right() <= second.left(), "{first:?} {second:?}");
        assert_eq!((first.top(), second.top()), (text.top(), text.top()), "one row");
        assert!(first.size.width > px(40.), "wide enough for its label: {first:?}");
        assert_eq!(text.size.height, px(14.), "no taller than its line");
    }

    /// A press on a chip reports the chip at its release, and the text's
    /// press as well; one that is released elsewhere reports no chip.
    #[test]
    fn a_press_on_a_chip_is_reported_on_release() {
        let (host, cx) = open(spoken(), None);
        let boxes = cx.update(|window, cx| crate::primitives::hit_targets(window, cx));
        let chip = boxes.iter().find(|record| record.name.as_ref() == "chip-1").map(|record| record.bounds).expect("drawn");
        let at = chip.center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(host.read_with(cx, |host, _| host.chips.borrow().clone()), [1]);
        assert_eq!(host.read_with(cx, |host, _| host.presses.borrow().len()), 1, "the text's press too");

        // Down on text, up on a chip: no chip.
        let text = cx.debug_bounds("text").expect("drawn");
        cx.simulate_mouse_down(point(text.left() + px(2.), text.top() + px(4.)), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(host.read_with(cx, |host, _| host.chips.borrow().clone()), [1]);
    }

    /// The frame knows the text's length and the byte nearest a point, a
    /// chip's character never split.
    #[test]
    fn the_frame_hits_a_byte_on_a_side_of_a_chip() {
        let (host, cx) = open(spoken(), None);
        let frame = host.read_with(cx, |host, _| host.frame.clone());
        assert_eq!(frame.len_of(&0), Some(spoken().len()));
        let boxes = cx.update(|window, cx| crate::primitives::hit_targets(window, cx));
        let chip = boxes.iter().find(|record| record.name.as_ref() == "chip-0").map(|record| record.bounds).expect("drawn");
        let before = frame.hit(point(chip.left() + px(1.), chip.center().y), |_| true).map(|(_, at)| at);
        let after = frame.hit(point(chip.right() - px(1.), chip.center().y), |_| true).map(|(_, at)| at);
        assert_eq!((before, after), (Some(8), Some(8 + TOKEN_CHAR.len_utf8())));
    }

    /// A selection across a chip runs over it: from the stop before the
    /// range to the stop after, the chip's width between, and a range that
    /// ends in the chip's character covers the chip whole.
    #[test]
    fn a_selection_covers_the_chips_in_it() {
        use crate::text_input::WrapRow;
        // `ab`, a 30 px chip, `cd`, with 6 px characters: one row.
        let tok = TOKEN_CHAR.len_utf8();
        let end = 2 + tok + 2;
        let stops = vec![(0, 0.), (1, 6.), (2, 12.), (2 + tok, 42.), (3 + tok, 48.), (end, 54.)];
        let wrap = WrapMap::new(vec![WrapRow { start: 0, end, wraps: false, stops }]);
        assert_eq!(selection_spans(&wrap, 1..3 + tok), [(0, 6., 48.)], "across the chip");
        assert_eq!(selection_spans(&wrap, 2..2 + tok), [(0, 12., 42.)], "the chip alone");
        assert_eq!(selection_spans(&wrap, 3..3), [], "nothing");
        // Past the row's end: the sliver of a selected line break.
        assert_eq!(selection_spans(&wrap, 0..end + 1), [(0, 0., 58.)]);
    }
}
