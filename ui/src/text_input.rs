//! A single-line text input: the palettes' filter and prompt, and the
//! settings dialog's fields.
//!
//! [`EditState`] holds the text, selection and IME composition and does all
//! the editing; it has no GPUI dependency, so it is unit-tested. [`TextInput`]
//! is the entity around it: focus, key actions, mouse, clipboard, and the
//! platform input handler that typed text and input methods arrive through.
//! [`TextInputElement`] shapes the line and paints the selection and caret.
//!
//! Gap (G-S1, OpenSpec change `env-secrets`): [`TextInput::masked`] is
//! shadcn's Input with `type="password"`, which gpui has no counterpart of.

use std::collections::VecDeque;
use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, ContentMask, CursorStyle, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, InteractiveElement, IntoElement,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, Pixels, Point,
    Render, ShapedLine, SharedString, Style, Styled, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, div, fill,
    point, px, relative, size,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::primitives::focus_visible::focus_from_pointer;
use crate::primitives::text_selection::{is_word_char, word_bounds};
use crate::actions::{
    TextInputBackspace, TextInputCopy, TextInputCut, TextInputDelete, TextInputDeleteWordBack, TextInputEnd,
    TextInputHome, TextInputLeft, TextInputPaste, TextInputRight, TextInputSelectAll, TextInputSelectEnd, TextInputSelectHome,
    TextInputSelectLeft, TextInputSelectRight, TextInputSelectWordLeft, TextInputSelectWordRight, TextInputWordLeft,
    TextInputWordRight,
};

// ---- editing core -----------------------------------------------------------

/// A cursor movement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
}

/// How many lines an [`EditState`] holds, which decides what becomes of
/// line breaks and other control characters in text put into it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lines {
    /// A text input's one line ([`single_line`]).
    #[default]
    One,
    /// A text area's lines ([`many_lines`]).
    Many,
}

impl Lines {
    /// `text` as this kind of state holds it.
    pub fn normalize(self, text: &str) -> String {
        match self {
            Lines::One => single_line(text),
            Lines::Many => many_lines(text),
        }
    }
}

/// An inline token's stand-in in a text area's text (gap G37): one
/// character (Unicode's object replacement character), so the cursor, the
/// selection and deletion treat a token as one unit. Only
/// [`EditState::insert_token`] makes one: in text that arrives any other way
/// it becomes U+FFFD ([`many_lines`]).
pub const TOKEN_CHAR: char = '\u{FFFC}';

/// [`TOKEN_CHAR`] as text.
const TOKEN: &str = "\u{FFFC}";

/// An inline token in a text area's text (gap G37), which stands for
/// something of its owner's: its owner's `id` for it, unique in the area,
/// and the `label` it is drawn, copied and read as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineToken {
    pub id: u64,
    pub label: SharedString,
}

/// The text of an input and what is selected in it. Offsets are byte
/// indices into `text`, always on char boundaries. The selection runs from
/// `anchor` to `head`, where the cursor is; they are equal when nothing is
/// selected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditState {
    text: String,
    /// A text area's tokens: the n-th [`TOKEN_CHAR`] in `text` is the n-th.
    tokens: Vec<InlineToken>,
    /// The tokens edits removed, for [`EditState::take_removed`].
    removed: Vec<u64>,
    /// Counts each change of the text, the selection or the cursor
    /// ([`EditState::revision`]).
    revision: u64,
    anchor: usize,
    head: usize,
    /// Text an input method is composing.
    marked: Option<Range<usize>>,
    lines: Lines,
    /// The most bytes an edit may leave (shadcn's Input with `maxLength`):
    /// typing, pasting and composing stop there ([`EditState::limit`]).
    max_len: Option<usize>,
    /// The texts its owner handed on, the first to be taken first
    /// ([`EditState::hand_over`], [`EditState::hand_over_rest`]).
    handed: VecDeque<Handed>,
}

/// Where a text handed on is, in pieces around one handed on before it;
/// `None` once an edit touched it, or when there was none.
type Handed = Option<Vec<Range<usize>>>;

