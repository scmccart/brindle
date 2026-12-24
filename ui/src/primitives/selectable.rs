//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/message (the Message pattern's text, which a browser selects natively)
//!
//! Selectable text (OpenSpec change `agents-chat-selection`, decision 3):
//! [`SelectableText`] draws one text with the range its owner names as
//! selected, and tells its owner of presses on it. gpui has no native text
//! selection, and `StyledText::with_highlights` can't be combined with the
//! runs a response sets (a constraint, `ui/README.md`), so the element owns
//! a `StyledText` and paints it in three passes: the runs' backgrounds
//! (inline code's and a citation chip's surfaces), then the selection as a
//! quad per drawn row ([`text_selection::row_quads`]) in the selection's
//! colour (gap G31, approved 2026-12-14: the foreground at 28%, as
//! `TextArea` draws its own), then the glyphs. So a selection sits over a
//! run's surface and under its glyphs, and the runs never change for it.
//!
//! The element keeps no selection: its owner holds it and names the range
//! ([`SelectableText::selected`]). Over the text it shows the I-beam when
//! the owner takes presses, and the pointing hand over a pressable range (a
//! link or a citation) while the owner's link modifiers are held. A primary
//! press is reported as a [`TextPress`] (its text's index, the nearest
//! offset, the click count and shift); with the link modifiers held on a
//! pressable range it is the range's instead, and a release on the same
//! range reports it. The press goes on to the elements around it (the zone's
//! press rule focuses the prompt).
//!
//! While it paints it records itself in its owner's [`SelectionFrame`] (its
//! key, its bounds clipped to the content mask and whole, and its layout), so
//! the owner can hit-test a drag across every text drawn in the last frame
//! and tell whether a text's start or end is in view, and, while
//! hit targets are recorded, under its owner's name for it.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId,
    LayoutId, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString,
    StyledText, TextAlign, TextLayout, TextRun, Window, fill, px, size,
};

use crate::components::response::holds_modifiers;
use crate::primitives::hit_targets::{hit_targets_enabled, record_hit_target};
use crate::primitives::text_selection::{self, Hit, Row, floor_char, row_quads};
use crate::text_input::WrapMap;
use crate::theme::ActiveTheme;

/// A primary press on a selectable text: the text's index among its owner's
/// texts, the byte offset nearest the pointer, the click count and whether
/// shift was held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextPress {
    pub text: usize,
    pub offset: usize,
    pub clicks: usize,
    pub shift: bool,
}

/// The selection's colour's share of the foreground (G31).
pub const SELECTION_OPACITY: f32 = 0.28;

pub(crate) type OnPress = Rc<dyn Fn(&TextPress, &mut Window, &mut App) + 'static>;
type OnRange = Rc<dyn Fn(usize, Modifiers, &mut Window, &mut App) + 'static>;
type OnHover = Rc<dyn Fn(Option<usize>, &mut Window, &mut App) + 'static>;
pub(crate) type Record = Rc<dyn Fn(Bounds<Pixels>, Bounds<Pixels>, Probe) + 'static>;

/// What a drawn text can be asked, once it has painted: how long it is and
/// which byte lies nearest a point. A text of gpui's own layout, or one with
/// chips in it ([`crate::primitives::chip_text::ChipText`]), which lays its
/// rows out itself.
#[derive(Clone)]
pub(crate) enum Probe {
    Text(TextLayout),
    Chips(Rc<ChipProbe>),
}

/// A text with chips, as it was laid out: its rows and where they were
/// drawn.
pub(crate) struct ChipProbe {
    pub wrap: WrapMap,
    pub origin: Point<Pixels>,
    pub line_height: Pixels,
    pub len: usize,
}

impl ChipProbe {
    /// The byte nearest `at`: its row's stop nearest across.
    pub(crate) fn offset_at(&self, at: Point<Pixels>) -> usize {
        let rows = self.wrap.rows().len();
        let row = ((at.y - self.origin.y) / self.line_height).floor().max(0.) as usize;
        self.wrap.offset_at(row.min(rows.saturating_sub(1)), f32::from(at.x - self.origin.x))
    }
}

