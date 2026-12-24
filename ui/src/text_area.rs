//! A text area: text of several lines, wrapped at its width, for a prompt.
//!
//! It shares the single-line input's editing core: [`EditState`] in its
//! `Lines::Many` mode holds the text, selection and composition and does
//! every edit, and the pure [`WrapMap`] (built from the shaped rows each
//! frame) answers where the cursor goes on up and down ([`motion_vertical`])
//! and which rows are shown ([`first_row_for_cursor`]). [`TextArea`] is the
//! entity: focus, the `TextArea` key context's actions, mouse, clipboard,
//! the platform input handler, and growth from one row to `max_lines` rows,
//! after which it scrolls to keep the cursor's row in view.
//!
//! It binds no escape, tab or shift-tab, binds enter only to pass it on
//! (`TextAreaEnter`, which keeps it while an input method is composing),
//! and lets up on its first row and down on its last go on, so its owner
//! can bind them (a prompt input binds enter to submit). Shift-enter
//! inserts a line break. A lone line break or tab arriving as typed text (a
//! key nothing bound) is dropped; pasted text keeps them.
//!
//! Brindle addition (G37, OpenSpec change `agents-prompt-paste-attachment`):
//! its owner can put inline tokens in the text ([`TextArea::insert_token`]),
//! each one unit for the cursor, a selection and deletion, drawn as an
//! `Inline` [`Attachment`] that never splits across rows (`token_rows`). The
//! owner is told the ids of the tokens an edit removed
//! ([`TextAreaEvent::TokensRemoved`]).
//!
//! [`EditState`]: crate::text_input::EditState

use std::ops::Range;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ClipboardItem, Context, ContentMask, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font, GlobalElementId,
    InteractiveElement, IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    ParentElement, Pixels, Point, Render, ScrollEvent, SharedString, Style, Styled, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, div, fill, point, prelude::FluentBuilder as _, px, relative, size,
};

use crate::actions::{
    TextAreaDown, TextAreaEnter, TextAreaLineEnd, TextAreaLineStart, TextAreaNewline, TextAreaSelectDown, TextAreaSelectLineEnd,
    TextAreaSelectLineStart, TextAreaSelectUp, TextAreaUp, TextInputBackspace, TextInputCopy, TextInputCut,
    TextInputDelete, TextInputDeleteWordBack, TextInputEnd, TextInputHome, TextInputLeft, TextInputPaste,
    TextInputRight, TextInputSelectAll, TextInputSelectEnd, TextInputSelectHome, TextInputSelectLeft,
    TextInputSelectRight, TextInputSelectWordLeft, TextInputSelectWordRight, TextInputWordLeft, TextInputWordRight,
};
use crate::a11y::{Role, Semantic as _, Semantics};
use crate::primitives::focus_visible::focus_from_pointer;
use crate::text_input::{
    EditState, InlineToken, Motion, Underline, Vertical, VerticalMotion, WrapMap, WrapRow, first_row_for_cursor,
    motion_vertical,
};
use crate::token_rows::{LaidLine, Piece, chip_box, lay_out, wrap_map};

/// The rows a text area grows to before it scrolls, unless its owner sets
/// another number.
pub const DEFAULT_MAX_LINES: usize = 8;

/// How faded the placeholder is against the text, and what a component
/// draws in its place.
pub(crate) const PLACEHOLDER_OPACITY: f32 = 0.45;

pub enum TextAreaEvent {
    /// The text changed through the user (typing, paste, deletion, IME), or
    /// its owner put a token in, took one out or made one text.
    Changed,
    /// These inline tokens are gone from the text, by their owner's ids: an
    /// edit removed them (after its [`TextAreaEvent::Changed`]), or the owner
    /// replaced or took out the text they were in. One the owner names
    /// itself ([`TextArea::remove_token`], [`TextArea::replace_token`]) isn't
    /// said.
    TokensRemoved(Vec<u64>),
}

/// Whether text that arrived as typed input is a key nothing bound (enter
/// or tab), which a text area leaves to its owner rather than insert.
pub fn is_unbound_key_text(text: &str) -> bool {
    matches!(text, "\n" | "\r" | "\r\n" | "\t")
}

/// How many rows a text area shows for `rows` rows of text: at least one,
/// at most `max_lines`.
pub fn shown_rows(rows: usize, max_lines: usize) -> usize {
    rows.clamp(1, max_lines.max(1))
}

/// The x of `offset` on `row`, from the row's start.
pub(crate) fn x_in_row(row: &WrapRow, offset: usize) -> f32 {
    let ix = row.stops.partition_point(|(stop, _)| *stop < offset);
    row.stops.get(ix).or(row.stops.last()).map_or(0., |(_, x)| *x)
}

/// The layout the last paint used: what the pointer and the input method
/// are measured against.
struct Painted {
    wrap: WrapMap,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    first_row: usize,
    visible: usize,
}

/// What the wrap map was built from, so an unchanged text at an unchanged
/// width isn't measured again.
#[derive(Clone, PartialEq)]
struct WrapKey {
    generation: u64,
    /// Each token's natural width.
    tokens: Vec<Pixels>,
    width: Pixels,
    font_size: Pixels,
    font: Font,
}

pub struct TextArea {
    focus_handle: FocusHandle,
    state: EditState,
    placeholder: SharedString,
    max_lines: usize,
    read_only: bool,
    /// The x a run of up and down keys aims at.
    goal_x: Option<f32>,
    /// The first row shown, once the text is taller than the area.
    first_row: usize,
    /// Bring the cursor's row into view at the next paint (it moved or the
    /// text changed); a wheel scroll leaves it where it is.
    follow_cursor: bool,
    /// Bumped on every change of the text, for the wrap map's cache.
    generation: u64,
    wrap_cache: Option<(WrapKey, WrapMap)>,
    painted: Option<Painted>,
    /// A drag selection is in progress.
    selecting: bool,
    /// What assistive technology calls the area ([`TextArea::set_name`]).
    name: Option<SharedString>,
    /// A copy key with nothing selected goes on to the contexts around
    /// the area ([`TextArea::copy_passes_when_empty`]).
    copy_passes_when_empty: bool,
    /// An owner draws a suggestion over the empty area
    /// ([`TextArea::set_ghost`]): what the node says in the placeholder's
    /// place.
    ghost: Option<SharedString>,
}

/// A multi-line input's node: named by its owner, its value the text (each
/// inline token's label in its place), the placeholder kept apart.
pub fn text_area_semantics(name: Option<&SharedString>, text: &str, placeholder: &SharedString) -> Semantics {
    let placeholder = Some(placeholder.clone()).filter(|placeholder| !placeholder.is_empty());
    Semantics::new(Role::MultilineTextInput)
        .maybe_name(name.cloned())
        .text(SharedString::from(text.to_string()), placeholder)
}

impl EventEmitter<TextAreaEvent> for TextArea {}

impl Focusable for TextArea {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextArea {
    pub fn new(text: &str, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            state: EditState::multiline(text),
            placeholder: SharedString::default(),
            max_lines: DEFAULT_MAX_LINES,
            read_only: false,
            goal_x: None,
            first_row: 0,
            follow_cursor: true,
            generation: 0,
            wrap_cache: None,
            painted: None,
            selecting: false,
            name: None,
            copy_passes_when_empty: false,
            ghost: None,
        }
    }