/// Input text is a single line: line breaks become spaces and other control
/// characters (a typed tab, say) are dropped.
pub fn single_line(text: &str) -> String {
    text.replace("\r\n", " ")
        .chars()
        .filter_map(|c| match c {
            '\r' | '\n' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// Text-area text keeps its lines: `\r\n` and a lone `\r` become `\n`, a
/// tab stays, and other control characters are dropped. A [`TOKEN_CHAR`]
/// becomes U+FFFD, so text never makes a token.
pub fn many_lines(text: &str) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .filter_map(|c| match c {
            '\r' | '\n' => Some('\n'),
            '\t' => Some('\t'),
            TOKEN_CHAR => Some('\u{FFFD}'),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// How a run of an input's text is underlined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Underline {
    None,
    /// The text an input method is composing.
    Composition,
}

/// Where a pointer at height `y` hits a one-line input whose line runs
/// from `top` to `bottom`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Above the line: the start of the text.
    Start,
    /// Below the line: the end of the text.
    End,
    /// On the line: the character nearest the pointer's `x`.
    Line,
}

pub fn hit_for_y(y: Pixels, top: Pixels, bottom: Pixels) -> Hit {
    if y < top {
        Hit::Start
    } else if y > bottom {
        Hit::End
    } else {
        Hit::Line
    }
}

impl EditState {
    /// One line of `text` with the cursor at its end.
    pub fn new(text: &str) -> Self {
        Self::with_lines(text, Lines::One)
    }

    /// The lines of `text`, as a text area holds them, with the cursor at
    /// its end.
    pub fn multiline(text: &str) -> Self {
        Self::with_lines(text, Lines::Many)
    }

    pub fn with_lines(text: &str, lines: Lines) -> Self {
        let text = lines.normalize(text);
        let end = text.len();
        Self { text, anchor: end, head: end, lines, ..Self::default() }
    }

    /// Stops edits at `max_len` bytes: what is typed, pasted or composed
    /// past it is cut at the last whole character that fits. Text already
    /// held, and text the owner sets, is kept as it is.
    pub fn limit(&mut self, max_len: usize) {
        self.max_len = Some(max_len);
    }

    /// The part of `new` that fits in place of `range` under the limit.
    fn fit<'a>(&self, range: &Range<usize>, new: &'a str) -> &'a str {
        let Some(max) = self.max_len else { return new };
        let kept = self.text.len() - (range.end - range.start);
        let room = max.saturating_sub(kept);
        if new.len() <= room {
            return new;
        }
        let end = (0..=room).rev().find(|&at| new.is_char_boundary(at)).unwrap_or(0);
        &new[..end]
    }

    pub fn lines(&self) -> Lines {
        self.lines
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.head
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Whether the cursor is at the start of the selection.
    pub fn reversed(&self) -> bool {
        self.head < self.anchor
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    /// Replaces the whole text, cursor at the end. Its tokens go.
    pub fn set_text(&mut self, text: &str) {
        let mut removed = std::mem::take(&mut self.removed);
        removed.extend(self.tokens.iter().map(|token| token.id));
        let revision = self.revision.wrapping_add(1);
        *self = Self { removed, revision, ..Self::with_lines(text, self.lines) };
    }

    /// A count that every change of the text, the selection or the cursor
    /// moves on, so an owner can tell whether anything happened since.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The selection from `anchor` to the cursor at `head`.
    fn set_selection(&mut self, anchor: usize, head: usize) {
        if (self.anchor, self.head) != (anchor, head) {
            (self.anchor, self.head) = (anchor, head);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn select_all(&mut self) {
        self.set_selection(0, self.text.len());
    }

    /// Sets the selection; `reversed` puts the cursor at its start.
    pub fn select(&mut self, range: Range<usize>, reversed: bool) {
        let start = self.clamp(range.start);
        let end = self.clamp(range.end).max(start);
        let (anchor, head) = if reversed { (end, start) } else { (start, end) };
        self.set_selection(anchor, head);
    }

    /// Moves the cursor to `offset`, extending the selection when `extend`.
    pub fn move_to(&mut self, offset: usize, extend: bool) {
        let head = self.clamp(offset);
        self.set_selection(if extend { self.anchor } else { head }, head);
    }

    // ---- inline tokens (gap G37) ----

    /// The tokens in the text, in order, each with its [`TOKEN_CHAR`]'s
    /// offset.
    pub fn tokens(&self) -> impl Iterator<Item = (usize, &InlineToken)> {
        self.text.match_indices(TOKEN_CHAR).map(|(at, _)| at).zip(&self.tokens)
    }

    /// Where token `id` is.
    fn token_range(&self, id: u64) -> Option<Range<usize>> {
        self.tokens().find(|(_, token)| token.id == id).map(|(at, _)| at..at + TOKEN.len())
    }

    /// Puts `token` at the cursor in place of the selection, the cursor
    /// after it. A composition ends first, its text staying. A one-line
    /// state takes none.
    pub fn insert_token(&mut self, token: InlineToken) {
        if self.lines == Lines::One {
            return;
        }
        self.marked = None;
        self.put(self.selection(), TOKEN, vec![token]);
    }

    /// Takes token `id` out from the owner, the cursor, the selection and a
    /// composition staying on the text they were on. Whether it was there;
    /// it isn't in [`EditState::take_removed`], since the owner knows.
    pub fn remove_token(&mut self, id: u64) -> bool {
        let Some(range) = self.token_range(id) else { return false };
        self.splice(range, "");
        self.removed.retain(|removed| *removed != id);
        true
    }

    /// Token `id` becomes `text`, the cursor after it. Whether it was there;
    /// it isn't in [`EditState::take_removed`], since the owner knows.
    pub fn replace_token(&mut self, id: u64, text: &str) -> bool {
        let Some(range) = self.token_range(id) else { return false };
        self.replace(range, text);
        self.removed.retain(|removed| *removed != id);
        true
    }

    /// The tokens that edits took out since this was last asked, in the
    /// order they went.
    pub fn take_removed(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.removed)
    }

    /// `range` of the text with each token's label in its place: what copy
    /// gives, and what assistive technology reads.
    pub fn labelled(&self, range: Range<usize>) -> String {
        let mut labels = self.tokens().filter(|(at, _)| range.contains(at)).map(|(_, token)| token.label.as_ref());
        let mut labelled = String::with_capacity(range.len());
        for piece in self.text[range.clone()].split_inclusive(TOKEN_CHAR) {
            match piece.strip_suffix(TOKEN_CHAR) {
                Some(before) => {
                    labelled.push_str(before);
                    labelled.push_str(labels.next().unwrap_or(TOKEN));
                }
                None => labelled.push_str(piece),
            }
        }
        labelled
    }

    /// Replaces `range` with `new`, which holds one [`TOKEN_CHAR`] for each
    /// of `tokens`: the one place the text changes, so the tokens always
    /// follow it.
    fn swap(&mut self, range: Range<usize>, new: &str, tokens: Vec<InlineToken>) {
        if !self.tokens.is_empty() || !tokens.is_empty() {
            let count = |text: &str| text.matches(TOKEN_CHAR).count();
            let from = count(&self.text[..range.start]).min(self.tokens.len());
            let to = (from + count(&self.text[range.clone()])).min(self.tokens.len());
            self.removed.extend(self.tokens.splice(from..to, tokens).map(|token| token.id));
        }
        self.text.replace_range(range, new);
        self.revision = self.revision.wrapping_add(1);
    }

    fn clamp(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn prev_char(&self, offset: usize) -> usize {
        self.text[..offset].char_indices().next_back().map_or(0, |(ix, _)| ix)
    }

    fn next_char(&self, offset: usize) -> usize {
        self.text[offset..].chars().next().map_or(offset, |c| offset + c.len_utf8())
    }

    /// The start of the word before `offset` (skipping separators first). A
    /// token is a word of its own.
    fn prev_word(&self, offset: usize) -> usize {
        let mut chars = self.text[..offset].char_indices().rev().peekable();
        while chars.next_if(|(_, c)| !is_word_char(*c) && *c != TOKEN_CHAR).is_some() {}
        if let Some((ix, _)) = chars.next_if(|(_, c)| *c == TOKEN_CHAR) {
            return ix;
        }
        let mut start = chars.peek().map_or(0, |(ix, c)| ix + c.len_utf8());
        while let Some((ix, _)) = chars.next_if(|(_, c)| is_word_char(*c)) {
            start = ix;
        }
        start
    }

    /// The end of the word after `offset` (skipping separators first). A
    /// token is a word of its own.
    fn next_word(&self, offset: usize) -> usize {
        let rest = &self.text[offset..];
        let mut chars = rest.char_indices().peekable();
        while chars.next_if(|(_, c)| !is_word_char(*c) && *c != TOKEN_CHAR).is_some() {}
        if let Some((ix, c)) = chars.next_if(|(_, c)| *c == TOKEN_CHAR) {
            return offset + ix + c.len_utf8();
        }
        while chars.next_if(|(_, c)| is_word_char(*c)).is_some() {}
        offset + chars.peek().map_or(rest.len(), |(ix, _)| *ix)
    }

    /// Applies a movement. Without `extend`, left and right collapse a
    /// selection to its start or end.
    pub fn motion(&mut self, motion: Motion, extend: bool) {
        let selection = self.selection();
        let target = match motion {
            Motion::Left if !extend && !selection.is_empty() => selection.start,
            Motion::Right if !extend && !selection.is_empty() => selection.end,
            Motion::Left => self.prev_char(self.head),
            Motion::Right => self.next_char(self.head),
            Motion::WordLeft => self.prev_word(self.head),
            Motion::WordRight => self.next_word(self.head),
            Motion::Home => 0,
            Motion::End => self.text.len(),
        };
        self.move_to(target, extend);
    }

    /// Replaces `range` with `new` and puts the cursor after it.
    pub fn replace(&mut self, range: Range<usize>, new: &str) {
        let new = self.lines.normalize(new);
        let start = self.clamp(range.start);
        let range = start..self.clamp(range.end).max(start);
        let new = self.fit(&range, &new).to_string();
        self.put(range, &new, Vec::new());
    }

    /// The owner's edit: `range` becomes `new`, the cursor after what
    /// changed. What `new` repeats of the start and the end of `range` stays
    /// as it was, its tokens included, so an owner can rewrite text around a
    /// token (a completed word) without losing it. Between them, a `new` with
    /// as many token characters as there were tokens gives each back (a list
    /// numbered again); with any other number they go, as in any edit.
    pub fn rewrite(&mut self, range: Range<usize>, new: &str) {
        let start = self.clamp(range.start);
        let old = &self.text[start..self.clamp(range.end).max(start)];
        let same = |pairs: &mut dyn Iterator<Item = (char, char)>| -> usize {
            pairs.take_while(|(old, new)| old == new).map(|(c, _)| c.len_utf8()).sum()
        };
        let head = same(&mut old.chars().zip(new.chars()));
        let tail = same(&mut old[head..].chars().rev().zip(new[head..].chars().rev()));
        let range = start + head..start + old.len() - tail;
        let new = &new[head..new.len() - tail];
        let held: Vec<InlineToken> =
            self.tokens().filter(|(at, _)| range.contains(at)).map(|(_, token)| token.clone()).collect();
        if held.is_empty() || new.matches(TOKEN_CHAR).count() != held.len() {
            return self.replace(range, new);
        }
        let texts: Vec<String> = new.split(TOKEN_CHAR).map(|text| self.lines.normalize(text)).collect();
        let kept: Vec<u64> = held.iter().map(|token| token.id).collect();
        self.put(range, &texts.join(TOKEN), held);
        self.removed.retain(|removed| !kept.contains(removed));
    }

    /// Replaces `range` with `new`, as it is, and puts the cursor after it.
    fn put(&mut self, range: Range<usize>, new: &str, tokens: Vec<InlineToken>) {
        self.swap(range.clone(), new, tokens);
        let after = |piece: Range<usize>| {
            if range.start >= piece.end {
                Some(piece)
            } else if range.end <= piece.start {
                let shift = |at: usize| at - range.len() + new.len();
                Some(shift(piece.start)..shift(piece.end))
            } else {
                None
            }
        };
        for handed in &mut self.handed {
            *handed = handed.take().and_then(|pieces| pieces.into_iter().map(after).collect());
        }
        self.move_to(range.start + new.len(), false);
        self.marked = None;
    }

    /// The owner handed the whole text on (a prompt it sent) and will take
    /// it out once that is accepted ([`EditState::take_handed`]). Edits
    /// before and after the text leave it known; one inside it makes it the
    /// person's again. What was handed on before is the person's again.
    pub fn hand_over(&mut self) {
        let whole = 0..self.text.len();
        self.handed = VecDeque::from([(!whole.is_empty()).then(|| vec![whole])]);
    }

    /// The owner handed on what is outside the first text it did, to be
    /// taken after that one ([`EditState::rest`]). A second one handed on
    /// before is the person's again.
    pub fn hand_over_rest(&mut self) {
        let mut rest = Vec::new();
        let mut at = 0;
        for piece in self.first_handed() {
            rest.push(at..piece.start);
            at = piece.end;
        }
        rest.push(at..self.text.len());
        rest.retain(|piece| !piece.is_empty());
        let rest = (!rest.is_empty()).then_some(rest);
        self.handed.resize(1, None);
        self.handed.push_back(rest);
    }

    /// The text outside the first one handed on, joined, and its tokens'
    /// ids in order: the whole text once an edit touched that one.
    pub fn rest(&self) -> (String, Vec<u64>) {
        let outside = |at: &usize| !self.first_handed().iter().any(|piece| piece.contains(at));
        let text = self.text.char_indices().filter(|(at, _)| outside(at)).map(|(_, c)| c).collect();
        (text, self.tokens().filter(|(at, _)| outside(at)).map(|(_, token)| token.id).collect())
    }

    /// Whether the text handed on last is as it was: no edit went inside it.
    pub fn last_handed_is_whole(&self) -> bool {
        self.handed.back().is_some_and(Option::is_some)
    }

    /// Where the first text handed on is, in order.
    fn first_handed(&self) -> &[Range<usize>] {
        self.handed.front().and_then(Option::as_deref).unwrap_or_default()
    }

    /// Takes the first text handed over out, once, and nothing else: the
    /// cursor, the selection and a composition stay on the text they were
    /// on. Whether there was any left as it was handed over.
    pub fn take_handed(&mut self) -> bool {
        let Some(pieces) = self.handed.pop_front().flatten() else { return false };
        for piece in pieces.into_iter().rev() {
            self.splice(piece, "");
        }
        true
    }

    /// Puts `text` before what is held, as the owner's: the cursor, the
    /// selection and a composition stay on the text they were on.
    pub fn put_before(&mut self, text: &str) {
        let text = self.lines.normalize(text);
        self.splice(0..0, &text);
    }

    /// Replaces `range` with `new` around what the person is doing: each
    /// offset past `range` moves with its text, one inside it goes to its
    /// start.
    fn splice(&mut self, range: Range<usize>, new: &str) {
        self.swap(range.clone(), new, Vec::new());
        let moved = |at: usize| {
            if at >= range.end {
                at - range.len() + new.len()
            } else {
                at.min(range.start)
            }
        };
        self.anchor = moved(self.anchor);
        self.head = moved(self.head);
        let moved_range = |held: Range<usize>| Some(moved(held.start)..moved(held.end)).filter(|held| !held.is_empty());
        self.marked = self.marked.take().and_then(moved_range);
        for handed in &mut self.handed {
            *handed = handed.take().map(|pieces| pieces.into_iter().filter_map(moved_range).collect::<Vec<_>>()).filter(|pieces| !pieces.is_empty());
        }
    }

    /// Typing and pasting: replaces the composition or the selection.
    pub fn insert(&mut self, new: &str) {
        let range = self.marked.clone().unwrap_or_else(|| self.selection());
        self.replace(range, new);
    }

    /// An input method's composition: replaces `range` (the current
    /// composition or selection when `None`) with `new`, marks it, and
    /// selects `selected` within it (the cursor after it when `None`).
    pub fn replace_and_mark(&mut self, range: Option<Range<usize>>, new: &str, selected: Option<Range<usize>>) {
        let range = range.or_else(|| self.marked.clone()).unwrap_or_else(|| self.selection());
        let new = self.lines.normalize(new);
        let start = self.clamp(range.start);
        let range = start..self.clamp(range.end).max(start);
        let new = self.fit(&range, &new).to_string();
        self.replace(range, &new);
        self.marked = (!new.is_empty()).then(|| start..start + new.len());
        match selected {
            Some(sel) => self.select(start + sel.start.min(new.len())..start + sel.end.min(new.len()), false),
            None => self.move_to(start + new.len(), false),
        }
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Whether the input shows its placeholder instead: there is no text
    /// and nothing being composed.
    pub fn shows_placeholder(&self) -> bool {
        self.text.is_empty() && self.marked.is_none()
    }

    /// The text's style runs, in order, as byte lengths: the composition
    /// underlined, the text before and after it plain, and no empty run.
    /// The lengths add up to the text's.
    pub fn run_lens(&self) -> Vec<(usize, Underline)> {
        let len = self.text.len();
        let runs = match &self.marked {
            Some(marked) => vec![
                (marked.start, Underline::None),
                (marked.end - marked.start, Underline::Composition),
                (len - marked.end, Underline::None),
            ],
            None => vec![(len, Underline::None)],
        };
        runs.into_iter().filter(|(len, _)| *len > 0).collect()
    }

    /// A primary press at `offset`, the `clicks`-th of a run of them: a
    /// double (or later) click selects the word there; a single press
    /// moves the cursor there, extending the selection when `extend`
    /// (shift held). Returns whether moving the pointer with the button
    /// down then extends the selection, which it does after a single press.
    pub fn press(&mut self, offset: usize, clicks: usize, extend: bool) -> bool {
        if clicks >= 2 {
            self.select_word_at(offset);
            false
        } else {
            self.move_to(offset, extend);
            true
        }
    }

    /// Deletes the selection, or the range from the cursor to `target`.
    fn delete_to(&mut self, target: impl FnOnce(&Self) -> usize) {
        let selection = self.selection();
        let range = if selection.is_empty() {
            let target = target(self);
            self.head.min(target)..self.head.max(target)
        } else {
            selection
        };
        self.replace(range, "");
    }

    pub fn backspace(&mut self) {
        self.delete_to(|s| s.prev_char(s.head));
    }

    pub fn delete(&mut self) {
        self.delete_to(|s| s.next_char(s.head));
    }

    pub fn delete_word_back(&mut self) {
        self.delete_to(|s| s.prev_word(s.head));
    }

    /// Double-click: selects the word (or run of separators) at `offset`. A
    /// token is selected by itself, also from its end, where a press on its
    /// second half lands, unless a word starts there.
    pub fn select_word_at(&mut self, offset: usize) {
        let offset = self.clamp(offset);
        if self.text.is_empty() {
            return;
        }
        let (before, after) = self.text.split_at(offset);
        if after.starts_with(TOKEN_CHAR) {
            return self.select(offset..offset + TOKEN.len(), false);
        }
        if before.ends_with(TOKEN_CHAR) && !after.starts_with(is_word_char) {
            return self.select(offset - TOKEN.len()..offset, false);
        }
        let word = word_bounds(&self.text, offset);
        self.select(word, false);
    }

    pub fn to_utf16(&self, offset: usize) -> usize {
        self.text[..self.clamp(offset)].encode_utf16().count()
    }

    pub fn from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (ix, c) in self.text.char_indices() {
            if units >= offset {
                return ix;
            }
            units += c.len_utf16();
        }
        self.text.len()
    }

    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }

    pub fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        // A platform may hand over a reversed range; order it so every
        // caller can slice the text with it.
        let (a, b) = (self.from_utf16(range.start), self.from_utf16(range.end));
        a.min(b)..a.max(b)
    }

    /// Debug description for `--dump-screen-after`: each inline token shows
    /// as its label in double brackets (`[[pasted text · 300 lines]]`); the
    /// cursor and selection are byte offsets in the text as held, a token's
    /// character three bytes.
    pub fn describe(&self) -> String {
        let sel = self.selection();
        let mut labels = self.tokens().map(|(_, token)| token.label.as_ref());
        let mut shown = String::with_capacity(self.text.len());
        for piece in self.text.split_inclusive(TOKEN_CHAR) {
            match piece.strip_suffix(TOKEN_CHAR) {
                Some(before) => {
                    shown.push_str(before);
                    match labels.next() {
                        Some(label) => shown.push_str(&format!("[[{label}]]")),
                        None => shown.push(TOKEN_CHAR),
                    }
                }
                None => shown.push_str(piece),
            }
        }
        format!("text={shown:?} cursor={} selection={}..{}", self.head, sel.start, sel.end)
    }
}

/// The horizontal scroll that keeps the caret visible: unchanged while the
/// caret is inside the field, otherwise just enough to bring it in. Text
/// narrower than the field is never scrolled.
pub fn scroll_for_caret(scroll: f32, caret_x: f32, width: f32, text_width: f32) -> f32 {
    const CARET: f32 = 2.0;
    let max = (text_width + CARET - width).max(0.0);
    let scroll = if caret_x < scroll {
        caret_x
    } else if caret_x + CARET > scroll + width {
        caret_x + CARET - width
    } else {
        scroll
    };
    scroll.clamp(0.0, max)
}

// ---- shown lines ------------------------------------------------------------

/// One shown line of a text area's text: a line of the text, or the part of
/// one that fits before it wraps.
#[derive(Clone, Debug, PartialEq)]
pub struct WrapRow {
    /// Where the row starts in the text.
    pub start: usize,
    /// Where it ends: the offset of its line break, the start of the row it
    /// wraps into, or the end of the text.
    pub end: usize,
    /// Whether the row wraps into the next one (so `end` is that row's
    /// start, and an offset there is shown on the next row).
    pub wraps: bool,
    /// Every char boundary from `start` to `end`, both included, with its
    /// distance in pixels from the row's start, in order.
    pub stops: Vec<(usize, f32)>,
}

impl WrapRow {
    /// The stops the cursor can be shown at on this row: all of them, but
    /// a wrapping row's end, which is shown at the next row's start.
    fn cursor_stops(&self) -> &[(usize, f32)] {
        match self.stops.split_last() {
            Some((_, rest)) if self.wraps && !rest.is_empty() => rest,
            _ => &self.stops,
        }
    }
}

/// How a text area's text is shown: its rows, top to bottom, as the
/// element laid it out at its width. Pure, so the vertical motions and the
/// pointer's offsets are unit-tested without a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WrapMap {
    rows: Vec<WrapRow>,
}

impl WrapMap {
    /// The rows, which must cover the text in order: each starts where the
    /// one before it wraps, or after its line break.
    pub fn new(rows: Vec<WrapRow>) -> Self {
        Self { rows }
    }

    pub fn rows(&self) -> &[WrapRow] {
        &self.rows
    }

    /// The row `offset` is shown on: the last one starting at or before it.
    pub fn row_of(&self, offset: usize) -> usize {
        self.rows.partition_point(|row| row.start <= offset).saturating_sub(1)
    }

    /// How far right of its row's start `offset` is shown.
    pub fn x_of(&self, offset: usize) -> f32 {
        let Some(row) = self.rows.get(self.row_of(offset)) else { return 0. };
        let ix = row.stops.partition_point(|(stop, _)| *stop < offset);
        row.stops.get(ix).or(row.stops.last()).map_or(0., |(_, x)| *x)
    }

    /// The offset on `row` nearest to `x` (from the row's start).
    pub fn offset_at(&self, row: usize, x: f32) -> usize {
        let Some(row) = self.rows.get(row) else { return 0 };
        row.cursor_stops()
            .iter()
            .min_by(|(_, a), (_, b)| (a - x).abs().total_cmp(&(b - x).abs()))
            .map_or(row.start, |(offset, _)| *offset)
    }

    /// The start of the row `offset` is shown on.
    pub fn row_start(&self, offset: usize) -> usize {
        self.rows.get(self.row_of(offset)).map_or(0, |row| row.start)
    }

    /// The end of the row `offset` is shown on: its line break or the end
    /// of the text, or, on a row that wraps, its last char boundary before
    /// the next row (an offset at the wrap is shown on the next row).
    pub fn row_end(&self, offset: usize) -> usize {
        self.rows
            .get(self.row_of(offset))
            .and_then(|row| row.cursor_stops().last().map(|(stop, _)| *stop))
            .unwrap_or(offset)
    }
}

/// Up or down a shown line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vertical {
    Up,
    Down,
}

/// What a vertical motion did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VerticalMotion {
    /// The cursor moved a row, aiming at `goal_x`, which the next vertical
    /// motion of the run keeps.
    Moved { goal_x: f32 },
    /// The cursor is on the first row (up) or the last (down): nothing
    /// moved, and the key is the owner's.
    AtEdge,
}