impl Probe {
    fn len(&self) -> usize {
        match self {
            Self::Text(layout) => layout.len(),
            Self::Chips(chips) => chips.len,
        }
    }

    fn nearest(&self, at: Point<Pixels>) -> usize {
        match self {
            Self::Text(layout) => layout.index_for_position(at).unwrap_or_else(|nearest| nearest),
            Self::Chips(chips) => chips.offset_at(at),
        }
    }
}

/// One text drawn in a frame, as [`SelectionFrame`] keeps it: its bounds
/// clipped to the content mask, and whole.
struct FrameText<K> {
    key: K,
    bounds: Bounds<Pixels>,
    whole: Bounds<Pixels>,
    layout: Probe,
}

/// The selectable texts an owner drew in its last frame: each one's key,
/// bounds clipped to the content mask and layout. The owner makes one,
/// clears it as it starts to render, and hands it to each text it draws
/// ([`SelectableText::frame`]); every layout in it has been prepainted
/// until the next render clears it, so it can be read in event handlers.
pub struct SelectionFrame<K>(Rc<RefCell<Vec<FrameText<K>>>>);

impl<K> Clone for SelectionFrame<K> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K> Default for SelectionFrame<K> {
    fn default() -> Self {
        Self(Rc::default())
    }
}

impl<K: Clone + PartialEq + 'static> SelectionFrame<K> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the last frame's texts: call it as the owner starts to
    /// render, before any text records itself.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    fn record(&self, key: K, bounds: Bounds<Pixels>, whole: Bounds<Pixels>, layout: Probe) {
        self.0.borrow_mut().push(FrameText { key, bounds, whole, layout });
    }

    /// What a text calls each time it paints to be recorded here under
    /// `key`.
    pub(crate) fn recorder(&self, key: K) -> Record {
        let frame = self.clone();
        Rc::new(move |bounds, whole, layout| frame.record(key.clone(), bounds, whole, layout))
    }

    /// Whether the last frame drew the start of the text under `key` in
    /// view (its top not cut off by the content mask).
    pub fn shows_start(&self, key: &K) -> bool {
        self.0.borrow().iter().any(|text| {
            text.key == *key && text.bounds.size.height > px(0.) && text.bounds.top() <= text.whole.top()
        })
    }

    /// Whether the last frame drew the end of the text under `key` in view
    /// (its bottom not cut off by the content mask).
    pub fn shows_end(&self, key: &K) -> bool {
        self.0.borrow().iter().any(|text| {
            text.key == *key && text.bounds.size.height > px(0.) && text.bounds.bottom() >= text.whole.bottom()
        })
    }

    /// Each text drawn in the last frame, in the order drawn, with its
    /// clipped bounds.
    pub fn texts(&self) -> Vec<(K, Bounds<Pixels>)> {
        self.0.borrow().iter().map(|text| (text.key.clone(), text.bounds)).collect()
    }

    /// The length of the text drawn under `key` in the last frame, if one
    /// was.
    pub fn len_of(&self, key: &K) -> Option<usize> {
        self.0.borrow().iter().find(|text| text.key == *key).map(|text| text.layout.len())
    }

    /// Where `at` lands among the texts `keep` admits ([`text_selection::nearest`]),
    /// as a key and a byte offset in that text: the layout's nearest index
    /// over or beside a text, its end past one. `None` when it admits none.
    pub fn hit(&self, at: Point<Pixels>, keep: impl Fn(&K) -> bool) -> Option<(K, usize)> {
        let texts = self.0.borrow();
        let kept: Vec<(usize, Bounds<Pixels>)> =
            texts.iter().enumerate().filter(|(_, text)| keep(&text.key)).map(|(ix, text)| (ix, text.bounds)).collect();
        let (ix, end) = match text_selection::nearest(at, &kept)? {
            Hit::Over(ix) => (ix, false),
            Hit::End(ix) => (ix, true),
        };
        let text = &texts[ix];
        let offset = if end { text.layout.len() } else { text.layout.nearest(at) };
        Some((text.key.clone(), offset))
    }
}

