//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/chat (the Message pattern's Markdown)
//!
//! Rich text as plain data: the blocks a response draws, after AI
//! Elements' Response.
//!
//! These are the shared contract between an owner that reads some markup
//! (the app's Markdown renderer) and the components that draw it. The crate
//! interprets no markup of its own: an owner builds these values and hands
//! them over. They hold no entity and no callback, so they compare, clone
//! and print like any value.
//!
//! [`Inline`] is the one type with an invariant: its runs cover its text
//! exactly and its links lie inside it, all on char boundaries and the links
//! apart, so a component slices it without a check that could panic. Its
//! fields are private and [`Inline::new`] checks them.
//!
//! [`Response`] draws a list of these blocks:
//!
//! - Paragraphs and headings are one `StyledText` each, its runs built from
//!   the [`Inline`]'s ([`text_runs`]): strong in a bold weight, emphasis in
//!   italics, strikethrough struck, code in the owner's code family
//!   (`.code_font`) in the foreground on the muted surface, muted runs in
//!   the muted foreground, and links in the `link` colour, underlined.
//!   Headings are bold, levels 1–3 at 1.25, 1.125 and 1 rem and the rest at
//!   the size around them.
//! - Lists have a marker column ([`list_marker`]: a bullet, the number from
//!   the list's start, or a drawn task mark) and their items' blocks beside
//!   it, so a nested list is indented by its parent's marker column.
//! - Quotes have a `border` bar at the start and their text in the muted
//!   foreground; rules are a `border` line.
//! - Code blocks are [`CodeBlock`]s, their copy button reporting through
//!   `.on_copy_code`, and their syntax colours the owner's
//!   (`.code_highlights`, one per block in [`code_blocks`]' order).
//! - Tables are a grid of equal-width columns in a `border` frame: the
//!   header row bold with a line under it, a line between body rows, each
//!   column aligned from its [`ColumnAlign`], cells wrapping.
//!
//! Brindle addition (G38): `Response::on_copy_table`, two `Copy Markdown` and `Copy HTML` buttons below each table's frame (a split table's last piece), outside it, as small muted text at its left edge, brighter under the pointer, that ask the owner and take no focus.
//!
//! **Texts.** Every paragraph, heading, table cell and code block's code is
//! a [`SelectableText`] (OpenSpec change `agents-chat-selection`), numbered
//! in the walk [`text_leaves`] gives. A selectable response
//! (`.selectable(frame, key)`) records each text in its owner's
//! [`SelectionFrame`], draws the ranges its owner names (`.selected`), and
//! reports a press on a text that no link took (`.on_select_press`); it
//! keeps no selection of its own and writes no clipboard.
//!
//! **Links.** A press released over the same link calls `.on_link` with the
//! link and the modifiers held at the release; the owner decides what that
//! means (its own gesture). In a response that takes select presses a link
//! takes a press only while the modifiers the owner named
//! (`.link_modifiers`) are held, so a plain press on one starts a selection;
//! otherwise it takes any. The pointer is a pointing hand over a link only
//! while those modifiers are held ([`holds_modifiers`]); a pointer move that
//! changes that redraws the window, and an owner whose focused ancestor sees
//! a modifiers change redraws too (`on_modifiers_changed`), so a still
//! pointer follows the keys. A link with a tooltip reports the pointer
//! coming and going (`.on_link_hover`) to the owner, which holds its
//! `HoverCardState` as for a citation's card and names the open one
//! (`.open_link_tooltip`): its [`Tooltip`] is drawn above the link's start,
//! on top of what follows. gpui keeps its own tooltip helpers to its
//! elements, so a response without such an owner shows no link tooltip.
//!
//! **Citations** (Inline Citation, OpenSpec change
//! `agents-ui-reference-gaps`). A citation is a run of its text
//! ([`Inline::cite`]) on the `secondary` surface in `secondary-foreground`:
//! a chip in the sentence, which gpui can't hold an element inside, so no
//! padding, radius or `xs` size of its own (a run's font size is its
//! text's). A press on it calls `.on_citation` as a link's does; the pointer
//! coming over it or its card, or leaving them, calls `.on_citation_hover`
//! with its [`CitationKey`] or `None`, and the owner, holding the card's
//! `HoverCardState`, names the open one with `.open_citation`: its card
//! (Hover Card's) is drawn above the run's start, on top of what follows.
//! Neither takes focus.

use std::fmt;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AvailableSpace, ElementId, Font, FontStyle, FontWeight, Hsla, InteractiveElement, IntoElement, Modifiers,
    ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, StrikethroughStyle, Styled, TextAlign, TextLayout,
    TextRun, UnderlineStyle, Window, canvas, div, point, prelude::FluentBuilder, px, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::{ACTIVATION_KEYS, activates};
use crate::components::code_block::{CodeBlock, CodeHighlight, OnCopy, pointer_only};
use crate::components::tooltip::Tooltip;
use crate::icon::Icon;
use crate::primitives::hit_targets::{HitTargetExt, hit_targets_enabled};
use crate::text_input::TOKEN_CHAR;
use crate::primitives::selectable::{SelectableText, SelectionFrame, TextPress};
use crate::style::{CHECKBOX_RADIUS, CHECKBOX_TICK_SIZE, checkbox_style, popover_style};
use crate::theme::{ActiveTheme, Tokens};

/// One block of rich text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RichBlock {
    Paragraph(Inline),
    Heading { level: HeadingLevel, text: Inline },
    Code(Code),
    List { kind: ListKind, items: Vec<ListItem> },
    Quote(Vec<RichBlock>),
    Table(Table),
    Rule,
}

/// A heading's level, 1 to 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeadingLevel {
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
}

/// Whether a list is bulleted or numbered, and from where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullet,
    Numbered { start: u64 },
}

/// One item of a list: its task mark, if it is a task, and its blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub task: Option<Task>,
    pub blocks: Vec<RichBlock>,
}

/// A task item's mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Open,
    Done,
}

/// A code block: its label (a language name, say) when it has one, and its
/// text. Built once by [`Code::new`], which keeps the text as shown (without
/// the one line break that ends its last line, which would draw an empty
/// line) and whether that break was there, so a render clones the shown
/// text and a copy gives the whole text back: the two can't disagree, but
/// where the owner says how the text is drawn ([`Code::drawn_as`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    label: Option<SharedString>,
    shown: SharedString,
    ends_in_break: bool,
    /// The text copied, when it isn't the one drawn.
    copied: Option<SharedString>,
}

impl Code {
    pub fn new(label: Option<SharedString>, mut text: String) -> Self {
        let ends_in_break = text.ends_with('\n');
        if ends_in_break {
            text.pop();
        }
        Self { label, shown: text.into(), ends_in_break, copied: None }
    }

    /// `text` drawn as `shown`, such as with its invisible characters
    /// written out: a copy gives `text`.
    pub fn drawn_as(label: Option<SharedString>, text: String, shown: String) -> Self {
        if text == shown || text.strip_suffix('\n') == Some(shown.as_str()) {
            return Self::new(label, text);
        }
        Self { copied: Some(text.into()), ..Self::new(label, shown) }
    }

    /// Its label, when it has one.
    pub fn label(&self) -> Option<&SharedString> {
        self.label.as_ref()
    }

    /// The text drawn.
    pub fn shown(&self) -> &SharedString {
        &self.shown
    }

    /// The text copied: the whole text, its last line break included.
    pub fn copy_text(&self) -> String {
        if let Some(copied) = &self.copied {
            return copied.to_string();
        }
        let mut text = String::with_capacity(self.shown.len() + 1);
        text.push_str(&self.shown);
        if self.ends_in_break {
            text.push('\n');
        }
        text
    }
}

/// A table column's alignment. Not the placement primitive's `Align`, which
/// lines a box up with its trigger and centres by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnAlign {
    #[default]
    Start,
    Center,
    End,
}

/// A table: a header row and body rows, every row one cell per column.
/// [`Table::new`] makes the rows that wide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    columns: Vec<ColumnAlign>,
    head: Vec<Inline>,
    rows: Vec<Vec<Inline>>,
    piece: Piece,
}

/// Which piece of a table a [`Table`] draws, when its owner lays a long
/// table out as several blocks one under another: the whole table, or its
/// first, a middle or its last run of rows. Every piece keeps the head (its
/// width and alignments come from it) and draws its columns as equal parts
/// of its width, so the pieces' columns line up; only the first draws the
/// head and the frame's top edge, only the last the bottom edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Piece {
    #[default]
    Whole,
    First,
    Middle,
    Last,
}

/// How a table piece is drawn: whether it draws the head, the frame's top
/// edge (and its rounding) and its bottom edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PieceEdges {
    pub head: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Piece {
    pub fn edges(self) -> PieceEdges {
        let (top, bottom) = match self {
            Self::Whole => (true, true),
            Self::First => (true, false),
            Self::Middle => (false, false),
            Self::Last => (false, true),
        };
        PieceEdges { head: top, top, bottom }
    }

    /// Whether body row `row` (from 0) of a piece of `rows` body rows has a
    /// line under it: every row but the table's last, so a run that goes on
    /// in the next piece is ruled under its last row too. The head, when
    /// drawn, always is when a body row follows.
    pub fn ruled(self, row: usize, rows: usize) -> bool {
        row + 1 < rows || !self.edges().bottom
    }
}

impl Table {
    /// A table as wide as its header. Short rows are padded with empty cells
    /// and cells past the header's width are dropped, as GFM does; so are
    /// alignments past it, and missing ones are [`ColumnAlign::Start`].
    pub fn new(mut columns: Vec<ColumnAlign>, head: Vec<Inline>, mut rows: Vec<Vec<Inline>>) -> Self {
        let width = head.len();
        columns.resize(width, ColumnAlign::Start);
        for row in &mut rows {
            row.resize_with(width, Inline::default);
        }
        Self { columns, head, rows, piece: Piece::Whole }
    }

    /// The same table drawn as `piece` of a longer one.
    pub fn with_piece(mut self, piece: Piece) -> Self {
        self.piece = piece;
        self
    }

    /// Which piece it draws: [`Piece::Whole`] unless given one.
    pub fn piece(&self) -> Piece {
        self.piece
    }

    /// The number of columns.
    pub fn width(&self) -> usize {
        self.head.len()
    }

    /// Each column's alignment, one per column.
    pub fn columns(&self) -> &[ColumnAlign] {
        &self.columns
    }

    /// The header row, one cell per column.
    pub fn head(&self) -> &[Inline] {
        &self.head
    }

    /// The body rows, each one cell per column.
    pub fn rows(&self) -> &[Vec<Inline>] {
        &self.rows
    }
}

/// How a run of text is drawn. The flags are independent: text can be
/// strong and struck at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RunStyle {
    pub strong: bool,
    pub emphasis: bool,
    pub strike: bool,
    /// Inline code: the owner's code family on the muted surface.
    pub code: bool,
    /// Secondary text, in the muted foreground.
    pub muted: bool,
    /// A citation's chip (Inline Citation): the secondary surface and
    /// foreground at the `xs` size ([`Inline::cite`]).
    pub citation: bool,
}

/// A citation over a range of an [`Inline`]'s text, in bytes: its chip's
/// label, and what its card shows and a press asks the owner with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineCitation {
    pub range: Range<usize>,
    pub target: SharedString,
    pub title: Option<SharedString>,
    pub description: Option<SharedString>,
}

/// A link over a range of an [`Inline`]'s text, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineLink {
    pub range: Range<usize>,
    pub target: SharedString,
    /// What a hover shows, when the owner wants one shown (the target, when
    /// it differs from the shown text).
    pub tooltip: Option<SharedString>,
}

/// A line of styled text with links: the text, its runs as (length in
/// bytes, style) in order, and its links in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    text: SharedString,
    runs: Vec<(usize, RunStyle)>,
    links: Vec<InlineLink>,
    citations: Vec<InlineCitation>,
}

/// Why [`Inline::new`] refused its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineError {
    /// The runs' lengths don't add up to the text's length.
    RunsDontCoverText { runs: usize, text: usize },
    /// A run or link boundary falls inside a character.
    NotCharBoundary { at: usize },
    /// A link's range doesn't lie inside the text.
    LinkOutOfRange { range: Range<usize>, text: usize },
    /// Two links share some of the text.
    LinksOverlap { first: Range<usize>, second: Range<usize> },
}

impl fmt::Display for InlineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RunsDontCoverText { runs, text } => {
                write!(f, "runs cover {runs} bytes of a {text}-byte text")
            }
            Self::NotCharBoundary { at } => write!(f, "byte {at} is inside a character"),
            Self::LinkOutOfRange { range, text } => {
                write!(f, "link {range:?} lies outside a {text}-byte text")
            }
            Self::LinksOverlap { first, second } => write!(f, "links {first:?} and {second:?} overlap"),
        }
    }
}

impl std::error::Error for InlineError {}

impl Inline {
    /// Text with its runs and links, checked: the runs' lengths add up to the
    /// text's, every run and link boundary is a char boundary, and the links
    /// lie inside the text without sharing any of it. The links are kept in
    /// the order of their starts.
    pub fn new(
        text: impl Into<SharedString>,
        runs: Vec<(usize, RunStyle)>,
        mut links: Vec<InlineLink>,
    ) -> Result<Self, InlineError> {
        let text = text.into();
        let len = text.len();
        let covered = runs
            .iter()
            .try_fold(0usize, |sum, (run, _)| sum.checked_add(*run))
            .unwrap_or(usize::MAX);
        if covered != len {
            return Err(InlineError::RunsDontCoverText { runs: covered, text: len });
        }
        let mut at = 0;
        for (run, _) in &runs {
            at += run;
            if !text.is_char_boundary(at) {
                return Err(InlineError::NotCharBoundary { at });
            }
        }
        for link in &links {
            let Range { start, end } = link.range;
            if start > end || end > len {
                return Err(InlineError::LinkOutOfRange { range: link.range.clone(), text: len });
            }
            if let Some(at) = [start, end].into_iter().find(|&at| !text.is_char_boundary(at)) {
                return Err(InlineError::NotCharBoundary { at });
            }
        }
        links.sort_by_key(|link| (link.range.start, link.range.end));
        if let Some(pair) = links.windows(2).find(|pair| pair[0].range.end > pair[1].range.start) {
            return Err(InlineError::LinksOverlap {
                first: pair[0].range.clone(),
                second: pair[1].range.clone(),
            });
        }
        Ok(Self { text, runs, links, citations: Vec::new() })
    }

    /// Text in one unstyled run, with no links.
    pub fn plain(text: impl Into<SharedString>) -> Self {
        let text = text.into();
        let runs = match text.len() {
            0 => Vec::new(),
            len => vec![(len, RunStyle::default())],
        };
        Self { text, runs, links: Vec::new(), citations: Vec::new() }
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// The runs as (length in bytes, style), in order, covering the text.
    pub fn runs(&self) -> &[(usize, RunStyle)] {
        &self.runs
    }

    /// The links, in the order of their starts, none sharing any text.
    pub fn links(&self) -> &[InlineLink] {
        &self.links
    }

    /// The citations, in the order they were added, each over its label.
    pub fn citations(&self) -> &[InlineCitation] {
        &self.citations
    }

    /// The text with a citation at its end (Inline Citation): a space when
    /// there is text before, then `label` as a citation run.
    pub fn cite(
        mut self,
        label: impl Into<SharedString>,
        target: SharedString,
        title: Option<SharedString>,
        description: Option<SharedString>,
    ) -> Self {
        let label = label.into();
        let mut text = self.text.to_string();
        if !text.is_empty() {
            text.push(' ');
            self.push_run(1, RunStyle::default());
        }
        let start = text.len();
        text.push_str(&label);
        self.push_run(label.len(), RunStyle { citation: true, ..RunStyle::default() });
        self.citations.push(InlineCitation { range: start..text.len(), target, title, description });
        self.text = text.into();
        self
    }

    fn push_run(&mut self, len: usize, style: RunStyle) {
        if len == 0 {
            return;
        }
        match self.runs.last_mut() {
            Some((last, own)) if *own == style => *last += len,
            Some(_) | None => self.runs.push((len, style)),
        }
    }
}

// ---- drawing ------------------------------------------------------------------

/// One stretch of an [`Inline`] drawn alike: its length in bytes, its run's
/// style and whether a link covers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub len: usize,
    pub style: RunStyle,
    pub link: bool,
}