    /// An owner draws a suggestion over the area while it is empty (a
    /// prompt input's ghost text): the area paints no placeholder then, and
    /// its node says `spoken` in the placeholder's place, so assistive
    /// technology hears the suggestion and not the placeholder. `None`
    /// brings the placeholder back. The area never takes the suggestion for
    /// its text.
    pub fn set_ghost(&mut self, spoken: Option<SharedString>, cx: &mut Context<Self>) {
        if self.ghost != spoken {
            self.ghost = spoken;
            cx.notify();
        }
    }

    /// What the node says in the placeholder's place, while a suggestion is
    /// drawn over the area.
    pub fn ghost(&self) -> Option<&SharedString> {
        self.ghost.as_ref()
    }

    /// Passes a copy key on to the contexts around the area when nothing is
    /// selected, so an outer binding of the same key acts (an agent zone's
    /// `Copy` of its conversation's selection, OpenSpec change
    /// `agents-chat-selection`); without it a copy key with nothing
    /// selected does nothing and goes no further.
    pub fn copy_passes_when_empty(mut self) -> Self {
        self.copy_passes_when_empty = true;
        self
    }

    /// Clears the selection, the cursor kept where it is.
    pub fn collapse_selection(&mut self, cx: &mut Context<Self>) {
        if self.state.selection().is_empty() {
            return;
        }
        self.state.move_to(self.state.cursor(), false);
        cx.notify();
    }

    pub fn with_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// What assistive technology calls the area. Every owner names it.
    pub fn with_name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// [`TextArea::with_name`], for an owner that names it later.
    pub fn set_name(&mut self, name: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.name = Some(name.into());
        cx.notify();
    }

    pub fn name(&self) -> Option<&SharedString> {
        self.name.as_ref()
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// The placeholder shown while the area is empty.
    pub fn placeholder(&self) -> &SharedString {
        &self.placeholder
    }

    /// The most rows it grows to before it scrolls (at least one).
    pub fn with_max_lines(mut self, max_lines: usize) -> Self {
        self.max_lines = max_lines.max(1);
        self
    }

    pub fn set_max_lines(&mut self, max_lines: usize, cx: &mut Context<Self>) {
        self.max_lines = max_lines.max(1);
        cx.notify();
    }

    pub fn max_lines(&self) -> usize {
        self.max_lines
    }

    /// Makes the area a tab stop, so `Window::focus_next` reaches it.
    pub fn tab_stop(mut self) -> Self {
        self.focus_handle = self.focus_handle.tab_stop(true);
        self
    }

    /// A read-only area still takes focus, moves the cursor, selects and
    /// copies, but changes nothing (its owner's prompt is disabled).
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if self.read_only != read_only {
            self.read_only = read_only;
            cx.notify();
        }
    }

    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// The text, a [`TOKEN_CHAR`](crate::text_input::TOKEN_CHAR) in each
    /// inline token's place ([`TextArea::tokens`]).
    pub fn text(&self) -> &str {
        self.state.text()
    }

    /// The inline tokens in the text (gap G37), in order, each with its
    /// character's offset.
    pub fn tokens(&self) -> impl Iterator<Item = (usize, &InlineToken)> {
        self.state.tokens()
    }

    /// A count that every change of the text, the selection or the cursor
    /// moves on: the same count as before means nothing happened to the area
    /// since.
    pub fn revision(&self) -> u64 {
        self.state.revision()
    }

    /// Puts `token` at the cursor in place of the selection, the cursor
    /// after it, as one edit. Whether it went in: a read-only area is left
    /// alone.
    pub fn insert_token(&mut self, token: InlineToken, cx: &mut Context<Self>) -> bool {
        self.edit(cx, |s| s.insert_token(token));
        !self.read_only
    }

    /// Takes token `id` out, what the person is doing around it left as it
    /// is, in a read-only area too: what it stood for is gone. Whether it
    /// was there.
    pub fn remove_token(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let there = self.state.remove_token(id);
        if there {
            self.changed_text();
            cx.emit(TextAreaEvent::Changed);
            cx.notify();
        }
        there
    }

    /// Token `id` becomes `text`, line breaks and tabs kept as in a paste,
    /// the cursor after it. Whether it did: a read-only area is left alone.
    pub fn replace_token(&mut self, id: u64, text: &str, cx: &mut Context<Self>) -> bool {
        let mut there = false;
        self.edit(cx, |s| there = s.replace_token(id, text));
        there
    }

    pub fn cursor(&self) -> usize {
        self.state.cursor()
    }

    pub fn selection(&self) -> Range<usize> {
        self.state.selection()
    }

    /// Whether an input method is composing text in the area: an enter
    /// then commits the composition and is no one else's.
    pub fn composing(&self) -> bool {
        self.state.marked().is_some()
    }

    /// The first row shown and how many rows show, as last painted.
    pub fn shown(&self) -> Option<(usize, usize)> {
        self.painted.as_ref().map(|p| (p.first_row, p.visible))
    }

    /// Where the text was painted last, in the window.
    pub fn text_bounds(&self) -> Option<Bounds<Pixels>> {
        self.painted.as_ref().map(|p| p.bounds)
    }

    /// How many rows the text took at the last paint.
    pub fn rows(&self) -> Option<usize> {
        self.painted.as_ref().map(|p| p.wrap.rows().len())
    }