/// What a text's element remembers across frames: the pressable range a
/// press with the link modifiers went down on, and the byte index the
/// pointer was last over.
#[derive(Default)]
struct PressState {
    pressed: Rc<Cell<Option<usize>>>,
    hovered: Rc<Cell<Option<usize>>>,
}

/// One selectable text. See the module doc.
pub struct SelectableText {
    id: ElementId,
    index: usize,
    text: SharedString,
    styled: StyledText,
    selected: Option<Range<usize>>,
    on_press: Option<OnPress>,
    ranges: Rc<[Range<usize>]>,
    on_range: Option<OnRange>,
    link_modifiers: Modifiers,
    on_hover: Option<OnHover>,
    record: Option<Record>,
    hit_name: Option<SharedString>,
    first_chars: Vec<(Range<usize>, SharedString)>,
}

impl SelectableText {
    /// `text`, drawn in the style around it, as its owner's text `index`.
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>, index: usize, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        Self {
            id: id.into(),
            index,
            styled: StyledText::new(text.clone()),
            text,
            selected: None,
            on_press: None,
            ranges: Rc::from([]),
            on_range: None,
            link_modifiers: Modifiers::none(),
            on_hover: None,
            record: None,
            hit_name: None,
            first_chars: Vec::new(),
        }
    }

    /// The text it draws.
    pub(crate) fn text(&self) -> &SharedString {
        &self.text
    }

    /// Draws the text in these runs, which cover it exactly.
    pub fn runs(mut self, runs: Vec<TextRun>) -> Self {
        self.styled = StyledText::new(self.text.clone()).with_runs(runs);
        self
    }

    /// The bytes drawn selected, as the owner holds them; clamped to the
    /// text and floored to char boundaries. Empty or `None` draws none.
    pub fn selected(mut self, range: Option<Range<usize>>) -> Self {
        self.selected = range;
        self
    }

    /// Called on a primary press that no pressable range takes. Without it
    /// the text takes no press of its own and shows no I-beam.
    pub fn on_press(mut self, on_press: impl Fn(&TextPress, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    pub(crate) fn on_press_shared(mut self, on_press: Option<OnPress>) -> Self {
        self.on_press = on_press;
        self
    }

    /// The pressable ranges (links, then citations) and what a press on one
    /// released on the same one does, told the range's index and the
    /// modifiers held at the release. While the owner takes presses, a
    /// range takes a press only with `modifiers` held; otherwise with any.
    pub fn pressable(
        mut self,
        ranges: impl Into<Rc<[Range<usize>]>>,
        modifiers: Modifiers,
        on_range: impl Fn(usize, Modifiers, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.ranges = ranges.into();
        self.link_modifiers = modifiers;
        self.on_range = Some(Rc::new(on_range));
        self
    }

    /// Called with the byte index under the pointer as it changes over the
    /// text, and `None` as it leaves.
    pub fn on_hover(mut self, on_hover: impl Fn(Option<usize>, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(on_hover));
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

    /// Records each range's first character under its name while hit
    /// targets are recorded (a link's or citation's, so its centre lies over
    /// it).
    pub fn first_char_targets(mut self, firsts: Vec<(Range<usize>, SharedString)>) -> Self {
        self.first_chars = firsts;
        self
    }

    /// Its layout, readable once it has been prepainted.
    pub fn layout(&self) -> &TextLayout {
        self.styled.layout()
    }
}

/// The rows a laid-out text is drawn in, from its layout: each wrapped row's
/// byte range, top and left edge (shifted as `align` places it in `bounds`),
/// and whether it ends at a line break the text goes on past. Read only
/// after the text's prepaint.
fn rows_of(layout: &TextLayout, bounds: Bounds<Pixels>, align: TextAlign) -> (Vec<Row>, Vec<RowX>) {
    let line_height = layout.line_height();
    let lines = layout.line_layouts();
    let mut rows = Vec::new();
    let mut xs = Vec::new();
    let mut top = bounds.top();
    let mut line_start = 0;
    let count = lines.len();
    for (number, line) in lines.iter().enumerate() {
        let unwrapped = &line.unwrapped_layout;
        let ends: Vec<usize> = line
            .wrap_boundaries()
            .iter()
            .map(|boundary| unwrapped.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index)
            .chain([line.len()])
            .collect();
        let mut start = 0;
        for (ix, &end) in ends.iter().enumerate() {
            let last_row = ix + 1 == ends.len();
            let start_x = unwrapped.x_for_index(start);
            let end_x = if last_row { unwrapped.width } else { unwrapped.x_for_index(end) };
            let width = end_x - start_x;
            let left = match align {
                TextAlign::Left => bounds.left(),
                TextAlign::Center => bounds.left() + (bounds.size.width - width) / 2.,
                TextAlign::Right => bounds.left() + bounds.size.width - width,
            };
            rows.push(Row {
                range: line_start + start..line_start + end,
                top,
                left,
                breaks: last_row && number + 1 < count,
            });
            xs.push(RowX { line: number, line_start, start_x });
            top += line_height;
            start = end;
        }
        line_start += line.len() + 1;
    }
    (rows, xs)
}

/// The quads that draw `range` of `text` (clamped and floored to char
/// boundaries) over its laid-out rows. Read only after the text's
/// prepaint.
fn selection_quads(text: &str, layout: &TextLayout, bounds: Bounds<Pixels>, align: TextAlign, range: Range<usize>) -> Vec<Bounds<Pixels>> {
    let (start, end) = (floor_char(text, range.start), floor_char(text, range.end));
    if start >= end {
        return Vec::new();
    }
    let (rows, xs) = rows_of(layout, bounds, align);
    let lines = layout.line_layouts();
    let x_of = |row: &Row, index: usize| {
        let at = rows.iter().position(|own| std::ptr::eq(own, row)).map(|at| xs[at]);
        at.and_then(|x| lines.get(x.line).map(|line| line.unwrapped_layout.x_for_index(index - x.line_start) - x.start_x))
            .unwrap_or_default()
    };
    row_quads(start..end, &rows, layout.line_height(), x_of)
}

/// The order a text's paint passes ran in, on this thread (tests only).
#[cfg(test)]
pub(crate) mod passes {
    use std::cell::RefCell;

    thread_local! {
        static PASSES: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn note(pass: &'static str) {
        PASSES.with(|passes| passes.borrow_mut().push(pass));
    }

    pub(crate) fn take() -> Vec<&'static str> {
        PASSES.with(|passes| std::mem::take(&mut *passes.borrow_mut()))
    }
}

/// How to read a row's x positions from its line's layout.
#[derive(Clone, Copy)]
struct RowX {
    line: usize,
    line_start: usize,
    start_x: Pixels,
}

impl Element for SelectableText {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.styled.request_layout(None, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.styled.prepaint(None, inspector_id, bounds, state, window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        let Some(global_id) = global_id else { return };
        window.with_element_state::<PressState, _>(global_id, |state, window| {
            let state = state.unwrap_or_default();
            self.paint_text(&layout, bounds, window, cx);
            self.listen(&layout, hitbox, &state, window);
            self.record_targets(&layout, bounds, window, cx);
            ((), state)
        });
    }
}

impl SelectableText {
    fn paint_text(&self, layout: &TextLayout, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        layout.paint_background(window, cx).ok();
        #[cfg(test)]
        passes::note("background");
        let range = self.selected.clone().unwrap_or_default();
        let quads = selection_quads(&self.text, layout, bounds, window.text_style().text_align, range);
        if !quads.is_empty() {
            let color = cx.ui_theme().foreground.opacity(SELECTION_OPACITY);
            for quad in quads {
                window.paint_quad(fill(quad, color));
                #[cfg(test)]
                passes::note("selection");
            }
        }
        layout.paint_foreground(window, cx).ok();
        #[cfg(test)]
        passes::note("foreground");
    }

    fn listen(&self, layout: &TextLayout, hitbox: &Hitbox, state: &PressState, window: &mut Window) {
        let armed = holds_modifiers(&window.modifiers(), &self.link_modifiers);
        let under = layout.index_for_position(window.mouse_position()).ok();
        let shows_hand = armed && under.is_some_and(|at| self.ranges.iter().any(|range| range.contains(&at)));
        if shows_hand {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        } else if self.on_press.is_some() {
            window.set_cursor_style(CursorStyle::IBeam, hitbox);
        }

        // Moves: the hover report, and a redraw when the pointer's shape
        // over a pressable range changes (the modifiers or the range).
        {
            let (hitbox, layout, hovered) = (hitbox.clone(), layout.clone(), state.hovered.clone());
            let on_hover = self.on_hover.clone();
            let ranges = self.ranges.clone();
            let wanted = self.link_modifiers;
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let index = hitbox.is_hovered(window).then(|| layout.index_for_position(event.position).ok()).flatten();
                if hovered.get() != index {
                    hovered.set(index);
                    if let Some(on_hover) = &on_hover {
                        on_hover(index, window, cx);
                    }
                }
                let over = index.and_then(|index| ranges.iter().position(|range| range.contains(&index)));
                let now = holds_modifiers(&event.modifiers, &wanted) && over.is_some();
                if hitbox.is_hovered(window) && now != shows_hand {
                    window.refresh();
                }
            });
        }

        // A primary press: a pressable range's with its modifiers held (any,
        // when the owner takes no presses), else the owner's.
        {
            let (hitbox, layout, pressed) = (hitbox.clone(), layout.clone(), state.pressed.clone());
            let ranges = self.ranges.clone();
            let (wanted, on_press, takes_ranges) = (self.link_modifiers, self.on_press.clone(), self.on_range.is_some());
            let (index, text) = (self.index, self.text.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                    return;
                }
                let offset = layout.index_for_position(event.position).unwrap_or_else(|nearest| nearest);
                let offset = floor_char(&text, offset);
                let on_range = layout
                    .index_for_position(event.position)
                    .ok()
                    .and_then(|at| ranges.iter().position(|range| range.contains(&at)))
                    .filter(|_| takes_ranges && (on_press.is_none() || holds_modifiers(&event.modifiers, &wanted)));
                if let Some(range) = on_range {
                    pressed.set(Some(range));
                    window.refresh();
                    return;
                }
                if let Some(on_press) = &on_press {
                    let press = TextPress { text: index, offset, clicks: event.click_count, shift: event.modifiers.shift };
                    on_press(&press, window, cx);
                }
            });
        }

        // The release of a range's press: on the same range, it acts.
        if state.pressed.get().is_some() {
            let (hitbox, layout, pressed) = (hitbox.clone(), layout.clone(), state.pressed.clone());
            let ranges = self.ranges.clone();
            let on_range = self.on_range.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                    return;
                }
                let Some(down) = pressed.take() else { return };
                let up = hitbox
                    .is_hovered(window)
                    .then(|| layout.index_for_position(event.position).ok())
                    .flatten()
                    .and_then(|at| ranges.iter().position(|range| range.contains(&at)));
                if up == Some(down)
                    && let Some(on_range) = &on_range
                {
                    on_range(down, event.modifiers, window, cx);
                }
                window.refresh();
            });
        }
    }

    fn record_targets(&self, layout: &TextLayout, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if let Some(record) = &self.record {
            let mask = window.content_mask().bounds;
            record(bounds.intersect(&mask), bounds, Probe::Text(layout.clone()));
        }
        if !hit_targets_enabled(cx) {
            return;
        }
        if let Some(name) = &self.hit_name {
            record_hit_target(name, bounds, window, cx);
        }
        let line_height = layout.line_height();
        for (first, name) in &self.first_chars {
            let Some(start) = layout.position_for_index(first.start) else { continue };
            // The next character's start, when it is on the same line; a
            // sliver at the start otherwise.
            let width = layout
                .position_for_index(first.end)
                .filter(|end| end.y == start.y && end.x > start.x)
                .map_or(px(1.), |end| end.x - start.x);
            record_hit_target(name, Bounds::new(start, size(width, line_height)), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext,
        div, point,
    };

    use super::*;
    use crate::test_support;

    /// What a host's texts told it.
    type Presses = Rc<RefCell<Vec<TextPress>>>;

    /// Two texts, 200 pixels wide: the first selected over `selected`,
    /// recorded in the host's frame unless `hide_second` leaves the second
    /// undrawn, in a box that clips them at `clip` pixels high when set.
    struct Host {
        first: SharedString,
        selected: Option<Range<usize>>,
        runs: Option<Vec<TextRun>>,
        hide_second: bool,
        clip: Option<Pixels>,
        frame: SelectionFrame<usize>,
        presses: Presses,
        layout: Rc<RefCell<Option<TextLayout>>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.frame.clear();
            let presses = self.presses.clone();
            let mut first = SelectableText::new("first", 0, self.first.clone())
                .selected(self.selected.clone())
                .frame(&self.frame, 0)
                .on_press(move |press, _, _| presses.borrow_mut().push(*press));
            if let Some(runs) = self.runs.clone() {
                first = first.runs(runs);
            }
            *self.layout.borrow_mut() = Some(first.layout().clone());
            let presses = self.presses.clone();
            let second = (!self.hide_second).then(|| {
                SelectableText::new("second", 1, "second text")
                    .frame(&self.frame, 1)
                    .on_press(move |press, _, _| presses.borrow_mut().push(*press))
            });
            let texts = div()
                .w(px(200.))
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(10.))
                .child(div().debug_selector(|| "first".into()).child(first))
                .children(second.map(|second| div().debug_selector(|| "second".into()).child(second)));
            match self.clip {
                Some(height) => div().h(height).overflow_hidden().child(texts).into_any_element(),
                None => texts.into_any_element(),
            }
        }
    }

    fn open(first: &'static str, selected: Option<Range<usize>>, runs: Option<Vec<TextRun>>) -> (gpui::Entity<Host>, &'static mut VisualTestContext) {
        let app: &'static mut TestAppContext = Box::leak(Box::new(test_support::app()));
        let (host, cx) = app.add_window_view(move |_, _| Host {
            first: first.into(),
            selected,
            runs,
            hide_second: false,
            clip: None,
            frame: SelectionFrame::new(),
            presses: Rc::default(),
            layout: Rc::default(),
        });
        cx.run_until_parked();
        (host, cx)
    }

    /// gpui's test text system draws every character 0.6 of the font size
    /// wide.
    fn advance(cx: &mut VisualTestContext) -> Pixels {
        cx.update(|window, _| window.text_style().font_size.to_pixels(window.rem_size())) * 0.6
    }

    /// Three rows of ten characters (200 pixels hold about twenty at 16px
    /// and 0.6: the words wrap at their spaces).
    const WRAPPED: &str = "aaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbb ccccccccccccccccc";

    /// The spec's "A selected range" and "A range over a wrapped line": a
    /// quad per covered row, from the range's start to the row's end, the
    /// middle row whole, and the last row to the range's end; the text
    /// with no range paints none.
    #[test]
    fn a_range_paints_a_quad_per_covered_row_and_none_outside_it() {
        passes::take();
        let (host, cx) = open(WRAPPED, Some(5..40), None);
        let quads = passes::take().iter().filter(|pass| **pass == "selection").count();
        assert_eq!(quads, 3, "one quad per covered row, none for the unselected text");
        let layout = host.read_with(cx, |host, _| host.layout.borrow().clone()).expect("laid out");
        let bounds = layout.bounds();
        let line_height = layout.line_height();
        assert_eq!(bounds.size.height, line_height * 3., "three rows");
        let quads = selection_quads(WRAPPED, &layout, bounds, TextAlign::Left, 5..40);
        let advance = advance(cx);
        assert_eq!(quads.len(), 3);
        assert!((quads[0].left() - (bounds.left() + advance * 5.)).abs() < px(0.5), "{quads:?}");
        assert_eq!(quads[0].top(), bounds.top());
        assert!((quads[1].left() - bounds.left()).abs() < px(0.5) && quads[1].top() == bounds.top() + line_height);
        assert!(quads[1].size.width > quads[0].size.width, "the middle row whole: {quads:?}");
        // "ccc…" starts at byte 36: the last quad ends four characters in.
        assert!((quads[2].right() - (bounds.left() + advance * 4.)).abs() < px(0.5), "{quads:?}");
        assert!(selection_quads(WRAPPED, &layout, bounds, TextAlign::Left, 7..7).is_empty());
    }

    /// The spec's "Inline code stays covered": the runs' backgrounds paint
    /// first, then the selection, then the glyphs.
    #[test]
    fn the_selection_paints_over_the_runs_backgrounds_and_under_the_glyphs() {
        let font = gpui::font("Sans");
        let code = TextRun {
            len: 5,
            font: gpui::Font { weight: FontWeight::BOLD, ..font.clone() },
            color: gpui::black(),
            background_color: Some(gpui::red()),
            underline: None,
            strikethrough: None,
        };
        let rest = TextRun { len: 5, background_color: None, font, ..code.clone() };
        passes::take();
        let _ = open("cargo test", Some(0..5), Some(vec![code, rest]));
        let passes = passes::take();
        let first: Vec<&str> = passes.iter().copied().take(3).collect();
        assert_eq!(first, ["background", "selection", "foreground"]);
    }

    /// The spec's "A press reports its place": text, offset, clicks and
    /// shift.
    #[test]
    fn a_press_reports_its_text_offset_clicks_and_shift() {
        let (host, cx) = open("Run cargo", None, None);
        let advance = advance(cx);
        let second = cx.debug_bounds("second").expect("drawn");
        let first = cx.debug_bounds("first").expect("drawn");
        // Before the `c` of "Run cargo": the left half of byte 4's cell.
        let at = point(first.left() + advance * 4. + px(1.), first.top() + px(4.));
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        let shifted = point(second.left() + advance * 2. + px(1.), second.top() + px(4.));
        cx.simulate_mouse_down(shifted, MouseButton::Left, Modifiers::shift());
        cx.simulate_mouse_up(shifted, MouseButton::Left, Modifiers::shift());
        cx.run_until_parked();
        let presses = host.read_with(cx, |host, _| host.presses.borrow().clone());
        assert_eq!(
            presses,
            [
                TextPress { text: 0, offset: 4, clicks: 1, shift: false },
                TextPress { text: 1, offset: 2, clicks: 1, shift: true },
            ]
        );
    }

    /// The frame holds the texts drawn in the last frame alone, and hits a
    /// point between them at the upper one's end.
    #[test]
    fn a_frame_holds_only_the_texts_drawn_in_it() {
        let (host, cx) = open("Run cargo", None, None);
        let frame = host.read_with(cx, |host, _| host.frame.clone());
        assert_eq!(frame.texts().iter().map(|(key, _)| *key).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(frame.len_of(&1), Some("second text".len()));
        let first = cx.debug_bounds("first").expect("drawn");
        let gap = point(first.left() + px(20.), first.bottom() + px(5.));
        assert_eq!(frame.hit(gap, |_| true), Some((0, "Run cargo".len())));
        assert_eq!(frame.hit(gap, |key| *key == 1).map(|(key, _)| key), Some(1));
        host.update(cx, |host, cx| {
            host.hide_second = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(frame.texts().iter().map(|(key, _)| *key).collect::<Vec<_>>(), [0]);
        assert_eq!(frame.len_of(&1), None);
    }

    /// The frame tells whether a text's start and end are in view: a text
    /// cut off by its clip shows its start and not its end, one drawn
    /// whole both, and one not drawn neither.
    #[test]
    fn a_frame_tells_whether_a_texts_ends_are_in_view() {
        let (host, cx) = open("Run cargo", None, None);
        let frame = host.read_with(cx, |host, _| host.frame.clone());
        assert!(frame.shows_start(&0) && frame.shows_end(&0) && frame.shows_start(&1) && frame.shows_end(&1));
        let second = cx.debug_bounds("second").expect("drawn");
        let first = cx.debug_bounds("first").expect("drawn");
        host.update(cx, |host, cx| {
            host.clip = Some(second.top() - first.top() + px(4.));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(frame.shows_start(&0) && frame.shows_end(&0), "the first whole");
        assert!(frame.shows_start(&1) && !frame.shows_end(&1), "the second cut off");
        assert!(!frame.shows_start(&2) && !frame.shows_end(&2), "no such text");
    }
}