/// The inline's runs cut where links start and end, so each stretch is
/// wholly inside a link or wholly outside every one. Empty runs are
/// dropped; the lengths still add up to the text's.
pub fn spans(inline: &Inline) -> Vec<Span> {
    let mut out = Vec::with_capacity(inline.runs.len() + 2 * inline.links.len());
    let mut links = inline.links.iter().peekable();
    let mut at = 0;
    for &(len, style) in &inline.runs {
        let end = at + len;
        let mut pos = at;
        while pos < end {
            while links.peek().is_some_and(|link| link.range.end <= pos) {
                links.next();
            }
            // A link still ahead ends after `pos`, so each step moves on.
            let (link, next) = match links.peek() {
                Some(link) if link.range.start <= pos => (true, link.range.end.min(end)),
                Some(link) => (false, link.range.start.min(end)),
                None => (false, end),
            };
            out.push(Span { len: next - pos, style, link });
            pos = next;
        }
        at = end;
    }
    out
}

/// What a text's runs start from: the family, weight and style around it,
/// its colour, whether it is bold throughout (a heading, a table's header)
/// and the owner's code family, if it gave one.
#[derive(Clone, Debug)]
pub struct RunBase {
    pub font: Font,
    pub color: Hsla,
    pub bold: bool,
    pub code_family: Option<SharedString>,
}

/// The text runs that draw `inline` over `base` in the tokens' colours (see
/// the module doc for each style).
pub fn text_runs(inline: &Inline, base: &RunBase, t: &Tokens) -> Vec<TextRun> {
    spans(inline)
        .into_iter()
        .map(|span| {
            let style = span.style;
            let mut font = base.font.clone();
            if base.bold || style.strong {
                font.weight = FontWeight::BOLD;
            }
            if style.emphasis {
                font.style = FontStyle::Italic;
            }
            if style.code
                && let Some(family) = &base.code_family
            {
                font.family = family.clone();
            }
            let color = if span.link {
                t.link
            } else if style.citation {
                t.secondary_foreground
            } else if style.code {
                t.foreground
            } else if style.muted {
                t.muted_foreground
            } else {
                base.color
            };
            // A citation's chip on the secondary surface, as code's on the
            // muted one (a run takes no padding or radius).
            let background = if style.citation {
                Some(t.secondary)
            } else {
                style.code.then_some(t.muted)
            };
            TextRun {
                len: span.len,
                font,
                color,
                background_color: background,
                underline: span.link.then_some(UnderlineStyle { thickness: px(1.), color: Some(t.link), wavy: false }),
                strikethrough: style.strike.then_some(StrikethroughStyle { thickness: px(1.), color: None }),
            }
        })
        .collect()
}

/// A list item's marker: a bullet, or the item's number counted from the
/// list's start. A bulleted task item has none (its task mark stands in
/// its place); a numbered one keeps its number before the mark.
pub fn list_marker(kind: ListKind, index: usize, task: Option<Task>) -> Option<SharedString> {
    match (kind, task) {
        (ListKind::Bullet, None) => Some("•".into()),
        (ListKind::Bullet, Some(_)) => None,
        (ListKind::Numbered { start }, _) => {
            let number = start.saturating_add(u64::try_from(index).unwrap_or(u64::MAX));
            Some(format!("{number}.").into())
        }
    }
}

/// Whether `held` holds every modifier in `wanted` (others may be held too).
/// No modifiers wanted is always held.
pub fn holds_modifiers(held: &Modifiers, wanted: &Modifiers) -> bool {
    (held.control || !wanted.control)
        && (held.alt || !wanted.alt)
        && (held.shift || !wanted.shift)
        && (held.platform || !wanted.platform)
        && (held.function || !wanted.function)
}

/// The tooltip of the link over the character at byte `index`, if a link
/// covers it and has one.
pub fn tooltip_at(links: &[InlineLink], index: usize) -> Option<&SharedString> {
    links.iter().find(|link| link.range.contains(&index)).and_then(|link| link.tooltip.as_ref())
}

// ---- the texts, for selecting and copying -----------------------------------------

/// What kind of text a [`TextLeaf`] is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeafKind {
    Paragraph,
    Heading,
    /// A code block's code, and whether its text ended in a line break that
    /// isn't drawn ([`Code::copy_text`] gives it back).
    Code { ends_in_break: bool },
    /// A table cell: the table's number among the response's tables, its
    /// row as drawn (0 the head, body rows from 1) and its column.
    Cell { table: usize, row: usize, column: usize },
}

/// Where a [`TextLeaf`] sits in a list: the outermost list's number among
/// the response's lists, how deep it is nested (0 in an outermost list's
/// item), and, on an item's first text, the item's marker as shown (`•`,
/// `3.`, `[ ]`, `3. [x]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemPlace {
    pub list: usize,
    pub depth: usize,
    pub marker: Option<SharedString>,
}

/// One selectable text of a response, in the order [`Response`] draws
/// them: its index in that walk (each paragraph, heading, table cell and
/// code block one, as the element ids count them), the string it shows,
/// its kind, its list item if it is in one, and how many quotes hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLeaf {
    pub index: usize,
    pub text: SharedString,
    pub kind: LeafKind,
    pub item: Option<ItemPlace>,
    pub quote: usize,
    /// The labels of the chips in the text (`agents-prompt-paste-attachment`,
    /// decision 7): its n-th [`TOKEN_CHAR`] is the n-th label, which a copy
    /// puts in its place. None for a text with no chip.
    pub chips: Vec<SharedString>,
}

/// The code blocks `blocks` draw, in the order [`Response::code_highlights`]
/// numbers them: document order, lists (item by item) and quotes entered, a
/// table holding none. The owner computes one highlight per entry, and the
/// component takes them by the same walk, so they can't disagree.
pub fn code_blocks<'a>(blocks: impl IntoIterator<Item = &'a RichBlock>) -> Vec<&'a Code> {
    fn walk<'a>(block: &'a RichBlock, found: &mut Vec<&'a Code>) {
        match block {
            RichBlock::Code(code) => found.push(code),
            RichBlock::List { items, .. } => items.iter().flat_map(|item| &item.blocks).for_each(|block| walk(block, found)),
            RichBlock::Quote(blocks) => blocks.iter().for_each(|block| walk(block, found)),
            RichBlock::Paragraph(_) | RichBlock::Heading { .. } | RichBlock::Table(_) | RichBlock::Rule => {}
        }
    }
    let mut found = Vec::new();
    blocks.into_iter().for_each(|block| walk(block, &mut found));
    found
}

/// The texts `blocks` draw, in [`Response`]'s walk order. List markers,
/// task marks, quote bars and rules are not texts; neither are a code
/// block's line numbers.
pub fn text_leaves<'a>(blocks: impl IntoIterator<Item = &'a RichBlock>) -> Vec<TextLeaf> {
    let mut walk = LeafWalk::default();
    for block in blocks {
        walk.block(block);
    }
    walk.leaves
}

#[derive(Default)]
struct LeafWalk {
    leaves: Vec<TextLeaf>,
    lists: usize,
    tables: usize,
    quote: usize,
    /// The list item being walked: its outermost list, its depth, and the
    /// marker its first text takes, until a text takes it.
    item: Option<(usize, usize, Option<SharedString>)>,
}

impl LeafWalk {
    fn push(&mut self, text: SharedString, kind: LeafKind) {
        let item = self.item.as_mut().map(|(list, depth, marker)| ItemPlace { list: *list, depth: *depth, marker: marker.take() });
        self.leaves.push(TextLeaf { index: self.leaves.len(), text, kind, item, quote: self.quote, chips: Vec::new() });
    }

    fn block(&mut self, block: &RichBlock) {
        match block {
            RichBlock::Paragraph(text) => self.push(text.text().clone(), LeafKind::Paragraph),
            RichBlock::Heading { text, .. } => self.push(text.text().clone(), LeafKind::Heading),
            RichBlock::Code(code) => self.push(code.shown().clone(), LeafKind::Code { ends_in_break: code.ends_in_break }),
            RichBlock::List { kind, items } => {
                let outer = self.item.clone();
                let (list, depth) = match &outer {
                    Some((list, depth, _)) => (*list, depth + 1),
                    None => {
                        self.lists += 1;
                        (self.lists - 1, 0)
                    }
                };
                for (index, item) in items.iter().enumerate() {
                    let shown = list_marker(*kind, index, item.task);
                    let mark = item.task.map(|task| match task {
                        Task::Open => "[ ]",
                        Task::Done => "[x]",
                    });
                    let own = match (shown, mark) {
                        (Some(shown), Some(mark)) => Some(SharedString::from(format!("{shown} {mark}"))),
                        (Some(shown), None) => Some(shown),
                        (None, Some(mark)) => Some(SharedString::from(mark)),
                        (None, None) => None,
                    };
                    // An item that opens with a nested list: the outer
                    // item's marker, not yet taken, goes before its own.
                    let pending = self.item.as_mut().and_then(|(_, _, marker)| marker.take());
                    let marker = match (pending, own) {
                        (Some(outer), Some(own)) => Some(SharedString::from(format!("{outer} {own}"))),
                        (outer, own) => own.or(outer),
                    };
                    self.item = Some((list, depth, marker));
                    for block in &item.blocks {
                        self.block(block);
                    }
                }
                self.item = outer.map(|(list, depth, _)| (list, depth, None));
            }
            RichBlock::Quote(blocks) => {
                self.quote += 1;
                for block in blocks {
                    self.block(block);
                }
                self.quote -= 1;
            }
            RichBlock::Table(table) => {
                let number = self.tables;
                self.tables += 1;
                let head = table.piece().edges().head.then(|| (0, table.head()));
                let rows = head.into_iter().chain(table.rows().iter().enumerate().map(|(at, row)| (at + 1, row.as_slice())));
                for (row, cells) in rows {
                    for (column, cell) in cells.iter().enumerate() {
                        self.push(cell.text().clone(), LeafKind::Cell { table: number, row, column });
                    }
                }
            }
            RichBlock::Rule => {}
        }
    }
}

/// What goes between two texts in a copy: a tab between a table row's
/// cells and a line break between its rows, a line break between texts of
/// one list, and a blank line between other blocks.
fn leaf_separator(before: &TextLeaf, after: &TextLeaf) -> &'static str {
    if let (LeafKind::Cell { table: a, row: ra, .. }, LeafKind::Cell { table: b, row: rb, .. }) = (&before.kind, &after.kind)
        && a == b
    {
        return if ra == rb { "\t" } else { "\n" };
    }
    match (&before.item, &after.item) {
        (Some(a), Some(b)) if a.list == b.list => "\n",
        (Some(_) | None, Some(_) | None) => "\n\n",
    }
}

/// The text a copy of `ranges` gives (OpenSpec change
/// `agents-chat-selection`, decision 6), each a text's index in `leaves`
/// and the bytes of it selected, in reading order: each selected slice; an
/// item's marker and a space before its first text when the range covers
/// that text from its start; a code block's line break back after its code
/// when the range reaches the code's end; and [`leaf_separator`]'s
/// separators between texts, less a line break already written. Indexes
/// that name no text are skipped, and ranges are clamped to their text and
/// floored to char boundaries.
pub fn leaf_copy_text(leaves: &[TextLeaf], ranges: &[(usize, Range<usize>)]) -> String {
    use crate::primitives::text_selection::floor_char;
    let mut out = String::new();
    let mut last: Option<&TextLeaf> = None;
    for (index, range) in ranges {
        let Some(leaf) = leaves.get(*index) else { continue };
        let text = leaf.text.as_ref();
        let (start, end) = (floor_char(text, range.start), floor_char(text, range.end));
        if let Some(before) = last {
            let separator = leaf_separator(before, leaf);
            let written = out.ends_with('\n') && separator.starts_with('\n');
            out.push_str(if written { &separator[1..] } else { separator });
        }
        if start == 0
            && let Some(marker) = leaf.item.as_ref().and_then(|item| item.marker.as_ref())
        {
            out.push_str(marker);
            out.push(' ');
        }
        out.push_str(&with_labels(leaf, start, &text[start..end.max(start)]));
        if let LeafKind::Code { ends_in_break: true } = leaf.kind
            && end == text.len()
        {
            out.push('\n');
        }
        last = Some(leaf);
    }
    out
}

/// `slice` of `leaf`'s text, which starts at byte `start` of it, with each
/// chip's character given as its label.
fn with_labels<'a>(leaf: &TextLeaf, start: usize, slice: &'a str) -> std::borrow::Cow<'a, str> {
    if leaf.chips.is_empty() || !slice.contains(TOKEN_CHAR) {
        return slice.into();
    }
    let mut labels = leaf.chips.iter().skip(leaf.text[..start].matches(TOKEN_CHAR).count());
    let mut out = String::with_capacity(slice.len());
    for piece in slice.split_inclusive(TOKEN_CHAR) {
        match piece.strip_suffix(TOKEN_CHAR) {
            Some(before) => {
                out.push_str(before);
                out.push_str(labels.next().map_or(TOKEN_CHAR.encode_utf8(&mut [0; 4]), |label| label.as_ref()));
            }
            None => out.push_str(piece),
        }
    }
    out.into()
}

/// A heading level's text size, when it isn't the size around it.
fn heading_size(level: HeadingLevel) -> Option<gpui::Rems> {
    match level {
        HeadingLevel::H1 => Some(rems(1.25)),
        HeadingLevel::H2 => Some(rems(1.125)),
        HeadingLevel::H3 => Some(rems(1.)),
        HeadingLevel::H4 | HeadingLevel::H5 | HeadingLevel::H6 => None,
    }
}

fn text_align(align: ColumnAlign) -> TextAlign {
    match align {
        ColumnAlign::Start => TextAlign::Left,
        ColumnAlign::Center => TextAlign::Center,
        ColumnAlign::End => TextAlign::Right,
    }
}

/// What the owner is told of a press released on the same link.
type OnLink = Rc<dyn Fn(&InlineLink, Modifiers, &mut Window, &mut App) + 'static>;

/// A pressable part of a response, for the owner to name as a hit target
/// ([`Response::hit_targets`]): in the response's top-level block `block`,
/// the `index`-th code block's copy button, link or citation, counted from
/// 0 in document order with nested ones included (each text's links in
/// [`Inline::links`]'s order, its citations in [`Inline::citations`]'s).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResponseTarget {
    CopyCode { block: usize, index: usize },
    /// A table's copy button in one format: the `index`-th table of the
    /// block, counting every table drawn in document order, nested ones and
    /// the pieces of a split table included (the buttons show under a whole
    /// table or a last piece only).
    CopyTable { block: usize, index: usize, format: TableFormat },
    /// Recorded as the box of the link's first character, so its centre
    /// lies over the link.
    Link { block: usize, index: usize },
    /// Recorded as the box of the citation's first character, as a link.
    Citation { block: usize, index: usize },
}

/// The form a table is copied in (Brindle addition G38).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableFormat {
    Markdown,
    Html,
}