    /// Replaces the text from the owner, cursor at the end, its inline
    /// tokens gone with it. This emits no `Changed`.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.state.text() != text {
            self.state.set_text(text);
            self.changed_text();
            self.say_removed(cx);
            cx.notify();
        }
    }

    /// The owner's rewriting of the text (a completion written in), the
    /// cursor at byte `cursor` of it. What it repeats of the text's start
    /// and end stays as it was, inline tokens included
    /// ([`EditState::rewrite`]). This emits no `Changed`.
    pub fn rewrite(&mut self, text: &str, cursor: usize, cx: &mut Context<Self>) {
        self.state.rewrite(0..self.state.text().len(), text);
        self.state.move_to(cursor, false);
        self.changed_text();
        self.say_removed(cx);
        cx.notify();
    }

    /// Remembers the text as handed on by the owner (a prompt it sent), for
    /// [`TextArea::take_handed`].
    pub fn hand_over(&mut self) {
        self.state.hand_over();
    }

    /// Remembers what is outside the first text handed on as handed on
    /// behind it ([`EditState::hand_over_rest`]).
    pub fn hand_over_rest(&mut self) {
        self.state.hand_over_rest();
    }

    /// The text outside the first one handed on, and its tokens' ids in
    /// order ([`EditState::rest`]).
    pub fn rest(&self) -> (String, Vec<u64>) {
        self.state.rest()
    }

    /// Whether no edit went inside the text handed on last
    /// ([`EditState::last_handed_is_whole`]).
    pub fn last_handed_is_whole(&self) -> bool {
        self.state.last_handed_is_whole()
    }

    /// Takes the first text handed over out, as the person goes on typing:
    /// what they typed around it stays, with the cursor, the selection and a
    /// composition on it. All of it stays when they edited that text since.
    /// This emits no `Changed`.
    pub fn take_handed(&mut self, cx: &mut Context<Self>) {
        if self.state.take_handed() {
            self.changed_text();
            self.say_removed(cx);
            cx.notify();
        }
    }

    /// Puts `text` before the text from the owner, the cursor, the selection
    /// and a composition staying on the text they were on. This emits no
    /// `Changed`.
    pub fn put_before(&mut self, text: &str, cx: &mut Context<Self>) {
        self.state.put_before(text);
        self.changed_text();
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.state.select_all();
        cx.notify();
    }

    /// Selects `range` (the cursor at its end; an empty range puts the
    /// cursor there).
    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.state.select(range, false);
        self.goal_x = None;
        self.follow_cursor = true;
        cx.notify();
    }

    /// Puts the cursor at the end of the text (a press below it).
    pub fn move_to_end(&mut self, cx: &mut Context<Self>) {
        self.motion(Motion::End, false, cx);
    }

    /// Inserts text as if typed (the `--send` debug hook): line breaks and
    /// tabs are kept, as a paste keeps them.
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        self.edit(cx, |s| s.insert(text));
    }

    /// Replaces `range` with `text` as one edit, as typing does (it emits
    /// `Changed`; a read-only area is left alone), and puts the cursor at
    /// byte `cursor` of the result: an owner's edit of the text. What `text`
    /// repeats of the range's start and end stays, inline tokens included
    /// ([`EditState::rewrite`]).
    pub fn replace(&mut self, range: Range<usize>, text: &str, cursor: usize, cx: &mut Context<Self>) {
        self.edit(cx, |s| {
            s.rewrite(range, text);
            s.move_to(cursor, false);
        });
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    pub fn describe(&self) -> String {
        self.state.describe()
    }

    fn changed_text(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.goal_x = None;
        self.follow_cursor = true;
    }

    /// Runs an edit, redraws, and reports a change of text. A read-only
    /// area runs none.
    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut EditState)) {
        if self.read_only {
            return;
        }
        // A token's character is any token's, so their ids are compared too.
        let held = |state: &EditState| (state.text().to_string(), state.tokens().map(|(_, t)| t.id).collect::<Vec<_>>());
        let old = held(&self.state);
        f(&mut self.state);
        self.goal_x = None;
        self.follow_cursor = true;
        if old != held(&self.state) {
            self.changed_text();
            cx.emit(TextAreaEvent::Changed);
        }
        self.say_removed(cx);
        cx.notify();
    }

    /// Tells the owner which tokens are gone, if any are.
    fn say_removed(&mut self, cx: &mut Context<Self>) {
        let removed = self.state.take_removed();
        if !removed.is_empty() {
            cx.emit(TextAreaEvent::TokensRemoved(removed));
        }
    }

    fn motion(&mut self, motion: Motion, extend: bool, cx: &mut Context<Self>) {
        self.state.motion(motion, extend);
        self.goal_x = None;
        self.follow_cursor = true;
        cx.notify();
    }

    /// Moves to `offset` (a shown line's start or end), keeping no goal.
    fn move_within_row(&mut self, end: bool, extend: bool, cx: &mut Context<Self>) {
        let Some(painted) = &self.painted else {
            self.motion(if end { Motion::End } else { Motion::Home }, extend, cx);
            return;
        };
        let cursor = self.state.cursor();
        let target = if end { painted.wrap.row_end(cursor) } else { painted.wrap.row_start(cursor) };
        self.state.move_to(target, extend);
        self.goal_x = None;
        self.follow_cursor = true;
        cx.notify();
    }

    /// Up or down a shown line. On the first row up, or the last down, the
    /// key goes on to the owner; with shift there, the selection extends
    /// to the text's start or end instead.
    fn vertical(&mut self, dir: Vertical, extend: bool, cx: &mut Context<Self>) {
        let Some(painted) = &self.painted else {
            cx.propagate();
            return;
        };
        match motion_vertical(&mut self.state, &painted.wrap, dir, self.goal_x, extend) {
            VerticalMotion::Moved { goal_x } => {
                self.goal_x = Some(goal_x);
                self.follow_cursor = true;
                cx.notify();
            }
            VerticalMotion::AtEdge if extend => {
                let motion = match dir {
                    Vertical::Up => Motion::Home,
                    Vertical::Down => Motion::End,
                };
                self.motion(motion, true, cx);
            }
            VerticalMotion::AtEdge => cx.propagate(),
        }
    }

    fn up(&mut self, _: &TextAreaUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(Vertical::Up, false, cx);
    }
    fn down(&mut self, _: &TextAreaDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(Vertical::Down, false, cx);
    }
    fn select_up(&mut self, _: &TextAreaSelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(Vertical::Up, true, cx);
    }
    fn select_down(&mut self, _: &TextAreaSelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(Vertical::Down, true, cx);
    }
    fn line_start(&mut self, _: &TextAreaLineStart, _: &mut Window, cx: &mut Context<Self>) {
        self.move_within_row(false, false, cx);
    }
    fn line_end(&mut self, _: &TextAreaLineEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_within_row(true, false, cx);
    }
    fn select_line_start(&mut self, _: &TextAreaSelectLineStart, _: &mut Window, cx: &mut Context<Self>) {
        self.move_within_row(false, true, cx);
    }
    fn select_line_end(&mut self, _: &TextAreaSelectLineEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_within_row(true, true, cx);
    }
    fn newline(&mut self, _: &TextAreaNewline, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |s| s.insert("\n"));
    }
    /// Enter is the owner's, except while an input method is composing:
    /// then it is the input method's, which commits the composition
    /// through the input handler, and goes no further.
    fn enter(&mut self, _: &TextAreaEnter, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing() {
            cx.propagate();
        }
    }

    fn left(&mut self, _: &TextInputLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::Left, false, cx);
    }
    fn right(&mut self, _: &TextInputRight, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::Right, false, cx);
    }
    fn word_left(&mut self, _: &TextInputWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::WordLeft, false, cx);
    }
    fn word_right(&mut self, _: &TextInputWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::WordRight, false, cx);
    }
    fn home(&mut self, _: &TextInputHome, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::Home, false, cx);
    }
    fn end(&mut self, _: &TextInputEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::End, false, cx);
    }
    fn select_left(&mut self, _: &TextInputSelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::Left, true, cx);
    }
    fn select_right(&mut self, _: &TextInputSelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::Right, true, cx);
    }
    fn select_word_left(&mut self, _: &TextInputSelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::WordLeft, true, cx);
    }
    fn select_word_right(&mut self, _: &TextInputSelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::WordRight, true, cx);
    }
    fn select_home(&mut self, _: &TextInputSelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::Home, true, cx);
    }
    fn select_end(&mut self, _: &TextInputSelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.motion(Motion::End, true, cx);
    }
    fn select_all_action(&mut self, _: &TextInputSelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
    }

    fn backspace(&mut self, _: &TextInputBackspace, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, EditState::backspace);
    }
    fn delete(&mut self, _: &TextInputDelete, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, EditState::delete);
    }
    fn delete_word_back(&mut self, _: &TextInputDeleteWordBack, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, EditState::delete_word_back);
    }

    fn copy(&mut self, _: &TextInputCopy, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.state.labelled(self.state.selection());
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        } else if self.copy_passes_when_empty {
            cx.propagate();
        }
    }
    fn cut(&mut self, _: &TextInputCut, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.state.labelled(self.state.selection());
        if !text.is_empty() && !self.read_only {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.edit(cx, |s| s.insert(""));
        }
    }
    fn paste(&mut self, _: &TextInputPaste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.edit(cx, |s| s.insert(&text));
        }
    }

    /// The text offset under a window position: the nearest place on the
    /// shown row under it (the first or last row above or below the area).
    fn offset_for_position(&self, position: Point<Pixels>) -> usize {
        let Some(painted) = &self.painted else { return 0 };
        let rows = painted.wrap.rows().len();
        if rows == 0 {
            return 0;
        }
        let from_top = ((position.y - painted.bounds.top()) / painted.line_height).floor();
        let row = (painted.first_row as f32 + from_top).clamp(0., (rows - 1) as f32) as usize;
        painted.wrap.offset_at(row, f32::from(position.x - painted.bounds.left()))
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The press is the area's: a frame around it doesn't also move the
        // cursor to the end.
        cx.stop_propagation();
        focus_from_pointer(&self.focus_handle, window, cx);
        let offset = self.offset_for_position(e.position);
        if self.state.press(offset, e.click_count, e.modifiers.shift) {
            self.selecting = true;
        }
        self.goal_x = None;
        cx.notify();
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting && e.pressed_button == Some(MouseButton::Left) {
            self.state.move_to(self.offset_for_position(e.position), true);
            self.follow_cursor = true;
            cx.notify();
        }
    }

    /// A wheel over a text taller than the area scrolls its rows, leaving
    /// the cursor where it is.
    fn scroll_wheel(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(painted) = &self.painted else { return };
        let total = painted.wrap.rows().len();
        if total <= painted.visible {
            return;
        }
        let delta = e.delta.pixel_delta(painted.line_height).y;
        let rows = -(delta / painted.line_height).round() as isize;
        let max = (total - painted.visible) as isize;
        let first = (self.first_row as isize + rows).clamp(0, max) as usize;
        if first != self.first_row {
            self.first_row = first;
            self.follow_cursor = false;
            cx.notify();
        }
        cx.stop_propagation();
    }
}