/// Moves the cursor to the row above or below, as near to `goal_x` (the
/// run's, else the cursor's own x) as that row allows, extending the
/// selection when `extend`. On the first row up, or the last down, nothing
/// moves.
pub fn motion_vertical(
    state: &mut EditState,
    wrap: &WrapMap,
    dir: Vertical,
    goal_x: Option<f32>,
    extend: bool,
) -> VerticalMotion {
    let row = wrap.row_of(state.cursor());
    let target = match dir {
        Vertical::Up => row.checked_sub(1),
        Vertical::Down => (row + 1 < wrap.rows().len()).then_some(row + 1),
    };
    let Some(target) = target else { return VerticalMotion::AtEdge };
    let goal_x = goal_x.unwrap_or_else(|| wrap.x_of(state.cursor()));
    state.move_to(wrap.offset_at(target, goal_x), extend);
    VerticalMotion::Moved { goal_x }
}

/// The first shown row of an area `visible` rows tall over `total` rows,
/// from the one shown first now: unchanged while `cursor_row` is in view,
/// else just enough to bring it in, and never past the last row.
pub fn first_row_for_cursor(first: usize, cursor_row: usize, visible: usize, total: usize) -> usize {
    let visible = visible.max(1);
    let first = if cursor_row < first {
        cursor_row
    } else if cursor_row >= first + visible {
        cursor_row + 1 - visible
    } else {
        first
    };
    first.min(total.saturating_sub(visible))
}

/// What a masked input draws for each grapheme of its text (a password
/// input's, shadcn's Input with `type="password"`: gpui has none).
pub const MASK: char = '\u{2022}';

/// Whether `c` joins the character before it into one grapheme: a
/// combining mark, a joiner, a variation selector, an emoji modifier or a
/// tag. The common ranges only: `brindle-ui` names no segmentation crate
/// (`ports R3`), so an exotic script's marks may draw their own mask.
fn extends_grapheme(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05C7
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200C
            | 0x200D
            | 0x20D0..=0x20FF
            | 0x3099..=0x309A
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0x1F3FB..=0x1F3FF
            | 0xE0020..=0xE007F
            | 0xE0100..=0xE01EF
    )
}

fn is_regional_indicator(c: char) -> bool {
    matches!(u32::from(c), 0x1F1E6..=0x1F1FF)
}

/// Hangul's leading consonants.
fn is_hangul_lead(c: char) -> bool {
    matches!(u32::from(c), 0x1100..=0x115F)
}

/// A precomposed Hangul syllable, which a vowel or a final can follow.
fn is_hangul_syllable(c: char) -> bool {
    matches!(u32::from(c), 0xAC00..=0xD7A3)
}

fn is_hangul_vowel(c: char) -> bool {
    matches!(u32::from(c), 0x1160..=0x11A7)
}

fn is_hangul_trail(c: char) -> bool {
    matches!(u32::from(c), 0x11A8..=0x11FF)
}

/// The end of the grapheme that starts at byte `start` of `text` (at a char
/// boundary, before the end of the text): the char there and the ones that
/// join it, a pair of regional indicators (a flag), what follows a zero
/// width joiner, and a Hangul syllable's jamo.
fn grapheme_end(text: &str, start: usize) -> usize {
    let mut chars = text[start..].char_indices();
    let Some((_, first)) = chars.next() else { return start };
    let (mut prev, mut indicators) = (first, usize::from(is_regional_indicator(first)));
    let mut end = start + first.len_utf8();
    for (at, c) in chars {
        let joins = extends_grapheme(c)
            || prev == '\u{200D}'
            || (is_regional_indicator(c) && indicators % 2 == 1)
            || (is_hangul_lead(prev) && (is_hangul_vowel(c) || is_hangul_lead(c)))
            || (is_hangul_syllable(prev) && (is_hangul_vowel(c) || is_hangul_trail(c)))
            || (is_hangul_vowel(prev) && (is_hangul_vowel(c) || is_hangul_trail(c)))
            || (is_hangul_trail(prev) && is_hangul_trail(c));
        if !joins {
            break;
        }
        indicators = if is_regional_indicator(c) { indicators + 1 } else { 0 };
        prev = c;
        end = start + at + c.len_utf8();
    }
    end
}

/// `text`'s graphemes as byte ranges, in order.
fn graphemes(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = 0;
    std::iter::from_fn(move || {
        (start < text.len()).then(|| {
            let end = grapheme_end(text, start);
            let range = start..end;
            start = end;
            range
        })
    })
}

/// `text` as a masked input draws it: a [`MASK`] per grapheme.
pub fn masked(text: &str) -> String {
    graphemes(text).map(|_| MASK).collect()
}

/// The offset in `text`'s masked form ([`masked`]) of byte offset
/// `offset` in `text`: after the graphemes that end at or before it, so an
/// offset inside one is shown before it.
pub fn masked_offset(text: &str, offset: usize) -> usize {
    graphemes(text).take_while(|grapheme| grapheme.end <= offset).count() * MASK.len_utf8()
}

/// The byte offset in `text` of offset `shown` in its masked form, the
/// grapheme it falls in or before.
pub fn unmasked_offset(text: &str, shown: usize) -> usize {
    graphemes(text).nth(shown / MASK.len_utf8()).map_or(text.len(), |grapheme| grapheme.start)
}

// ---- entity -----------------------------------------------------------------

pub enum TextInputEvent {
    /// The text changed through the user (typing, paste, deletion, IME).
    Changed,
}

pub struct TextInput {
    focus_handle: FocusHandle,
    state: EditState,
    placeholder: SharedString,
    /// Horizontal scroll of the text, in pixels.
    scroll_x: f32,
    /// The last painted line and where its first glyph starts, for mouse
    /// positioning and the input method's geometry.
    last_line: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    text_origin_x: Pixels,
    /// A drag selection is in progress.
    selecting: bool,
    /// What assistive technology calls the input ([`TextInput::set_name`]).
    name: Option<SharedString>,
    /// Who gives the input its node ([`TextInput::hosted`]).
    node: InputNode,
    /// Its text is drawn masked and never copied ([`TextInput::masked`]).
    masked: bool,
    /// Its form needs it answered ([`TextInput::required`]).
    required: bool,
    /// Why its form refuses its text ([`TextInput::set_error`]).
    error: Option<SharedString>,
}

/// Who carries a text input's accessibility node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputNode {
    /// The input's own element: a text input node, the focused one.
    Own,
    /// As `Own`, a search input node (a find bar's query).
    Search,
    /// An element of the owner's around the input, which tracks the same
    /// focus handle and carries the node (a command list's combobox, whose
    /// options must be inside the focused node to be its active
    /// descendant). The input's element has no id, so no node.
    Host,
}