impl TableFormat {
    /// The button's label: also its accessible name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Copy Markdown",
            Self::Html => "Copy HTML",
        }
    }
}

/// What the owner is asked when a table's copy button is pressed: which
/// table, as [`ResponseTarget::CopyTable`] numbers it, and in which form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TableCopy {
    pub block: usize,
    pub index: usize,
    pub format: TableFormat,
}

type OnCopyTable = Rc<dyn Fn(TableCopy, &mut Window, &mut App) + 'static>;

/// How the owner names a response's parts.
type NameTarget = Rc<dyn Fn(ResponseTarget) -> SharedString + 'static>;

/// How the owner names a response's texts, by their index in the walk.
type NameText = Rc<dyn Fn(usize) -> SharedString + 'static>;

/// Puts a text, by its index in the walk, in the owner's selection frame.
pub(crate) type InFrame = Rc<dyn Fn(SelectableText, usize) -> SelectableText + 'static>;

/// A link's place in a response, as a [`CitationKey`] is a citation's: the
/// text that holds it, in the walk's order, and its index among that
/// text's links.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LinkKey {
    pub text: usize,
    pub index: usize,
}

type OnLinkHover = Rc<dyn Fn(Option<LinkKey>, &mut Window, &mut App) + 'static>;
pub(crate) type OnSelectPress = Rc<dyn Fn(&TextPress, &mut Window, &mut App) + 'static>;

/// A response: rich-text blocks the owner gives as plain data. See the
/// module doc.
#[derive(IntoElement)]
pub struct Response {
    id: ElementId,
    blocks: Vec<Arc<RichBlock>>,
    code_font: Option<SharedString>,
    link_modifiers: Modifiers,
    on_link: Option<OnLink>,
    on_copy_code: Option<OnCopy>,
    on_copy_table: Option<OnCopyTable>,
    on_citation: Option<OnCitation>,
    on_citation_hover: Option<OnCitationHover>,
    open_citation: Option<CitationKey>,
    hit_targets: Option<NameTarget>,
    text_targets: Option<NameText>,
    frame: Option<InFrame>,
    selected: Rc<[(usize, Range<usize>)]>,
    on_select_press: Option<OnSelectPress>,
    on_link_hover: Option<OnLinkHover>,
    open_link_tooltip: Option<LinkKey>,
    code_highlights: Arc<[Option<CodeHighlight>]>,
}

impl Response {
    /// `id` is unique among its siblings (a list item's index, say).
    pub fn new(id: impl Into<ElementId>, blocks: impl IntoIterator<Item = Arc<RichBlock>>) -> Self {
        Self {
            id: id.into(),
            blocks: blocks.into_iter().collect(),
            code_font: None,
            link_modifiers: Modifiers::none(),
            on_link: None,
            on_copy_code: None,
            on_copy_table: None,
            on_citation: None,
            on_citation_hover: None,
            open_citation: None,
            hit_targets: None,
            text_targets: None,
            frame: None,
            selected: Rc::from([]),
            on_select_press: None,
            on_link_hover: None,
            open_link_tooltip: None,
            code_highlights: Arc::from([]),
        }
    }

    /// One optional highlight per code block, the `n`th over the `n`th
    /// block's shown text in [`code_blocks`]' order: a block with none, or
    /// past the end of these, is drawn plain, and one over another text than
    /// its block's is ignored. A highlight changes only colours.
    pub fn code_highlights(mut self, highlights: impl Into<Arc<[Option<CodeHighlight>]>>) -> Self {
        self.code_highlights = highlights.into();
        self
    }

    /// Records each text in `frame` as it paints, under `key` of its index
    /// in the walk ([`text_leaves`]' index), so the owner can hit-test a
    /// drag over them.
    pub fn selectable<K: Clone + PartialEq + 'static>(
        mut self,
        frame: &SelectionFrame<K>,
        key: impl Fn(usize) -> K + 'static,
    ) -> Self {
        let frame = frame.clone();
        self.frame = Some(Rc::new(move |text: SelectableText, index| text.frame(&frame, key(index))));
        self
    }

    /// The range of each text drawn selected, by its index in the walk, as
    /// the owner holds the selection.
    pub fn selected(mut self, ranges: impl IntoIterator<Item = (usize, Range<usize>)>) -> Self {
        self.selected = ranges.into_iter().collect();
        self
    }

    /// Called on a primary press on a text that no link or citation took
    /// (one takes a press only with the link modifiers held): the text's
    /// index in the walk, the offset nearest the pointer, the click count
    /// and shift. With it the texts show the I-beam.
    pub fn on_select_press(mut self, on_press: impl Fn(&TextPress, &mut Window, &mut App) + 'static) -> Self {
        self.on_select_press = Some(Rc::new(on_press));
        self
    }

    /// Names each text as a hit target by its index in the walk, recorded
    /// over its bounds (test instrumentation).
    pub fn text_targets(mut self, name: impl Fn(usize) -> SharedString + 'static) -> Self {
        self.text_targets = Some(Rc::new(name));
        self
    }

    /// Called as the pointer comes over a link that has a tooltip (`Some`)
    /// or leaves it (`None`), for the owner's [`HoverCardState`].
    ///
    /// [`HoverCardState`]: crate::components::hover_card::HoverCardState
    pub fn on_link_hover(mut self, on_hover: impl Fn(Option<LinkKey>, &mut Window, &mut App) + 'static) -> Self {
        self.on_link_hover = Some(Rc::new(on_hover));
        self
    }

    /// The link whose tooltip shows, as the owner's state says: drawn above
    /// the link's start.
    pub fn open_link_tooltip(mut self, key: Option<LinkKey>) -> Self {
        self.open_link_tooltip = key;
        self
    }

    /// Names the code blocks' copy buttons, the links and the citations as
    /// hit targets ([`ResponseTarget`]; `primitives::hit_targets`, test
    /// instrumentation: nothing drawn changes). Without it, none is
    /// recorded.
    pub fn hit_targets(mut self, name: impl Fn(ResponseTarget) -> SharedString + 'static) -> Self {
        self.hit_targets = Some(Rc::new(name));
        self
    }

    /// Called on a press and release on the same citation, with it and the
    /// modifiers held at the release, as [`Response::on_link`] is.
    pub fn on_citation(mut self, on_citation: impl Fn(&InlineCitation, Modifiers, &mut Window, &mut App) + 'static) -> Self {
        self.on_citation = Some(Rc::new(on_citation));
        self
    }

    /// Called as the pointer comes over a citation or its card (`Some`) or
    /// leaves them (`None`), for the owner's [`HoverCardState`].
    ///
    /// [`HoverCardState`]: crate::components::hover_card::HoverCardState
    pub fn on_citation_hover(mut self, on_hover: impl Fn(Option<CitationKey>, &mut Window, &mut App) + 'static) -> Self {
        self.on_citation_hover = Some(Rc::new(on_hover));
        self
    }

    /// The citation whose card shows, as the owner's state says.
    pub fn open_citation(mut self, key: Option<CitationKey>) -> Self {
        self.open_citation = key;
        self
    }

    /// The family code is drawn in, inline and in blocks: the owner's
    /// monospace one. Without it, the family around the response.
    pub fn code_font(mut self, family: impl Into<SharedString>) -> Self {
        self.code_font = Some(family.into());
        self
    }

    /// The modifiers that make a press on a link act, for the pointer: a
    /// pointing hand shows over a link only while they are held. None by
    /// default, so the hand always shows.
    pub fn link_modifiers(mut self, modifiers: Modifiers) -> Self {
        self.link_modifiers = modifiers;
        self
    }

    /// Called on a press and release on the same link, with the link and
    /// the modifiers held at the release.
    pub fn on_link(mut self, on_link: impl Fn(&InlineLink, Modifiers, &mut Window, &mut App) + 'static) -> Self {
        self.on_link = Some(Rc::new(on_link));
        self
    }

    /// Called with a code block's text on a press on its copy button.
    pub fn on_copy_code(mut self, on_copy: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy_code = Some(Rc::new(on_copy));
        self
    }

    /// Draws two buttons below each table's frame, outside it, `Copy
    /// Markdown` and `Copy HTML` (Brindle addition G38): small muted text at
    /// the frame's left edge, brighter under the pointer. A press calls this
    /// with the table and the form; the component writes no clipboard. The
    /// buttons are pointer-only, as a code block's copy button is, so the
    /// owner gives the keyboard its own path. A split table's last piece has
    /// them and its other pieces none. Without this, no table has buttons.
    pub fn on_copy_table(mut self, on_copy: impl Fn(TableCopy, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy_table = Some(Rc::new(on_copy));
        self
    }
}

/// The walk over a response's blocks, with what every block needs.
struct Draw<'a> {
    t: &'a Tokens,
    /// The theme scope's set the response is drawn in, if any, which its
    /// link tooltips are drawn in too.
    scope: Option<Tokens>,
    base: Font,
    /// The text colour of the block being drawn (muted inside a quote).
    color: Hsla,
    code_family: Option<SharedString>,
    line_height: Pixels,
    link_modifiers: Modifiers,
    frame: Option<InFrame>,
    selected: Rc<[(usize, Range<usize>)]>,
    on_select_press: Option<OnSelectPress>,
    text_targets: Option<NameText>,
    on_link_hover: Option<OnLinkHover>,
    open_link_tooltip: Option<LinkKey>,
    on_link: Option<OnLink>,
    on_copy: Option<OnCopy>,
    on_copy_table: Option<OnCopyTable>,
    on_citation: Option<OnCitation>,
    on_citation_hover: Option<OnCitationHover>,
    open_citation: Option<CitationKey>,
    /// Numbers the texts and code blocks, for their element ids.
    next: usize,
    /// The owner's names for the parts, while recording is on.
    name_target: Option<NameTarget>,
    /// The top-level block being drawn, and how many of its code blocks,
    /// links and citations came before, for [`ResponseTarget`]s.
    top: usize,
    codes: usize,
    tables: usize,
    links: usize,
    cites: usize,
    /// The owner's highlights, by [`code_blocks`]' order, and how many code
    /// blocks have been drawn: whatever `top` and `codes` are doing.
    code_highlights: Arc<[Option<CodeHighlight>]>,
    drawn_codes: usize,
}