impl EntityInputHandler for TextArea {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.state.range_from_utf16(&range_utf16);
        actual_range.replace(self.state.range_to_utf16(&range));
        Some(self.state.text()[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.state.range_to_utf16(&self.state.selection()), reversed: self.state.reversed() })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.state.marked().map(|range| self.state.range_to_utf16(&range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.state.unmark();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Enter or tab with nothing bound to it is the owner's to have
        // left alone, not a character to insert.
        if range_utf16.is_none() && !self.composing() && is_unbound_key_text(text) {
            return;
        }
        self.edit(cx, |s| match range_utf16 {
            Some(range) => {
                let range = s.range_from_utf16(&range);
                s.replace(range, text);
            }
            None => s.insert(text),
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |s| {
            let range = range_utf16.map(|r| s.range_from_utf16(&r));
            // The selection is relative to the new text, in its UTF-16 units.
            let selected = selected_utf16.map(|r| EditState::multiline(text).range_from_utf16(&r));
            s.replace_and_mark(range, text, selected);
        });
    }

    /// The range's place on its shown row, for the input method's window:
    /// from its start to its end when both are on that row, else from its
    /// start to the row's end.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let painted = self.painted.as_ref()?;
        let range = self.state.range_from_utf16(&range_utf16);
        let row_ix = painted.wrap.row_of(range.start);
        let row = painted.wrap.rows().get(row_ix)?;
        let end = if painted.wrap.row_of(range.end) == row_ix { range.end } else { row.end };
        let top = painted.bounds.top() + painted.line_height * (row_ix as f32 - painted.first_row as f32);
        let left = painted.bounds.left();
        Some(Bounds::from_corners(
            point(left + px(x_in_row(row, range.start)), top),
            point(left + px(x_in_row(row, end)), top + painted.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.painted.as_ref()?;
        let offset = self.offset_for_position(position);
        Some(self.state.to_utf16(offset))
    }
}

impl Render for TextArea {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A fixed id: the entity's view scopes it.
        div()
            .id("ui-text-area")
            .semantics(&text_area_semantics(
                self.name.as_ref(),
                &self.state.labelled(0..self.state.text().len()),
                self.ghost.as_ref().unwrap_or(&self.placeholder),
            ))
            .key_context("TextArea")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .flex()
            .flex_1()
            .min_w_0()
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::line_start))
            .on_action(cx.listener(Self::line_end))
            .on_action(cx.listener(Self::select_line_start))
            .on_action(cx.listener(Self::select_line_end))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::select_all_action))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_back))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_scroll(cx.listener(Self::scroll_wheel))
            .child(TextAreaElement { area: cx.entity() })
    }
}

// ---- element ----------------------------------------------------------------

/// Paints a [`TextArea`]'s rows, in the inherited text style: the
/// selection and caret use the text color, the placeholder a faded one.
struct TextAreaElement {
    area: Entity<TextArea>,
}

struct Prepainted {
    /// The laid out lines, each with the y its first row is drawn at.
    lines: Vec<(LaidLine, Pixels)>,
    /// The inline tokens on the shown rows.
    tokens: Vec<AnyElement>,
    selection: Vec<PaintQuad>,
    caret: Option<PaintQuad>,
}

/// An inline token as it is drawn: a compact attachment in the middle of a
/// row `height` high, as wide as its label asks, or `width`.
fn token_chip(token: &InlineToken, height: Pixels, width: Option<Pixels>, faded: bool) -> AnyElement {
    let id = token.id;
    chip_box(ElementId::NamedInteger("text-token".into(), id), token.label.clone(), height, width)
        .debug_selector(move || format!("text-token-{id}"))
        .when(faded, |d| d.opacity(0.5))
        .into_any_element()
}