/// A single-line input's node: named by its owner, its value the text, the
/// placeholder kept apart, required when its form needs it answered; a
/// search input's role for [`InputNode::Search`], a password input's for a
/// `masked` one (`text` is then its masks). `None` for [`InputNode::Host`],
/// whose owner carries the node.
pub fn text_input_semantics(
    node: InputNode,
    name: Option<&SharedString>,
    text: &str,
    placeholder: &SharedString,
    required: bool,
    masked: bool,
) -> Option<Semantics> {
    let role = match node {
        InputNode::Own if masked => Role::PasswordInput,
        InputNode::Own => Role::TextInput,
        InputNode::Search => Role::SearchInput,
        InputNode::Host => return None,
    };
    let placeholder = Some(placeholder.clone()).filter(|placeholder| !placeholder.is_empty());
    let semantics = Semantics::new(role).maybe_name(name.cloned()).text(SharedString::from(text.to_string()), placeholder);
    Some(if required { semantics.required(true) } else { semantics })
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(text: &str, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            state: EditState::new(text),
            placeholder: SharedString::default(),
            scroll_x: 0.0,
            last_line: None,
            last_bounds: None,
            text_origin_x: px(0.0),
            selecting: false,
            name: None,
            node: InputNode::Own,
            masked: false,
            required: false,
            error: None,
        }
    }

    /// An input its form needs answered (shadcn's Input with `required`):
    /// read as required to assistive technology; its label shows the mark.
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// A password input (shadcn's Input with `type="password"`; the
    /// approved gap G-S1 of `env-secrets`): its text is drawn as a [`MASK`]
    /// per grapheme and read to assistive technology the same way, with no
    /// control to reveal it. Copy and cut do nothing, and neither does any
    /// word motion or double press show a word of it: they go to an end
    /// or select all. Paste and an input method's commit work as in any
    /// input. Its `describe` leaves the text out.
    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    /// An input that stops at `max_len` bytes (shadcn's Input with
    /// `maxLength`): what is typed, pasted or composed past it is cut
    /// ([`EditState::limit`]).
    pub fn max_len(mut self, max_len: usize) -> Self {
        self.state.limit(max_len);
        self
    }

    /// The offset in what is drawn of byte offset `offset` in the text.
    fn shown_offset(&self, offset: usize) -> usize {
        if self.masked { masked_offset(self.state.text(), offset) } else { offset }
    }

    /// The byte offset in the text of offset `shown` in what is drawn.
    fn text_offset(&self, shown: usize) -> usize {
        if self.masked { unmasked_offset(self.state.text(), shown) } else { shown }
    }

    pub fn with_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// What assistive technology calls the input: its field's label, or
    /// what it is for. Every owner names its input.
    pub fn with_name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// [`TextInput::with_name`], for an owner that names it later.
    pub fn set_name(&mut self, name: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.name = Some(name.into());
        cx.notify();
    }

    /// Why its form refuses the text, as the error under its field shows
    /// it, or none: read in the description
    /// ([`crate::a11y::spoken_description`]). Nothing is drawn for it.
    pub fn set_error(&mut self, error: Option<SharedString>, cx: &mut Context<Self>) {
        if self.error != error {
            self.error = error;
            cx.notify();
        }
    }

    pub fn name(&self) -> Option<&SharedString> {
        self.name.as_ref()
    }

    /// Leaves the node to the owner ([`InputNode::Host`]).
    pub fn hosted(mut self) -> Self {
        self.node = InputNode::Host;
        self
    }

    /// Makes its node a search input ([`InputNode::Search`]).
    pub fn search(mut self) -> Self {
        self.node = InputNode::Search;
        self
    }

    /// The placeholder shown while the input is empty.
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// Replaces the placeholder, for an owner that gets it after creating
    /// the entity.
    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Makes the input a tab stop, so `Window::focus_next` reaches it.
    pub fn tab_stop(mut self) -> Self {
        self.focus_handle = self.focus_handle.tab_stop(true);
        self
    }

    pub fn text(&self) -> &str {
        self.state.text()
    }

    /// Replaces the text from the owner. This emits no `Changed`.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.state.text() != text {
            self.state.set_text(text);
            cx.notify();
        }
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.state.select_all();
        cx.notify();
    }

    /// Inserts text as if typed (the `--send` debug hook).
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        self.edit(cx, |s| s.insert(text));
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    /// A debug description of the text and selection; a password input's
    /// text is never in it, only its length in graphemes.
    pub fn describe(&self) -> String {
        if self.masked {
            let sel = self.state.selection();
            return format!(
                "masked={} cursor={} selection={}..{}",
                graphemes(self.state.text()).count(),
                masked_offset(self.state.text(), self.state.cursor()) / MASK.len_utf8(),
                masked_offset(self.state.text(), sel.start) / MASK.len_utf8(),
                masked_offset(self.state.text(), sel.end) / MASK.len_utf8(),
            );
        }
        self.state.describe()
    }

    /// Whether it is a password input ([`TextInput::masked`]).
    pub fn is_masked(&self) -> bool {
        self.masked
    }

    /// Whether an input method's composition is under way (marked text):
    /// its owner leaves keys such as escape to it then.
    pub fn composing(&self) -> bool {
        self.state.marked().is_some()
    }

    /// Runs an edit, redraws, and reports a change of text.
    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut EditState)) {
        let old = self.state.text().to_string();
        f(&mut self.state);
        if old != self.state.text() {
            cx.emit(TextInputEvent::Changed);
        }
        cx.notify();
    }

    fn motion(&mut self, motion: Motion, extend: bool, cx: &mut Context<Self>) {
        // A password input has no words: a word motion goes to an end, as a
        // browser's does, so the motions show nothing of the text.
        let motion = match (self.masked, motion) {
            (true, Motion::WordLeft) => Motion::Home,
            (true, Motion::WordRight) => Motion::End,
            (_, motion) => motion,
        };
        self.state.motion(motion, extend);
        cx.notify();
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
        if self.masked {
            self.edit(cx, |s| {
                if s.selection().is_empty() {
                    s.select(0..s.cursor(), false);
                }
                s.insert("");
            });
            return;
        }
        self.edit(cx, EditState::delete_word_back);
    }

    fn copy(&mut self, _: &TextInputCopy, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.state.selected_text();
        if !text.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        }
    }
    fn cut(&mut self, _: &TextInputCut, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.state.selected_text().to_string();
        if !text.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.edit(cx, |s| s.insert(""));
        }
    }
    fn paste(&mut self, _: &TextInputPaste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.edit(cx, |s| s.insert(&text));
        }
    }

    /// The text offset under a window position.
    fn offset_for_position(&self, position: Point<Pixels>) -> usize {
        let (Some(line), Some(bounds)) = (&self.last_line, self.last_bounds) else { return 0 };
        if self.state.text().is_empty() {
            return 0;
        }
        match hit_for_y(position.y, bounds.top(), bounds.bottom()) {
            Hit::Start => 0,
            Hit::End => self.state.text().len(),
            Hit::Line => self.text_offset(line.closest_index_for_x(position.x - self.text_origin_x)),
        }
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        focus_from_pointer(&self.focus_handle, window, cx);
        let offset = self.offset_for_position(e.position);
        if self.masked && e.click_count >= 2 {
            // No words in a password input: a double press selects it all.
            self.state.select_all();
        } else if self.state.press(offset, e.click_count, e.modifiers.shift) {
            self.selecting = true;
        }
        cx.notify();
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting && e.pressed_button == Some(MouseButton::Left) {
            self.state.move_to(self.offset_for_position(e.position), true);
            cx.notify();
        }
    }
}

/// The part of `asked` (byte offsets) a platform input method is handed
/// by `text_for_range`: all of it, unless the input is `masked`, which hands
/// only what lies in the text being composed (`marked`), so an IME's
/// prediction and history never see a password's value, as a browser's
/// password input keeps it from them. Commit still goes through
/// `replace_text_in_range`. `None` hands nothing.
fn ime_range(asked: Range<usize>, marked: Option<Range<usize>>, masked: bool) -> Option<Range<usize>> {
    if !masked {
        return Some(asked);
    }
    let marked = marked?;
    let (start, end) = (asked.start.max(marked.start), asked.end.min(marked.end));
    (start < end).then_some(start..end)
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let asked = self.state.range_from_utf16(&range_utf16);
        let range = ime_range(asked, self.state.marked(), self.masked)?;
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
            let selected = selected_utf16.map(|r| {
                let state = EditState::new(text);
                state.range_from_utf16(&r)
            });
            s.replace_and_mark(range, text, selected);
        });
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_line.as_ref()?;
        let range = self.state.range_from_utf16(&range_utf16);
        let left = self.text_origin_x;
        Some(Bounds::from_corners(
            point(left + line.x_for_index(self.shown_offset(range.start)), bounds.top()),
            point(left + line.x_for_index(self.shown_offset(range.end)), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let line = self.last_line.as_ref()?;
        let index = line.index_for_x(position.x - self.text_origin_x)?;
        Some(self.state.to_utf16(self.text_offset(index)))
    }
}

impl Render for TextInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = div()
            .key_context("TextInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .flex()
            .flex_1()
            .min_w_0()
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
            .child(TextInputElement { input: cx.entity() });
        // A fixed id: the entity's view scopes it.
        let shown = if self.masked { masked(self.state.text()) } else { self.state.text().to_string() };
        match text_input_semantics(self.node, self.name.as_ref(), &shown, &self.placeholder, self.required, self.masked) {
            Some(semantics) => input.id("ui-text-input").semantics(&semantics.error(self.error.clone())).into_any_element(),
            None => input.into_any_element(),
        }
    }
}

// ---- element ----------------------------------------------------------------

/// Paints a [`TextInput`]'s line, in the inherited text style: the
/// selection and caret use the text color, the placeholder a faded one.
struct TextInputElement {
    input: Entity<TextInput>,
}

struct Prepainted {
    line: Option<ShapedLine>,
    origin_x: Pixels,
    selection: Option<PaintQuad>,
    caret: Option<PaintQuad>,
}