impl Draw<'_> {
    fn number(&mut self) -> usize {
        let n = self.next;
        self.next += 1;
        n
    }

    fn block(&mut self, block: &RichBlock) -> AnyElement {
        match block {
            RichBlock::Paragraph(text) => self.inline(text, false),
            RichBlock::Heading { level, text } => {
                div().when_some(heading_size(*level), |d, size| d.text_size(size)).child(self.inline(text, true)).into_any_element()
            }
            RichBlock::Code(code) => {
                let n = self.number();
                let index = self.codes;
                self.codes += 1;
                let name = self.name_target.as_ref().map(|name| name(ResponseTarget::CopyCode { block: self.top, index }));
                let text = self.selectable(n, code.shown().clone());
                let highlight = self.code_highlights.get(self.drawn_codes).cloned().flatten();
                self.drawn_codes += 1;
                CodeBlock::new(("response-code", n), code.clone())
                    .code_text(text)
                    .highlight_shared(highlight)
                    .when_some(self.code_family.clone(), |block, family| block.font(family))
                    .on_copy_shared(self.on_copy.clone())
                    .hit_target_shared(name)
                    .into_any_element()
            }
            RichBlock::List { kind, items } => self.list(*kind, items),
            RichBlock::Quote(blocks) => {
                let color = std::mem::replace(&mut self.color, self.t.muted_foreground);
                let children: Vec<AnyElement> = blocks.iter().map(|block| self.block(block)).collect();
                self.color = color;
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .border_l_2()
                    .border_color(self.t.border)
                    .pl_3()
                    .text_color(self.t.muted_foreground)
                    .children(children)
                    .into_any_element()
            }
            RichBlock::Table(table) => self.table(table),
            RichBlock::Rule => div().my_1().h(px(1.)).w_full().bg(self.t.border).into_any_element(),
        }
    }

    fn list(&mut self, kind: ListKind, items: &[ListItem]) -> AnyElement {
        let mut rows = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            let marker = list_marker(kind, index, item.task).map(|marker| {
                let selector = marker.clone();
                div().debug_selector(move || format!("response-marker {selector}")).child(marker)
            });
            let mark = item.task.map(|task| self.task_mark(task));
            let blocks: Vec<AnyElement> = item.blocks.iter().map(|block| self.block(block)).collect();
            rows.push(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_1()
                            .min_w(rems(0.75))
                            .h(self.line_height)
                            .children(marker)
                            .children(mark),
                    )
                    .child(div().flex_1().min_w_0().flex().flex_col().gap_2().children(blocks)),
            );
        }
        div().flex().flex_col().gap_1().children(rows).into_any_element()
    }

    /// A task's mark, drawn as a checkbox is but taking no focus or press.
    fn task_mark(&self, task: Task) -> AnyElement {
        let done = match task {
            Task::Open => false,
            Task::Done => true,
        };
        let style = checkbox_style(done, self.t);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(CHECKBOX_TICK_SIZE)
            .rounded(CHECKBOX_RADIUS)
            .border_1()
            .border_color(style.border)
            .when_some(style.background, |d, background| d.bg(background))
            .when(done, |d| d.child(Icon::Check.size(rems(0.625)).color(style.tick)))
            .into_any_element()
    }

    /// A table's two copy buttons (Brindle addition G38), in a row under
    /// its frame: small muted text with no background or border, brighter
    /// under the pointer, at the frame's left edge, wrapping onto lines
    /// when the table is narrow. `Button` has no look like it (`ghost` fills
    /// under the pointer and `link` is the primary colour), so each is a
    /// node of its own, a button named by its label that takes no focus,
    /// and a press on it moves none.
    fn table_buttons(&self, index: usize) -> Option<AnyElement> {
        let on_copy = self.on_copy_table.clone()?;
        let block = self.top;
        let (muted, bright) = (self.t.muted_foreground, self.t.foreground);
        let button = |format: TableFormat, selector: &'static str, key: &str| {
            let on_copy = on_copy.clone();
            let id = ElementId::Name(format!("response-table-{block}-{index}-{key}").into());
            let name = self.name_target.as_ref().map(|name| name(ResponseTarget::CopyTable { block, index, format }));
            let label = div()
                .id(id)
                .semantics(&Semantics::new(Role::Button).name(format.label()))
                .cursor_pointer()
                .whitespace_nowrap()
                .py_0p5()
                .text_size(rems(0.75))
                .text_color(muted)
                .hover(move |style| style.text_color(bright))
                .child(format.label());
            let label = activates(label, &ACTIVATION_KEYS, Box::new(move |_, window, cx| on_copy(TableCopy { block, index, format }, window, cx)))
                .maybe_hit_target(name);
            pointer_only(selector, label)
        };
        Some(
            div()
                .debug_selector(|| "response-table-copy".into())
                .flex()
                .flex_wrap()
                .gap_x_3()
                .w_full()
                .child(button(TableFormat::Markdown, "response-table-copy-markdown", "markdown"))
                .child(button(TableFormat::Html, "response-table-copy-html", "html"))
                .into_any_element(),
        )
    }

    fn table(&mut self, table: &Table) -> AnyElement {
        // Every table counts, headed or not: the owner's `index` is its
        // place among the block's tables.
        let index = self.tables;
        self.tables += 1;
        let block = self.top;
        let buttons = table.piece().edges().bottom.then(|| self.table_buttons(index)).flatten();
        let width = table.width();
        let columns = u16::try_from(width).unwrap_or(u16::MAX);
        let piece = table.piece();
        let edges = piece.edges();
        let body = table.rows().len();
        let mut cells = Vec::with_capacity(width * (body + 1));
        // Row 0 is the head, drawn only by a whole table or a first piece;
        // body rows count from 1 either way.
        let head = edges.head.then(|| (0, table.head()));
        let rows = head.into_iter().chain(table.rows().iter().enumerate().map(|(at, row)| (at + 1, row.as_slice())));
        for (row, cells_of_row) in rows {
            for (column, (cell, align)) in cells_of_row.iter().zip(table.columns()).enumerate() {
                let text = self.inline(cell, row == 0);
                // A line under the header and between body rows, and under a
                // piece's last row when the table goes on below it.
                let ruled = match row {
                    0 => body > 0,
                    row => piece.ruled(row - 1, body),
                };
                cells.push(
                    div()
                        .debug_selector(move || format!("response-cell {row},{column}"))
                        .min_w_0()
                        .px_2()
                        .py_1()
                        .text_align(text_align(*align))
                        .when(ruled, |d| d.border_b_1().border_color(self.t.border))
                        .child(text),
                );
            }
        }
        let radius = self.t.radius_md();
        let frame = div()
            .debug_selector(move || format!("response-table-frame {block}.{index}"))
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .border_l_1()
            .border_r_1()
            .border_color(self.t.border)
            .when(edges.top, |d| d.border_t_1().rounded_t(radius))
            .when(edges.bottom, |d| d.border_b_1().rounded_b(radius))
            .overflow_hidden()
            .child(div().grid().grid_cols(columns).w_full().children(cells));
        // The buttons are under the frame, outside it; with none, the frame
        // is the table as it was.
        match buttons {
            Some(buttons) => div().flex().flex_col().gap_1().w_full().min_w_0().child(frame).child(buttons).into_any_element(),
            None => frame.into_any_element(),
        }
    }

    /// A selectable text numbered `n` in the walk, with what every text
    /// takes from its owner: its selected range, its press, its place in
    /// the owner's frame and its name.
    fn selectable(&self, n: usize, text: SharedString) -> SelectableText {
        let selected = self.selected.iter().find(|(at, _)| *at == n).map(|(_, range)| range.clone());
        let text = SelectableText::new(("response-text", n), n, text)
            .selected(selected)
            .on_press_shared(self.on_select_press.clone())
            .hit_target(self.text_targets.as_ref().map(|name| name(n)));
        match &self.frame {
            Some(frame) => frame(text, n),
            None => text,
        }
    }

    /// One text: styled runs, selectable, and links and citations when it
    /// has any.
    fn inline(&mut self, inline: &Inline, bold: bool) -> AnyElement {
        let n = self.number();
        let base = RunBase { font: self.base.clone(), color: self.color, bold, code_family: self.code_family.clone() };
        let firsts = self.part_targets(inline);
        let mut text = self
            .selectable(n, inline.text().clone())
            .runs(text_runs(inline, &base, self.t))
            .first_char_targets(firsts);
        let layout = text.layout().clone();
        let wrapper = div().debug_selector(move || format!("response-text {n}")).w_full().min_w_0().relative();
        let links: Rc<[InlineLink]> = inline.links().into();
        let citations: Rc<[InlineCitation]> = inline.citations().into();
        // Links' ranges, then citations': a press on either asks its owner.
        let on_link = self.on_link.clone().filter(|_| !links.is_empty());
        let on_citation = self.on_citation.clone().filter(|_| !citations.is_empty());
        if on_link.is_some() || on_citation.is_some() {
            let ranges: Rc<[Range<usize>]> = links
                .iter()
                .map(|link| link.range.clone())
                .chain(citations.iter().map(|citation| citation.range.clone()))
                .collect();
            let (links, citations) = (links.clone(), citations.clone());
            text = text.pressable(ranges, self.link_modifiers, move |ix, modifiers, window, cx| {
                match (links.get(ix), ix.checked_sub(links.len()).and_then(|at| citations.get(at))) {
                    (Some(link), _) => {
                        if let Some(on_link) = &on_link {
                            on_link(link, modifiers, window, cx);
                        }
                    }
                    (None, Some(citation)) => {
                        if let Some(on_citation) = &on_citation {
                            on_citation(citation, modifiers, window, cx);
                        }
                    }
                    (None, None) => {}
                }
            });
        }
        // The pointer over a link with a tooltip, or a citation's run, or
        // off them, for the owner's tooltip and card.
        let link_hover = self.on_link_hover.clone().filter(|_| links.iter().any(|link| link.tooltip.is_some()));
        let cite_hover = self.on_citation_hover.clone().filter(|_| !citations.is_empty());
        if link_hover.is_some() || cite_hover.is_some() {
            let (links, citations) = (links.clone(), citations.clone());
            let (link_hover, cite_hover) = (link_hover.clone(), cite_hover.clone());
            text = text.on_hover(move |index, window, cx| {
                if let Some(on_hover) = &link_hover {
                    let found = index.and_then(|index| {
                        links.iter().position(|link| link.tooltip.is_some() && link.range.contains(&index))
                    });
                    on_hover(found.map(|index| LinkKey { text: n, index }), window, cx);
                }
                if let Some(on_hover) = &cite_hover {
                    let found = index.and_then(|index| citations.iter().position(|c| c.range.contains(&index)));
                    on_hover(found.map(|index| CitationKey { text: n, index }), window, cx);
                }
            });
        }
        let tooltip = self.open_link_tooltip.filter(|key| key.text == n).and_then(|key| {
            let link = links.get(key.index)?;
            let label = link.tooltip.clone()?;
            Some(link_tooltip(key, label, link.range.start, layout.clone(), self.scope))
        });
        let Some(on_hover) = cite_hover else {
            return wrapper.child(text).children(tooltip).into_any_element();
        };
        // The open citation's card above its run.
        let open = self.open_citation.filter(|key| key.text == n);
        let card = open.and_then(|key| {
            let citation = citations.get(key.index)?.clone();
            let label: SharedString = inline.text().get(citation.range.clone()).unwrap_or_default().to_string().into();
            Some(citation_card(key, citation, label, layout.clone(), self.t, on_hover.clone()))
        });
        let left = on_hover;
        wrapper
            .id(("response-cited", n))
            .on_hover(move |hovered, window, cx| {
                if !hovered {
                    left(None, window, cx);
                }
            })
            .child(text)
            .children(card)
            .children(tooltip)
            .into_any_element()
    }

    /// The first characters of `inline`'s links and citations under the
    /// owner's names, when it names them; it counts them either way.
    fn part_targets(&mut self, inline: &Inline) -> Vec<(Range<usize>, SharedString)> {
        let (links, cites) = (self.links, self.cites);
        self.links += inline.links().len();
        self.cites += inline.citations().len();
        let Some(name) = self.name_target.as_ref() else { return Vec::new() };
        let first_char = |range: &Range<usize>| {
            let width = inline.text().get(range.start..).and_then(|rest| rest.chars().next()).map_or(0, char::len_utf8);
            range.start..range.start + width
        };
        let block = self.top;
        let link_names = inline.links().iter().enumerate().map(|(k, link)| {
            (first_char(&link.range), name(ResponseTarget::Link { block, index: links + k }))
        });
        let cite_names = inline.citations().iter().enumerate().map(|(k, citation)| {
            (first_char(&citation.range), name(ResponseTarget::Citation { block, index: cites + k }))
        });
        link_names.chain(cite_names).collect()
    }
}