/// What the area shows (its text, else the placeholder) and the runs to
/// shape it with.
fn shown_text(area: &TextArea, window: &Window) -> (SharedString, Vec<TextRun>) {
    let style = window.text_style();
    let color = style.color;
    let run = TextRun {
        len: 0,
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    if area.state.shows_placeholder() {
        // A suggestion drawn over the empty area takes the placeholder's
        // place.
        let text = if area.ghost.is_some() { SharedString::default() } else { area.placeholder.clone() };
        let faded = TextRun { len: text.len(), color: color.opacity(PLACEHOLDER_OPACITY), ..run };
        return (text, vec![faded]);
    }
    let color = if area.read_only { color.opacity(0.5) } else { color };
    let runs = area
        .state
        .run_lens()
        .into_iter()
        .map(|(len, underline)| TextRun {
            len,
            color,
            underline: match underline {
                Underline::None => None,
                Underline::Composition => Some(UnderlineStyle { color: Some(color), thickness: px(1.0), wavy: false }),
            },
            ..run.clone()
        })
        .collect();
    (area.state.text().to_string().into(), runs)
}

impl Element for TextAreaElement {
    /// Each inline token's natural width.
    type RequestLayoutState = Vec<Pixels>;
    type PrepaintState = Prepainted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    /// As tall as its rows at the width it is given, from one to
    /// `max_lines`.
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Vec<Pixels>) {
        let area = self.area.read(cx);
        let (text, runs) = shown_text(area, window);
        let max_lines = area.max_lines;
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let chips: Vec<AnyElement> =
            area.state.tokens().map(|(_, token)| token_chip(token, line_height, None, false)).collect();
        let natural = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let tokens: Vec<Pixels> =
            chips.into_iter().map(|mut chip| chip.layout_as_root(natural, window, cx).width.ceil()).collect();
        let widths = tokens.clone();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
            });
            let rows = lay_out(&text, &runs, &widths, font_size, width, window).iter().map(LaidLine::rows).sum();
            size(width.unwrap_or(px(0.)), line_height * shown_rows(rows, max_lines) as f32)
        });
        (layout, tokens)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        tokens: &mut Vec<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Prepainted {
        let area = self.area.read(cx);
        let style = window.text_style();
        let color = style.color;
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let (text, runs) = shown_text(area, window);
        let placeholder = area.state.shows_placeholder();
        let shaped = lay_out(&text, &runs, tokens, font_size, Some(bounds.size.width), window);
        // The rows of the text itself (an empty text's one row while the
        // placeholder shows), from the cache while nothing changed.
        let key = WrapKey {
            generation: area.generation,
            tokens: std::mem::take(tokens),
            width: bounds.size.width,
            font_size,
            font: style.font(),
        };
        let wrap = match &area.wrap_cache {
            Some((cached, wrap)) if *cached == key && !placeholder => wrap.clone(),
            _ if placeholder => WrapMap::new(vec![WrapRow { start: 0, end: 0, wraps: false, stops: vec![(0, 0.)] }]),
            _ => wrap_map(&shaped),
        };
        let total = wrap.rows().len();
        let visible = ((bounds.size.height / line_height).round() as usize).max(1);
        let cursor = area.state.cursor();
        let cursor_row = wrap.row_of(cursor);
        let first_row = if area.follow_cursor {
            first_row_for_cursor(area.first_row, cursor_row, visible, total)
        } else {
            area.first_row.min(total.saturating_sub(visible))
        };
        let row_top = |row: usize| bounds.top() + line_height * (row as f32 - first_row as f32);

        // Each laid out line's first row is where its rows start counting.
        let mut lines = Vec::with_capacity(shaped.len());
        let mut row = 0;
        for line in shaped {
            let rows = line.rows();
            lines.push((line, row_top(row)));
            row += rows;
        }
        // The tokens on the rows the area shows, each where its row has it.
        let held: Vec<&InlineToken> = area.state.tokens().map(|(_, token)| token).collect();
        let mut chips = Vec::new();
        for (line, top) in &lines {
            let LaidLine::Tokens(_, rows) = line else { continue };
            for (ix, row) in rows.iter().enumerate() {
                let top = *top + line_height * ix as f32;
                if top + line_height <= bounds.top() || top >= bounds.bottom() {
                    continue;
                }
                for piece in &row.pieces {
                    if let Piece::Token { x, ix, width } = piece
                        && let Some(token) = held.get(*ix)
                    {
                        let chip = token_chip(token, line_height, Some(*width), area.read_only);
                        chips.push((chip, point(bounds.left() + *x, top), *width));
                    }
                }
            }
        }

        let selection = area.state.selection();
        let selection_quads = if selection.is_empty() || placeholder {
            Vec::new()
        } else {
            wrap.rows()
                .iter()
                .enumerate()
                .filter(|(_, r)| r.start <= selection.end && selection.start <= r.end)
                .map(|(ix, r)| {
                    let from = x_in_row(r, selection.start.max(r.start));
                    let to = x_in_row(r, selection.end.min(r.end));
                    // A selected line break shows as a sliver past the row.
                    let to = if selection.end > r.end && !r.wraps { to + 4. } else { to };
                    fill(
                        Bounds::from_corners(
                            point(bounds.left() + px(from), row_top(ix)),
                            point(bounds.left() + px(to), row_top(ix) + line_height),
                        ),
                        color.opacity(0.28),
                    )
                })
                .collect()
        };
        let caret_x = if placeholder { 0. } else { wrap.x_of(cursor) };
        let caret = (!area.read_only).then(|| {
            fill(Bounds::new(point(bounds.left() + px(caret_x), row_top(cursor_row)), size(px(1.5), line_height)), color)
        });
        self.area.update(cx, |area, _| {
            area.first_row = first_row;
            area.follow_cursor = false;
            if !placeholder {
                area.wrap_cache = Some((key, wrap.clone()));
            }
            area.painted = Some(Painted { wrap, bounds, line_height, first_row, visible });
        });
        let tokens = window.with_content_mask(Some(ContentMask { bounds }), |window| {
            chips
                .into_iter()
                .map(|(mut chip, origin, width)| {
                    chip.prepaint_as_root(origin, size(width.into(), line_height.into()), window, cx);
                    chip
                })
                .collect()
        });
        Prepainted { lines, tokens, selection: selection_quads, caret }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Vec<Pixels>,
        prepainted: &mut Prepainted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.area.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.area.clone()), cx);
        let focused = focus_handle.is_focused(window);
        let line_height = window.line_height();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in prepainted.selection.drain(..) {
                window.paint_quad(quad);
            }
            for (line, top) in &prepainted.lines {
                let height = line_height * line.rows() as f32;
                // Lines wholly outside the area paint nothing.
                if *top + height < bounds.top() || *top > bounds.bottom() {
                    continue;
                }
                let rows = match line {
                    LaidLine::Text(line) => {
                        line.paint(point(bounds.left(), *top), line_height, TextAlign::Left, None, window, cx).ok();
                        continue;
                    }
                    LaidLine::Tokens(_, rows) => rows,
                };
                for (ix, row) in rows.iter().enumerate() {
                    let top = *top + line_height * ix as f32;
                    for piece in &row.pieces {
                        // A token is painted after the texts.
                        if let Piece::Text { x, line } = piece {
                            line.paint(point(bounds.left() + *x, top), line_height, TextAlign::Left, None, window, cx).ok();
                        }
                    }
                }
            }
            for token in &mut prepainted.tokens {
                token.paint(window, cx);
            }
            if focused && let Some(caret) = prepainted.caret.take() {
                window.paint_quad(caret);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext, ClipboardItem, Context, Entity, InteractiveElement, IntoElement, KeyBinding, ParentElement,
        Render, Styled, VisualTestContext, Window, actions, div, px,
    };

    use super::*;
    use crate::test_support;

    actions!(text_area_test, [OwnerEnter, OwnerUp, OwnerDown, OwnerTab, OwnerEscape]);

    /// An owner around a text area that binds the keys the area leaves it,
    /// and counts them.
    struct Host {
        area: Entity<TextArea>,
        owned: Vec<&'static str>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("Owner")
                .on_action(cx.listener(|host, _: &OwnerEnter, _, _| host.owned.push("enter")))
                .on_action(cx.listener(|host, _: &OwnerUp, _, _| host.owned.push("up")))
                .on_action(cx.listener(|host, _: &OwnerDown, _, _| host.owned.push("down")))
                .on_action(cx.listener(|host, _: &OwnerTab, _, _| host.owned.push("tab")))
                .on_action(cx.listener(|host, _: &OwnerEscape, _, _| host.owned.push("escape")))
                // 20 characters wide: the test text system's characters
                // are 0.6em, so 6px at 10px.
                .w(px(120.))
                .text_size(px(10.))
                .line_height(px(10.))
                .child(self.area.clone())
        }
    }

    /// A focused text area holding `text`, cursor at its end, in an owner.
    fn area(text: &str) -> (Entity<Host>, Entity<TextArea>, &'static mut VisualTestContext) {
        let mut app = test_support::app();
        app.update(|cx| {
            cx.bind_keys([
                KeyBinding::new("enter", OwnerEnter, Some("Owner")),
                KeyBinding::new("up", OwnerUp, Some("Owner")),
                KeyBinding::new("down", OwnerDown, Some("Owner")),
                KeyBinding::new("tab", OwnerTab, Some("Owner")),
                KeyBinding::new("escape", OwnerEscape, Some("Owner")),
            ])
        });
        let text = text.to_string();
        let (host, cx) = app.add_window_view(move |_, cx| Host { area: cx.new(|cx| TextArea::new(&text, cx)), owned: Vec::new() });
        let area = host.read_with(cx, |host, _| host.area.clone());
        cx.update(|window, cx| window.focus(&area.focus_handle(cx), cx));
        cx.run_until_parked();
        // `add_window_view` keeps its context until the test ends.
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        (host, area, cx)
    }

    fn text(area: &Entity<TextArea>, cx: &mut VisualTestContext) -> String {
        area.read_with(cx, |area, _| area.text().to_string())
    }

    fn owned(host: &Entity<Host>, cx: &mut VisualTestContext) -> Vec<&'static str> {
        host.read_with(cx, |host, _| host.owned.clone())
    }

    actions!(text_area_copy_test, [OwnerCopy]);

    /// An owner binding ctrl-c itself around `field`, counting its copies.
    struct CopyHost {
        field: gpui::AnyView,
        copies: usize,
    }

    impl Render for CopyHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("CopyOwner")
                .on_action(cx.listener(|host, _: &OwnerCopy, _, _| host.copies += 1))
                .w(px(200.))
                .child(self.field.clone())
        }
    }

    /// A focused `field` holding `word` in an owner binding ctrl-c; selected
    /// whole when `select`.
    fn copy_host<V: Render + Focusable>(
        make: impl FnOnce(&mut Context<V>) -> V + 'static,
        select: impl FnOnce(&mut V, &mut Context<V>) + 'static,
    ) -> (Entity<CopyHost>, &'static mut VisualTestContext) {
        let mut app = test_support::app();
        app.update(|cx| cx.bind_keys([KeyBinding::new("ctrl-c", OwnerCopy, Some("CopyOwner"))]));
        let (host, cx) = app.add_window_view(move |_, cx| {
            let field = cx.new(|cx| {
                let mut field = make(cx);
                select(&mut field, cx);
                field
            });
            CopyHost { field: field.into(), copies: 0 }
        });
        let field = host.read_with(cx, |host, _| host.field.clone());
        let field = field.downcast::<V>().expect("the field");
        cx.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
        cx.run_until_parked();
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        (host, cx)
    }

    /// The spec's "Passed on when empty" and "Kept when something is
    /// selected" (OpenSpec change `agents-chat-selection`): with the option,
    /// ctrl-c with nothing selected reaches the owner's binding, and with a
    /// selection copies it and goes no further; without it, ctrl-c with
    /// nothing selected goes nowhere.
    #[test]
    fn a_copy_key_passes_on_only_with_the_option_and_nothing_selected() {
        let copies = |host: &Entity<CopyHost>, cx: &mut VisualTestContext| host.read_with(cx, |host, _| host.copies);
        let (host, cx) = copy_host(|cx| TextArea::new("word", cx).copy_passes_when_empty(), |_, _| {});
        cx.simulate_keystrokes("ctrl-c");
        assert_eq!(copies(&host, cx), 1, "passed on to the owner");
        let (host, cx) = copy_host(|cx| TextArea::new("word", cx).copy_passes_when_empty(), |area, cx| area.select_all(cx));
        cx.simulate_keystrokes("ctrl-c");
        assert_eq!(copies(&host, cx), 0, "kept: something is selected");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("word"));
        let (host, cx) = copy_host(|cx| TextArea::new("word", cx), |_, _| {});
        cx.simulate_keystrokes("ctrl-c");
        assert_eq!(copies(&host, cx), 0, "without the option, kept");
        // The find bar's and the palettes' single-line input: unchanged.
        let (host, cx) = copy_host(|cx| crate::text_input::TextInput::new("word", cx), |_, _| {});
        cx.simulate_keystrokes("ctrl-c");
        assert_eq!(copies(&host, cx), 0, "a text input keeps its copy key");
    }

    /// An owner clears the selection, the cursor kept.
    #[test]
    fn collapsing_the_selection_keeps_the_cursor() {
        let (_, area, cx) = area("one two");
        cx.update(|_, cx| area.update(cx, |area, cx| area.select(4..7, cx)));
        cx.update(|_, cx| area.update(cx, |area, cx| area.collapse_selection(cx)));
        assert_eq!(area.read_with(cx, |area, _| (area.selection(), area.cursor())), (7..7, 7));
    }

    /// The spec's "Multi-line paste".
    #[test]
    fn a_paste_keeps_its_lines() {
        let (_, area, cx) = area("");
        cx.write_to_clipboard(ClipboardItem::new_string("one\r\ntwo".to_string()));
        cx.simulate_keystrokes("ctrl-v");
        assert_eq!(text(&area, cx), "one\ntwo");
        assert_eq!(area.read_with(cx, |area, _| area.rows()), Some(2));
    }

    /// The spec's "Wrapping": 30 characters in 20 show on two rows and
    /// hold no line break.
    #[test]
    fn long_lines_wrap_at_the_width() {
        let (_, area, cx) = area("");
        cx.simulate_input("abcdefghijklmnopqrstuvwxyz0123");
        assert_eq!(text(&area, cx), "abcdefghijklmnopqrstuvwxyz0123");
        assert_eq!(area.read_with(cx, |area, _| area.rows()), Some(2));
    }

    /// The spec's "Down keeps the column".
    #[test]
    fn down_keeps_the_column() {
        let (host, area, cx) = area("abcdef\nxy\nabcdef");
        cx.simulate_keystrokes("ctrl-home right right right right down down");
        assert_eq!(area.read_with(cx, |area, _| area.cursor()), 14);
        // On the last row, down is the owner's; so is up on the first.
        cx.simulate_keystrokes("down");
        cx.simulate_keystrokes("ctrl-home up");
        assert_eq!(owned(&host, cx), ["down", "up"]);
        // With shift there, the selection reaches the text's end instead.
        cx.simulate_keystrokes("shift-down shift-down shift-down");
        assert_eq!(area.read_with(cx, |area, _| area.selection()), 0..16);
        assert_eq!(owned(&host, cx), ["down", "up"]);
    }

    /// The spec's "Shift-enter".
    #[test]
    fn shift_enter_breaks_the_line() {
        let (_, area, cx) = area("ab");
        cx.simulate_keystrokes("ctrl-home right shift-enter");
        assert_eq!(text(&area, cx), "a\nb");
    }

    /// The spec's "Enter goes to the owner", and the other keys it leaves.
    #[test]
    fn enter_escape_and_tab_go_to_the_owner() {
        let (host, area, cx) = area("ab");
        cx.simulate_keystrokes("enter tab escape");
        assert_eq!(owned(&host, cx), ["enter", "tab", "escape"]);
        assert_eq!(text(&area, cx), "ab");
    }

    /// With no owner binding them, enter and tab still insert nothing.
    #[test]
    fn unbound_enter_and_tab_insert_nothing() {
        let mut app = test_support::app();
        let (area, cx) = app.add_window_view(|_, cx| TextArea::new("ab", cx));
        cx.update(|window, cx| window.focus(&area.focus_handle(cx), cx));
        cx.simulate_keystrokes("enter tab");
        assert_eq!(area.read_with(cx, |area, _| area.text().to_string()), "ab");
        assert!(is_unbound_key_text("\r\n") && !is_unbound_key_text("a\n"));
    }

    /// The spec's "Composing": enter commits the composition, which the
    /// input method sends, and never reaches the owner.
    #[test]
    fn enter_while_composing_is_not_the_owners() {
        let (host, area, cx) = area("ab");
        cx.update(|window, cx| {
            area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, "e", None, window, cx));
        });
        assert!(area.read_with(cx, |area, _| area.composing()));
        cx.simulate_keystrokes("enter");
        cx.update(|window, cx| area.update(cx, |area, cx| area.replace_text_in_range(None, "é", window, cx)));
        assert_eq!(text(&area, cx), "abé");
        assert!(!area.read_with(cx, |area, _| area.composing()));
        assert!(owned(&host, cx).is_empty());
        // Composed, enter is the owner's again.
        cx.simulate_keystrokes("enter");
        assert_eq!(owned(&host, cx), ["enter"]);
    }

    /// The spec's "Grows then scrolls": 12 lines in an area of 8 make it 8
    /// rows tall, showing the cursor's row.
    #[test]
    fn grows_to_its_lines_then_scrolls() {
        let (_, area, cx) = area("one");
        let height = |cx: &mut VisualTestContext| {
            area.read_with(cx, |area, _| area.painted.as_ref().map(|p| f32::from(p.bounds.size.height)))
        };
        assert_eq!(height(cx), Some(10.));
        cx.simulate_keystrokes("shift-enter shift-enter");
        assert_eq!(height(cx), Some(30.));
        let twelve: Vec<String> = (1..=12).map(|n| n.to_string()).collect();
        cx.update(|_, cx| area.update(cx, |area, cx| area.set_text(&twelve.join("\n"), cx)));
        cx.run_until_parked();
        assert_eq!(height(cx), Some(80.));
        assert_eq!(area.read_with(cx, |area, _| (area.shown(), area.rows())), (Some((4, 8)), Some(12)));
        // Back to the first line: its row comes into view.
        cx.simulate_keystrokes("ctrl-home");
        assert_eq!(area.read_with(cx, |area, _| area.shown()), Some((0, 8)));
        // An owner's lower limit holds too.
        cx.update(|_, cx| area.update(cx, |area, cx| area.set_max_lines(3, cx)));
        cx.run_until_parked();
        assert_eq!(height(cx), Some(30.));
    }

    /// Home and end go to the shown line's ends, ctrl-home and ctrl-end to
    /// the text's.
    #[test]
    fn home_and_end_of_the_shown_line() {
        let (_, area, cx) = area("abcdefghijklmnopqrstuvwxyz0123\nxy");
        let cursor = |cx: &mut VisualTestContext| area.read_with(cx, |area, _| area.cursor());
        cx.simulate_keystrokes("ctrl-home right right end");
        assert_eq!(cursor(cx), 19);
        cx.simulate_keystrokes("down home");
        assert_eq!(cursor(cx), 20);
        cx.simulate_keystrokes("end");
        assert_eq!(cursor(cx), 30);
        cx.simulate_keystrokes("ctrl-end");
        assert_eq!(cursor(cx), 33);
        cx.simulate_keystrokes("shift-home");
        assert_eq!(area.read_with(cx, |area, _| area.selection()), 31..33);
    }

    /// A read-only area moves and selects but changes nothing.
    #[test]
    fn a_read_only_area_changes_nothing() {
        let (_, area, cx) = area("ab");
        cx.update(|_, cx| area.update(cx, |area, cx| area.set_read_only(true, cx)));
        cx.simulate_input("x");
        cx.simulate_keystrokes("backspace shift-enter left");
        assert_eq!(text(&area, cx), "ab");
        assert_eq!(area.read_with(cx, |area, _| area.cursor()), 1);
    }

    // ---- inline tokens (OpenSpec change `agents-prompt-paste-attachment`) ----

    /// Puts token `id` at the cursor, labelled `label`, and draws it.
    fn put_token(area: &Entity<TextArea>, id: u64, label: &str, cx: &mut VisualTestContext) {
        let token = InlineToken { id, label: label.to_string().into() };
        assert!(cx.update(|_, cx| area.update(cx, |area, cx| area.insert_token(token, cx))));
        cx.run_until_parked();
    }

    /// Where token `id` is drawn, from the text's top left corner: its left,
    /// top, width and height.
    fn token_box(area: &Entity<TextArea>, id: u64, cx: &mut VisualTestContext) -> Option<[f32; 4]> {
        let origin = area.read_with(cx, |area, _| area.text_bounds()).expect("painted").origin;
        // A test names a few tokens only.
        let selector = match id {
            1 => "text-token-1",
            _ => "text-token-2",
        };
        let bounds = cx.debug_bounds(selector)?;
        let at = bounds.origin - origin;
        Some([at.x, at.y, bounds.size.width, bounds.size.height].map(f32::from))
    }

    /// The events `area` emits, each as a word.
    fn events(area: &Entity<TextArea>, cx: &mut VisualTestContext) -> std::rc::Rc<std::cell::RefCell<Vec<String>>> {
        let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = said.clone();
        cx.update(|_, cx| {
            cx.subscribe(area, move |_, event: &TextAreaEvent, _| {
                log.borrow_mut().push(match event {
                    TextAreaEvent::Changed => "changed".to_string(),
                    TextAreaEvent::TokensRemoved(ids) => format!("removed {ids:?}"),
                })
            })
            .detach()
        });
        said
    }

    /// A token is drawn where it is in the text, a compact attachment within
    /// its row, and the cursor passes it in one step.
    #[test]
    fn a_token_is_drawn_at_its_place_and_passed_in_one_step() {
        let (_, area, cx) = area("look");
        put_token(&area, 1, "log", cx);
        let [left, top, width, height] = token_box(&area, 1, cx).expect("drawn");
        // Four characters of 6px before it; its label's three of 7.2px, the
        // icon (12), the gap (4), and the padding, border and margins (12).
        assert_eq!((left, top, height), (24., 0., 10.));
        assert!((49. ..=51.).contains(&width), "{width}");
        assert!(cx.debug_bounds("attachment-media").is_some() && cx.debug_bounds("attachment-title").is_some());
        cx.simulate_input("ed");
        assert_eq!(text(&area, cx), "look\u{FFFC}ed");
        let x_of = |offset: usize, cx: &mut VisualTestContext| {
            area.read_with(cx, |area, _| area.painted.as_ref().map(|p| p.wrap.x_of(offset))).expect("painted")
        };
        assert_eq!([x_of(4, cx), x_of(7, cx), x_of(9, cx)], [24., 24. + width, 36. + width]);
        cx.simulate_keystrokes("left left left");
        assert_eq!(area.read_with(cx, |area, _| area.cursor()), 4);
        cx.simulate_keystrokes("shift-right");
        assert_eq!(area.read_with(cx, |area, _| area.selection()), 4..7);
        assert_eq!(area.read_with(cx, |area, _| area.rows()), Some(1));
    }

    /// The spec's "At a line's end": a token that doesn't fit in what is
    /// left of its row is drawn whole on the next, after a space, a word it
    /// touches or a line break alike; and one wider than a row is cut to it.
    #[test]
    fn a_token_wraps_whole() {
        for before in ["abcdefgh ijklmno ", "abcdefghijklmnop"] {
            let (_, area, cx) = area(before);
            put_token(&area, 1, "log", cx);
            let [left, top, width, _] = token_box(&area, 1, cx).expect("drawn");
            assert_eq!((left, top), (0., 10.), "{before:?}");
            assert!(width < 60.);
            assert_eq!(area.read_with(cx, |area, _| area.rows()), Some(2));
            // Text after it stays on its row, and wraps in turn.
            cx.simulate_input(" and fix it all");
            assert_eq!(area.read_with(cx, |area, _| area.rows()), Some(3), "{before:?}");
        }
        let (_, area, cx) = area("a ");
        put_token(&area, 1, "a label far longer than one row", cx);
        assert_eq!(token_box(&area, 1, cx), Some([0., 10., 120., 10.]));
        cx.simulate_input(" b");
        // A token after it, and a line of its own without one.
        put_token(&area, 2, "2", cx);
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("plain");
        let [left, top, ..] = token_box(&area, 2, cx).expect("drawn");
        assert_eq!((left, top), (12., 20.));
        assert_eq!(area.read_with(cx, |area, _| area.rows()), Some(4));
        // Up from the last row keeps the column through the tokens' rows.
        cx.simulate_keystrokes("home right up");
        assert_eq!(area.read_with(cx, |area, _| area.painted.as_ref().map(|p| p.wrap.row_of(area.cursor()))), Some(2));
    }

    /// The spec's "Backspace over a token" and "A selection holding two
    /// tokens", as the owner hears them.
    #[test]
    fn an_edit_over_tokens_tells_the_owner_after_the_change() {
        let (_, area, cx) = area("a");
        let said = events(&area, cx);
        put_token(&area, 1, "one", cx);
        assert_eq!(said.take(), ["changed"]);
        cx.simulate_keystrokes("backspace");
        assert_eq!(said.take(), ["changed", "removed [1]"]);
        assert_eq!(text(&area, cx), "a");
        cx.run_until_parked();
        put_token(&area, 1, "one", cx);
        cx.simulate_input("b");
        put_token(&area, 2, "two", cx);
        said.take();
        cx.simulate_keystrokes("shift-left shift-left shift-left");
        cx.simulate_input("x");
        assert_eq!((text(&area, cx).as_str(), said.take()), ("ax", vec!["changed".into(), "removed [1, 2]".to_string()]));
        // One token in place of another is a change, though the text reads
        // the same.
        put_token(&area, 1, "one", cx);
        cx.simulate_keystrokes("shift-left");
        said.take();
        put_token(&area, 2, "two", cx);
        assert_eq!(said.take(), ["changed", "removed [1]"]);
    }

    /// The owner's own edits: a token named isn't said, one that goes with
    /// the text is, and a read-only area takes no new one.
    #[test]
    fn the_owner_puts_replaces_and_takes_out_tokens() {
        let (_, area, cx) = area("a");
        let said = events(&area, cx);
        put_token(&area, 1, "one", cx);
        put_token(&area, 2, "two", cx);
        said.take();
        let replaced = cx.update(|_, cx| area.update(cx, |area, cx| area.replace_token(1, "x\ny", cx)));
        assert!(replaced);
        assert_eq!((text(&area, cx).as_str(), said.take()), ("ax\ny\u{FFFC}", vec!["changed".to_string()]));
        cx.update(|_, cx| {
            area.update(cx, |area, cx| {
                area.set_read_only(true, cx);
                assert!(!area.insert_token(InlineToken { id: 3, label: "3".into() }, cx));
                assert!(!area.replace_token(2, "no", cx));
                assert!(area.remove_token(2, cx) && !area.remove_token(2, cx));
                area.set_read_only(false, cx);
            })
        });
        assert_eq!((text(&area, cx).as_str(), said.take()), ("ax\ny", vec!["changed".to_string()]));
        put_token(&area, 1, "one", cx);
        said.take();
        // A draft handed over and taken goes with its tokens; so does a text
        // the owner sets.
        cx.update(|_, cx| area.update(cx, |area, _| area.hand_over()));
        cx.simulate_input("next");
        cx.update(|_, cx| area.update(cx, |area, cx| area.take_handed(cx)));
        assert_eq!((text(&area, cx).as_str(), said.take().last().cloned()), ("next", Some("removed [1]".to_string())));
        put_token(&area, 2, "two", cx);
        said.take();
        cx.update(|_, cx| area.update(cx, |area, cx| area.rewrite("next! \u{FFFC}", 6, cx)));
        assert_eq!((area.read_with(cx, |area, _| (area.tokens().count(), area.cursor())), said.take()), ((1, 6), vec![]));
        cx.update(|_, cx| area.update(cx, |area, cx| area.set_text("", cx)));
        assert_eq!(said.take(), ["removed [2]"]);
    }

    /// The spec's "Copied": copy and cut give a token's label, and what is
    /// pasted is text.
    #[test]
    fn a_copied_token_is_its_label() {
        let (_, area, cx) = area("a");
        put_token(&area, 1, "pasted text · 300 lines", cx);
        cx.simulate_input("b");
        cx.simulate_keystrokes("ctrl-a ctrl-c");
        let copied = |cx: &mut VisualTestContext| cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied(cx).as_deref(), Some("apasted text · 300 linesb"));
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        let said = events(&area, cx);
        cx.simulate_keystrokes("ctrl-x");
        assert_eq!(copied(cx).as_deref(), Some("apasted text · 300 linesb"));
        assert_eq!(said.take(), ["changed", "removed [1]"]);
        cx.simulate_keystrokes("ctrl-v");
        assert_eq!(text(&area, cx), "apasted text · 300 linesb");
        assert_eq!(area.read_with(cx, |area, _| area.tokens().count()), 0);
    }

    /// A press lands on the nearer side of a token, two presses select it,
    /// and each key or press that moves the cursor moves the revision on.
    #[test]
    fn a_press_on_a_token_and_the_revision() {
        let (_, area, cx) = area("ab");
        put_token(&area, 1, "log", cx);
        cx.simulate_input(" c");
        let token = cx.debug_bounds("text-token-1").expect("drawn");
        let quarter = point(token.size.width / 4., px(0.));
        let state = |cx: &mut VisualTestContext| area.read_with(cx, |area, _| (area.selection(), area.revision()));
        let (_, first) = state(cx);
        cx.simulate_click(token.center() - quarter, gpui::Modifiers::none());
        let (selection, second) = state(cx);
        assert_eq!((selection, second != first), (2..2, true));
        cx.simulate_click(token.center() + quarter, gpui::Modifiers::none());
        assert_eq!(state(cx).0, 5..5);
        for side in [token.center() - quarter, token.center() + quarter] {
            let press = MouseDownEvent { position: side, button: MouseButton::Left, click_count: 2, ..Default::default() };
            cx.simulate_event(press);
            cx.run_until_parked();
            assert_eq!(state(cx).0, 2..5);
        }
        let (_, before) = state(cx);
        cx.run_until_parked();
        assert_eq!(state(cx).1, before, "nothing happened");
        cx.simulate_keystrokes("left");
        assert_ne!(state(cx).1, before);
    }

    /// Tokens on rows scrolled out of view aren't drawn.
    #[test]
    fn a_token_scrolled_out_of_view_is_not_drawn() {
        let (_, area, cx) = area("");
        put_token(&area, 1, "log", cx);
        cx.update(|_, cx| area.update(cx, |area, cx| area.set_max_lines(2, cx)));
        cx.simulate_keystrokes("shift-enter shift-enter shift-enter");
        put_token(&area, 2, "end", cx);
        assert_eq!(area.read_with(cx, |area, _| area.shown()), Some((2, 2)));
        assert_eq!(token_box(&area, 1, cx), None);
        assert_eq!(token_box(&area, 2, cx).map(|[left, top, ..]| (left, top)), Some((0., 10.)));
    }

    /// The input method's window sits at the range on its wrapped row.
    #[test]
    fn caret_bounds_follow_wrapped_rows() {
        let (_, area, cx) = area("abcdefghijklmnopqrstuvwxyz0123");
        let bounds = cx.update(|window, cx| {
            area.update(cx, |area, cx| area.bounds_for_range(22..23, Bounds::default(), window, cx))
        });
        let bounds = bounds.expect("bounds on a painted area");
        let origin = area.read_with(cx, |area, _| area.painted.as_ref().map(|p| p.bounds.origin)).unwrap_or_default();
        assert_eq!(f32::from(bounds.top() - origin.y), 10.);
        assert_eq!(f32::from(bounds.left() - origin.x), 12.);
        assert_eq!(f32::from(bounds.size.width), 6.);
    }
}