impl Element for TextInputElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepainted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepainted {
        let input = self.input.read(cx);
        let state = &input.state;
        let style = window.text_style();
        let color = style.color;
        let placeholder = state.shows_placeholder();
        let (text, text_color): (SharedString, _) = if placeholder {
            (input.placeholder.clone(), color.opacity(0.45))
        } else if input.masked {
            (masked(state.text()).into(), color)
        } else {
            (state.text().to_string().into(), color)
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs: Vec<TextRun> = if placeholder {
            vec![run]
        } else {
            let mut start = 0;
            state
                .run_lens()
                .into_iter()
                .map(|(len, underline)| TextRun {
                    // A masked run is as long as its masks.
                    len: {
                        let (from, to) = (input.shown_offset(start), input.shown_offset(start + len));
                        start += len;
                        to - from
                    },
                    underline: match underline {
                        Underline::None => None,
                        Underline::Composition => {
                            Some(UnderlineStyle { color: Some(color), thickness: px(1.0), wavy: false })
                        }
                    },
                    ..run.clone()
                })
                .collect()
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(text, font_size, &runs, None);

        let caret_x = if placeholder { px(0.0) } else { line.x_for_index(input.shown_offset(state.cursor())) };
        let scroll = scroll_for_caret(input.scroll_x, caret_x.into(), bounds.size.width.into(), line.width.into());
        let origin_x = bounds.left() - px(scroll);

        let selection = state.selection();
        let selection = (!selection.is_empty()).then(|| {
            fill(
                Bounds::from_corners(
                    point(origin_x + line.x_for_index(input.shown_offset(selection.start)), bounds.top()),
                    point(origin_x + line.x_for_index(input.shown_offset(selection.end)), bounds.bottom()),
                ),
                color.opacity(0.28),
            )
        });
        let caret = fill(Bounds::new(point(origin_x + caret_x, bounds.top()), size(px(1.5), bounds.size.height)), color);
        self.input.update(cx, |input, _| input.scroll_x = scroll);
        Prepainted { line: Some(line), origin_x, selection, caret: Some(caret) }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepainted: &mut Prepainted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.input.clone()), cx);
        let focused = focus_handle.is_focused(window);
        let Some(line) = prepainted.line.take() else { return };
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepainted.selection.take() {
                window.paint_quad(selection);
            }
            line.paint(point(prepainted.origin_x, bounds.top()), window.line_height(), TextAlign::Left, None, window, cx).ok();
            if focused && let Some(caret) = prepainted.caret.take() {
                window.paint_quad(caret);
            }
        });
        let origin_x = prepainted.origin_x;
        self.input.update(cx, |input, _| {
            input.last_line = Some(line);
            input.last_bounds = Some(bounds);
            input.text_origin_x = origin_x;
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::VisualTestContext;

    use super::*;

    /// An input's own node is a text or search input with its text and
    /// placeholder; a hosted one has none.
    #[test]
    fn an_inputs_node_follows_who_carries_it() {
        let (name, placeholder) = (SharedString::from("Find"), SharedString::from("Find"));
        let own = text_input_semantics(InputNode::Own, Some(&name), "abc", &placeholder, false, false).expect("a node");
        assert_eq!((own.role, own.name.as_deref(), own.state.required), (Role::TextInput, Some("Find"), None));
        let search = text_input_semantics(InputNode::Search, Some(&name), "", &placeholder, false, false).expect("a node");
        assert_eq!(search.role, Role::SearchInput);
        assert_eq!(text_input_semantics(InputNode::Host, Some(&name), "", &placeholder, true, false), None);
        let required = text_input_semantics(InputNode::Own, Some(&name), "", &placeholder, true, false).expect("a node");
        assert_eq!(required.state.required, Some(true));
        // N10: a masked input is a password input.
        let password = text_input_semantics(InputNode::Own, Some(&name), "••", &placeholder, false, true).expect("a node");
        assert_eq!(password.role, Role::PasswordInput);
    }

    /// S8: a masked input hands the input method only the text it is
    /// composing, never the rest of its value; an unmasked one hands it
    /// what it asks for.
    #[test]
    fn a_masked_input_hands_the_ime_only_its_composition() {
        assert_eq!(ime_range(0..10, None, false), Some(0..10));
        assert_eq!(ime_range(0..10, None, true), None, "no composition: nothing");
        assert_eq!(ime_range(0..10, Some(4..6), true), Some(4..6), "only the marked text");
        assert_eq!(ime_range(5..10, Some(4..6), true), Some(5..6));
        assert_eq!(ime_range(7..10, Some(4..6), true), None, "outside the composition");
    }

    /// A limited input stops at its bytes: typing, a paste and a
    /// composition are cut at the last whole character that fits, a
    /// replaced selection makes room, and nothing past the limit goes in.
    #[test]
    fn a_limited_input_stops_at_its_bytes() {
        let mut state = EditState::new("ab");
        state.limit(5);
        state.insert("cdefg");
        assert_eq!((state.text(), state.cursor()), ("abcde", 5));
        state.insert("x");
        assert_eq!(state.text(), "abcde", "full");
        state.select(0..2, false);
        state.insert("é€");
        assert_eq!(state.text(), "écde", "`€` is three bytes and doesn't fit beside `é`");
        state.select(0..2, false);
        state.replace_and_mark(None, "xyz", Some(0..3));
        assert_eq!((state.text(), state.marked()), ("xycde", Some(0..2)));
        assert_eq!(state.selection(), 0..2, "the selection cut with the composition");
        let mut unlimited = EditState::new("");
        unlimited.insert(&"x".repeat(10_000));
        assert_eq!(unlimited.text().len(), 10_000);
    }

    /// A masked input draws a mask per character, and offsets map both
    /// ways between the text and the masks, whatever a character's width.
    #[test]
    fn a_masked_text_is_a_mask_per_character() {
        assert_eq!(masked("s3cré"), "\u{2022}".repeat(5));
        assert_eq!(masked(""), "");
        let text = "aé b";
        assert_eq!(masked_offset(text, 0), 0);
        assert_eq!(masked_offset(text, 1), 3, "after `a`");
        assert_eq!(masked_offset(text, 3), 6, "after `é`, two bytes");
        assert_eq!(masked_offset(text, text.len()), 12);
        assert_eq!(unmasked_offset(text, 0), 0);
        assert_eq!(unmasked_offset(text, 6), 3);
        assert_eq!(unmasked_offset(text, 7), 3, "inside a mask, its character's start");
        assert_eq!(unmasked_offset(text, 12), text.len());
        assert_eq!(unmasked_offset(text, 99), text.len());
    }

    /// G-S1: a mask per grapheme, not per char: a base and its combining
    /// marks, an emoji with a modifier, a joined family, a flag (two
    /// regional indicators) and a Hangul syllable of jamo each draw one.
    #[test]
    fn a_masked_text_is_a_mask_per_grapheme() {
        let mask = |n: usize| "\u{2022}".repeat(n);
        assert_eq!(masked("e\u{301}"), mask(1), "e and a combining acute");
        assert_eq!(masked("a\u{301}\u{323}b"), mask(2));
        assert_eq!(masked("\u{1F44D}\u{1F3FD}"), mask(1), "thumbs up, a skin tone");
        assert_eq!(masked("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"), mask(1), "a joined family");
        assert_eq!(masked("\u{2764}\u{FE0F}"), mask(1), "a variation selector");
        assert_eq!(masked("\u{1F1E9}\u{1F1EA}\u{1F1EB}\u{1F1F7}"), mask(2), "two flags, not one of four");
        assert_eq!(masked("\u{1100}\u{1161}\u{11A8}"), mask(1), "a Hangul syllable of jamo");
        assert_eq!(masked("\u{AC00}\u{11A8}"), mask(1), "a Hangul syllable and its final");
        assert_eq!(masked("\u{301}"), mask(1), "a lone mark");
        // Offsets: after the graphemes that end at or before the byte offset.
        let text = "e\u{301}x";
        assert_eq!(text.len(), 4);
        assert_eq!(masked_offset(text, 0), 0);
        assert_eq!(masked_offset(text, 1), 0, "inside the first grapheme: before it");
        assert_eq!(masked_offset(text, 3), 3, "after e and its mark");
        assert_eq!(masked_offset(text, 4), 6);
        assert_eq!(unmasked_offset(text, 3), 3, "before `x`");
        assert_eq!(unmasked_offset(text, 6), 4);
        assert_eq!(unmasked_offset(text, 4), 3, "inside a mask: its start");
    }

    /// A focused empty masked input in a window.
    fn masked_input() -> (Entity<TextInput>, &'static mut VisualTestContext) {
        let mut app = crate::test_support::app();
        let (input, cx) = app.add_window_view(|_, cx| TextInput::new("", cx).masked());
        cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));
        cx.run_until_parked();
        // `add_window_view` keeps its context until the test ends.
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        (input, cx)
    }

    fn text_of(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
        input.read_with(cx, |input, _| input.text().to_string())
    }

    /// What the element last drew.
    fn drawn(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> Option<String> {
        input.read_with(cx, |input, _| input.last_line.as_ref().map(|line| line.text.to_string()))
    }

    /// The spec's "Set": typed characters are drawn only as masks, and
    /// the input and its description never hold them.
    #[test]
    fn a_masked_input_paints_masks_only() {
        let (input, cx) = masked_input();
        cx.simulate_input("sk-123");
        cx.run_until_parked();
        assert_eq!(text_of(&input, cx), "sk-123");
        assert_eq!(drawn(&input, cx).as_deref(), Some("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}"));
        let described = input.read_with(cx, |input, _| input.describe());
        assert!(!described.contains("sk-123") && described.starts_with("masked=6 "), "{described}");
        // A combining mark typed after a letter adds no mask.
        cx.simulate_input("e\u{301}");
        cx.run_until_parked();
        assert_eq!(drawn(&input, cx).map(|line| line.chars().count()), Some(7));
        // Not masked: the text itself.
        let (plain, cx) = {
            let mut app = crate::test_support::app();
            let (plain, cx) = app.add_window_view(|_, cx| TextInput::new("abc", cx));
            cx.run_until_parked();
            let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
            (plain, cx)
        };
        assert_eq!(drawn(&plain, cx).as_deref(), Some("abc"));
    }

    /// The spec's "Copy refused": ctrl-c and ctrl-x leave the clipboard
    /// alone, and cut leaves the text.
    #[test]
    fn a_masked_input_refuses_copy_and_cut() {
        let (input, cx) = masked_input();
        cx.simulate_input("sk-123");
        cx.write_to_clipboard(ClipboardItem::new_string("before".to_string()));
        cx.simulate_keystrokes("ctrl-a ctrl-c");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("before"));
        cx.simulate_keystrokes("ctrl-x");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("before"));
        assert_eq!(text_of(&input, cx), "sk-123", "cut removed nothing");
    }

    /// A paste goes in, replacing the selection, and is drawn as masks.
    #[test]
    fn a_masked_input_keeps_paste() {
        let (input, cx) = masked_input();
        cx.simulate_input("ab");
        cx.write_to_clipboard(ClipboardItem::new_string("secret".to_string()));
        cx.simulate_keystrokes("ctrl-a ctrl-v");
        assert_eq!(text_of(&input, cx), "secret");
        cx.run_until_parked();
        assert_eq!(drawn(&input, cx).map(|line| line.chars().count()), Some(6));
    }

    /// An input method's composition and its commit work in a masked input:
    /// the composition is drawn as masks too, and the commit replaces it.
    #[test]
    fn a_masked_input_keeps_ime_commit() {
        let (input, cx) = masked_input();
        cx.simulate_input("a");
        cx.update(|window, cx| {
            input.update(cx, |input, cx| input.replace_and_mark_text_in_range(None, "e", None, window, cx));
        });
        cx.run_until_parked();
        assert!(input.read_with(cx, |input, _| input.composing()));
        assert_eq!(drawn(&input, cx).map(|line| line.chars().count()), Some(2));
        cx.update(|window, cx| input.update(cx, |input, cx| input.replace_text_in_range(None, "é", window, cx)));
        cx.run_until_parked();
        assert_eq!(text_of(&input, cx), "aé");
        assert!(!input.read_with(cx, |input, _| input.composing()));
        assert_eq!(drawn(&input, cx).map(|line| line.chars().count()), Some(2));
    }

    /// No word of a masked input shows: a word motion goes to an end, and
    /// delete-word-back deletes to the start.
    #[test]
    fn a_masked_input_has_no_words() {
        let (input, cx) = masked_input();
        cx.simulate_input("one two three");
        cx.simulate_keystrokes("ctrl-left");
        assert_eq!(input.read_with(cx, |input, _| input.state.cursor()), 0);
        cx.simulate_keystrokes("ctrl-right");
        assert_eq!(input.read_with(cx, |input, _| input.state.cursor()), 13);
        cx.simulate_keystrokes("ctrl-backspace");
        assert_eq!(text_of(&input, cx), "");
    }

    /// A state with the cursor at the `|` in `marked`.
    fn at(marked: &str) -> EditState {
        let cursor = marked.find('|').unwrap();
        let mut s = EditState::new(&marked.replace('|', ""));
        s.move_to(cursor, false);
        s
    }

    /// The state written with `|` at the cursor, or `[...]` around the
    /// selection.
    fn show(s: &EditState) -> String {
        let sel = s.selection();
        let t = s.text();
        if sel.is_empty() {
            format!("{}|{}", &t[..sel.start], &t[sel.start..])
        } else {
            format!("{}[{}]{}", &t[..sel.start], &t[sel.clone()], &t[sel.end..])
        }
    }

    #[test]
    fn insert_in_the_middle() {
        let mut s = at("t|mx");
        s.insert("u");
        assert_eq!(show(&s), "tu|mx");
    }

    #[test]
    fn multibyte_characters() {
        let mut s = at("café|");
        s.motion(Motion::Left, false);
        assert_eq!(show(&s), "caf|é");
        s.backspace();
        assert_eq!(show(&s), "ca|é");
        s.delete();
        assert_eq!(show(&s), "ca|");
        // Offsets past the end or inside a character are clamped.
        let mut s = EditState::new("é");
        s.move_to(1, false);
        assert_eq!(s.cursor(), 0);
        s.move_to(9, false);
        assert_eq!(s.cursor(), 2);
    }

    #[test]
    fn word_movement() {
        let mut s = at("git -C work|");
        s.motion(Motion::WordLeft, false);
        assert_eq!(show(&s), "git -C |work");
        s.motion(Motion::WordLeft, false);
        assert_eq!(show(&s), "git -|C work");
        s.motion(Motion::WordRight, false);
        assert_eq!(show(&s), "git -C| work");
        s.motion(Motion::WordRight, false);
        assert_eq!(show(&s), "git -C work|");
        s.motion(Motion::WordRight, false);
        assert_eq!(show(&s), "git -C work|");
        let mut s = at("|  ab_c9 x");
        s.motion(Motion::WordRight, false);
        assert_eq!(show(&s), "  ab_c9| x");
    }

    #[test]
    fn home_and_end() {
        let mut s = at("ab|c");
        s.motion(Motion::Home, false);
        s.insert("x");
        assert_eq!(show(&s), "x|abc");
        s.motion(Motion::End, false);
        assert_eq!(show(&s), "xabc|");
    }

    #[test]
    fn select_all_then_type() {
        let mut s = at("ma|in");
        s.select_all();
        assert_eq!(show(&s), "[main]");
        assert!(!s.reversed());
        s.insert("work");
        assert_eq!(show(&s), "work|");
    }

    #[test]
    fn deleting() {
        let mut s = at("~/src/brindle|");
        s.delete_word_back();
        assert_eq!(show(&s), "~/src/|");
        s.delete_word_back();
        assert_eq!(show(&s), "~/|");
        let mut s = at("|ab");
        s.backspace();
        assert_eq!(show(&s), "|ab");
        let mut s = at("ab|");
        s.delete();
        assert_eq!(show(&s), "ab|");
        // A selection is deleted instead.
        let mut s = at("abcd|");
        s.motion(Motion::Left, true);
        s.motion(Motion::Left, true);
        s.delete();
        assert_eq!(show(&s), "ab|");
    }

    #[test]
    fn selection() {
        let mut s = at("main|");
        s.motion(Motion::Home, true);
        assert_eq!(show(&s), "[main]");
        assert!(s.reversed());
        assert_eq!(s.selected_text(), "main");
        s.insert("work");
        assert_eq!(show(&s), "work|");
        // Left and right collapse a selection to its ends.
        let mut s = at("a|bcd");
        s.motion(Motion::Right, true);
        s.motion(Motion::Right, true);
        assert_eq!(show(&s), "a[bc]d");
        let mut left = s.clone();
        left.motion(Motion::Left, false);
        assert_eq!(show(&left), "a|bcd");
        s.motion(Motion::Right, false);
        assert_eq!(show(&s), "abc|d");
        // Shrinking past the anchor flips the selection.
        let mut s = at("ab|cd");
        s.motion(Motion::Right, true);
        s.motion(Motion::Left, true);
        s.motion(Motion::Left, true);
        assert_eq!(show(&s), "a[b]cd");
        assert!(s.reversed());
    }

    #[test]
    fn paste_replaces_the_selection_on_one_line() {
        let mut s = EditState::new("/bin/bash");
        s.select(5..9, false);
        s.insert("zsh");
        assert_eq!(show(&s), "/bin/zsh|");
        let mut s = EditState::new("");
        s.insert("one\ntwo\r\nthree\tfour");
        assert_eq!(s.text(), "one two threefour");
        assert_eq!(EditState::new("a\rb").text(), "a b");
    }

    #[test]
    fn mouse_selection() {
        // Press, then drag left and right of the anchor.
        let mut s = EditState::new("/bin/zsh");
        s.move_to(5, false);
        s.move_to(8, true);
        assert_eq!(show(&s), "/bin/[zsh]");
        s.move_to(1, true);
        assert_eq!(show(&s), "/[bin/]zsh");
        // Shift-click extends from the anchor.
        s.move_to(5, false);
        s.move_to(0, true);
        assert_eq!(show(&s), "[/bin/]zsh");
    }

    #[test]
    fn double_click_selects_a_word() {
        let mut s = EditState::new("git -C work_1");
        s.select_word_at(9);
        assert_eq!(show(&s), "git -C [work_1]");
        s.select_word_at(13);
        assert_eq!(show(&s), "git -C [work_1]");
        s.select_word_at(3);
        assert_eq!(show(&s), "git[ -]C work_1");
        let mut empty = EditState::new("");
        empty.select_word_at(0);
        assert_eq!(show(&empty), "|");
    }

    #[test]
    fn utf16_conversions() {
        // 'é' is 2 bytes / 1 unit, '😀' is 4 bytes / 2 units.
        let s = EditState::new("aé😀b");
        assert_eq!(s.to_utf16(0), 0);
        assert_eq!(s.to_utf16(1), 1);
        assert_eq!(s.to_utf16(3), 2);
        assert_eq!(s.to_utf16(7), 4);
        assert_eq!(s.to_utf16(8), 5);
        assert_eq!(s.from_utf16(2), 3);
        assert_eq!(s.from_utf16(4), 7);
        assert_eq!(s.from_utf16(5), 8);
        assert_eq!(s.from_utf16(99), 8);
        assert_eq!(s.range_from_utf16(&(1..4)), 1..7);
        assert_eq!(s.range_to_utf16(&(1..7)), 1..4);
    }

    #[test]
    fn a_reversed_utf16_range_is_ordered() {
        let s = EditState::new("aé😀b");
        #[allow(clippy::reversed_empty_ranges)]
        let reversed = 4..1;
        assert_eq!(s.range_from_utf16(&reversed), 1..7);
    }

    #[test]
    fn every_utf16_range_slices_the_text() {
        let s = EditState::new("aé😀b");
        for a in 0..=8 {
            for b in 0..=8 {
                let range = s.range_from_utf16(&Range { start: a, end: b });
                assert!(range.start <= range.end, "{a}..{b} gave {range:?}");
                assert!(s.text().get(range.clone()).is_some(), "{a}..{b} gave {range:?}");
            }
        }
    }

    #[test]
    fn composition() {
        let mut s = at("ab|");
        s.replace_and_mark(None, "e", None);
        assert_eq!(s.marked(), Some(2..3));
        s.replace_and_mark(None, "é", Some(0..0));
        assert_eq!(s.text(), "abé");
        assert_eq!(s.marked(), Some(2..4));
        assert_eq!(s.cursor(), 2);
        // Committing replaces the composition.
        s.insert("é");
        assert_eq!(show(&s), "abé|");
        assert_eq!(s.marked(), None);
        // A composition started over a selection replaces it.
        let mut s = EditState::new("xyz");
        s.select(0..3, false);
        s.replace_and_mark(None, "k", None);
        assert_eq!(s.text(), "k");
        s.insert("か");
        assert_eq!(show(&s), "か|");
        // An empty composition clears the mark.
        let mut s = at("a|");
        s.replace_and_mark(None, "x", None);
        s.replace_and_mark(None, "", None);
        assert_eq!((s.text(), s.marked()), ("a", None));
    }

    #[test]
    fn caret_scroll() {
        // Fits: never scrolled.
        assert_eq!(scroll_for_caret(0.0, 50.0, 100.0, 60.0), 0.0);
        // Caret past the right edge: scroll just enough.
        assert_eq!(scroll_for_caret(0.0, 150.0, 100.0, 200.0), 52.0);
        // Caret inside the visible part: unchanged.
        assert_eq!(scroll_for_caret(52.0, 100.0, 100.0, 200.0), 52.0);
        // Caret left of the visible part: scroll back to it.
        assert_eq!(scroll_for_caret(52.0, 20.0, 100.0, 200.0), 20.0);
        // Text got shorter: no empty space after it.
        assert_eq!(scroll_for_caret(80.0, 90.0, 100.0, 120.0), 22.0);
    }

    #[test]
    fn describe() {
        let mut s = EditState::new("split");
        s.move_to(4, false);
        assert_eq!(s.describe(), "text=\"split\" cursor=4 selection=4..4");
    }

    /// A token shows as its label in double brackets; the offsets stay the
    /// text's.
    #[test]
    fn describe_names_each_token() {
        let mut s = EditState::multiline("look at ");
        s.insert_token(InlineToken { id: 1, label: "pasted text · 300 lines".into() });
        assert_eq!(s.describe(), "text=\"look at [[pasted text · 300 lines]]\" cursor=11 selection=11..11");
    }

    /// b43 #2: the placeholder shows only for no text and no composition,
    /// and the text's runs underline the composition alone, with no empty
    /// run.
    #[test]
    fn runs_and_the_placeholder() {
        use Underline::{Composition, None as Plain};
        let marked = |text: &str, cursor: usize, composing: &str| {
            let mut s = EditState::new(text);
            s.move_to(cursor, false);
            s.replace_and_mark(None, composing, None);
            s
        };
        type Runs = &'static [(usize, Underline)];
        let cases: [(EditState, bool, Runs); 6] = [
            (EditState::new(""), true, &[]),
            (EditState::new("ls"), false, &[(2, Plain)]),
            (marked("", 0, "か"), false, &[(3, Composition)]),
            (marked("ab", 1, "x"), false, &[(1, Plain), (1, Composition), (1, Plain)]),
            (marked("ab", 0, "x"), false, &[(1, Composition), (2, Plain)]),
            (marked("ab", 2, "xy"), false, &[(2, Plain), (2, Composition)]),
        ];
        for (state, placeholder, runs) in cases {
            assert_eq!(state.shows_placeholder(), placeholder, "{state:?}");
            assert_eq!(state.run_lens(), runs, "{state:?}");
            assert_eq!(state.run_lens().iter().map(|(len, _)| len).sum::<usize>(), state.text().len());
        }
    }

    /// b43 #3: above the line is the text's start, below it its end, and
    /// on it (its edges included) the nearest character.
    #[test]
    fn where_a_press_hits() {
        let (top, bottom) = (px(10.), px(30.));
        for (y, hit) in [
            (px(0.), Hit::Start),
            (px(9.9), Hit::Start),
            (px(10.), Hit::Line),
            (px(20.), Hit::Line),
            (px(30.), Hit::Line),
            (px(30.1), Hit::End),
            (px(400.), Hit::End),
        ] {
            assert_eq!(hit_for_y(y, top, bottom), hit, "{y:?}");
        }
    }

    /// Text handed over leaves alone, whatever was typed around it: the
    /// cursor, a selection either way round and a composition stay on
    /// theirs.
    #[test]
    fn handed_text_goes_and_what_was_typed_around_it_stays() {
        let mut s = EditState::multiline("two");
        s.hand_over();
        s.insert("three");
        s.motion(Motion::Left, false);
        s.motion(Motion::Left, true);
        assert_eq!((s.selection(), s.reversed()), (6..7, true));
        s.replace(0..0, "é ");
        s.select(9..10, true);
        assert!(s.take_handed());
        assert_eq!((s.text(), s.selection(), s.reversed()), ("é three", 6..7, true));
        assert!(!s.take_handed(), "once");

        let mut s = EditState::multiline("two");
        s.hand_over();
        s.replace_and_mark(None, "ka", None);
        assert!(s.take_handed());
        assert_eq!((s.text(), s.marked(), s.cursor()), ("ka", Some(0..2), 2));

        // A selection that reached into it is left with what stays.
        let mut s = EditState::multiline("two");
        s.hand_over();
        s.insert(" three");
        s.select(1..5, false);
        assert!(s.take_handed());
        assert_eq!((s.text(), s.selection()), (" three", 0..2));
    }

    /// An edit inside the text handed over makes it the person's: nothing
    /// is guessed from what it still looks like.
    #[test]
    fn handed_text_that_was_edited_stays() {
        type Edit = fn(&mut EditState);
        let edits: [(Edit, &str); 5] = [
            (|s| s.replace(1..1, "X"), "tXwo"),
            (EditState::backspace, "tw"),
            (|s| s.replace(0..3, "two and more"), "two and more"),
            (|s| s.replace_and_mark(Some(2..3), "u", None), "twu"),
            (|s| s.set_text("two three"), "two three"),
        ];
        for (edit, text) in edits {
            let mut s = EditState::multiline("two");
            s.hand_over();
            edit(&mut s);
            assert!(!s.take_handed(), "{text}");
            assert_eq!(s.text(), text);
        }
        let mut empty = EditState::multiline("");
        empty.hand_over();
        empty.insert("typed");
        assert!(!empty.take_handed());
    }

    /// What is outside the first text handed over is handed over behind it,
    /// around it too, and each is taken in turn, whatever was typed since.
    #[test]
    fn a_second_text_is_handed_over_behind_the_first() {
        let mut s = EditState::multiline("two");
        s.hand_over();
        assert_eq!(s.rest(), (String::new(), vec![]));
        s.insert(" three");
        s.replace(0..0, "é ");
        assert_eq!(s.rest().0, "é  three");
        s.hand_over_rest();
        s.move_to(s.text().len(), false);
        s.insert(" four");
        assert_eq!((s.text(), s.rest().0.as_str()), ("é two three four", "é  three four"));
        assert!(s.take_handed());
        assert_eq!((s.text(), s.cursor()), ("é  three four", s.text().len()));
        // The second is the first now.
        assert_eq!(s.rest().0, " four");
        assert!(s.take_handed());
        assert_eq!((s.text(), s.cursor()), (" four", 5));
        assert!(!s.take_handed(), "once each");

        // Typed between the second's pieces once the first went.
        let mut s = EditState::multiline("b");
        s.hand_over();
        s.insert("c");
        s.replace(0..0, "a");
        s.hand_over_rest();
        assert!(s.take_handed());
        s.replace(1..1, "X");
        assert!(s.take_handed());
        assert_eq!(s.text(), "X");
    }

    /// Each text handed over is the person's again on its own: an edit in
    /// one leaves the other to be taken in its turn.
    #[test]
    fn an_edit_in_one_text_handed_over_leaves_the_other() {
        let handed = || {
            let mut s = EditState::multiline("two");
            s.hand_over();
            s.insert(" three");
            s.hand_over_rest();
            s
        };
        let mut s = handed();
        s.insert(" four");
        s.replace(0..0, "é");
        assert!(s.last_handed_is_whole(), "typed around it");
        for edit in [6..7, 6..6, 4..10] {
            let mut s = handed();
            s.replace(edit.clone(), "X");
            assert!(!s.last_handed_is_whole(), "{edit:?}");
        }

        let mut s = handed();
        s.replace(1..1, "X");
        assert_eq!(s.rest().0, "tXwo three", "the first is the person's");
        assert!(s.last_handed_is_whole());
        assert!(!s.take_handed());
        assert!(s.take_handed());
        assert_eq!(s.text(), "tXwo");

        let mut s = handed();
        s.replace(5..5, "X");
        assert!(s.take_handed());
        assert!(!s.take_handed());
        assert_eq!(s.text(), " tXhree");

        // Deleted: nothing is left of it to take.
        let mut s = handed();
        s.replace(3..9, "");
        assert_eq!(s.rest().0, "");
        assert!(s.take_handed());
        assert!(!s.take_handed());

        // Handing over the rest again replaces the second, and the whole
        // text both.
        let mut s = handed();
        s.insert(" four");
        s.hand_over_rest();
        assert!(s.take_handed() && s.take_handed());
        assert_eq!(s.text(), "");
        let mut s = handed();
        s.hand_over();
        assert!(s.take_handed() && !s.take_handed());
        assert_eq!(s.text(), "");
    }

    // ---- inline tokens (OpenSpec change `agents-prompt-paste-attachment`) ----

    #[test]
    fn the_rest_has_its_own_tokens() {
        let mut s = with_tokens("a1b");
        s.hand_over();
        s.insert("c");
        s.insert_token(token(2));
        s.insert("d");
        assert_eq!(s.rest(), (format!("c{TOKEN_CHAR}d"), vec![2]));
        s.hand_over_rest();
        s.insert_token(token(3));
        assert!(s.take_handed());
        assert_eq!((s.take_removed(), s.rest()), (vec![1], (TOKEN_CHAR.to_string(), vec![3])));
        assert!(s.take_handed());
        assert_eq!((s.take_removed(), shown(&s).as_str()), (vec![2], "3"));
    }

    /// Token `id`, labelled `[id]`.
    fn token(id: u64) -> InlineToken {
        InlineToken { id, label: format!("[{id}]").into() }
    }

    /// A text area's text written with a digit for each token.
    fn with_tokens(text: &str) -> EditState {
        let mut s = EditState::multiline("");
        for c in text.chars() {
            match c.to_digit(10) {
                Some(id) => s.insert_token(token(id.into())),
                None => s.insert(&c.to_string()),
            }
        }
        s
    }

    /// The state's text written so.
    fn shown(s: &EditState) -> String {
        let mut ids = s.tokens().map(|(_, token)| token.id.to_string());
        let text = s.text().split_inclusive(TOKEN_CHAR).map(|piece| match piece.strip_suffix(TOKEN_CHAR) {
            Some(before) => format!("{before}{}", ids.next().expect("a token for each character")),
            None => piece.to_string(),
        });
        let text = text.collect();
        assert_eq!(ids.next(), None, "a character for each token");
        text
    }

    #[test]
    fn a_token_goes_in_at_the_cursor_and_over_a_selection() {
        let mut s = EditState::multiline("look at  and");
        s.select(8..8, false);
        s.insert_token(token(1));
        assert_eq!((shown(&s).as_str(), s.cursor()), ("look at 1 and", 11));
        assert_eq!(s.tokens().map(|(at, token)| (at, token.id)).collect::<Vec<_>>(), [(8, 1)]);
        s.select(0..8, true);
        s.insert_token(token(2));
        assert_eq!((shown(&s).as_str(), s.selection()), ("21 and", 3..3));
        assert!(s.take_removed().is_empty());
        // A one-line state takes none.
        let mut one = EditState::new("a");
        one.insert_token(token(1));
        assert_eq!((one.text(), one.tokens().count()), ("a", 0));
    }

    /// The spec's "Moving past a token", by character and by word.
    #[test]
    fn the_cursor_passes_a_token_in_one_step() {
        let mut s = with_tokens("a1b");
        let mut at = |motion| {
            s.motion(motion, false);
            s.cursor()
        };
        assert_eq!([at(Motion::Left), at(Motion::Left), at(Motion::Left)], [4, 1, 0]);
        assert_eq!([at(Motion::Right), at(Motion::Right), at(Motion::Right)], [1, 4, 5]);
        // `foo 1 bar`: foo is 0..3, the token 4..7, bar 8..11.
        let mut s = with_tokens("foo 1 bar");
        let mut at = |motion| {
            s.motion(motion, false);
            s.cursor()
        };
        assert_eq!([at(Motion::WordLeft), at(Motion::WordLeft), at(Motion::WordLeft)], [8, 4, 0]);
        assert_eq!([at(Motion::WordRight), at(Motion::WordRight), at(Motion::WordRight)], [3, 7, 11]);
    }

    /// The spec's "Backspace over a token", and delete, delete word and a
    /// double click, each of which takes the token alone.
    #[test]
    fn deleting_over_a_token_removes_it_and_says_so() {
        type Edit = fn(&mut EditState);
        let cases: [(usize, Edit, &str); 4] = [
            (7, EditState::backspace, "foo  bar"),
            (4, EditState::delete, "foo  bar"),
            (7, EditState::delete_word_back, "foo  bar"),
            (4, EditState::backspace, "foo1 bar"),
        ];
        for (at, edit, left) in cases {
            let mut s = with_tokens("foo 1 bar");
            s.move_to(at, false);
            edit(&mut s);
            assert_eq!(shown(&s), left);
            assert_eq!(s.take_removed(), if left.contains('1') { vec![] } else { vec![1] });
            assert!(s.take_removed().is_empty(), "said once");
        }
        let mut s = with_tokens("foo 1 bar");
        for at in [4, 7] {
            s.select_word_at(at);
            assert_eq!(s.selection(), 4..7, "from {at}");
        }
        let mut s = with_tokens("1foo");
        s.select_word_at(3);
        assert_eq!(s.selection(), 3..6, "the word that starts there");
    }

    /// The spec's "A selection holding two tokens": typed over, cut and
    /// pasted over; the tokens left keep their order.
    #[test]
    fn a_selection_over_tokens_removes_them_together() {
        for (new, left) in [("x", "1ax4"), ("", "1a4"), ("p\r\nq", "1ap\nq4")] {
            let mut s = with_tokens("1a2b3c4");
            s.select(4..12, false);
            assert_eq!(s.labelled(s.selection()), "[2]b[3]c");
            s.insert(new);
            assert_eq!((shown(&s).as_str(), s.take_removed()), (left, vec![2, 3]));
        }
        let mut s = with_tokens("1a2");
        s.select_all();
        s.insert_token(token(3));
        assert_eq!((shown(&s).as_str(), s.take_removed()), ("3", vec![1, 2]));
        s.set_text("new");
        assert_eq!((shown(&s).as_str(), s.take_removed()), ("new", vec![3]));
    }

    /// Edits before, between and after tokens leave each its own.
    #[test]
    fn tokens_keep_their_order_as_the_text_around_them_changes() {
        let mut s = with_tokens("1b2");
        s.replace(0..0, "é ");
        s.replace(6..7, "new");
        s.put_before("one\n");
        s.move_to(s.text().len(), false);
        s.insert_token(token(3));
        s.insert(" end");
        assert_eq!(shown(&s), "one\né 1new23 end");
        assert_eq!(s.labelled(0..s.text().len()), "one\né [1]new[2][3] end");
        assert!(s.take_removed().is_empty());
    }

    /// Only the owner makes a token: the character typed, pasted, composed
    /// or set is U+FFFD.
    #[test]
    fn text_never_makes_a_token() {
        let mut s = EditState::multiline("a\u{FFFC}");
        s.insert("b\u{FFFC}");
        s.replace_and_mark(None, "\u{FFFC}", None);
        s.unmark();
        s.put_before("\u{FFFC}");
        assert_eq!((s.text(), s.tokens().count()), ("\u{FFFD}a\u{FFFD}b\u{FFFD}\u{FFFD}", 0));
        s.set_text("\u{FFFC}");
        assert_eq!(s.text(), "\u{FFFD}");
        let mut s = with_tokens("1");
        s.replace_token(1, "x\u{FFFC}");
        assert_eq!((s.text(), s.tokens().count()), ("x\u{FFFD}", 0));
        assert_eq!(many_lines("\u{FFFC}\r\n"), "\u{FFFD}\n");
    }

    /// The spec's "Replaced with text", and a token its owner takes out:
    /// neither is said, since the owner did it.
    #[test]
    fn the_owner_replaces_and_removes_a_token_by_its_id() {
        let mut s = with_tokens("a1b2");
        assert!(s.replace_token(1, "one\r\ntwo"));
        assert_eq!((shown(&s).as_str(), s.cursor()), ("aone\ntwob2", 8));
        assert!(!s.replace_token(1, "again") && !s.remove_token(1));
        s.select(0..1, true);
        assert!(s.remove_token(2));
        assert_eq!((shown(&s).as_str(), s.selection(), s.reversed()), ("aone\ntwob", 0..1, true));
        assert!(s.take_removed().is_empty());
    }

    /// A composition ends as a token goes in, its text staying before it.
    #[test]
    fn a_token_ends_a_composition() {
        let mut s = EditState::multiline("ab");
        s.select(1..1, false);
        s.replace_and_mark(None, "か", None);
        s.insert_token(token(1));
        assert_eq!((shown(&s).as_str(), s.marked(), s.cursor()), ("aか1b", None, 7));
        // One it is around goes on composing when the owner takes it out.
        s.move_to(s.text().len(), false);
        s.replace_and_mark(None, "k", None);
        assert!(s.remove_token(1));
        assert_eq!((shown(&s).as_str(), s.marked()), ("aかbk", Some(5..6)));
    }

    /// The owner's rewriting keeps the tokens it doesn't touch, and what is
    /// handed over stays handed over.
    #[test]
    fn a_rewriting_keeps_the_tokens_around_what_changed() {
        let mut s = with_tokens("1 see @sr 2");
        let text = s.text().replace("@sr", "@src/main.rs ");
        s.rewrite(0..s.text().len(), &text);
        assert_eq!((shown(&s).as_str(), s.take_removed()), ("1 see @src/main.rs  2", vec![]));
        assert_eq!(s.cursor(), 21, "after what changed");
        // Changes on both sides of tokens: a list numbered again.
        let mut s = with_tokens("a. 1\nb. 2\nc");
        let text = s.text().replace("a. ", "x. ").replace("b. ", "y. ").replace("\nc", "\nz\r\n");
        s.rewrite(0..s.text().len(), &text);
        assert_eq!((shown(&s).as_str(), s.take_removed()), ("x. 1\ny. 2\nz\n", vec![]));
        // Another number of them: they go, and the character given is text.
        s.rewrite(0..s.text().len(), "x\u{FFFC}y");
        assert_eq!((s.take_removed(), s.text()), (vec![1, 2], "x\u{FFFD}y"));
        let mut s = with_tokens("a1");
        s.hand_over();
        s.insert(" /mo");
        let text = s.text().replace("/mo", "/model ");
        s.rewrite(0..s.text().len(), &text);
        assert!(s.take_handed());
        assert_eq!((s.take_removed(), s.text()), (vec![1], " /model "));
    }

    /// The count moves on with the text, the selection and the cursor, and
    /// with nothing else.
    #[test]
    fn the_revision_follows_the_text_and_the_cursor() {
        type Step = fn(&mut EditState);
        let steps: [(Step, bool); 12] = [
            (|s| s.insert("x"), true),
            (|s| s.motion(Motion::Left, false), true),
            (|s| s.motion(Motion::Left, true), true),
            (|s| s.motion(Motion::Home, false), true),
            (|s| s.motion(Motion::Home, false), false),
            (EditState::select_all, true),
            (EditState::select_all, false),
            (|s| s.insert_token(token(9)), true),
            (|s| s.put_before("y"), true),
            (|s| assert!(s.remove_token(9)), true),
            (EditState::hand_over, false),
            (|s| s.set_text("z"), true),
        ];
        let mut s = with_tokens("a1");
        for (ix, (step, moves)) in steps.into_iter().enumerate() {
            let before = s.revision();
            step(&mut s);
            assert_eq!(s.revision() != before, moves, "step {ix}");
        }
    }

    #[test]
    fn text_put_before_leaves_the_cursor_and_the_composition_on_theirs() {
        let mut s = EditState::multiline("ab");
        s.select(1..1, false);
        s.replace_and_mark(None, "k", None);
        s.put_before("one\r\n");
        assert_eq!((s.text(), s.marked(), s.cursor()), ("one\nakb", Some(5..6), 6));
        s.select(0..0, false);
        s.put_before("x");
        assert_eq!(s.cursor(), 1, "before what was typed, after what was put");
    }

    /// A text area's lines keep their breaks and tabs; `\r\n` and `\r`
    /// become `\n`, other controls go. A one-line state is unchanged.
    #[test]
    fn many_lines_keep_their_breaks() {
        assert_eq!(many_lines("one\r\ntwo\rthree\nfour\tfive\u{7}\u{1b}"), "one\ntwo\nthree\nfour\tfive");
        let mut s = EditState::multiline("");
        assert_eq!(s.lines(), Lines::Many);
        s.insert("one\r\ntwo");
        assert_eq!(show(&s), "one\ntwo|");
        s.set_text("a\rb");
        assert_eq!((s.text(), s.lines()), ("a\nb", Lines::Many));
        s.replace_and_mark(None, "x\r\ny", None);
        assert_eq!(s.text(), "a\nbx\ny");
        assert_eq!(s.marked(), Some(3..6));
        // Word motions cross line breaks as separators.
        let mut s = EditState::multiline("ab\ncd");
        s.motion(Motion::WordLeft, false);
        assert_eq!(show(&s), "ab\n|cd");
        s.motion(Motion::WordLeft, false);
        assert_eq!(show(&s), "|ab\ncd");
        // The single-line rule is unchanged.
        assert_eq!(EditState::new("a\r\nb\tc").text(), "a bc");
        assert_eq!(Lines::default(), Lines::One);
    }

    /// Rows of `text` wrapped at `cols` characters, each one pixel wide.
    fn monospace(text: &str, cols: usize) -> WrapMap {
        let mut rows = Vec::new();
        let mut line_start = 0;
        for line in text.split('\n') {
            let bounds: Vec<usize> =
                line.char_indices().map(|(ix, _)| line_start + ix).chain([line_start + line.len()]).collect();
            let chars = bounds.len() - 1;
            let mut first = 0;
            loop {
                let last = (first + cols).min(chars);
                let wraps = last < chars;
                let stops = (first..=last).map(|ix| (bounds[ix], (ix - first) as f32)).collect();
                rows.push(WrapRow { start: bounds[first], end: bounds[last], wraps, stops });
                if !wraps {
                    break;
                }
                first = last;
            }
            line_start += line.len() + 1;
        }
        WrapMap::new(rows)
    }

    #[test]
    fn rows_and_their_offsets() {
        let wrap = monospace("abcdef\nxy\nabcdefghij", 4);
        let starts: Vec<(usize, usize, bool)> = wrap.rows().iter().map(|r| (r.start, r.end, r.wraps)).collect();
        assert_eq!(starts, [(0, 4, true), (4, 6, false), (7, 9, false), (10, 14, true), (14, 18, true), (18, 20, false)]);
        // An offset at a wrap shows on the next row; at a line break, on
        // its own line.
        assert_eq!(wrap.row_of(3), 0);
        assert_eq!(wrap.row_of(4), 1);
        assert_eq!(wrap.row_of(6), 1);
        assert_eq!(wrap.row_of(7), 2);
        assert_eq!(wrap.row_of(20), 5);
        assert_eq!(wrap.x_of(5), 1.);
        assert_eq!(wrap.x_of(9), 2.);
        // A wrapping row's end isn't a place for the cursor on that row.
        assert_eq!(wrap.offset_at(0, 9.), 3);
        assert_eq!(wrap.offset_at(1, 9.), 6);
        assert_eq!(wrap.offset_at(2, 1.4), 8);
        // Home and end of the shown line.
        assert_eq!((wrap.row_start(2), wrap.row_end(2)), (0, 3));
        assert_eq!((wrap.row_start(5), wrap.row_end(4)), (4, 6));
        assert_eq!((wrap.row_start(12), wrap.row_end(12)), (10, 13));
        assert_eq!((wrap.row_start(19), wrap.row_end(19)), (18, 20));
        // An empty text is one empty row.
        let empty = monospace("", 4);
        assert_eq!(empty.rows().len(), 1);
        assert_eq!((empty.row_of(0), empty.offset_at(0, 3.), empty.row_end(0)), (0, 0, 0));
    }

    /// The spec's "Down keeps the column": down twice from after `abcd`
    /// passes the short line and comes back to the same column.
    #[test]
    fn down_keeps_the_column() {
        let mut s = EditState::multiline("abcdef\nxy\nabcdef");
        s.move_to(4, false);
        let wrap = monospace(s.text(), 20);
        let VerticalMotion::Moved { goal_x } = motion_vertical(&mut s, &wrap, Vertical::Down, None, false) else {
            panic!("moved down");
        };
        assert_eq!((show(&s), goal_x), ("abcdef\nxy|\nabcdef".to_string(), 4.));
        assert_eq!(motion_vertical(&mut s, &wrap, Vertical::Down, Some(goal_x), false), VerticalMotion::Moved { goal_x });
        assert_eq!(show(&s), "abcdef\nxy\nabcd|ef");
        // On the last row down is the owner's; so is up on the first.
        assert_eq!(motion_vertical(&mut s, &wrap, Vertical::Down, Some(goal_x), false), VerticalMotion::AtEdge);
        assert_eq!(show(&s), "abcdef\nxy\nabcd|ef");
        let mut top = EditState::multiline("ab\ncd");
        top.move_to(1, false);
        let top_wrap = monospace(top.text(), 20);
        assert_eq!(motion_vertical(&mut top, &top_wrap, Vertical::Up, None, false), VerticalMotion::AtEdge);
        assert_eq!(show(&top), "a|b\ncd");
        // A fresh run aims at the cursor's own column.
        assert!(matches!(motion_vertical(&mut s, &wrap, Vertical::Up, None, false), VerticalMotion::Moved { goal_x } if goal_x == 4.));
        assert_eq!(show(&s), "abcdef\nxy|\nabcdef");
    }

    #[test]
    fn vertical_motion_over_wrapped_rows_and_with_shift() {
        // 30 characters at 20 wide: two rows, no line break.
        let text = "abcdefghijklmnopqrstuvwxyz0123";
        let mut s = EditState::multiline(text);
        let wrap = monospace(text, 20);
        assert_eq!(wrap.rows().len(), 2);
        s.move_to(3, false);
        motion_vertical(&mut s, &wrap, Vertical::Down, None, false);
        assert_eq!(s.cursor(), 23);
        motion_vertical(&mut s, &wrap, Vertical::Up, None, true);
        assert_eq!((s.cursor(), s.selection()), (3, 3..23));
        // From past the second row's end, up goes to the same x above.
        s.move_to(30, false);
        motion_vertical(&mut s, &wrap, Vertical::Up, None, false);
        assert_eq!(s.cursor(), 10);
    }

    #[test]
    fn the_first_row_follows_the_cursor() {
        // Fits: never scrolled.
        assert_eq!(first_row_for_cursor(0, 3, 8, 5), 0);
        // 12 rows in 8: the cursor's row is brought in, just.
        assert_eq!(first_row_for_cursor(0, 11, 8, 12), 4);
        assert_eq!(first_row_for_cursor(4, 6, 8, 12), 4);
        assert_eq!(first_row_for_cursor(4, 2, 8, 12), 2);
        // Text got shorter: no empty rows after it.
        assert_eq!(first_row_for_cursor(6, 6, 8, 9), 1);
        assert_eq!(first_row_for_cursor(3, 0, 0, 2), 0);
    }

    /// b43 #3: a single press moves the cursor (extending with shift) and
    /// starts a drag selection; a double click selects the word and
    /// doesn't.
    #[test]
    fn a_press_moves_the_cursor_or_selects_a_word() {
        let mut s = at("echo hello| world");
        assert!(s.press(2, 1, false));
        assert_eq!(show(&s), "ec|ho hello world");
        assert!(s.press(7, 1, true));
        assert_eq!(show(&s), "ec[ho he]llo world");
        assert!(!s.press(7, 2, false));
        assert_eq!(s.selected_text(), "hello");
        assert!(!s.press(1, 3, false));
        assert_eq!(s.selected_text(), "echo");
    }
}