/// The open link's tooltip, drawn above the link's start as a citation's
/// card is, once the text has been laid out; in the scope's set when the
/// response is drawn in one.
fn link_tooltip(key: LinkKey, label: SharedString, start: usize, layout: TextLayout, scope: Option<Tokens>) -> impl IntoElement {
    let tooltip = div()
        .id(ElementId::Name(format!("response-link-tooltip-{}-{}", key.text, key.index).into()))
        .child(Tooltip::new(label).in_scope(scope))
        .into_any_element();
    canvas(
        move |_, window, cx| {
            let Some(run) = layout.position_for_index(start) else { return };
            let mut tooltip = tooltip;
            let size = tooltip.layout_as_root(AvailableSpace::min_size(), window, cx);
            let origin = point(run.x, run.y - size.height - px(4.));
            window.defer_draw(tooltip, origin, 1, None);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A citation's place in a response: the text that holds it, counted in
/// the walk's order (each paragraph, heading and table cell one), and its
/// index among that text's citations. The same blocks give the same keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CitationKey {
    pub text: usize,
    pub index: usize,
}

type OnCitation = Rc<dyn Fn(&InlineCitation, Modifiers, &mut Window, &mut App) + 'static>;
type OnCitationHover = Rc<dyn Fn(Option<CitationKey>, &mut Window, &mut App) + 'static>;

/// The open citation's card (Inline Citation's Hover Card): its title, else
/// its label, `font-medium`; its description muted; its target `xs` muted.
/// Laid out once the text has been, and drawn above the run's start, on
/// top of what follows (`side="top"`, `sideOffset=4`). The pointer over it
/// is over the citation.
fn citation_card(
    key: CitationKey,
    citation: InlineCitation,
    label: SharedString,
    layout: TextLayout,
    t: &Tokens,
    on_hover: OnCitationHover,
) -> impl IntoElement {
    let style = popover_style(t);
    let card = div()
        .id(ElementId::Name(format!("response-citation-card-{}-{}", key.text, key.index).into()))
        .debug_selector(|| "response-citation-card".into())
        // Drawn over the text and what is around it, as a hover card is:
        // the pointer over it is the card's, not what is under it.
        .occlude()
        .w(rems(16.))
        .p_4()
        .flex()
        .flex_col()
        .gap_1()
        .rounded(style.radius)
        .border_1()
        .border_color(style.border)
        .bg(style.background)
        .text_color(style.foreground)
        .shadow_md()
        .on_hover(move |hovered, window, cx| on_hover(hovered.then_some(key), window, cx))
        .child(div().font_weight(FontWeight::MEDIUM).child(citation.title.clone().unwrap_or(label)))
        .children(citation.description.clone().map(|description| {
            div().text_sm().text_color(t.muted_foreground).child(description)
        }))
        .child(div().text_xs().text_color(t.muted_foreground).child(citation.target.clone()))
        .into_any_element();
    let start = citation.range.start;
    canvas(
        move |_, window, cx| {
            let Some(run) = layout.position_for_index(start) else { return };
            let mut card = card;
            let size = card.layout_as_root(AvailableSpace::min_size(), window, cx);
            let origin = point(run.x, run.y - size.height - px(4.));
            window.defer_draw(card, origin, 1, None);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl RenderOnce for Response {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let style = window.text_style();
        let mut draw = Draw {
            t: &t,
            scope: cx.scoped_theme(),
            base: style.font(),
            color: style.color,
            code_family: self.code_font,
            line_height: window.line_height(),
            link_modifiers: self.link_modifiers,
            frame: self.frame,
            selected: self.selected,
            on_select_press: self.on_select_press,
            // Nothing to name while nothing is recorded.
            text_targets: self.text_targets.filter(|_| hit_targets_enabled(cx)),
            on_link_hover: self.on_link_hover,
            open_link_tooltip: self.open_link_tooltip,
            on_link: self.on_link,
            on_copy: self.on_copy_code,
            on_copy_table: self.on_copy_table,
            on_citation: self.on_citation,
            on_citation_hover: self.on_citation_hover,
            open_citation: self.open_citation,
            next: 0,
            // Nothing to name while nothing is recorded.
            name_target: self.hit_targets.filter(|_| hit_targets_enabled(cx)),
            top: 0,
            codes: 0,
            tables: 0,
            links: 0,
            cites: 0,
            code_highlights: self.code_highlights,
            drawn_codes: 0,
        };
        let blocks: Vec<AnyElement> = self
            .blocks
            .iter()
            .enumerate()
            .map(|(top, block)| {
                (draw.top, draw.codes, draw.tables, draw.links, draw.cites) = (top, 0, 0, 0, 0);
                draw.block(block)
            })
            .collect();
        div().id(self.id).flex().flex_col().gap_3().w_full().min_w_0().children(blocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> RunStyle {
        RunStyle::default()
    }

    fn strong() -> RunStyle {
        RunStyle { strong: true, ..RunStyle::default() }
    }

    fn link(range: Range<usize>) -> InlineLink {
        InlineLink { range, target: "https://example.com".into(), tooltip: None }
    }

    #[test]
    fn a_valid_inline_keeps_its_parts() {
        let inline = Inline::new(
            "see the docs",
            vec![(4, plain()), (3, strong()), (5, plain())],
            vec![link(8..12)],
        )
        .expect("valid");
        assert_eq!(inline.text().as_ref(), "see the docs");
        assert_eq!(inline.runs(), &[(4, plain()), (3, strong()), (5, plain())]);
        assert_eq!(inline.links(), &[link(8..12)]);
    }

    #[test]
    fn links_are_kept_in_order_of_their_starts() {
        let inline = Inline::new("ab cd", vec![(5, plain())], vec![link(3..5), link(0..2)]).expect("valid");
        assert_eq!(inline.links(), &[link(0..2), link(3..5)]);
    }

    #[test]
    fn empty_and_plain_inlines_are_valid() {
        assert_eq!(Inline::new("", Vec::new(), Vec::new()), Ok(Inline::default()));
        assert_eq!(Inline::plain(""), Inline::default());
        let plain_text = Inline::plain("héllo");
        assert_eq!(Inline::new("héllo", vec![(6, plain())], Vec::new()), Ok(plain_text));
    }

    #[test]
    fn runs_must_cover_the_text() {
        assert_eq!(
            Inline::new("hello", vec![(3, plain())], Vec::new()),
            Err(InlineError::RunsDontCoverText { runs: 3, text: 5 })
        );
        assert_eq!(
            Inline::new("hello", vec![(3, plain()), (3, strong())], Vec::new()),
            Err(InlineError::RunsDontCoverText { runs: 6, text: 5 })
        );
        assert_eq!(
            Inline::new("hi", vec![(usize::MAX, plain()), (2, plain())], Vec::new()),
            Err(InlineError::RunsDontCoverText { runs: usize::MAX, text: 2 })
        );
    }

    #[test]
    fn a_run_must_end_on_a_char_boundary() {
        // "é" is two bytes: a run of 2 ends inside it.
        assert_eq!(
            Inline::new("hé", vec![(2, plain()), (1, strong())], Vec::new()),
            Err(InlineError::NotCharBoundary { at: 2 })
        );
    }

    #[test]
    fn a_link_must_lie_on_char_boundaries() {
        assert_eq!(
            Inline::new("hé!", vec![(4, plain())], vec![link(0..2)]),
            Err(InlineError::NotCharBoundary { at: 2 })
        );
        assert_eq!(
            Inline::new("hé!", vec![(4, plain())], vec![link(2..4)]),
            Err(InlineError::NotCharBoundary { at: 2 })
        );
    }

    #[test]
    fn a_link_must_lie_inside_the_text() {
        assert_eq!(
            Inline::new("hello", vec![(5, plain())], vec![link(3..6)]),
            Err(InlineError::LinkOutOfRange { range: 3..6, text: 5 })
        );
        let backwards = Range { start: 4, end: 2 };
        assert_eq!(
            Inline::new("hello", vec![(5, plain())], vec![link(backwards.clone())]),
            Err(InlineError::LinkOutOfRange { range: backwards, text: 5 })
        );
    }

    #[test]
    fn links_must_not_overlap() {
        assert_eq!(
            Inline::new("hello world", vec![(11, plain())], vec![link(6..11), link(0..7)]),
            Err(InlineError::LinksOverlap { first: 0..7, second: 6..11 })
        );
        // Touching is not overlapping.
        assert!(Inline::new("helloworld", vec![(10, plain())], vec![link(0..5), link(5..10)]).is_ok());
    }

    #[test]
    fn errors_read_as_sentences() {
        let error = InlineError::LinksOverlap { first: 0..7, second: 6..11 };
        assert_eq!(error.to_string(), "links 0..7 and 6..11 overlap");
    }

    fn cell(text: &'static str) -> Inline {
        Inline::plain(text)
    }

    #[test]
    fn a_short_row_is_padded_with_empty_cells() {
        let table = Table::new(
            vec![ColumnAlign::Start, ColumnAlign::Center, ColumnAlign::End],
            vec![cell("a"), cell("b"), cell("c")],
            vec![vec![cell("1"), cell("2")]],
        );
        assert_eq!(table.width(), 3);
        assert_eq!(table.rows(), &[vec![cell("1"), cell("2"), Inline::default()]]);
        assert_eq!(table.columns(), &[ColumnAlign::Start, ColumnAlign::Center, ColumnAlign::End]);
    }

    #[test]
    fn cells_past_the_header_are_dropped() {
        let table = Table::new(
            vec![ColumnAlign::End, ColumnAlign::End, ColumnAlign::Center],
            vec![cell("a"), cell("b")],
            vec![vec![cell("1"), cell("2"), cell("3")], vec![cell("4")]],
        );
        assert_eq!(table.head(), &[cell("a"), cell("b")]);
        assert_eq!(table.rows(), &[vec![cell("1"), cell("2")], vec![cell("4"), Inline::default()]]);
        assert_eq!(table.columns(), &[ColumnAlign::End, ColumnAlign::End]);
    }

    #[test]
    fn missing_alignments_are_start() {
        let table = Table::new(Vec::new(), vec![cell("a"), cell("b")], Vec::new());
        assert_eq!(table.columns(), &[ColumnAlign::Start, ColumnAlign::Start]);
    }

    // ---- drawing, pure ---------------------------------------------------------

    fn code() -> RunStyle {
        RunStyle { code: true, ..RunStyle::default() }
    }

    fn span(len: usize, style: RunStyle, link: bool) -> Span {
        Span { len, style, link }
    }

    #[test]
    fn spans_cut_runs_where_links_start_and_end() {
        // "see the docs now": a strong run over "the docs", a link over
        // "docs now" crossing the run's end.
        let inline = Inline::new(
            "see the docs now",
            vec![(4, plain()), (8, strong()), (0, plain()), (4, plain())],
            vec![link(8..16)],
        )
        .expect("valid");
        assert_eq!(
            spans(&inline),
            [span(4, plain(), false), span(4, strong(), false), span(4, strong(), true), span(4, plain(), true)]
        );
        // Two links in one run, apart and touching.
        let inline = Inline::new("abcdef", vec![(6, plain())], vec![link(0..2), link(2..3), link(4..6)]).expect("valid");
        assert_eq!(
            spans(&inline),
            [span(2, plain(), true), span(1, plain(), true), span(1, plain(), false), span(2, plain(), true)]
        );
        // An empty link takes nothing; no runs, no spans.
        let inline = Inline::new("ab", vec![(2, plain())], vec![link(1..1)]).expect("valid");
        assert_eq!(spans(&inline), [span(1, plain(), false), span(1, plain(), false)]);
        assert_eq!(spans(&Inline::default()), []);
    }

    fn tokens() -> Tokens {
        Tokens::neutral_light()
    }

    fn base(bold: bool) -> RunBase {
        RunBase { font: gpui::font("Sans"), color: gpui::red(), bold, code_family: Some("Mono".into()) }
    }

    /// Inline Citation: a citation follows the text after a space, as a
    /// run of its own over its label; a lone one has no space.
    #[test]
    fn a_citation_follows_the_text_as_its_own_run() {
        let cited = Inline::plain("Routes stream.").cite("nextjs.org", "https://nextjs.org/docs".into(), None, None);
        assert_eq!(cited.text().as_ref(), "Routes stream. nextjs.org");
        let chip = RunStyle { citation: true, ..RunStyle::default() };
        assert_eq!(cited.runs(), [(15, RunStyle::default()), (10, chip)]);
        assert_eq!(cited.citations()[0].range, 15..25);
        let lone = Inline::default().cite("a.b", "https://a.b".into(), Some("A".into()), None);
        assert_eq!((lone.text().as_ref(), lone.citations()[0].range.clone()), ("a.b", 0..3));
    }

    #[test]
    fn runs_take_each_style() {
        let t = tokens();
        let emphasis = RunStyle { emphasis: true, ..RunStyle::default() };
        let strike = RunStyle { strike: true, ..RunStyle::default() };
        let muted = RunStyle { muted: true, ..RunStyle::default() };
        let inline = Inline::new(
            "abcdef",
            vec![(1, plain()), (1, strong()), (1, emphasis), (1, strike), (1, code()), (1, muted)],
            Vec::new(),
        )
        .expect("valid");
        let runs = text_runs(&inline, &base(false), &t);
        assert_eq!(runs.iter().map(|run| run.len).collect::<Vec<_>>(), [1; 6]);
        let [plain_run, strong_run, emphasis_run, strike_run, code_run, muted_run] = runs.as_slice() else {
            panic!("six runs");
        };
        assert_eq!((plain_run.font.weight, plain_run.color, plain_run.background_color), (FontWeight::NORMAL, gpui::red(), None));
        assert_eq!(strong_run.font.weight, FontWeight::BOLD);
        assert_eq!(emphasis_run.font.style, FontStyle::Italic);
        assert!(strike_run.strikethrough.is_some() && plain_run.strikethrough.is_none());
        assert_eq!(
            (code_run.font.family.as_ref(), code_run.color, code_run.background_color),
            ("Mono", t.foreground, Some(t.muted))
        );
        assert_eq!(plain_run.font.family.as_ref(), "Sans");
        assert_eq!(muted_run.color, t.muted_foreground);
        assert!(runs.iter().all(|run| run.underline.is_none()));
    }

    #[test]
    fn links_are_the_link_colour_underlined_and_bold_text_bold_throughout() {
        let t = tokens();
        let inline = Inline::new("a link", vec![(6, plain())], vec![link(2..6)]).expect("valid");
        let runs = text_runs(&inline, &base(true), &t);
        assert_eq!(runs.len(), 2);
        assert_eq!((runs[0].color, runs[0].underline), (gpui::red(), None));
        assert_eq!(runs[1].color, t.link);
        assert_eq!(runs[1].underline.and_then(|underline| underline.color), Some(t.link));
        assert!(runs.iter().all(|run| run.font.weight == FontWeight::BOLD));
        // Without a code family, code keeps the family around it.
        let inline = Inline::new("x", vec![(1, code())], Vec::new()).expect("valid");
        let runs = text_runs(&inline, &RunBase { code_family: None, ..base(false) }, &t);
        assert_eq!(runs[0].font.family.as_ref(), "Sans");
    }

    #[test]
    fn markers_are_a_bullet_or_the_number_from_the_start() {
        let numbered = ListKind::Numbered { start: 3 };
        let marker = |kind, index, task| list_marker(kind, index, task).map(|m| m.to_string());
        assert_eq!(marker(ListKind::Bullet, 0, None).as_deref(), Some("•"));
        assert_eq!(marker(ListKind::Bullet, 0, Some(Task::Open)), None);
        assert_eq!(marker(numbered, 0, None).as_deref(), Some("3."));
        assert_eq!(marker(numbered, 1, Some(Task::Done)).as_deref(), Some("4."));
        assert_eq!(marker(ListKind::Numbered { start: u64::MAX }, 2, None), Some(format!("{}.", u64::MAX)));
    }

    #[test]
    fn link_modifiers_are_held_when_each_is() {
        let ctrl = Modifiers::control();
        assert!(holds_modifiers(&ctrl, &ctrl));
        assert!(holds_modifiers(&Modifiers { shift: true, ..ctrl }, &ctrl));
        assert!(!holds_modifiers(&Modifiers::none(), &ctrl));
        assert!(!holds_modifiers(&Modifiers::alt(), &ctrl));
        // None wanted: always held.
        assert!(holds_modifiers(&Modifiers::none(), &Modifiers::none()));
        assert!(holds_modifiers(&ctrl, &Modifiers::none()));
    }

    #[test]
    fn a_tooltip_is_the_covering_links() {
        let links = [
            InlineLink { range: 0..4, target: "https://a".into(), tooltip: Some("https://a".into()) },
            InlineLink { range: 5..9, target: "https://b".into(), tooltip: None },
        ];
        assert_eq!(tooltip_at(&links, 0).map(|t| t.as_ref()), Some("https://a"));
        assert_eq!(tooltip_at(&links, 3).map(|t| t.as_ref()), Some("https://a"));
        assert_eq!(tooltip_at(&links, 4), None);
        assert_eq!(tooltip_at(&links, 6), None);
    }

    // ---- the texts, for selecting and copying -------------------------------------

    fn para(text: &'static str) -> RichBlock {
        RichBlock::Paragraph(Inline::plain(text))
    }

    fn item(task: Option<Task>, blocks: Vec<RichBlock>) -> ListItem {
        ListItem { task, blocks }
    }

    fn shown(leaves: &[TextLeaf]) -> Vec<(usize, &str)> {
        leaves.iter().map(|leaf| (leaf.index, leaf.text.as_ref())).collect()
    }

    /// Every text of `leaves` whole, in order.
    fn copy_all(leaves: &[TextLeaf]) -> String {
        let ranges: Vec<(usize, Range<usize>)> = leaves.iter().map(|leaf| (leaf.index, 0..leaf.text.len())).collect();
        leaf_copy_text(leaves, &ranges)
    }

    /// A copy puts each chip's label where its character is, whole or in
    /// part, counting the chips before a slice's start.
    #[test]
    fn a_copy_gives_each_chip_as_its_label() {
        let text = format!("look {TOKEN_CHAR} and {TOKEN_CHAR}!");
        let leaf = TextLeaf {
            index: 0,
            text: text.clone().into(),
            kind: LeafKind::Paragraph,
            item: None,
            quote: 0,
            chips: vec!["pasted text · 21 KiB".into(), "a.rs".into()],
        };
        let leaves = [leaf];
        assert_eq!(copy_all(&leaves), "look pasted text · 21 KiB and a.rs!");
        let second = text.find(TOKEN_CHAR).unwrap() + TOKEN_CHAR.len_utf8() + 5;
        assert_eq!(leaf_copy_text(&leaves, &[(0, second..text.len())]), "a.rs!", "the second chip is the second label");
        assert_eq!(leaf_copy_text(&leaves, &[(0, 0..4)]), "look");
    }

    #[test]
    fn a_paragraph_and_a_heading_are_texts_a_rule_isnt() {
        let blocks = [
            RichBlock::Heading { level: HeadingLevel::H2, text: Inline::plain("Title") },
            RichBlock::Rule,
            para("Body text"),
        ];
        let leaves = text_leaves(&blocks);
        assert_eq!(shown(&leaves), [(0, "Title"), (1, "Body text")]);
        assert_eq!((&leaves[0].kind, &leaves[1].kind), (&LeafKind::Heading, &LeafKind::Paragraph));
        assert_eq!(copy_all(&leaves), "Title\n\nBody text");
        // Part of one text: its slice alone.
        assert_eq!(leaf_copy_text(&leaves, &[(1, 5..9)]), "text");
        // An empty range copies nothing; an index past the texts is skipped.
        assert_eq!(leaf_copy_text(&leaves, &[(1, 3..3), (9, 0..1)]), "");
    }

    /// The spec's "A list keeps its markers", nested: a line break between
    /// items, each item's marker before it, a nested list's too.
    #[test]
    fn a_nested_list_copies_its_markers_and_line_breaks() {
        let nested = RichBlock::List { kind: ListKind::Bullet, items: vec![item(None, vec![para("inner")])] };
        let blocks = [
            RichBlock::List {
                kind: ListKind::Numbered { start: 3 },
                items: vec![item(None, vec![para("three")]), item(None, vec![para("four"), nested])],
            },
            para("after"),
        ];
        let leaves = text_leaves(&blocks);
        assert_eq!(shown(&leaves), [(0, "three"), (1, "four"), (2, "inner"), (3, "after")]);
        let place = |at: usize| leaves[at].item.clone().map(|item| (item.list, item.depth, item.marker.map(|m| m.to_string())));
        assert_eq!(place(0), Some((0, 0, Some("3.".into()))));
        assert_eq!(place(2), Some((0, 1, Some("•".into()))));
        assert_eq!(place(3), None);
        assert_eq!(copy_all(&leaves), "3. three\n4. four\n• inner\n\nafter");
        let bullets = [RichBlock::List {
            kind: ListKind::Bullet,
            items: vec![item(None, vec![para("one")]), item(None, vec![para("two")])],
        }];
        assert_eq!(copy_all(&text_leaves(&bullets)), "• one\n• two");
    }

    #[test]
    fn a_task_list_copies_its_marks() {
        let blocks = [
            RichBlock::List {
                kind: ListKind::Bullet,
                items: vec![item(Some(Task::Open), vec![para("todo")]), item(Some(Task::Done), vec![para("done")])],
            },
            RichBlock::List { kind: ListKind::Numbered { start: 1 }, items: vec![item(Some(Task::Done), vec![para("n")])] },
        ];
        let leaves = text_leaves(&blocks);
        assert_eq!(leaves[2].item.as_ref().map(|item| item.list), Some(1), "a second list is its own");
        assert_eq!(copy_all(&leaves), "[ ] todo\n[x] done\n\n1. [x] n");
    }

    /// A range that starts inside an item's text leaves its marker out; the
    /// next item, covered from its start, keeps its own.
    #[test]
    fn a_range_starting_mid_item_has_no_marker() {
        let blocks = [RichBlock::List {
            kind: ListKind::Bullet,
            items: vec![item(None, vec![para("first")]), item(None, vec![para("second")])],
        }];
        let leaves = text_leaves(&blocks);
        assert_eq!(leaf_copy_text(&leaves, &[(0, 2..5), (1, 0..3)]), "rst\n• sec");
    }

    #[test]
    fn a_quote_is_counted_and_copied_as_blocks() {
        let blocks = [RichBlock::Quote(vec![para("said"), para("more")]), para("plain")];
        let leaves = text_leaves(&blocks);
        assert_eq!(leaves.iter().map(|leaf| leaf.quote).collect::<Vec<_>>(), [1, 1, 0]);
        assert_eq!(copy_all(&leaves), "said\n\nmore\n\nplain");
    }

    /// The spec's "A table row": a tab between cells, a line break between
    /// rows, the head counted as row 0.
    #[test]
    fn a_table_copies_tabs_between_cells_and_line_breaks_between_rows() {
        let table = Table::new(
            vec![ColumnAlign::Start, ColumnAlign::End],
            vec![cell("name"), cell("value")],
            vec![vec![cell("a"), cell("b")], vec![cell("c"), cell("d")]],
        );
        let leaves = text_leaves(&[RichBlock::Table(table), para("end")]);
        assert_eq!(shown(&leaves), [(0, "name"), (1, "value"), (2, "a"), (3, "b"), (4, "c"), (5, "d"), (6, "end")]);
        assert_eq!(leaves[3].kind, LeafKind::Cell { table: 0, row: 1, column: 1 });
        assert_eq!(copy_all(&leaves), "name\tvalue\na\tb\nc\td\n\nend");
        assert_eq!(leaf_copy_text(&leaves, &[(2, 0..1), (3, 0..1)]), "a\tb");
    }

    /// A continued table's piece draws no head: its texts are its body
    /// rows, numbered from 1 as drawn.
    #[test]
    fn a_continued_table_piece_has_no_head_texts() {
        let table = two_columns(&[("x", "1"), ("y", "2")]).with_piece(Piece::Middle);
        let leaves = text_leaves(&[RichBlock::Table(table)]);
        assert_eq!(shown(&leaves), [(0, "x"), (1, "1"), (2, "y"), (3, "2")]);
        assert_eq!(leaves[0].kind, LeafKind::Cell { table: 0, row: 1, column: 0 });
        assert_eq!(copy_all(&leaves), "x\t1\ny\t2");
    }

    /// The spec's "A paragraph and a code block": the code as it is, its
    /// line break back when the range reaches its end, and no extra blank
    /// line after it.
    #[test]
    fn a_code_block_copies_as_it_is() {
        let blocks = [
            para("Run:"),
            RichBlock::Code(Code::new(Some("sh".into()), "cargo test\n".into())),
            para("then"),
        ];
        let leaves = text_leaves(&blocks);
        assert_eq!(shown(&leaves), [(0, "Run:"), (1, "cargo test"), (2, "then")]);
        assert_eq!(leaves[1].kind, LeafKind::Code { ends_in_break: true });
        assert_eq!(leaf_copy_text(&leaves, &[(0, 0..4), (1, 0..10)]), "Run:\n\ncargo test\n");
        assert_eq!(copy_all(&leaves), "Run:\n\ncargo test\n\nthen");
        // Short of its end: no line break.
        assert_eq!(leaf_copy_text(&leaves, &[(1, 0..5)]), "cargo");
    }

    fn fenced(text: &str) -> RichBlock {
        RichBlock::Code(Code::new(None, text.to_string()))
    }

    /// The spec's "Two code blocks": document order, a list's items in
    /// order and a quote entered, tables, paragraphs and headings none.
    #[test]
    fn code_blocks_come_in_document_order_into_lists_and_quotes() {
        let blocks = [
            para("intro"),
            fenced("one\n"),
            RichBlock::List {
                kind: ListKind::Bullet,
                items: vec![
                    item(None, vec![para("a"), fenced("two\n")]),
                    item(None, vec![RichBlock::Quote(vec![fenced("three\n"), para("q")])]),
                ],
            },
            RichBlock::Table(two_columns(&[("x", "1")])),
            fenced("four\n"),
        ];
        let shown: Vec<&str> = code_blocks(&blocks).iter().map(|code| code.shown().as_ref()).collect();
        assert_eq!(shown, ["one", "two", "three", "four"]);
        assert!(code_blocks(&[para("none")]).is_empty());
    }

    // ---- drawing, in a window ----------------------------------------------------

    use std::cell::RefCell;
    use std::time::Duration;

    use gpui::{Bounds, Context, MouseButton, Render, TestAppContext, VisualTestContext, point};

    use crate::test_support;

    fn paragraph(inline: Inline) -> Arc<RichBlock> {
        Arc::new(RichBlock::Paragraph(inline))
    }

    /// What a host's response told it, as `target modifiers`.
    type Log = Rc<RefCell<Vec<(SharedString, Modifiers)>>>;

    struct Host {
        blocks: Vec<Arc<RichBlock>>,
        log: Log,
        /// A theme scope the response is drawn in.
        scope: Option<Tokens>,
        /// The link the pointer is over, whose tooltip it opens at once.
        tooltip: Option<LinkKey>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let log = self.log.clone();
            let host = cx.entity().downgrade();
            let response = div().w(px(400.)).child(
                Response::new("response", self.blocks.iter().cloned())
                    .code_font("Mono")
                    .link_modifiers(Modifiers::control())
                    .on_link(move |link, modifiers, _, _| log.borrow_mut().push((link.target.clone(), modifiers)))
                    .on_link_hover(move |key, _, cx| {
                        host.update(cx, |this, cx| {
                            this.tooltip = key;
                            cx.notify();
                        })
                        .ok();
                    })
                    .open_link_tooltip(self.tooltip),
            );
            match self.scope {
                Some(tokens) => crate::ThemeScope::new(tokens, response).into_any_element(),
                None => response.into_any_element(),
            }
        }
    }

    fn open(blocks: Vec<Arc<RichBlock>>) -> (Log, &'static mut VisualTestContext) {
        open_in(blocks, None)
    }

    fn open_in(blocks: Vec<Arc<RichBlock>>, scope: Option<Tokens>) -> (Log, &'static mut VisualTestContext) {
        let app: &'static mut TestAppContext = Box::leak(Box::new(test_support::app()));
        let log: Log = Rc::default();
        let held = log.clone();
        let (_, cx) = app.add_window_view(move |_, _| Host { blocks, log: held, scope, tooltip: None });
        cx.run_until_parked();
        (log, cx)
    }

    /// The middle of the character at byte `at` of the one-line text drawn
    /// as `selector`. gpui's test text system draws every character 0.6 of
    /// the font size wide.
    fn over(cx: &mut VisualTestContext, selector: &'static str, text: &str, at: usize) -> gpui::Point<Pixels> {
        let bounds = cx.debug_bounds(selector).expect("drawn");
        let advance = cx.update(|window, _| window.text_style().font_size.to_pixels(window.rem_size())) * 0.6;
        let chars = text[..at].chars().count() as f32;
        point(bounds.left() + advance * (chars + 0.5), bounds.top() + px(4.))
    }

    /// The spec's "Styled runs": plain, strong and code runs stay on one
    /// line, as tall as a plain line.
    #[test]
    fn styled_runs_stay_on_one_line() {
        let styled = Inline::new("plain bold code", vec![(6, plain()), (5, strong()), (4, code())], Vec::new())
            .expect("valid");
        let (_, cx) = open(vec![paragraph(styled), paragraph(Inline::plain("x"))]);
        let styled = cx.debug_bounds("response-text 0").expect("drawn");
        let plain_line = cx.debug_bounds("response-text 1").expect("drawn");
        assert_eq!(styled.size.height, plain_line.size.height);
        assert!(styled.top() < plain_line.top());
    }

    /// The spec's "Nested list": a numbered list from 3 numbers its items 3
    /// and 4, and the bulleted list in item 4 sits under it, indented.
    #[test]
    fn a_numbered_list_counts_from_its_start_and_indents_what_it_holds() {
        let nested = RichBlock::List {
            kind: ListKind::Bullet,
            items: vec![ListItem { task: None, blocks: vec![RichBlock::Paragraph(Inline::plain("inner"))] }],
        };
        let list = RichBlock::List {
            kind: ListKind::Numbered { start: 3 },
            items: vec![
                ListItem { task: None, blocks: vec![RichBlock::Paragraph(Inline::plain("three"))] },
                ListItem {
                    task: None,
                    blocks: vec![RichBlock::Paragraph(Inline::plain("four")), nested],
                },
            ],
        };
        let (_, cx) = open(vec![Arc::new(list)]);
        let three = cx.debug_bounds("response-marker 3.").expect("item 3");
        let four = cx.debug_bounds("response-marker 4.").expect("item 4");
        let bullet = cx.debug_bounds("response-marker •").expect("the nested bullet");
        assert!(three.top() < four.top(), "{three:?} {four:?}");
        assert!(bullet.top() > four.top(), "the nested list isn't under item 4: {bullet:?} {four:?}");
        assert!(bullet.left() > four.left(), "the nested list isn't indented: {bullet:?} {four:?}");
        assert!(cx.debug_bounds("response-marker 1.").is_none());
    }

    fn linked() -> Arc<RichBlock> {
        // "go to docs or home": "docs" links with a tooltip, "home" without.
        let inline = Inline::new(
            "go to docs or home",
            vec![(18, plain())],
            vec![
                InlineLink { range: 6..10, target: "https://docs".into(), tooltip: Some("https://docs".into()) },
                InlineLink { range: 14..18, target: "https://home".into(), tooltip: None },
            ],
        )
        .expect("valid");
        paragraph(inline)
    }

    const LINKED: &str = "go to docs or home";

    /// A response naming its parts `KIND:B.K`, telling its log of presses
    /// on links and citations.
    struct Named {
        blocks: Vec<Arc<RichBlock>>,
        log: Log,
    }

    impl Render for Named {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::primitives::hit_targets::clear_hit_targets(window, cx);
            let (links, cites) = (self.log.clone(), self.log.clone());
            div().w(px(400.)).child(
                Response::new("response", self.blocks.iter().cloned())
                    .link_modifiers(Modifiers::control())
                    .on_link(move |link, modifiers, _, _| links.borrow_mut().push((link.target.clone(), modifiers)))
                    .on_citation(move |citation, modifiers, _, _| cites.borrow_mut().push((citation.target.clone(), modifiers)))
                    .hit_targets(|target| match target {
                        ResponseTarget::CopyCode { block, index } => format!("copy-code:{block}.{index}").into(),
                        ResponseTarget::CopyTable { block, index, format } => format!("copy-table:{block}.{index}.{format:?}").into(),
                        ResponseTarget::Link { block, index } => format!("link:{block}.{index}").into(),
                        ResponseTarget::Citation { block, index } => format!("citation:{block}.{index}").into(),
                    }),
            )
        }
    }

    /// The spec's "A link in a response": the copy buttons, links and
    /// citations are recorded under the owner's names, counted per
    /// top-level block in document order, nested ones included; a link's
    /// recorded centre lies over its first character, and a ctrl press
    /// there (or on a citation's) reaches the owner's handler for it.
    #[test]
    fn a_response_names_its_copy_buttons_links_and_citations() {
        let app: &'static mut TestAppContext = Box::leak(Box::new(test_support::app()));
        app.update(crate::primitives::hit_targets::enable_hit_targets);
        let log: Log = Rc::default();
        let held = log.clone();
        let code = || Arc::new(RichBlock::Code(Code::new(None, "x\n".into())));
        let cited = paragraph(Inline::plain("See").cite("ref", "https://ref".into(), None, None));
        let quote = Arc::new(RichBlock::Quote(vec![(*code()).clone(), (*linked()).clone()]));
        let blocks = vec![linked(), code(), quote, cited];
        let (_, cx) = app.add_window_view(move |_, _| Named { blocks, log: held });
        cx.run_until_parked();
        let records = cx.update(|window, cx| crate::primitives::hit_targets::hit_targets(window, cx));
        let mut names: Vec<&str> = records.iter().map(|r| r.name.as_ref()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["citation:3.0", "copy-code:1.0", "copy-code:2.0", "link:0.0", "link:0.1", "link:2.0", "link:2.1"]
        );
        assert!(records.iter().all(|r| !r.hidden), "{records:?}");
        let at = |name: &str| records.iter().find(|r| r.name.as_ref() == name).expect("recorded").bounds.center();
        // `docs` starts at byte 6, `home` at 14: the middle of each first
        // character.
        let (docs, home) = (at("link:0.0"), at("link:0.1"));
        for (centre, start) in [(docs, 6), (home, 14)] {
            let first = over(cx, "response-text 0", LINKED, start);
            assert!((centre.x - first.x).abs() < px(0.5), "{centre:?} {first:?}");
            let text = cx.debug_bounds("response-text 0").expect("drawn");
            assert!(text.contains(&centre), "{centre:?} {text:?}");
        }
        cx.simulate_click(home, Modifiers::control());
        cx.run_until_parked();
        cx.simulate_click(docs, Modifiers::control());
        cx.run_until_parked();
        cx.simulate_click(at("citation:3.0"), Modifiers::control());
        cx.run_until_parked();
        let targets: Vec<SharedString> = log.borrow().iter().map(|(target, _)| target.clone()).collect();
        assert_eq!(targets, ["https://home", "https://docs", "https://ref"]);
    }

    /// The spec's "Unnamed parts": a response its owner doesn't name
    /// records nothing, recording on.
    #[test]
    fn an_unnamed_response_records_nothing() {
        let app: &'static mut TestAppContext = Box::leak(Box::new(test_support::app()));
        app.update(crate::primitives::hit_targets::enable_hit_targets);
        let code = Arc::new(RichBlock::Code(Code::new(None, "x\n".into())));
        let blocks = vec![linked(), code];
        let (_, cx) = app.add_window_view(move |_, _| Host { blocks, log: Rc::default(), scope: None, tooltip: None });
        cx.run_until_parked();
        let records = cx.update(|window, cx| crate::primitives::hit_targets::hit_targets(window, cx));
        assert!(records.is_empty(), "{records:?}");
    }

    /// The spec's "Press on a link": a press and release on it with ctrl
    /// held tells the owner which link, with ctrl; a plain one tells it too,
    /// without.
    #[test]
    fn a_press_and_release_on_a_link_reports_it_with_the_modifiers() {
        let (log, cx) = open(vec![linked()]);
        let docs = over(cx, "response-text 0", LINKED, 7);
        cx.simulate_click(docs, Modifiers::control());
        cx.run_until_parked();
        assert_eq!(log.borrow().as_slice(), &[(SharedString::from("https://docs"), Modifiers::control())]);
        let home = over(cx, "response-text 0", LINKED, 15);
        cx.simulate_click(home, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(log.borrow().len(), 2);
        assert_eq!(log.borrow()[1], (SharedString::from("https://home"), Modifiers::none()));
    }

    /// The spec's "Release elsewhere": a press on a link released off it
    /// (on plain text, or on the other link) reports nothing.
    #[test]
    fn a_release_off_the_link_reports_nothing() {
        let (log, cx) = open(vec![linked()]);
        let docs = over(cx, "response-text 0", LINKED, 7);
        for elsewhere in [over(cx, "response-text 0", LINKED, 1), over(cx, "response-text 0", LINKED, 15)] {
            cx.simulate_mouse_down(docs, MouseButton::Left, Modifiers::control());
            cx.run_until_parked();
            cx.simulate_mouse_move(elsewhere, MouseButton::Left, Modifiers::control());
            cx.simulate_mouse_up(elsewhere, MouseButton::Left, Modifiers::control());
            cx.run_until_parked();
        }
        assert_eq!(log.borrow().as_slice(), &[]);
    }

    /// Whether a tooltip shows once the pointer has rested at `at`.
    fn tooltip_shown_at(cx: &mut VisualTestContext, at: gpui::Point<Pixels>) -> bool {
        cx.simulate_mouse_move(point(px(390.), px(300.)), None, Modifiers::none());
        cx.run_until_parked();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        cx.executor().advance_clock(Duration::from_millis(800));
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.debug_bounds("tooltip").is_some()
    }

    /// A selectable response: its owner takes presses on its texts and
    /// names them `text:N` and records them in its frame.
    struct Selecting {
        blocks: Vec<Arc<RichBlock>>,
        log: Log,
        presses: Rc<RefCell<Vec<TextPress>>>,
        frame: SelectionFrame<usize>,
    }

    impl Render for Selecting {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::primitives::hit_targets::clear_hit_targets(window, cx);
            self.frame.clear();
            let (log, presses) = (self.log.clone(), self.presses.clone());
            div().w(px(400.)).child(
                Response::new("response", self.blocks.iter().cloned())
                    .link_modifiers(Modifiers::control())
                    .on_link(move |link, modifiers, _, _| log.borrow_mut().push((link.target.clone(), modifiers)))
                    .selectable(&self.frame, |n| n)
                    .on_select_press(move |press, _, _| presses.borrow_mut().push(*press))
                    .text_targets(|n| format!("text:{n}").into()),
            )
        }
    }

    fn selecting(blocks: Vec<Arc<RichBlock>>) -> (gpui::Entity<Selecting>, &'static mut VisualTestContext) {
        let app: &'static mut TestAppContext = Box::leak(Box::new(test_support::app()));
        app.update(crate::primitives::hit_targets::enable_hit_targets);
        let (host, cx) = app.add_window_view(move |_, _| Selecting {
            blocks,
            log: Rc::default(),
            presses: Rc::default(),
            frame: SelectionFrame::new(),
        });
        cx.run_until_parked();
        (host, cx)
    }

    /// The spec's "A drag over a link" and "A link pressed with its
    /// modifiers": in a selectable response a plain press on a link is a
    /// press on the text, and opens nothing; with ctrl it is the link's,
    /// and no press on the text.
    #[test]
    fn a_plain_press_on_a_link_selects_and_a_ctrl_press_acts() {
        let (host, cx) = selecting(vec![linked()]);
        let docs = over(cx, "response-text 0", LINKED, 7);
        cx.simulate_click(docs, Modifiers::none());
        cx.run_until_parked();
        let (links, presses) = host.read_with(cx, |host, _| (host.log.borrow().clone(), host.presses.borrow().clone()));
        assert!(links.is_empty(), "{links:?}");
        assert_eq!(presses, [TextPress { text: 0, offset: 7, clicks: 1, shift: false }]);
        cx.simulate_click(docs, Modifiers::control());
        cx.run_until_parked();
        let (links, presses) = host.read_with(cx, |host, _| (host.log.borrow().clone(), host.presses.borrow().clone()));
        assert_eq!(links, [(SharedString::from("https://docs"), Modifiers::control())]);
        assert_eq!(presses.len(), 1, "a ctrl press on a link is no press on the text");
    }

    /// Decision 2: each text the response draws is the one `text_leaves`
    /// names at that index, recorded over its bounds, code blocks and
    /// table cells included.
    #[test]
    fn each_recorded_text_is_the_one_text_leaves_names() {
        let table = Table::new(vec![ColumnAlign::Start], vec![cell("head")], vec![vec![cell("body")]]);
        let blocks: Vec<Arc<RichBlock>> = vec![
            Arc::new(RichBlock::Heading { level: HeadingLevel::H1, text: Inline::plain("Title") }),
            Arc::new(RichBlock::List {
                kind: ListKind::Bullet,
                items: vec![ListItem { task: None, blocks: vec![RichBlock::Paragraph(Inline::plain("an item"))] }],
            }),
            Arc::new(RichBlock::Code(Code::new(None, "let x = 1;\n".into()))),
            Arc::new(RichBlock::Quote(vec![RichBlock::Paragraph(Inline::plain("quoted words"))])),
            Arc::new(RichBlock::Table(table)),
        ];
        let leaves = text_leaves(blocks.iter().map(|block| block.as_ref()));
        let (host, cx) = selecting(blocks);
        let frame = host.read_with(cx, |host, _| host.frame.clone());
        let records = cx.update(|window, cx| crate::primitives::hit_targets::hit_targets(window, cx));
        let drawn: Vec<usize> = frame.texts().iter().map(|(key, _)| *key).collect();
        assert_eq!(drawn, leaves.iter().map(|leaf| leaf.index).collect::<Vec<_>>());
        for leaf in &leaves {
            assert_eq!(frame.len_of(&leaf.index), Some(leaf.text.len()), "{leaf:?}");
            let name = format!("text:{}", leaf.index);
            let record = records.iter().find(|record| record.name.as_ref() == name).unwrap_or_else(|| panic!("no {name}"));
            let (_, bounds) = frame.texts().into_iter().find(|(key, _)| *key == leaf.index).expect("in the frame");
            assert_eq!(record.bounds, bounds, "{name}");
            assert_eq!(frame.hit(record.bounds.center(), |_| true).map(|(key, _)| key), Some(leaf.index), "{name}");
        }
    }

    /// The spec's "A link's tooltip": a link with a tooltip reports the
    /// pointer to the owner, and shows the tooltip while the owner names it
    /// open; one without reports nothing and shows none.
    #[test]
    fn only_a_link_with_a_tooltip_shows_one() {
        let (_, cx) = open(vec![linked()]);
        let home = over(cx, "response-text 0", LINKED, 15);
        let docs = over(cx, "response-text 0", LINKED, 7);
        assert!(!tooltip_shown_at(cx, home), "a link without a tooltip showed one");
        assert!(tooltip_shown_at(cx, docs), "the link's tooltip didn't show");
        let window = cx.update(|_, cx| cx.window_theme());
        assert!(cx.debug_bounds(test_support::tooltip_in(&window)).is_none(), "outside a scope, the window's set");
    }

    /// The spec's "Tooltip inside a scope", for a link: a response drawn
    /// in a theme scope shows its link's tooltip in the scope's set.
    #[test]
    fn a_link_tooltip_inside_a_scope_takes_its_set() {
        let dark = Tokens { background: gpui::red(), ..Tokens::neutral_dark() };
        let (_, cx) = open_in(vec![linked()], Some(dark));
        let docs = over(cx, "response-text 0", LINKED, 7);
        assert!(tooltip_shown_at(cx, docs), "the link's tooltip didn't show");
        assert!(cx.debug_bounds(test_support::tooltip_in(&dark)).is_some(), "the tooltip isn't drawn in the scope's set");
    }

    /// The spec's "Short row": a three-column table whose row has two cells
    /// keeps three equal columns, the third cell empty.
    #[test]
    fn a_short_row_keeps_the_columns_and_an_empty_cell() {
        let table = Table::new(
            vec![ColumnAlign::Start, ColumnAlign::Center, ColumnAlign::End],
            vec![cell("name"), cell("a much longer header"), cell("n")],
            vec![vec![cell("x"), cell("y")]],
        );
        let (_, cx) = open(vec![Arc::new(RichBlock::Table(table))]);
        let cells: Vec<Vec<Bounds<Pixels>>> = (0..2)
            .map(|row| {
                (0..3)
                    .map(|column| {
                        let selector: &'static str = Box::leak(format!("response-cell {row},{column}").into_boxed_str());
                        cx.debug_bounds(selector).unwrap_or_else(|| panic!("no cell {row},{column}"))
                    })
                    .collect()
            })
            .collect();
        let widths: Vec<Pixels> = cells[0].iter().map(|bounds| bounds.size.width).collect();
        assert!(widths.iter().all(|width| (*width - widths[0]).abs() <= px(0.5)), "{widths:?}");
        for (head, body) in cells[0].iter().zip(&cells[1]) {
            assert_eq!(body.left(), head.left());
            assert!(body.top() >= head.bottom());
        }
        // The padded cell is there, as tall as its row.
        assert_eq!(cells[1][2].size.height, cells[1][0].size.height);
    }

    // OpenSpec change `agents-markdown-long-blocks`, decision 3: a long
    // table drawn in pieces.

    fn two_columns(rows: &[(&'static str, &'static str)]) -> Table {
        Table::new(
            vec![ColumnAlign::Start, ColumnAlign::End],
            vec![cell("name"), cell("value")],
            rows.iter().map(|(a, b)| vec![cell(a), cell(b)]).collect(),
        )
    }

    #[test]
    fn a_table_is_whole_until_given_a_piece() {
        let table = two_columns(&[("a", "1")]);
        assert_eq!(table.piece(), Piece::Whole);
        let first = table.clone().with_piece(Piece::First);
        assert_eq!(first.piece(), Piece::First);
        assert_eq!((first.head(), first.rows()), (table.head(), table.rows()), "a piece keeps its head and rows");
        assert_ne!(first, table);
    }

    #[test]
    fn a_pieces_edges_and_rules() {
        let edges = |piece: Piece| {
            let PieceEdges { head, top, bottom } = piece.edges();
            (head, top, bottom)
        };
        assert_eq!(edges(Piece::Whole), (true, true, true));
        assert_eq!(edges(Piece::First), (true, true, false));
        assert_eq!(edges(Piece::Middle), (false, false, false));
        assert_eq!(edges(Piece::Last), (false, false, true));
        // Under every body row but the table's last.
        for piece in [Piece::Whole, Piece::Last] {
            assert_eq!((0..3).map(|row| piece.ruled(row, 3)).collect::<Vec<_>>(), [true, true, false], "{piece:?}");
        }
        for piece in [Piece::First, Piece::Middle] {
            assert_eq!((0..3).map(|row| piece.ruled(row, 3)).collect::<Vec<_>>(), [true, true, true], "{piece:?}");
        }
    }

    /// The cell at `row`, `column` of the one table drawn in `cx`, if any.
    fn cell_bounds(cx: &mut VisualTestContext, row: usize, column: usize) -> Option<Bounds<Pixels>> {
        let selector: &'static str = Box::leak(format!("response-cell {row},{column}").into_boxed_str());
        cx.debug_bounds(selector)
    }

    #[test]
    fn a_continued_table_draws_no_header_and_joins_its_frame() {
        let rows = [("a", "1"), ("b", "2")];
        for (piece, head) in [(Piece::Whole, true), (Piece::First, true), (Piece::Middle, false), (Piece::Last, false)] {
            let (_, cx) = open(vec![Arc::new(RichBlock::Table(two_columns(&rows).with_piece(piece)))]);
            assert_eq!(cell_bounds(cx, 0, 0).is_some(), head, "{piece:?}'s head");
            let first = cell_bounds(cx, 1, 0).unwrap_or_else(|| panic!("{piece:?}: no row 1"));
            let second = cell_bounds(cx, 2, 0).unwrap_or_else(|| panic!("{piece:?}: no row 2"));
            assert!(second.top() >= first.bottom(), "{piece:?}: {first:?} {second:?}");
            // The frame's edges are `Piece::edges`, pinned above: borders
            // leave no bounds of their own to read.
        }
    }

    #[test]
    fn pieces_of_one_table_line_up_their_columns() {
        let first = two_columns(&[("a short", "1"), ("b", "a cell much longer than the other ones")]).with_piece(Piece::First);
        let last = two_columns(&[("an even longer first cell than the first piece's", "2")]).with_piece(Piece::Last);
        let (_, first_cx) = open(vec![Arc::new(RichBlock::Table(first))]);
        let first: Vec<Bounds<Pixels>> = (0..2).map(|column| cell_bounds(first_cx, 1, column).expect("drawn")).collect();
        let (_, last_cx) = open(vec![Arc::new(RichBlock::Table(last))]);
        let last: Vec<Bounds<Pixels>> = (0..2).map(|column| cell_bounds(last_cx, 1, column).expect("drawn")).collect();
        for (a, b) in first.iter().zip(&last) {
            assert!((a.left() - b.left()).abs() <= px(0.5), "{a:?} {b:?}");
            assert!((a.size.width - b.size.width).abs() <= px(0.5), "{a:?} {b:?}");
        }
    }

    /// A response holding `Routes stream.` cited `nextjs.org`, whose owner
    /// keeps a [`HoverCardState`] at the test's clock, as the zone does.
    struct Cited {
        card: crate::components::hover_card::HoverCardState,
        over: Option<CitationKey>,
        now: Rc<std::cell::Cell<std::time::Instant>>,
        log: Log,
        /// Beneath the response, to see what the card lets through.
        under: test_support::Reach,
    }

    const ROUTES: &str = "Routes stream. nextjs.org";

    impl Render for Cited {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let inline = Inline::plain("Routes stream.").cite(
                "nextjs.org",
                "https://nextjs.org/docs/app".into(),
                Some("Linking and Navigating".into()),
                Some("How routes link".into()),
            );
            let log = self.log.clone();
            let host = cx.entity().downgrade();
            let open = self.card.at(self.now.get()).open.then_some(self.over).flatten();
            div().relative().w(px(600.)).pt(px(200.)).child(self.under.element().absolute().top_0().left_0().size_full()).child(
                Response::new("response", [paragraph(inline)])
                    .link_modifiers(Modifiers::control())
                    .on_citation(move |citation, modifiers, _, _| log.borrow_mut().push((citation.target.clone(), modifiers)))
                    .on_citation_hover(move |key, _, cx| {
                        host.update(cx, |this, cx| {
                            let now = this.now.get();
                            this.card = this.card.at(now).hover(key.is_some(), now);
                            this.over = key.or(this.over);
                            cx.notify();
                        })
                        .ok();
                    })
                    .open_citation(open),
            )
        }
    }

    fn cited() -> (Log, Rc<std::cell::Cell<std::time::Instant>>, gpui::Entity<Cited>, &'static mut VisualTestContext) {
        let app: &'static mut TestAppContext = Box::leak(Box::new(test_support::app()));
        let log: Log = Rc::default();
        let now = Rc::new(std::cell::Cell::new(std::time::Instant::now()));
        let (held, clock) = (log.clone(), now.clone());
        let (host, cx) = app.add_window_view(move |_, _| Cited {
            card: crate::components::hover_card::HoverCardState::closed(clock.get()),
            over: None,
            now: clock,
            log: held,
            under: test_support::Reach::default(),
        });
        cx.run_until_parked();
        (log, now, host, cx)
    }

    /// The open citation card is drawn over the text and what is behind it:
    /// the pointer over the card, with a press and the wheel, reaches
    /// nothing under it; beside the card it still does.
    #[test]
    fn a_citations_card_takes_the_pointer_from_what_is_under_it() {
        use test_support::Reached;
        let (_, now, host, cx) = cited();
        let chip = over(cx, "response-text 0", ROUTES, 16);
        cx.simulate_mouse_move(chip, None, Modifiers::none());
        cx.run_until_parked();
        now.set(now.get() + crate::components::hover_card::HOVER_OPEN_DELAY);
        cx.update(|_, cx| host.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        let card = cx.debug_bounds("response-citation-card").expect("the card");
        let under = cx.update(|_, cx| host.read(cx).under.clone());
        assert_eq!(under.probe(cx, card.center()), Reached::NONE, "over the card");
        assert_eq!(under.probe(cx, point(px(590.), px(10.))), Reached::ALL, "beside the card");
    }

    /// The spec's "A chip in the sentence" and "The card": the chip follows
    /// the sentence on its line; resting on it the open delay opens a card
    /// above it with the title, the description and the target, which
    /// closes once the pointer has been away the close delay.
    #[test]
    fn a_citations_card_opens_above_it_after_a_rest_and_closes_after_leaving() {
        let (_, now, host, cx) = cited();
        let text = cx.debug_bounds("response-text 0").expect("drawn");
        let one_line = cx.update(|window, _| window.line_height());
        assert!(text.size.height <= one_line + px(0.5), "the chip wraps: {text:?}");
        let chip = over(cx, "response-text 0", ROUTES, 16);
        cx.simulate_mouse_move(chip, None, Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("response-citation-card").is_none(), "opened before the delay");
        now.set(now.get() + crate::components::hover_card::HOVER_OPEN_DELAY);
        cx.update(|_, cx| host.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        let card = cx.debug_bounds("response-citation-card").expect("the card");
        assert!(card.bottom() <= text.top(), "above the chip: {card:?} {text:?}");
        assert!(card.left() > text.left() + px(40.), "at the chip, not the sentence's start: {card:?}");
        // Off the text: closed once the close delay has passed.
        cx.simulate_mouse_move(point(px(590.), px(10.)), None, Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("response-citation-card").is_some(), "closed at once");
        now.set(now.get() + crate::components::hover_card::HOVER_CLOSE_DELAY);
        cx.update(|_, cx| host.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        // gpui keeps a selector's last bounds across frames, so the card's
        // leaving shows in what the owner draws, not in `debug_bounds`.
        let open = cx.update(|_, cx| {
            let host = host.read(cx);
            host.card.at(host.now.get()).open
        });
        assert!(!open, "still open past the close delay");
    }

    /// The spec's "Ctrl-click": a press on the chip asks the owner with its
    /// target and the modifiers; a press on the sentence asks nothing.
    #[test]
    fn a_press_on_a_citation_asks_the_owner() {
        let (log, _, _, cx) = cited();
        let (sentence, chip) = (over(cx, "response-text 0", ROUTES, 2), over(cx, "response-text 0", ROUTES, 18));
        cx.simulate_click(sentence, Modifiers::control());
        cx.run_until_parked();
        assert!(log.borrow().is_empty());
        cx.simulate_click(chip, Modifiers::control());
        cx.run_until_parked();
        assert_eq!(log.borrow().as_slice(), &[(SharedString::from("https://nextjs.org/docs/app"), Modifiers::control())]);
        assert!(cx.update(|window, cx| window.focused(cx).is_none()), "took focus");
    }

    // Table copy buttons (OpenSpec change `agents-table-copy`).

    fn table(piece: Piece) -> RichBlock {
        let cell = |text: &str| Inline::plain(text.to_string());
        let rows = (0..3).map(|n| vec![cell(&format!("r{n}")), cell("x")]).collect();
        RichBlock::Table(
            Table::new(vec![ColumnAlign::Start, ColumnAlign::End], vec![cell("Name"), cell("Size")], rows).with_piece(piece),
        )
    }

    /// A response of `blocks`, `width` wide, naming its table buttons
    /// `table:B.K.Format`, with an owner for table copies or none, and a
    /// focus handle it must leave focused.
    struct Tabled {
        blocks: Vec<Arc<RichBlock>>,
        width: Pixels,
        asked: Option<Rc<RefCell<Vec<TableCopy>>>>,
        elsewhere: gpui::FocusHandle,
    }

    impl Render for Tabled {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::primitives::hit_targets::clear_hit_targets(window, cx);
            let response = Response::new("response", self.blocks.iter().cloned()).hit_targets(|target| match target {
                ResponseTarget::CopyTable { block, index, format } => format!("table:{block}.{index}.{format:?}").into(),
                ResponseTarget::CopyCode { block, index } => format!("copy-code:{block}.{index}").into(),
                ResponseTarget::Link { block, index } => format!("link:{block}.{index}").into(),
                ResponseTarget::Citation { block, index } => format!("citation:{block}.{index}").into(),
            });
            let response = match self.asked.clone() {
                Some(asked) => response.on_copy_table(move |copy, _, _| asked.borrow_mut().push(copy)),
                None => response,
            };
            div()
                .track_focus(&self.elsewhere)
                .w(self.width)
                .child(response)
        }
    }

    type Asked = Rc<RefCell<Vec<TableCopy>>>;

    fn open_tables(
        blocks: Vec<RichBlock>,
        width: Pixels,
        owner: bool,
    ) -> (Asked, gpui::FocusHandle, &'static mut VisualTestContext) {
        let app: &'static mut TestAppContext = Box::leak(Box::new(test_support::app()));
        app.update(crate::primitives::hit_targets::enable_hit_targets);
        let asked: Asked = Rc::default();
        let held = owner.then(|| asked.clone());
        let blocks = blocks.into_iter().map(Arc::new).collect();
        let (host, cx) = app.add_window_view(move |_, cx| Tabled { blocks, width, asked: held, elsewhere: cx.focus_handle() });
        let elsewhere = cx.update(|_, cx| host.read(cx).elsewhere.clone());
        cx.update(|window, cx| window.focus(&elsewhere, cx));
        cx.run_until_parked();
        (asked, elsewhere, cx)
    }

    fn named(cx: &mut VisualTestContext) -> Vec<(String, Bounds<Pixels>)> {
        let records = cx.update(|window, cx| crate::primitives::hit_targets::hit_targets(window, cx));
        let mut named: Vec<_> = records.iter().map(|r| (r.name.to_string(), r.bounds)).collect();
        named.sort_by(|a, b| a.0.cmp(&b.0));
        named
    }

    /// The spec's "Asked of the owner": with two tables, a press on the
    /// second one's `Copy HTML` asks once, for the second, as HTML; one on
    /// the first's `Copy Markdown` asks for the first; focus stays.
    #[test]
    fn a_press_on_a_tables_button_asks_the_owner_for_that_table_and_form() {
        let quote = RichBlock::Quote(vec![RichBlock::Paragraph(Inline::plain("q")), table(Piece::Whole), table(Piece::Whole)]);
        let (asked, elsewhere, cx) = open_tables(vec![table(Piece::Whole), quote], px(400.), true);
        let names: Vec<String> = named(cx).into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            ["table:0.0.Html", "table:0.0.Markdown", "table:1.0.Html", "table:1.0.Markdown", "table:1.1.Html", "table:1.1.Markdown"]
        );
        let at = |cx: &mut VisualTestContext, name: &str| named(cx).into_iter().find(|(n, _)| n == name).expect(name).1.center();
        let second = at(cx, "table:1.1.Html");
        cx.simulate_click(second, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.borrow().as_slice(), &[TableCopy { block: 1, index: 1, format: TableFormat::Html }]);
        let first = at(cx, "table:0.0.Markdown");
        cx.simulate_click(first, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.borrow()[1], TableCopy { block: 0, index: 0, format: TableFormat::Markdown });
        assert_eq!(asked.borrow().len(), 2);
        assert!(cx.update(|window, _| elsewhere.is_focused(window)), "a press moved focus");
    }

    /// The spec's "A table drawn in pieces": only the last has the
    /// buttons, and every table is counted in its index.
    #[test]
    fn only_a_whole_table_or_a_last_piece_has_the_buttons() {
        let blocks = vec![table(Piece::First), table(Piece::Middle), table(Piece::Last)];
        let (_, _, cx) = open_tables(blocks, px(400.), true);
        let names: Vec<String> = named(cx).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["table:2.0.Html", "table:2.0.Markdown"], "on the last piece, which is block 2");
        assert!(cx.debug_bounds("response-table-copy").is_some());
        let (_, _, cx) = open_tables(vec![table(Piece::First), table(Piece::Middle)], px(400.), true);
        assert!(named(cx).is_empty(), "a table still going on below has none yet");
        assert!(cx.debug_bounds("response-table-copy").is_none());
        // Within one block, a piece that has none still takes its place in
        // the count, so the owner's `index` is the table's place in the block.
        let list = RichBlock::List {
            kind: ListKind::Bullet,
            items: vec![
                ListItem { task: None, blocks: vec![table(Piece::Middle)] },
                ListItem { task: None, blocks: vec![table(Piece::Whole)] },
            ],
        };
        let (_, _, cx) = open_tables(vec![list], px(400.), true);
        let names: Vec<String> = named(cx).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["table:0.1.Html", "table:0.1.Markdown"]);
    }

    /// A long table's pieces, one under another as an agent zone lays them
    /// out: the buttons sit once, under the last piece's frame and at the
    /// left edge, and a press asks for the last piece's block.
    #[test]
    fn a_split_tables_buttons_show_once_under_its_last_piece() {
        let blocks = vec![table(Piece::First), table(Piece::Middle), table(Piece::Last)];
        let (asked, _, cx) = open_tables(blocks, px(400.), true);
        let frames = [
            cx.debug_bounds("response-table-frame 0.0").expect("first"),
            cx.debug_bounds("response-table-frame 1.0").expect("middle"),
            cx.debug_bounds("response-table-frame 2.0").expect("last"),
        ];
        let (markdown, html) = (cx.debug_bounds("response-table-copy-markdown").expect("markdown"), cx.debug_bounds("response-table-copy-html").expect("html"));
        assert!(markdown.top() >= frames[2].bottom() && html.top() >= frames[2].bottom(), "under the last frame {frames:?}: {markdown:?}");
        let at = named(cx).into_iter().find(|(name, _)| name == "table:2.0.Markdown").expect("the last piece's").1.center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.borrow().as_slice(), &[TableCopy { block: 2, index: 0, format: TableFormat::Markdown }]);
    }

    /// The spec's "No owner": the tables are drawn as before, with no
    /// buttons below them.
    #[test]
    fn without_an_owner_a_table_has_no_buttons_and_is_unchanged() {
        let (_, _, with) = open_tables(vec![table(Piece::Whole)], px(400.), true);
        let (_, _, without) = open_tables(vec![table(Piece::Whole)], px(400.), false);
        assert!(without.debug_bounds("response-table-copy").is_none());
        assert!(named(without).is_empty());
        let (framed, plain) = (with.debug_bounds("response-table-frame 0.0").expect("drawn"), without.debug_bounds("response-table-frame 0.0").expect("drawn"));
        assert_eq!(framed, plain, "the frame is the same with and without the buttons");
        assert_eq!(
            with.debug_bounds("response-cell 0,0").expect("drawn"),
            without.debug_bounds("response-cell 0,0").expect("drawn"),
            "the head is the frame's first row, with nothing above it"
        );
    }

    /// The spec's "Below the frame": the head is the frame's first row,
    /// with nothing above it, and both buttons lie under the frame, outside
    /// it, side by side, their text at the frame's left edge.
    #[test]
    fn the_buttons_lie_under_the_frame_with_their_text_at_its_left_edge() {
        let (_, _, cx) = open_tables(vec![table(Piece::Whole)], px(600.), true);
        let (frame, head, markdown, html) = (
            cx.debug_bounds("response-table-frame 0.0").expect("frame"),
            cx.debug_bounds("response-cell 0,0").expect("head"),
            cx.debug_bounds("response-table-copy-markdown").expect("markdown"),
            cx.debug_bounds("response-table-copy-html").expect("html"),
        );
        assert!((head.top() - frame.top()).abs() <= px(1.5), "the head is the frame's first row: {head:?} in {frame:?}");
        for button in [markdown, html] {
            assert!(button.top() >= frame.bottom(), "under the frame, outside it: {button:?} {frame:?}");
            assert!(button.top() - frame.bottom() <= px(8.), "close under it: {button:?} {frame:?}");
        }
        assert!((markdown.left() - frame.left()).abs() <= px(0.5), "the first label at the frame's left edge: {markdown:?} {frame:?}");
        assert!((markdown.top() - html.top()).abs() < px(0.5), "side by side: {markdown:?} {html:?}");
        assert!(markdown.right() <= html.left());
        assert!(markdown.size.height < px(24.), "small: {markdown:?}");
    }

    /// The spec's "A narrow zone": at 160 px both buttons show whole,
    /// wrapped one under the other, below the frame and inside the width.
    #[test]
    fn both_buttons_show_whole_below_a_narrow_table() {
        let (_, _, cx) = open_tables(vec![table(Piece::Whole)], px(160.), true);
        let (frame, row, markdown, html) = (
            cx.debug_bounds("response-table-frame 0.0").expect("frame"),
            cx.debug_bounds("response-table-copy").expect("row"),
            cx.debug_bounds("response-table-copy-markdown").expect("markdown"),
            cx.debug_bounds("response-table-copy-html").expect("html"),
        );
        for button in [markdown, html] {
            assert!(button.top() >= frame.bottom(), "{button:?} under {frame:?}");
            assert!(row.contains(&button.origin) && row.contains(&point(button.right() - px(1.), button.bottom() - px(1.))), "{button:?} not in {row:?}");
            assert!(button.right() <= frame.right() + px(0.5), "{button:?} past the width {frame:?}");
        }
        assert!(html.top() >= markdown.bottom(), "one under the other: {markdown:?} {html:?}");
        // The label is whole: wider than its characters at the smallest
        // size a character can be drawn.
        let labels = TableFormat::Markdown.label().len().max(TableFormat::Html.label().len()) as f32;
        assert!(markdown.size.width > px(labels * 4.), "the label shows whole: {markdown:?}");
    }

    /// The buttons take no keyboard focus and are named for assistive
    /// technology by their visible words.
    #[test]
    fn the_buttons_are_named_for_what_they_copy_and_take_no_focus() {
        for format in [TableFormat::Markdown, TableFormat::Html] {
            let semantics = Semantics::new(Role::Button).name(format.label());
            assert_eq!((semantics.role, semantics.name.as_deref()), (Role::Button, Some(format.label())));
        }
        let (_, elsewhere, cx) = open_tables(vec![table(Piece::Whole)], px(400.), true);
        // No tab stop: tab goes nowhere, so focus stays where it was.
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| elsewhere.is_focused(window)), "tab moved focus onto a button");
    }

    use crate::components::code_block::CodeToken;

    /// A response of the blocks, with these highlights over its code blocks.
    struct Colored {
        blocks: Vec<Arc<RichBlock>>,
        highlights: Vec<Option<CodeHighlight>>,
    }

    impl Render for Colored {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).child(
                Response::new("response", self.blocks.iter().cloned())
                    .code_font("Mono")
                    .code_highlights(self.highlights.clone()),
            )
        }
    }

    /// The first code colour of each highlighted code block drawn, in the
    /// order drawn (`None`: drawn plain).
    fn drawn_roles(blocks: Vec<RichBlock>, highlights: Vec<Option<CodeHighlight>>) -> Vec<Option<Hsla>> {
        let mut app = test_support::app();
        crate::components::code_block::drawn::take();
        let blocks = blocks.into_iter().map(Arc::new).collect();
        let (_, cx) = app.add_window_view(move |_, _| Colored { blocks, highlights });
        cx.run_until_parked();
        crate::components::code_block::drawn::take().into_iter().map(|runs| runs.map(|runs| runs[0].1)).collect()
    }

    fn keyword_over(code: &str, token: CodeToken) -> Option<CodeHighlight> {
        let shown = code.strip_suffix('\n').unwrap_or(code).to_string();
        CodeHighlight::new(shown, [(0..1, token)])
    }

    /// The spec's "Two code blocks": a paragraph, a code block, a list whose
    /// item holds a code block, and a third code block, with three
    /// highlights: the first colours the first, the second the one in the
    /// list, the third the last.
    #[test]
    fn each_code_block_takes_the_highlight_of_its_place() {
        let t = Tokens::neutral_light();
        let blocks = vec![
            para("intro"),
            fenced("one\n"),
            RichBlock::List { kind: ListKind::Bullet, items: vec![item(None, vec![para("a"), fenced("two\n")])] },
            fenced("three\n"),
        ];
        let highlights =
            vec![keyword_over("one\n", CodeToken::Keyword), keyword_over("two\n", CodeToken::String), keyword_over("three\n", CodeToken::Tag)];
        assert_eq!(drawn_roles(blocks.clone(), highlights), [Some(t.code_keyword), Some(t.code_string), Some(t.code_tag)]);
        // One owner's answer short, or none for a block: that block is plain,
        // the others keep theirs.
        let some = vec![keyword_over("one\n", CodeToken::Keyword), None];
        assert_eq!(drawn_roles(blocks.clone(), some), [Some(t.code_keyword), None, None]);
        // A highlight over another text than its block's is ignored, not
        // given to the next block.
        let wrong = vec![keyword_over("zzz\n", CodeToken::Keyword), keyword_over("two\n", CodeToken::String)];
        assert_eq!(drawn_roles(blocks, wrong), [None, Some(t.code_string), None]);
    }

    /// Highlighting repeats across top-level blocks in the same numbering:
    /// `Draw::codes` restarts at each, the highlights' count does not.
    #[test]
    fn the_highlights_are_counted_through_every_top_level_block() {
        let t = Tokens::neutral_light();
        let quote = |text: &str| RichBlock::Quote(vec![fenced(text)]);
        let blocks = vec![quote("a\n"), quote("b\n"), fenced("c\n")];
        let highlights = vec![
            keyword_over("a\n", CodeToken::Comment),
            keyword_over("b\n", CodeToken::Constant),
            keyword_over("c\n", CodeToken::Entity),
        ];
        assert_eq!(drawn_roles(blocks, highlights), [Some(t.code_comment), Some(t.code_constant), Some(t.code_entity)]);
    }
}
