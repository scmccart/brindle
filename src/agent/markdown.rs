//! Markdown in agent messages and thoughts (`agent-zones`, design.md
//! decisions 4, 7 and 11): the source rendered as `brindle-ui`'s rich-text
//! data, one [`Part`] per top-level block; what a press on a link does
//! ([`link_action`]); and the dump's words for a part.
//!
//! The app's one door to `pulldown-cmark`: no other file names it, so a
//! parser swap touches only this one. Pure: plain values in and out, no IO,
//! clock or environment (`fcis R1`–`R3`). The source is another process's
//! text, so nothing here panics on it: every slice is on a range the parser
//! gave or a char boundary checked first, nesting and table width are
//! bounded ([`MAX_DEPTH`], [`MAX_COLUMNS`]), and an [`Inline`] the walk
//! somehow builds wrong falls back to its plain text (`railway R5`).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use brindle_ui::{
    Code, ColumnAlign, HeadingLevel, Inline, InlineCitation, InlineLink, ListItem, ListKind, Piece, RichBlock, RunStyle, Table, Task,
};
use gpui::SharedString;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};

use crate::agent::table_copy::{Align, CellItem, SourceCell, SourceTable, Wrap};
use crate::agent::transcript::Citation;
use crate::links::{self, Plan, Refusal};

/// How deep lists and quotes nest before deeper ones are kept as the
/// paragraphs of their text at this depth.
pub const MAX_DEPTH: usize = 16;

/// The widest table drawn as a grid; a wider one shows as a code block of
/// its source.
pub const MAX_COLUMNS: usize = 32;

/// How much of an image's target its text shows.
const IMAGE_TARGET_CHARS: usize = 120;

/// CommonMark plus GitHub's strikethrough, task lists and tables, nothing
/// else: footnotes, math, smart punctuation, heading attributes, metadata
/// blocks and `> [!NOTE]` tags stay text as written.
fn options() -> Options {
    Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES
}

/// A top-level table of more body rows than this is drawn in parts of this
/// many rows (OpenSpec change `agents-markdown-long-blocks`, decision 2):
/// the conversation's list lays out every item in view on every frame, so
/// an item stays about this size.
pub const TABLE_ROWS: usize = 50;
/// The same for a top-level list's items.
pub const LIST_ITEMS: usize = 50;

/// One top-level block of a message, or a run of a long top-level table's
/// rows or list's items: its range in the source, what it draws, and
/// whether it continues the part before it (the same table or list).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub range: Range<usize>,
    pub block: Arc<RichBlock>,
    pub continues: bool,
    /// For each table the part draws as a grid, in document order and
    /// nested ones included, its start in the source (OpenSpec change
    /// `agents-table-copy`, decision 1): the `index`-th table a response
    /// names is `tables[index]`. Only the start, which text appended after
    /// it never moves, so a growing table's parts stay equal and the
    /// copy reads to the table's end as the source has it now. Each part
    /// of a split table holds the whole table's start.
    pub tables: Vec<usize>,
}

impl Part {
    /// A part of one block that draws no table, and doesn't continue the
    /// part before it.
    pub fn plain(range: Range<usize>, block: RichBlock) -> Self {
        Self { range, block: Arc::new(block), continues: false, tables: Vec::new() }
    }
}

/// `source` as Markdown, one part per top-level block in order, a top-level
/// table of more than [`TABLE_ROWS`] body rows or list of more than
/// [`LIST_ITEMS`] items as a part per run of that many. Source with no
/// block (empty, blank lines, only a link reference definition) is one
/// empty paragraph covering it, so a message that has started shows.
pub fn render(source: &str) -> Vec<Part> {
    walk(source, true)
}

/// [`render`] without splitting a long table or list: for Markdown drawn
/// as one list item, a thought's or a tool text item's.
pub fn render_whole(source: &str) -> Vec<Part> {
    walk(source, false)
}

fn walk(source: &str, split: bool) -> Vec<Part> {
    walk_planned(source, split, Vec::new()).0
}

/// The walk, attaching each planned chip to the inline that starts at its
/// source offset; also gives each inline's start, in order, and the chips
/// no inline took.
fn walk_planned(source: &str, split: bool, plan: Vec<(usize, Chip)>) -> (Vec<Part>, Vec<usize>, Vec<Chip>) {
    let mut walk = Walk::new(source, split);
    walk.plan = plan;
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        walk.event(event, range);
    }
    let starts = std::mem::take(&mut walk.starts);
    let left = std::mem::take(&mut walk.plan).into_iter().map(|(_, chip)| chip).collect();
    (walk.finish(), starts, left)
}

/// A citation as its chip draws it (Inline Citation): its label, target,
/// title and description.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Chip {
    label: SharedString,
    target: SharedString,
    title: Option<SharedString>,
    description: Option<SharedString>,
}

impl Chip {
    fn of(citation: &Citation) -> Self {
        Self {
            label: citation_label(&citation.uri, &citation.name).into(),
            target: citation.uri.clone().into(),
            title: citation.title.clone().map(Into::into),
            description: citation.description.clone().map(Into::into),
        }
    }

    fn onto(self, inline: Inline) -> Inline {
        inline.cite(self.label, self.target, self.title, self.description)
    }
}

/// An agent message rendered as [`render`] renders it, with its citations
/// placed (OpenSpec change `agents-ui-reference-gaps`, decision 3): each at
/// the end of the inline text (a paragraph, a list item's text, a heading,
/// a table cell, in a quote too) that starts before its `at`, so one that
/// came after a code block or a rule follows the text before it; one before
/// every inline is a paragraph of its own, first. The citations are in
/// `at` order; each keeps its place among those of its inline.
pub fn render_cited(source: &str, citations: &[Citation]) -> Vec<Part> {
    if citations.is_empty() {
        return render(source);
    }
    let (_, starts, _) = walk_planned(source, true, Vec::new());
    let mut plan = Vec::new();
    let mut first = Vec::new();
    for citation in citations {
        let at = usize::try_from(citation.at).unwrap_or(usize::MAX);
        match starts.iter().take_while(|start| **start < at).last() {
            Some(start) => plan.push((*start, Chip::of(citation))),
            None => first.push(Chip::of(citation)),
        }
    }
    let (mut parts, _, left) = walk_planned(source, true, plan);
    // A source with no block is one empty paragraph: the chips take it.
    let empty = matches!(&parts[..], [only] if *only.block == RichBlock::Paragraph(Inline::default()));
    if empty {
        parts.clear();
    }
    if !first.is_empty() {
        let inline = first.into_iter().fold(Inline::default(), |inline, chip| chip.onto(inline));
        parts.insert(0, Part::plain(0..0, RichBlock::Paragraph(inline)));
    }
    // Chips planned for an inline the walk didn't build (never): last.
    if !left.is_empty() {
        let inline = left.into_iter().fold(Inline::default(), |inline, chip| chip.onto(inline));
        let end = source.len();
        parts.push(Part::plain(end..end, RichBlock::Paragraph(inline)));
    }
    if parts.is_empty() {
        parts.push(Part::plain(0..source.len(), RichBlock::Paragraph(Inline::default())));
    }
    parts
}

/// A citation chip's label: its target's host, else (a `file:` URI, one
/// with no host) its name, else the target.
pub fn citation_label(uri: &str, name: &str) -> String {
    match host_of(uri) {
        Some(host) => host.to_string(),
        None if !name.is_empty() => name.to_string(),
        None => uri.to_string(),
    }
}

/// A URI's host: what follows `scheme://` up to the path, without user
/// information or port; none for `file:` and for a URI with no authority.
fn host_of(uri: &str) -> Option<&str> {
    let (scheme, rest) = uri.split_once("://")?;
    if scheme.eq_ignore_ascii_case("file") || scheme.is_empty() {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = match host.strip_prefix('[') {
        Some(inner) => inner.split_once(']').map_or(inner, |(address, _)| address),
        None => host.split(':').next().unwrap_or_default(),
    };
    (!host.is_empty()).then_some(host)
}

/// An agent message's text as Copy Last Agent Message copies it: each
/// citation written in as a Markdown link of its name (its target when it
/// has none) and target, at its place, after a space when text that isn't
/// one comes before it.
pub fn cited_copy(text: &str, citations: &[Citation]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for citation in citations {
        let at = usize::try_from(citation.at).unwrap_or(usize::MAX).clamp(from, text.len());
        let at = (from..=at).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(from);
        out.push_str(&text[from..at]);
        if out.chars().last().is_some_and(|c| !c.is_whitespace()) {
            out.push(' ');
        }
        let name = if citation.name.is_empty() { &citation.uri } else { &citation.name };
        out.push_str(&format!("[{name}]({})", citation.uri));
        from = at;
    }
    out.push_str(&text[from..]);
    out
}

/// Inline text being built: its runs, its links, and the byte ranges of
/// plain text (not code, not in a link or an image) a bare URL may be
/// found in.
#[derive(Default)]
struct InlineBuf {
    text: String,
    runs: Vec<(usize, RunStyle)>,
    links: Vec<InlineLink>,
    plain: Vec<Range<usize>>,
    /// The citations at its end ([`render_cited`]).
    chips: Vec<Chip>,
}

impl InlineBuf {
    fn push(&mut self, text: &str, style: RunStyle, plain: bool) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        match self.runs.last_mut() {
            Some((len, last)) if *last == style => *len += text.len(),
            Some(_) | None => self.runs.push((text.len(), style)),
        }
        if plain {
            let end = self.text.len();
            match self.plain.last_mut() {
                Some(range) if range.end == start => range.end = end,
                Some(_) | None => self.plain.push(start..end),
            }
        }
    }

    /// The inline, with bare URLs in its plain text linked.
    fn finish(mut self) -> Inline {
        for range in std::mem::take(&mut self.plain) {
            let Some(slice) = self.text.get(range.clone()) else { continue };
            // Every scheme ends in a colon: most text has none to look at.
            if !slice.contains(':') {
                continue;
            }
            let starts: Vec<usize> = slice.char_indices().map(|(at, _)| at).collect();
            let chars: Vec<char> = slice.chars().collect();
            for url in links::find_urls(&chars) {
                let Some(&from) = starts.get(url.start) else { continue };
                let to = starts.get(url.end).copied().unwrap_or(slice.len());
                let Some(target) = slice.get(from..to) else { continue };
                let link = InlineLink {
                    range: range.start + from..range.start + to,
                    target: target.to_string().into(),
                    tooltip: None,
                };
                self.links.push(link);
            }
        }
        let text = SharedString::from(self.text);
        let inline = match Inline::new(text.clone(), self.runs, self.links) {
            Ok(inline) => inline,
            // A bug in the walk, never the text's fault: the tests' corpus
            // would find it, and a user sees the text unstyled.
            Err(error) => {
                if cfg!(test) {
                    panic!("the walk built an invalid inline: {error}");
                }
                Inline::plain(text)
            }
        };
        self.chips.into_iter().fold(inline, |inline, chip| chip.onto(inline))
    }
}

/// A leaf block being built.
enum Leaf {
    Paragraph(InlineBuf),
    Heading(HeadingLevel, InlineBuf),
    Code { label: Option<SharedString>, text: String },
    Html(String),
    Table(TableBuf),
}

#[derive(Default)]
struct TableBuf {
    columns: Vec<ColumnAlign>,
    head: Vec<Inline>,
    rows: Vec<Vec<Inline>>,
    row: Vec<Inline>,
    cell: Option<InlineBuf>,
}

/// A container being built.
enum Frame {
    Quote(Vec<RichBlock>),
    List { kind: ListKind, items: Vec<ListItem> },
    Item { task: Option<Task>, blocks: Vec<RichBlock> },
}

/// A link whose text is being built: where it starts in the inline, and
/// its target.
struct OpenLink {
    start: usize,
    target: String,
}

/// An image whose alt text is being collected.
struct OpenImage {
    target: String,
    alt: String,
    depth: usize,
}

/// The walk over the parser's events.
struct Walk<'a> {
    source: &'a str,
    /// Whether long top-level tables and lists are split into parts.
    split: bool,
    parts: Vec<Part>,
    /// Where each body row of the top-level table being built starts, and
    /// each item of the top-level list.
    row_starts: Vec<usize>,
    item_starts: Vec<usize>,
    /// The range of the top-level block being built.
    top: Option<Range<usize>>,
    /// The last event's range, for content outside any block.
    last: Range<usize>,
    frames: Vec<Frame>,
    leaf: Option<Leaf>,
    /// Lists, quotes and items past [`MAX_DEPTH`] being skipped.
    skipped: usize,
    /// Inside a table past [`MAX_COLUMNS`]: its nesting.
    wide_table: usize,
    strong: usize,
    emphasis: usize,
    strike: usize,
    link: Option<OpenLink>,
    /// Links opened inside a link (or an image), kept as text.
    inner_links: usize,
    image: Option<OpenImage>,
    /// Where text goes that has no inline to go to (never, from the
    /// parser): dropped rather than a panic.
    spare: InlineBuf,
    /// Each link target made so far, so a reference used many times holds
    /// one (OpenSpec change `agents-absorb-cost`, decision 8).
    targets: HashMap<String, SharedString>,
    /// Each inline's source start, in the order they were begun.
    starts: Vec<usize>,
    /// The chips still to attach, each with the start of the inline it
    /// goes at the end of ([`render_cited`]).
    plan: Vec<(usize, Chip)>,
    /// The start of each table drawn as a grid since the last part was
    /// made, for [`Part::tables`].
    grids: Vec<usize>,
}

fn heading_level(level: pulldown_cmark::HeadingLevel) -> HeadingLevel {
    match level {
        pulldown_cmark::HeadingLevel::H1 => HeadingLevel::H1,
        pulldown_cmark::HeadingLevel::H2 => HeadingLevel::H2,
        pulldown_cmark::HeadingLevel::H3 => HeadingLevel::H3,
        pulldown_cmark::HeadingLevel::H4 => HeadingLevel::H4,
        pulldown_cmark::HeadingLevel::H5 => HeadingLevel::H5,
        pulldown_cmark::HeadingLevel::H6 => HeadingLevel::H6,
    }
}

fn column_align(align: &Alignment) -> ColumnAlign {
    match align {
        Alignment::None | Alignment::Left => ColumnAlign::Start,
        Alignment::Center => ColumnAlign::Center,
        Alignment::Right => ColumnAlign::End,
    }
}

/// A link's target: an e-mail autolink's address gets `mailto:`, as
/// CommonMark's HTML does.
fn link_target(link_type: LinkType, dest: &str) -> String {
    match link_type {
        LinkType::Email => format!("mailto:{dest}"),
        LinkType::Inline
        | LinkType::Reference
        | LinkType::ReferenceUnknown
        | LinkType::Collapsed
        | LinkType::CollapsedUnknown
        | LinkType::Shortcut
        | LinkType::ShortcutUnknown
        | LinkType::Autolink
        | LinkType::WikiLink { .. } => dest.to_string(),
    }
}

/// An image's text: `[image: ALT]`, a space and the target, cut to its
/// first [`IMAGE_TARGET_CHARS`] characters with `…` after.
fn image_text(alt: &str, target: &str) -> String {
    let mut shown: String = target.chars().take(IMAGE_TARGET_CHARS).collect();
    if target.chars().nth(IMAGE_TARGET_CHARS).is_some() {
        shown.push('…');
    }
    format!("[image: {alt}] {shown}")
}

impl<'a> Walk<'a> {
    fn new(source: &'a str, split: bool) -> Self {
        Self {
            source,
            split,
            parts: Vec::new(),
            row_starts: Vec::new(),
            item_starts: Vec::new(),
            top: None,
            last: 0..0,
            frames: Vec::new(),
            leaf: None,
            skipped: 0,
            wide_table: 0,
            strong: 0,
            emphasis: 0,
            strike: 0,
            link: None,
            inner_links: 0,
            image: None,
            spare: InlineBuf::default(),
            targets: HashMap::new(),
            starts: Vec::new(),
            plan: Vec::new(),
            grids: Vec::new(),
        }
    }

    /// `target` as this render's one string for it.
    fn shared(&mut self, target: String) -> SharedString {
        if let Some(shared) = self.targets.get(&target) {
            return shared.clone();
        }
        let shared = SharedString::from(target.clone());
        self.targets.insert(target, shared.clone());
        shared
    }

    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        self.last = range.clone();
        if self.wide_table > 0 {
            match event {
                Event::Start(Tag::Table(_)) => self.wide_table += 1,
                Event::End(TagEnd::Table) => self.wide_table -= 1,
                Event::Start(_)
                | Event::End(_)
                | Event::Text(_)
                | Event::Code(_)
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::FootnoteReference(_)
                | Event::SoftBreak
                | Event::HardBreak
                | Event::Rule
                | Event::TaskListMarker(_) => {}
            }
            return;
        }
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(end) => self.end(end),
            Event::Text(text) => self.text(&text, false),
            Event::Code(text) => self.text(&text, true),
            // Never produced under these options; shown as written.
            Event::InlineMath(_) | Event::DisplayMath(_) | Event::FootnoteReference(_) => {
                let written = self.source.get(range).unwrap_or_default();
                self.inline(written, self.style(), false);
            }
            Event::Html(html) => match &mut self.leaf {
                Some(Leaf::Html(text)) => text.push_str(&html),
                Some(Leaf::Paragraph(_) | Leaf::Heading(..) | Leaf::Code { .. } | Leaf::Table(_)) | None => {
                    self.inline(&html, self.style(), false)
                }
            },
            Event::InlineHtml(html) => self.inline(&html, self.style(), false),
            Event::SoftBreak => self.inline(" ", self.style(), true),
            Event::HardBreak => self.inline("\n", self.style(), true),
            Event::Rule => {
                self.begin_block(range);
                self.emit(RichBlock::Rule);
            }
            Event::TaskListMarker(done) => {
                if self.skipped == 0
                    && let Some(Frame::Item { task, .. }) = self.frames.last_mut()
                {
                    *task = Some(if done { Task::Done } else { Task::Open });
                }
            }
        }
    }

    fn style(&self) -> RunStyle {
        RunStyle { strong: self.strong > 0, emphasis: self.emphasis > 0, strike: self.strike > 0, ..RunStyle::default() }
    }

    fn depth(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| match frame {
                Frame::Quote(_) | Frame::List { .. } => true,
                Frame::Item { .. } => false,
            })
            .count()
    }

    /// A block starts: an open implicit paragraph (a tight item's text)
    /// ends, and at the top level it starts a part.
    fn begin_block(&mut self, range: Range<usize>) {
        self.close_leaf();
        if self.frames.is_empty() && self.top.is_none() {
            self.top = Some(range);
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        match tag {
            Tag::Paragraph => {
                self.begin_block(range.clone());
                self.leaf = Some(Leaf::Paragraph(self.new_inline(range.start)));
            }
            Tag::Heading { level, .. } => {
                self.begin_block(range.clone());
                self.leaf = Some(Leaf::Heading(heading_level(level), self.new_inline(range.start)));
            }
            Tag::CodeBlock(kind) => {
                self.begin_block(range);
                let label = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().map(|word| word.to_string().into()),
                    CodeBlockKind::Indented => None,
                };
                self.leaf = Some(Leaf::Code { label, text: String::new() });
            }
            Tag::HtmlBlock => {
                self.begin_block(range);
                self.leaf = Some(Leaf::Html(String::new()));
            }
            Tag::BlockQuote(_) => {
                self.begin_block(range);
                self.open_container(Frame::Quote(Vec::new()));
            }
            Tag::List(start) => {
                self.begin_block(range);
                if self.frames.is_empty() {
                    self.item_starts.clear();
                }
                let kind = match start {
                    Some(start) => ListKind::Numbered { start },
                    None => ListKind::Bullet,
                };
                self.open_container(Frame::List { kind, items: Vec::new() });
            }
            Tag::Item => {
                self.close_leaf();
                if self.skipped > 0 {
                    self.skipped += 1;
                } else {
                    if let [Frame::List { .. }] = self.frames.as_slice() {
                        self.item_starts.push(range.start);
                    }
                    self.frames.push(Frame::Item { task: None, blocks: Vec::new() });
                }
            }
            Tag::Table(aligns) => {
                self.begin_block(range.clone());
                if self.frames.is_empty() {
                    self.row_starts.clear();
                }
                if aligns.len() > MAX_COLUMNS {
                    let text = self.source.get(range).unwrap_or_default().to_string();
                    self.emit(RichBlock::Code(Code::new(None, text)));
                    self.wide_table = 1;
                } else {
                    self.grids.push(range.start);
                    let columns = aligns.iter().map(column_align).collect();
                    self.leaf = Some(Leaf::Table(TableBuf { columns, ..TableBuf::default() }));
                }
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(Leaf::Table(table)) = &mut self.leaf {
                    table.row.clear();
                    if matches!(tag, Tag::TableRow) && self.frames.is_empty() {
                        self.row_starts.push(range.start);
                    }
                }
            }
            Tag::TableCell => {
                if matches!(self.leaf, Some(Leaf::Table(_))) {
                    let cell = self.new_inline(range.start);
                    if let Some(Leaf::Table(table)) = &mut self.leaf {
                        table.cell = Some(cell);
                    }
                }
            }
            Tag::Emphasis => self.emphasis += 1,
            Tag::Strong => self.strong += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Link { link_type, dest_url, .. } => {
                if self.link.is_some() || self.image.is_some() {
                    self.inner_links += 1;
                } else {
                    let start = self.inline_len();
                    self.link = Some(OpenLink { start, target: link_target(link_type, &dest_url) });
                }
            }
            Tag::Image { link_type, dest_url, .. } => match &mut self.image {
                Some(image) => image.depth += 1,
                None => {
                    let target = link_target(link_type, &dest_url);
                    self.image = Some(OpenImage { target, alt: String::new(), depth: 1 });
                }
            },
            // Never produced under these options: their content flows into
            // the block around them.
            Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript
            | Tag::MetadataBlock(_) => {}
        }
    }

    /// Opens a list or quote, or skips it past [`MAX_DEPTH`].
    fn open_container(&mut self, frame: Frame) {
        if self.skipped > 0 || self.depth() >= MAX_DEPTH {
            self.skipped += 1;
        } else {
            self.frames.push(frame);
        }
    }

    fn end(&mut self, end: TagEnd) {
        match end {
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::Table => {
                self.close_leaf()
            }
            TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item => {
                self.close_leaf();
                if self.skipped > 0 {
                    self.skipped -= 1;
                } else if let Some(frame) = self.frames.pop() {
                    self.close_frame(frame);
                }
            }
            TagEnd::TableHead => {
                if let Some(Leaf::Table(table)) = &mut self.leaf {
                    table.head = std::mem::take(&mut table.row);
                }
            }
            TagEnd::TableRow => {
                if let Some(Leaf::Table(table)) = &mut self.leaf {
                    let row = std::mem::take(&mut table.row);
                    table.rows.push(row);
                }
            }
            TagEnd::TableCell => {
                if let Some(Leaf::Table(table)) = &mut self.leaf {
                    let cell = table.cell.take().unwrap_or_default();
                    table.row.push(cell.finish());
                }
            }
            TagEnd::Emphasis => self.emphasis = self.emphasis.saturating_sub(1),
            TagEnd::Strong => self.strong = self.strong.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Link => {
                if self.inner_links > 0 {
                    self.inner_links -= 1;
                } else if let Some(link) = self.link.take() {
                    self.close_link(link);
                }
            }
            TagEnd::Image => {
                let done = match &mut self.image {
                    Some(image) => {
                        image.depth -= 1;
                        image.depth == 0
                    }
                    None => false,
                };
                if done && let Some(image) = self.image.take() {
                    self.close_image(image);
                }
            }
            TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::MetadataBlock(_) => {}
        }
    }

    fn close_link(&mut self, link: OpenLink) {
        let mut start = link.start;
        if self.inline_len() == start {
            // `[](url)`: the target is its text, so there is something to
            // press.
            self.inline(&link.target, self.style(), false);
        }
        let buf = self.buf();
        let end = buf.text.len();
        if start > end {
            start = end;
        }
        let differs = buf.text.get(start..end).unwrap_or_default() != link.target;
        let target = self.shared(link.target);
        let tooltip = differs.then(|| target.clone());
        self.buf().links.push(InlineLink { range: start..end, target, tooltip });
    }

    fn close_image(&mut self, image: OpenImage) {
        let text = image_text(&image.alt, &image.target);
        let style = RunStyle { muted: true, ..self.style() };
        let linked = self.link.is_none();
        let target = self.shared(image.target);
        let buf = self.buf();
        let start = buf.text.len();
        buf.push(&text, style, false);
        if linked {
            let end = buf.text.len();
            buf.links.push(InlineLink { range: start..end, target: target.clone(), tooltip: Some(target) });
        }
    }

    /// Text in the current leaf: a code block's or an HTML block's as it
    /// is, else a run (`code` for a code span).
    fn text(&mut self, text: &str, code: bool) {
        match &mut self.leaf {
            Some(Leaf::Code { text: own, .. }) | Some(Leaf::Html(own)) if !code => own.push_str(text),
            Some(Leaf::Code { .. } | Leaf::Html(_) | Leaf::Paragraph(_) | Leaf::Heading(..) | Leaf::Table(_)) | None => {
                let style = RunStyle { code, ..self.style() };
                self.inline(text, style, !code);
            }
        }
    }

    /// A run in the current inline: an image's alt text while one is open,
    /// else the leaf's text (a paragraph opened for it when there is none).
    fn inline(&mut self, text: &str, style: RunStyle, plain: bool) {
        if let Some(image) = &mut self.image {
            image.alt.push_str(text);
            return;
        }
        let plain = plain && self.link.is_none();
        self.buf().push(text, style, plain);
    }

    fn inline_len(&self) -> usize {
        match &self.leaf {
            Some(Leaf::Paragraph(buf) | Leaf::Heading(_, buf)) => buf.text.len(),
            Some(Leaf::Table(table)) => table.cell.as_ref().map_or(0, |cell| cell.text.len()),
            Some(Leaf::Code { .. } | Leaf::Html(_)) | None => 0,
        }
    }

    /// A new inline starting at source offset `start`: noted, with the
    /// chips planned for it.
    fn new_inline(&mut self, start: usize) -> InlineBuf {
        self.starts.push(start);
        let (chips, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.plan).into_iter().partition(|(own, _)| *own == start);
        self.plan = rest;
        // Only the first inline begun at a start takes its chips.
        InlineBuf { chips: chips.into_iter().map(|(_, chip)| chip).collect(), ..InlineBuf::default() }
    }

    /// The inline being built, a paragraph opened when the leaf has none
    /// (a tight list item's text) or isn't inline (never, from the parser).
    fn buf(&mut self) -> &mut InlineBuf {
        let inline = match &self.leaf {
            Some(Leaf::Paragraph(_) | Leaf::Heading(..) | Leaf::Table(_)) => true,
            Some(Leaf::Code { .. } | Leaf::Html(_)) | None => false,
        };
        if !inline {
            let last = self.last.clone();
            self.begin_block(last.clone());
            self.leaf = Some(Leaf::Paragraph(self.new_inline(last.start)));
        }
        if let Some(Leaf::Table(TableBuf { cell: None, .. })) = &self.leaf {
            // Text in a table outside a cell (never, from the parser).
            let cell = self.new_inline(self.last.start);
            if let Some(Leaf::Table(table)) = &mut self.leaf {
                table.cell = Some(cell);
            }
        }
        match &mut self.leaf {
            Some(Leaf::Table(table)) => table.cell.get_or_insert_with(InlineBuf::default),
            Some(Leaf::Paragraph(buf) | Leaf::Heading(_, buf)) => buf,
            // A paragraph was just opened, so this can't be; text written
            // here is dropped rather than panicking.
            Some(Leaf::Code { .. } | Leaf::Html(_)) | None => &mut self.spare,
        }
    }

    /// Ends the open leaf, if any, and adds its block where it belongs.
    fn close_leaf(&mut self) {
        let Some(leaf) = self.leaf.take() else { return };
        self.link = None;
        self.inner_links = 0;
        self.image = None;
        (self.strong, self.emphasis, self.strike) = (0, 0, 0);
        let block = match leaf {
            Leaf::Paragraph(buf) => RichBlock::Paragraph(buf.finish()),
            Leaf::Heading(level, buf) => RichBlock::Heading { level, text: buf.finish() },
            Leaf::Code { label, text } => RichBlock::Code(Code::new(label, text)),
            Leaf::Html(text) => RichBlock::Paragraph(Inline::plain(text.trim_end_matches('\n').to_string())),
            Leaf::Table(table) => match self.runs(table.rows.len(), TABLE_ROWS, &self.row_starts) {
                Some(bounds) => {
                    let TableBuf { columns, head, rows, .. } = table;
                    let count = bounds.len() - 1;
                    let mut rows = rows.into_iter();
                    let pieces = (0..count).map(|k| {
                        let piece = match (k == 0, k + 1 == count) {
                            (true, _) => Piece::First,
                            (false, false) => Piece::Middle,
                            (false, true) => Piece::Last,
                        };
                        let run: Vec<Vec<Inline>> = rows.by_ref().take(TABLE_ROWS).collect();
                        RichBlock::Table(Table::new(columns.clone(), head.clone(), run).with_piece(piece))
                    });
                    let pieces: Vec<RichBlock> = pieces.collect();
                    // Each piece names the whole table.
                    let whole: Vec<usize> = self.grids.pop().into_iter().collect();
                    let tables = vec![whole; pieces.len()];
                    self.push_runs(&bounds, pieces, tables);
                    return;
                }
                None => RichBlock::Table(Table::new(table.columns, table.head, table.rows)),
            },
        };
        self.emit(block);
    }

    /// The bounds of a top-level table's or list's runs of `bound` rows or
    /// items, when it is split: its start, each later run's first row's or
    /// item's start, and its end. `None` for a block kept whole: not split,
    /// not at the top level, no longer than `bound`, or starts that don't
    /// match it (never, from the parser).
    fn runs(&self, count: usize, bound: usize, starts: &[usize]) -> Option<Vec<usize>> {
        if !self.split || !self.frames.is_empty() || count <= bound || starts.len() != count {
            return None;
        }
        let range = self.top.clone().unwrap_or_else(|| self.last.clone());
        let mut bounds = vec![range.start];
        bounds.extend(starts.iter().skip(bound).step_by(bound).copied());
        bounds.push(range.end);
        bounds.windows(2).all(|pair| pair[0] < pair[1]).then_some(bounds)
    }

    /// One part per run, the top-level block's range cut at `bounds`, each
    /// with its `tables`.
    fn push_runs(&mut self, bounds: &[usize], blocks: Vec<RichBlock>, tables: Vec<Vec<usize>>) {
        self.top = None;
        for (k, (block, tables)) in blocks.into_iter().zip(tables).enumerate() {
            let range = bounds[k]..bounds[k + 1];
            self.parts.push(Part { range, block: Arc::new(block), continues: k > 0, tables });
        }
    }

    /// The tables made since the last part that start before `end`, which
    /// are the ones of a list's runs before it.
    fn tables_before(&mut self, end: usize) -> Vec<usize> {
        let at = self.grids.partition_point(|start| *start < end);
        self.grids.drain(..at).collect()
    }

    fn close_frame(&mut self, frame: Frame) {
        match frame {
            Frame::Quote(blocks) => self.emit(RichBlock::Quote(blocks)),
            Frame::List { kind, items } => match self.runs(items.len(), LIST_ITEMS, &self.item_starts) {
                Some(bounds) => {
                    let mut items = items.into_iter();
                    let runs = (0..bounds.len() - 1).map(|k| {
                        let kind = match kind {
                            ListKind::Numbered { start } => {
                                ListKind::Numbered { start: start.saturating_add((k * LIST_ITEMS) as u64) }
                            }
                            ListKind::Bullet => ListKind::Bullet,
                        };
                        RichBlock::List { kind, items: items.by_ref().take(LIST_ITEMS).collect() }
                    });
                    let runs: Vec<RichBlock> = runs.collect();
                    let last = runs.len().saturating_sub(1);
                    let tables = (0..runs.len())
                        .map(|k| if k == last { std::mem::take(&mut self.grids) } else { self.tables_before(bounds[k + 1]) })
                        .collect();
                    self.push_runs(&bounds, runs, tables);
                }
                None => self.emit(RichBlock::List { kind, items }),
            },
            Frame::Item { task, blocks } => match self.frames.last_mut() {
                Some(Frame::List { items, .. }) => items.push(ListItem { task, blocks }),
                Some(Frame::Quote(_) | Frame::Item { .. }) | None => {
                    for block in blocks {
                        self.emit(block);
                    }
                }
            },
        }
    }

    /// A finished block: into the container around it, else a part.
    fn emit(&mut self, block: RichBlock) {
        match self.frames.last_mut() {
            Some(Frame::Quote(blocks) | Frame::Item { blocks, .. }) => blocks.push(block),
            Some(Frame::List { items, .. }) => items.push(ListItem { task: None, blocks: vec![block] }),
            None => {
                let range = self.top.take().unwrap_or_else(|| self.last.clone());
                let tables = std::mem::take(&mut self.grids);
                self.parts.push(Part { range, block: Arc::new(block), continues: false, tables });
            }
        }
    }

    fn finish(mut self) -> Vec<Part> {
        self.close_leaf();
        self.skipped = 0;
        while let Some(frame) = self.frames.pop() {
            self.close_frame(frame);
        }
        if self.parts.is_empty() {
            let block = RichBlock::Paragraph(Inline::default());
            self.parts.push(Part::plain(0..self.source.len(), block));
        }
        self.parts
    }
}

/// What a ctrl-click on a link an agent wrote does (design.md decision 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkAction {
    /// Open it now: an http or https link the terminal would open.
    Open,
    /// Ask first: a link the terminal would open, of another scheme.
    Confirm,
    /// Never: the terminal's refusal.
    Refuse(Refusal),
}

/// What a click on `target` does, given the terminal's `plan` for it: its
/// refusals stand, and of what it would open only http and https links
/// open without asking.
pub fn link_action(target: &str, plan: Plan) -> LinkAction {
    match plan {
        Plan::Refuse(refusal) => LinkAction::Refuse(refusal),
        Plan::Open(_) | Plan::Reveal(_) => {
            let scheme = target.split_once(':').map_or("", |(scheme, _)| scheme);
            if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
                LinkAction::Open
            } else {
                LinkAction::Confirm
            }
        }
    }
}

/// The dump's word for a link's action.
pub fn action_word(action: &LinkAction) -> &'static str {
    match action {
        LinkAction::Open => "open",
        LinkAction::Confirm => "confirm",
        LinkAction::Refuse(Refusal::NoScheme) => "refuse:no-scheme",
        LinkAction::Refuse(Refusal::Scheme(_)) => "refuse:scheme",
        LinkAction::Refuse(Refusal::OtherHost(_)) => "refuse:other-host",
        LinkAction::Refuse(Refusal::NoDrive) => "refuse:no-drive",
    }
}

/// The dump's `kind` for a block: `paragraph`, `heading:L`, `code`,
/// `code:LANG` (the label with every character but an ASCII letter, digit
/// or one of `+#._-` dropped; `code` when nothing is left), `list`,
/// `quote`, `table` or `rule`.
pub fn kind_word(block: &RichBlock) -> String {
    match block {
        RichBlock::Paragraph(_) => "paragraph".into(),
        RichBlock::Heading { level, .. } => {
            let level = match level {
                HeadingLevel::H1 => 1,
                HeadingLevel::H2 => 2,
                HeadingLevel::H3 => 3,
                HeadingLevel::H4 => 4,
                HeadingLevel::H5 => 5,
                HeadingLevel::H6 => 6,
            };
            format!("heading:{level}")
        }
        RichBlock::Code(code) => {
            let lang: String = code
                .label()
                .map_or("", |label| label.as_ref())
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '.' | '_' | '-'))
                .collect();
            if lang.is_empty() { "code".into() } else { format!("code:{lang}") }
        }
        RichBlock::List { .. } => "list".into(),
        RichBlock::Quote(_) => "quote".into(),
        RichBlock::Table(_) => "table".into(),
        RichBlock::Rule => "rule".into(),
    }
}

/// A block's text as the dump shows it: a paragraph's or heading's runs
/// joined; code exactly; a list's items one per line after `- ` or `N. `
/// (and `[ ] ` or `[x] ` for a task), nested blocks two spaces in; a
/// quote's lines each after `> `; a table's rows one per line, cells
/// joined by ` | `; a rule nothing.
pub fn shown_text(block: &RichBlock) -> String {
    match block {
        RichBlock::Paragraph(text) | RichBlock::Heading { text, .. } => text.text().to_string(),
        RichBlock::Code(code) => code.copy_text(),
        RichBlock::List { kind, items } => {
            let mut lines = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let marker = match kind {
                    ListKind::Bullet => "- ".to_string(),
                    ListKind::Numbered { start } => format!("{}. ", start.saturating_add(index as u64)),
                };
                let task = match item.task {
                    None => "",
                    Some(Task::Open) => "[ ] ",
                    Some(Task::Done) => "[x] ",
                };
                let body = blocks_text(&item.blocks);
                for (at, line) in body.split('\n').enumerate() {
                    lines.push(if at == 0 { format!("{marker}{task}{line}") } else { format!("  {line}") });
                }
            }
            lines.join("\n")
        }
        RichBlock::Quote(blocks) => {
            blocks_text(blocks).split('\n').map(|line| format!("> {line}")).collect::<Vec<_>>().join("\n")
        }
        // A later piece of a split table leaves its head to the first, so
        // the pieces' texts joined are the whole table's.
        RichBlock::Table(table) => {
            let row = |cells: &[Inline]| cells.iter().map(|cell| cell.text().as_ref()).collect::<Vec<_>>().join(" | ");
            let head = table_head_shown(table).then(|| row(table.head()));
            head.into_iter().chain(table.rows().iter().map(|cells| row(cells))).collect::<Vec<_>>().join("\n")
        }
        RichBlock::Rule => String::new(),
    }
}

/// Whether a table's head counts as its own: a whole table's and a split
/// one's first piece's.
fn table_head_shown(table: &Table) -> bool {
    match table.piece() {
        Piece::Whole | Piece::First => true,
        Piece::Middle | Piece::Last => false,
    }
}

/// Blocks' texts one after another, each without its final line break.
fn blocks_text(blocks: &[RichBlock]) -> String {
    blocks
        .iter()
        .map(|block| {
            let text = shown_text(block);
            text.strip_suffix('\n').map(str::to_string).unwrap_or(text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A block's links in document order (in its lists, quotes and table cells
/// too), each with the text it covers.
pub fn block_links(block: &RichBlock) -> Vec<(&InlineLink, &str)> {
    let mut found = Vec::new();
    each_inline(block, &mut |inline| {
        for link in inline.links() {
            found.push((link, inline.text().get(link.range.clone()).unwrap_or_default()));
        }
    });
    found
}

/// The citations in `block`, in reading order, each with its label
/// (OpenSpec change `agents-ui-reference-gaps`, decision 3).
pub fn block_citations(block: &RichBlock) -> Vec<(&InlineCitation, &str)> {
    let mut found = Vec::new();
    each_inline(block, &mut |inline| {
        for citation in inline.citations() {
            found.push((citation, inline.text().get(citation.range.clone()).unwrap_or_default()));
        }
    });
    found
}

/// Calls `each` on every inline text of `block` that is shown, in reading
/// order.
fn each_inline<'b>(block: &'b RichBlock, each: &mut dyn FnMut(&'b Inline)) {
    match block {
        RichBlock::Paragraph(text) | RichBlock::Heading { text, .. } => each(text),
        RichBlock::Code(_) | RichBlock::Rule => {}
        RichBlock::List { items, .. } => {
            for block in items.iter().flat_map(|item| &item.blocks) {
                each_inline(block, each);
            }
        }
        RichBlock::Quote(blocks) => {
            for block in blocks {
                each_inline(block, each);
            }
        }
        RichBlock::Table(table) => {
            let head = if table_head_shown(table) { table.head() } else { &[] };
            for cell in head.iter().chain(table.rows().iter().flatten()) {
                each(cell);
            }
        }
    }
}

/// The last code block in `block`, at any depth.
pub fn last_code(block: &RichBlock) -> Option<&Code> {
    match block {
        RichBlock::Code(code) => Some(code),
        RichBlock::List { items, .. } => items.iter().rev().flat_map(|item| item.blocks.iter().rev()).find_map(last_code),
        RichBlock::Quote(blocks) => blocks.iter().rev().find_map(last_code),
        RichBlock::Paragraph(_) | RichBlock::Heading { .. } | RichBlock::Table(_) | RichBlock::Rule => None,
    }
}

/// How many code blocks `block` holds, at any depth.
pub fn code_count(block: &RichBlock) -> usize {
    match block {
        RichBlock::Code(_) => 1,
        RichBlock::List { items, .. } => items.iter().flat_map(|item| &item.blocks).map(code_count).sum(),
        RichBlock::Quote(blocks) => blocks.iter().map(code_count).sum(),
        RichBlock::Paragraph(_) | RichBlock::Heading { .. } | RichBlock::Table(_) | RichBlock::Rule => 0,
    }
}

/// Whether `html`, an inline HTML event of a table cell, is a bare line
/// break: `<br>`, `<br/>` or `<br />`, in any case.
fn is_break(html: &str) -> bool {
    ["<br>", "<br/>", "<br />"].iter().any(|tag| html.eq_ignore_ascii_case(tag))
}

/// The table that starts at `start` in `source` (a [`Part::tables`] entry),
/// read cell by cell for [`crate::agent::table_copy`]: each cell's source as
/// written and its content, to the table's end in `source` as it is now
/// (text that came since the part was drawn is in it). `None` when no
/// table starts there, as when the source isn't the text the start came
/// from. Parsed whole, so a table in a quote or a list reads as it does
/// there; run when a copy is asked for, never while drawing (`process R14`).
pub fn table_at(source: &str, start: usize) -> Option<SourceTable> {
    let mut events = Parser::new_ext(source, options()).into_offset_iter();
    let aligns = loop {
        match events.next()? {
            (Event::Start(Tag::Table(aligns)), at) if at.start == start => break aligns,
            // Pulldown's own event type: any other event is not the table.
            _ => {}
        }
    };
    let mut table = SourceTable { aligns: aligns.iter().map(table_align).collect(), head: Vec::new(), rows: Vec::new() };
    let mut head = false;
    let mut row: Vec<SourceCell> = Vec::new();
    let mut cell: Option<SourceCell> = None;
    // The positions in the cell's items of its plain text (not code, a
    // link's, or an image's), where a bare URL may be found.
    let mut plain: Vec<usize> = Vec::new();
    // The alternative text of the image being read, and how deep in it;
    // how deep in the outermost link.
    let mut image: Option<(String, usize)> = None;
    let mut link = 0usize;
    for (event, at) in events {
        if let Some((alt, depth)) = &mut image {
            let done = match event {
                Event::Start(Tag::Image { .. }) => {
                    *depth += 1;
                    false
                }
                Event::End(TagEnd::Image) => {
                    *depth -= 1;
                    *depth == 0
                }
                Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) | Event::Html(text) => {
                    alt.push_str(&text);
                    false
                }
                Event::SoftBreak | Event::HardBreak => {
                    alt.push(' ');
                    false
                }
                Event::Start(_)
                | Event::End(_)
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
                | Event::FootnoteReference(_)
                | Event::Rule
                | Event::TaskListMarker(_) => false,
            };
            if done && let Some((alt, _)) = image.take() {
                cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Text(alt.clone())));
            }
            continue;
        }
        match event {
            Event::End(TagEnd::Table) => break,
            Event::Start(Tag::TableHead) => head = true,
            Event::End(TagEnd::TableHead) => {
                table.head = std::mem::take(&mut row);
                head = false;
            }
            Event::Start(Tag::TableRow) => row.clear(),
            Event::End(TagEnd::TableRow) => {
                if !head {
                    table.rows.push(std::mem::take(&mut row));
                }
            }
            Event::Start(Tag::TableCell) => {
                // Only the spaces and tabs the pipes are padded with, not
                // Unicode's white space: a no-break space is the cell's.
                let source = source.get(at).unwrap_or_default().trim_matches([' ', '\t']);
                cell = Some(SourceCell { source: source.to_string(), items: Vec::new() });
                plain.clear();
                link = 0;
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(cell) = &mut cell {
                    cell.items = link_bare_urls(std::mem::take(&mut cell.items), &plain);
                }
                row.extend(cell.take());
            }
            Event::Start(Tag::Image { .. }) => image = Some((String::new(), 1)),
            Event::Start(Tag::Link { link_type, dest_url, .. }) => {
                link += 1;
                if link == 1 {
                    let target = link_target(link_type, &dest_url);
                    cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Start(Wrap::Link(target.clone()))));
                }
            }
            Event::End(TagEnd::Link) => {
                if link == 1 {
                    cell.iter_mut().for_each(|cell| cell.items.push(CellItem::End));
                }
                link = link.saturating_sub(1);
            }
            Event::Start(Tag::Emphasis) => cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Start(Wrap::Emphasis))),
            Event::Start(Tag::Strong) => cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Start(Wrap::Strong))),
            Event::Start(Tag::Strikethrough) => cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Start(Wrap::Strike))),
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                cell.iter_mut().for_each(|cell| cell.items.push(CellItem::End));
            }
            Event::Text(text) => cell.iter_mut().for_each(|cell| {
                if link == 0 {
                    plain.push(cell.items.len());
                }
                cell.items.push(CellItem::Text(text.to_string()));
            }),
            Event::Code(text) => cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Code(text.to_string()))),
            Event::SoftBreak => cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Text(" ".into()))),
            Event::HardBreak => cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Break)),
            Event::InlineHtml(html) | Event::Html(html) => cell.iter_mut().for_each(|cell| {
                cell.items.push(if is_break(&html) { CellItem::Break } else { CellItem::Text(html.to_string()) });
            }),
            // Never produced under these options; read as written.
            Event::InlineMath(_) | Event::DisplayMath(_) | Event::FootnoteReference(_) => {
                let written = source.get(at).unwrap_or_default().to_string();
                cell.iter_mut().for_each(|cell| cell.items.push(CellItem::Text(written.clone())));
            }
            Event::Start(_) | Event::End(_) | Event::Rule | Event::TaskListMarker(_) => {}
        }
    }
    Some(table)
}

/// `items` with the bare URLs in their plain text (`plain`: the positions of
/// the items that are) made links, as the walk links them on screen
/// ([`InlineBuf::finish`]). Runs of adjacent plain text are read as one,
/// since the parser may cut a URL into several text events; a URL that
/// markup (emphasis) cuts stays text. The target is as found: the HTML's
/// scheme rule applies to it as to any link.
fn link_bare_urls(items: Vec<CellItem>, plain: &[usize]) -> Vec<CellItem> {
    let mut out = Vec::with_capacity(items.len());
    let mut at = 0;
    while at < items.len() {
        if plain.binary_search(&at).is_err() {
            out.push(items[at].clone());
            at += 1;
            continue;
        }
        let mut text = String::new();
        let mut end = at;
        while end < items.len() && plain.binary_search(&end).is_ok() {
            if let CellItem::Text(piece) = &items[end] {
                text.push_str(piece);
            }
            end += 1;
        }
        at = end;
        let starts: Vec<usize> = text.char_indices().map(|(from, _)| from).collect();
        let chars: Vec<char> = text.chars().collect();
        let mut from = 0;
        for url in links::find_urls(&chars) {
            let (Some(&start), to) = (starts.get(url.start), starts.get(url.end).copied().unwrap_or(text.len())) else { continue };
            let Some(target) = text.get(start..to) else { continue };
            if start > from {
                out.push(CellItem::Text(text[from..start].to_string()));
            }
            out.push(CellItem::Start(Wrap::Link(target.to_string())));
            out.push(CellItem::Text(target.to_string()));
            out.push(CellItem::End);
            from = to;
        }
        if from < text.len() {
            out.push(CellItem::Text(text[from..].to_string()));
        }
    }
    out
}

fn table_align(align: &Alignment) -> Align {
    match align {
        Alignment::None => Align::Unset,
        Alignment::Left => Align::Left,
        Alignment::Center => Align::Center,
        Alignment::Right => Align::Right,
    }
}

/// How many tables with copy buttons `block` draws, at any depth: the
/// whole tables and last pieces, which have the buttons under them.
pub fn table_count(block: &RichBlock) -> usize {
    match block {
        RichBlock::Table(table) => usize::from(table.piece().edges().bottom),
        RichBlock::List { items, .. } => items.iter().flat_map(|item| &item.blocks).map(table_count).sum(),
        RichBlock::Quote(blocks) => blocks.iter().map(table_count).sum(),
        RichBlock::Paragraph(_) | RichBlock::Heading { .. } | RichBlock::Code(_) | RichBlock::Rule => 0,
    }
}

/// Where a rendered part sits in the dump's numbering (`--- block`, `---
/// link` and `--- citation` lines' `part=P`, and a pointer step's
/// `N.P.K`): its group, the parts of a long table or list being one group
/// as the dump prints them, and how many code blocks, tables with copy
/// buttons, links, citations and selectable texts (OpenSpec change
/// `agents-chat-selection`) the group's earlier parts hold, which its own
/// are counted on from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PartPlace {
    pub group: usize,
    pub codes: usize,
    pub tables: usize,
    pub links: usize,
    pub citations: usize,
    pub texts: usize,
}

/// Each of `parts`' places, in order.
pub fn part_places(parts: &[Part]) -> Vec<PartPlace> {
    let mut places: Vec<PartPlace> = Vec::with_capacity(parts.len());
    let mut before: Option<(&Part, PartPlace)> = None;
    for part in parts {
        let place = match before {
            Some((last, place)) if part.continues => PartPlace {
                group: place.group,
                codes: place.codes + code_count(&last.block),
                tables: place.tables + table_count(&last.block),
                links: place.links + block_links(&last.block).len(),
                citations: place.citations + block_citations(&last.block).len(),
                texts: place.texts + brindle_ui::text_leaves([last.block.as_ref()]).len(),
            },
            Some((_, place)) => PartPlace { group: place.group + 1, ..PartPlace::default() },
            None => PartPlace::default(),
        };
        places.push(place);
        before = Some((part, place));
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::plan;

    fn cite(at: usize, uri: &str, name: &str) -> Citation {
        Citation { at: at as u64, uri: uri.into(), name: name.into(), title: None, description: None }
    }

    /// Each part's shown text, its chips' labels and targets checked.
    fn cited(source: &str, citations: &[Citation]) -> Vec<String> {
        render_cited(source, citations).iter().map(|part| shown_text(&part.block)).collect()
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 3: each
    /// citation at the end of the inline text that starts before its `at`.
    #[test]
    fn a_citation_goes_at_the_end_of_the_inline_text_before_it() {
        let web = "https://nextjs.org/docs/app";
        // A paragraph, the link after it.
        let text = "Routes stream.";
        assert_eq!(cited(text, &[cite(text.len(), web, "Linking")]), ["Routes stream. nextjs.org"]);
        // Inside a paragraph, and a blank line after it: still its own.
        let text = "One.\n\nTwo.";
        assert_eq!(cited(text, &[cite(2, web, "a"), cite(5, web, "b")]), ["One. nextjs.org nextjs.org", "Two."]);
        // A list item's text, a heading, a quote and a table cell.
        let text = "- a\n- b\n";
        assert_eq!(cited(text, &[cite(3, web, "n")]), ["- a nextjs.org\n- b"]);
        let text = "# Title\n\nbody";
        assert_eq!(cited(text, &[cite(7, web, "n")]), ["Title nextjs.org", "body"]);
        let text = "> quoted";
        assert!(cited(text, &[cite(text.len(), web, "n")])[0].contains("quoted nextjs.org"));
        let text = "| h |\n| - |\n| c |\n";
        let shown = cited(text, &[cite(16, web, "n")]);
        assert!(shown[0].contains("c nextjs.org"), "{shown:?}");
        // After a code block or a rule: the text before it.
        let text = "Run:\n\n```\nx\n```\n";
        assert_eq!(cited(text, &[cite(text.len(), web, "n")]), ["Run: nextjs.org", "x\n"]);
        let text = "Above.\n\n---\n";
        assert_eq!(cited(text, &[cite(text.len(), web, "n")]), ["Above. nextjs.org", ""]);
        // Before every inline: a paragraph of its own, first; an empty
        // message is the chip alone.
        let text = "```\nx\n```\n";
        assert_eq!(cited(text, &[cite(0, web, "n")]), ["nextjs.org", "x\n"]);
        assert_eq!(cited("", &[cite(0, web, "n")]), ["nextjs.org"]);
        let parts = render_cited("Routes.", &[Citation { title: Some("Linking".into()), ..cite(7, web, "n") }]);
        let RichBlock::Paragraph(inline) = &*parts[0].block else { panic!() };
        let chip = &inline.citations()[0];
        assert_eq!((chip.target.as_ref(), chip.title.as_ref().map(|t| t.as_ref()), &inline.text()[chip.range.clone()]), (web, Some("Linking"), "nextjs.org"));
    }

    #[test]
    fn a_citations_label_is_its_host_else_its_name() {
        assert_eq!(citation_label("https://nextjs.org/docs", "Linking"), "nextjs.org");
        assert_eq!(citation_label("https://me@docs.rs:443/serde", "serde"), "docs.rs");
        assert_eq!(citation_label("http://[::1]:8080/", "local"), "::1");
        assert_eq!(citation_label("file:///p/src/main.rs", "main.rs"), "main.rs");
        assert_eq!(citation_label("urn:isbn:0451450523", "a book"), "a book");
        assert_eq!(citation_label("mailto:a@b.c", ""), "mailto:a@b.c");
    }

    #[test]
    fn the_copy_writes_each_citation_as_a_markdown_link() {
        let text = "Routes stream. Done.";
        let citations = [cite(14, "https://nextjs.org/a", "Linking"), cite(20, "file:///n.md", "")];
        assert_eq!(cited_copy(text, &citations), "Routes stream. [Linking](https://nextjs.org/a) Done. [file:///n.md](file:///n.md)");
        assert_eq!(cited_copy("plain", &[]), "plain");
    }

    /// Each part's kind and shown text.
    fn kinds(source: &str) -> Vec<(String, String)> {
        render(source).iter().map(|part| (kind_word(&part.block), shown_text(&part.block))).collect()
    }

    fn pair(kind: &str, text: &str) -> (String, String) {
        (kind.to_string(), text.to_string())
    }

    /// The one block `source` renders to.
    fn one(source: &str) -> RichBlock {
        let parts = render(source);
        assert_eq!(parts.len(), 1, "{source:?}: {parts:#?}");
        (*parts[0].block).clone()
    }

    /// The inline of the one paragraph `source` renders to.
    fn para(source: &str) -> Inline {
        match one(source) {
            RichBlock::Paragraph(inline) => inline,
            other => panic!("{source:?}: not a paragraph: {other:?}"),
        }
    }

    /// The inline's runs as (text, style).
    fn runs(inline: &Inline) -> Vec<(String, RunStyle)> {
        let mut at = 0;
        inline
            .runs()
            .iter()
            .map(|(len, style)| {
                let text = inline.text()[at..at + len].to_string();
                at += len;
                (text, *style)
            })
            .collect()
    }

    /// The inline's links as (shown text, target, tooltip).
    fn links_of(inline: &Inline) -> Vec<(String, String, Option<String>)> {
        inline
            .links()
            .iter()
            .map(|link| {
                let shown = inline.text()[link.range.clone()].to_string();
                (shown, link.target.to_string(), link.tooltip.as_ref().map(|t| t.to_string()))
            })
            .collect()
    }

    fn style(f: impl FnOnce(&mut RunStyle)) -> RunStyle {
        let mut style = RunStyle::default();
        f(&mut style);
        style
    }

    /// Every inline in `block` checks again, and nesting is bounded.
    fn check(block: &RichBlock, depth: usize) {
        assert!(depth <= MAX_DEPTH, "nested {depth} deep");
        let inline_ok = |inline: &Inline| {
            let again = Inline::new(inline.text().clone(), inline.runs().to_vec(), inline.links().to_vec());
            assert_eq!(again.as_ref(), Ok(inline), "{inline:?}");
        };
        match block {
            RichBlock::Paragraph(text) | RichBlock::Heading { text, .. } => inline_ok(text),
            RichBlock::Code(_) | RichBlock::Rule => {}
            RichBlock::List { items, .. } => {
                for block in items.iter().flat_map(|item| &item.blocks) {
                    check(block, depth + 1);
                }
            }
            RichBlock::Quote(blocks) => {
                for block in blocks {
                    check(block, depth + 1);
                }
            }
            RichBlock::Table(table) => {
                assert!(table.width() <= MAX_COLUMNS);
                for cell in table.head().iter().chain(table.rows().iter().flatten()) {
                    inline_ok(cell);
                }
            }
        }
    }

    /// `source` renders without a panic, every inline valid, its parts in
    /// order inside the source.
    fn renders_cleanly(source: &str) {
        let parts = render(source);
        assert!(!parts.is_empty(), "{source:?}");
        let mut end = 0;
        for part in &parts {
            assert!(part.range.start >= end && part.range.end <= source.len().max(end), "{source:?}: {parts:?}");
            end = part.range.end;
            check(&part.block, 0);
            // The dump's words never panic either.
            let _ = (shown_text(&part.block), kind_word(&part.block), block_links(&part.block));
        }
    }

    #[test]
    fn an_empty_source_is_one_empty_paragraph() {
        for source in ["", "\n\n", "   \n", "[d]: https://example.com"] {
            let parts = render(source);
            assert_eq!(
                parts,
                [Part::plain(0..source.len(), RichBlock::Paragraph(Inline::default()))]
            );
        }
    }

    #[test]
    fn each_top_level_block_is_a_part_with_its_source_range() {
        let source = "Try:\n\n```rust\nfn main() {}\n```\nSee [docs](https://example.com).";
        let parts = render(source);
        assert_eq!(
            kinds(source),
            [pair("paragraph", "Try:"), pair("code:rust", "fn main() {}\n"), pair("paragraph", "See docs.")]
        );
        let texts: Vec<&str> = parts.iter().map(|part| source[part.range.clone()].trim_end()).collect();
        assert_eq!(texts, ["Try:", "```rust\nfn main() {}\n```", "See [docs](https://example.com)."]);
    }

    #[test]
    fn paragraphs_keep_tabs_and_read_soft_breaks_as_spaces_and_hard_breaks_as_line_breaks() {
        assert_eq!(
            kinds("one\n\ntwo\tthree\n\nfour"),
            [pair("paragraph", "one"), pair("paragraph", "two\tthree"), pair("paragraph", "four")]
        );
        assert_eq!(para("a\nb").text().as_ref(), "a b");
        assert_eq!(para("a  \nb").text().as_ref(), "a\nb");
        assert_eq!(para("a\\\nb").text().as_ref(), "a\nb");
    }

    #[test]
    fn headings_atx_and_setext() {
        assert_eq!(one("## Plan"), RichBlock::Heading { level: HeadingLevel::H2, text: Inline::plain("Plan") });
        assert_eq!(kinds("# a\n\n###### f"), [pair("heading:1", "a"), pair("heading:6", "f")]);
        assert_eq!(kinds("Title\n====="), [pair("heading:1", "Title")]);
        assert_eq!(kinds("Title\n---"), [pair("heading:2", "Title")]);
    }

    #[test]
    fn code_blocks_keep_their_text_and_take_the_info_strings_first_word() {
        let code = |label: Option<&str>, text: &str| {
            RichBlock::Code(Code::new(label.map(|l| l.to_string().into()), text.to_string()))
        };
        assert_eq!(one("```rust\nfn main() {}\n```"), code(Some("rust"), "fn main() {}\n"));
        assert_eq!(one("```rust ignore\n  a\n\n  b\n```"), code(Some("rust"), "  a\n\n  b\n"));
        assert_eq!(one("```\nx\n```"), code(None, "x\n"));
        assert_eq!(one("~~~py\nx\n~~~"), code(Some("py"), "x\n"));
        assert_eq!(one("    a\n      b\n"), code(None, "a\n  b\n"));
        assert_eq!(one("    a"), code(None, "a"), "the parser's text exactly, at the end of input too");
        assert_eq!(one("```\n```"), code(None, ""));
    }

    #[test]
    fn lists_bulleted_numbered_tasks_and_nested() {
        let RichBlock::List { kind, items } = one("3. a\n4. b\n   - c") else { panic!() };
        assert_eq!(kind, ListKind::Numbered { start: 3 });
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].blocks, [RichBlock::Paragraph(Inline::plain("a"))]);
        assert!(matches!(&items[1].blocks[1], RichBlock::List { kind: ListKind::Bullet, items } if items.len() == 1));
        assert_eq!(kinds("3. a\n4. b\n   - c"), [pair("list", "3. a\n4. b\n  - c")]);

        let RichBlock::List { kind, items } = one("- [x] build\n- [ ] test\n- plain") else { panic!() };
        assert_eq!(kind, ListKind::Bullet);
        let tasks: Vec<Option<Task>> = items.iter().map(|item| item.task).collect();
        assert_eq!(tasks, [Some(Task::Done), Some(Task::Open), None]);
        assert_eq!(kinds("- [x] build\n- [ ] test"), [pair("list", "- [x] build\n- [ ] test")]);

        // A loose list's items hold paragraphs; blank lines inside stay one part.
        assert_eq!(kinds("- a\n\n- b\n\n  more"), [pair("list", "- a\n- b\n  more")]);
        assert_eq!(kinds("* a\n* b"), [pair("list", "- a\n- b")]);
        assert_eq!(kinds("1. a\n\n```\nx\n```"), [pair("list", "1. a"), pair("code", "x\n")]);
        assert_eq!(kinds("- ```\n  x\n  ```"), [pair("list", "- x")]);
    }

    #[test]
    fn quotes_hold_their_blocks() {
        assert_eq!(one("> a\n> b"), RichBlock::Quote(vec![RichBlock::Paragraph(Inline::plain("a b"))]));
        assert_eq!(kinds("> a\n>\n> - b\n> > c"), [pair("quote", "> a\n> - b\n> > c")]);
        // GitHub's alert tags are text.
        assert_eq!(kinds("> [!NOTE]\n> x"), [pair("quote", "> [!NOTE] x")]);
    }

    #[test]
    fn tables_with_their_alignments() {
        let source = "| name | size | x |\n| :--- | ---: | :-: |\n| a | 1 |\n| b | 2 | 3 | 4 |";
        let RichBlock::Table(table) = one(source) else { panic!() };
        assert_eq!(table.columns(), [ColumnAlign::Start, ColumnAlign::End, ColumnAlign::Center]);
        assert_eq!(table.head(), [Inline::plain("name"), Inline::plain("size"), Inline::plain("x")]);
        assert_eq!(table.rows()[0], [Inline::plain("a"), Inline::plain("1"), Inline::default()]);
        assert_eq!(table.rows()[1], [Inline::plain("b"), Inline::plain("2"), Inline::plain("3")]);
        assert_eq!(kinds(source), [pair("table", "name | size | x\na | 1 | \nb | 2 | 3")]);
        let RichBlock::Table(table) = one("| **a** |\n| --- |\n| `b` |") else { panic!() };
        assert_eq!(runs(&table.head()[0]), [("a".to_string(), style(|s| s.strong = true))]);
        assert_eq!(runs(&table.rows()[0][0]), [("b".to_string(), style(|s| s.code = true))]);
    }

    #[test]
    fn rules() {
        assert_eq!(kinds("a\n\n---\n\nb"), [pair("paragraph", "a"), pair("rule", ""), pair("paragraph", "b")]);
        assert_eq!(one("***"), RichBlock::Rule);
    }

    #[test]
    fn emphasis_strong_strikethrough_and_inline_code() {
        let inline = para("Run **cargo test** and *read* the ~~old~~ `log` ***both***");
        assert_eq!(inline.text().as_ref(), "Run cargo test and read the old log both");
        assert_eq!(
            runs(&inline),
            [
                ("Run ".to_string(), RunStyle::default()),
                ("cargo test".to_string(), style(|s| s.strong = true)),
                (" and ".to_string(), RunStyle::default()),
                ("read".to_string(), style(|s| s.emphasis = true)),
                (" the ".to_string(), RunStyle::default()),
                ("old".to_string(), style(|s| s.strike = true)),
                (" ".to_string(), RunStyle::default()),
                ("log".to_string(), style(|s| s.code = true)),
                (" ".to_string(), RunStyle::default()),
                ("both".to_string(), style(|s| (s.strong, s.emphasis) = (true, true))),
            ]
        );
        assert_eq!(runs(&para("**a `b`**"))[1], ("b".to_string(), style(|s| (s.strong, s.code) = (true, true))));
    }

    #[test]
    fn links_and_email_autolinks() {
        let inline = para("[docs](https://example.com/docs) <https://example.com> <dev@example.com> [r][d]\n\n[d]: https://r.example");
        assert_eq!(
            links_of(&inline),
            [
                ("docs".into(), "https://example.com/docs".into(), Some("https://example.com/docs".into())),
                ("https://example.com".into(), "https://example.com".into(), None),
                ("dev@example.com".into(), "mailto:dev@example.com".into(), Some("mailto:dev@example.com".into())),
                ("r".into(), "https://r.example".into(), Some("https://r.example".into())),
            ]
        );
        assert_eq!(inline.text().as_ref(), "docs https://example.com dev@example.com r");
        // An empty link shows its target.
        assert_eq!(links_of(&para("[](https://x.example)")), [("https://x.example".into(), "https://x.example".into(), None)]);
        // Styled link text keeps its styles.
        let inline = para("[**a** b](https://x.example)");
        assert_eq!(runs(&inline)[0], ("a".to_string(), style(|s| s.strong = true)));
        assert_eq!(links_of(&inline)[0].0, "a b");
    }

    #[test]
    fn html_is_text_as_written() {
        let inline = para("a <b>bold</b> claim <script>x()</script>");
        assert_eq!(inline.text().as_ref(), "a <b>bold</b> claim <script>x()</script>");
        assert!(inline.runs().iter().all(|(_, style)| !style.strong), "{inline:?}");
        assert_eq!(kinds("<div>\n<b>x</b>\n</div>\n\nafter"), [pair("paragraph", "<div>\n<b>x</b>\n</div>"), pair("paragraph", "after")]);
        assert_eq!(kinds("<!-- note -->"), [pair("paragraph", "<!-- note -->")]);
    }

    #[test]
    fn images_are_muted_text_linked_to_their_whole_target() {
        let inline = para("see ![chart](https://example.com/c.png) now");
        assert_eq!(inline.text().as_ref(), "see [image: chart] https://example.com/c.png now");
        let muted = style(|s| s.muted = true);
        assert_eq!(runs(&inline)[1], ("[image: chart] https://example.com/c.png".to_string(), muted));
        assert_eq!(
            links_of(&inline),
            [(
                "[image: chart] https://example.com/c.png".into(),
                "https://example.com/c.png".into(),
                Some("https://example.com/c.png".into())
            )]
        );
        let long = format!("data:image/png;base64,{}", "A".repeat(500));
        let inline = para(&format!("![x *y*]({long})"));
        let cut: String = long.chars().take(120).collect();
        assert_eq!(inline.text().as_ref(), format!("[image: x y] {cut}…"));
        assert_eq!(inline.links()[0].target.as_ref(), long);
        // Inside a link the link's target is the one pressed.
        let inline = para("[![a](https://i.example/a.png)](https://example.com)");
        assert_eq!(links_of(&inline).len(), 1);
        assert_eq!(inline.links()[0].target.as_ref(), "https://example.com");
    }

    #[test]
    fn footnotes_math_and_smart_quotes_stay_as_written() {
        assert_eq!(kinds("See [^1]\n\n[^1]: the note"), [pair("paragraph", "See [^1]"), pair("paragraph", "[^1]: the note")]);
        assert_eq!(kinds("$x^2$ and $$y$$"), [pair("paragraph", "$x^2$ and $$y$$")]);
        assert_eq!(kinds("\"quoted\" -- 'it's' ..."), [pair("paragraph", "\"quoted\" -- 'it's' ...")]);
        assert_eq!(kinds("# H {#id}"), [pair("heading:1", "H {#id}")]);
        assert_eq!(kinds("H~2~O ^x^"), [pair("paragraph", "H~2~O ^x^")]);
    }

    #[test]
    fn bare_urls_link_in_plain_text_only() {
        let inline = para("see https://example.com/a for more");
        assert_eq!(links_of(&inline), [("https://example.com/a".into(), "https://example.com/a".into(), None)]);
        let inline = para("(see https://example.com/a), and https://b.example/x_(y).");
        assert_eq!(
            links_of(&inline).into_iter().map(|(shown, ..)| shown).collect::<Vec<_>>(),
            ["https://example.com/a", "https://b.example/x_(y)"]
        );
        assert_eq!(links_of(&para("[https://example.com/a]")).len(), 1);
        assert_eq!(links_of(&para("run `https://example.com` now")), []);
        assert!(block_links(&one("```\nhttps://example.com\n```")).is_empty());
        assert!(block_links(&one("    https://example.com")).is_empty());
        let inline = para("[see https://a.example](https://b.example)");
        assert_eq!(links_of(&inline), [("see https://a.example".into(), "https://b.example".into(), Some("https://b.example".into()))]);
        assert_eq!(links_of(&para("www.example.com and a@example.com")), []);
        // Across styles and in a list.
        assert_eq!(links_of(&para("**https://example.com/a**")).len(), 1);
        let RichBlock::List { items, .. } = one("- https://example.com/a_b_c") else { panic!() };
        let RichBlock::Paragraph(inline) = &items[0].blocks[0] else { panic!() };
        assert_eq!(links_of(inline), [("https://example.com/a_b_c".into(), "https://example.com/a_b_c".into(), None)]);
        // Multi-byte text before a URL keeps the ranges on char boundaries.
        let inline = para("é → https://example.com/ü ok");
        assert_eq!(links_of(&inline)[0].0, "https://example.com/ü");
    }

    #[test]
    fn nesting_past_max_depth_is_kept_as_paragraphs() {
        let quotes = format!("{}deep", "> ".repeat(20));
        let parts = render(&quotes);
        assert_eq!(parts.len(), 1);
        check(&parts[0].block, 0);
        let mut block = &*parts[0].block;
        let mut depth = 0;
        while let RichBlock::Quote(blocks) = block {
            depth += 1;
            block = &blocks[0];
        }
        assert_eq!(depth, MAX_DEPTH);
        assert_eq!(block, &RichBlock::Paragraph(Inline::plain("deep")));

        let lists = format!("{}x\n{}y", "- ".repeat(20), "  ".repeat(19));
        let parts = render(&lists);
        check(&parts[0].block, 0);
        let mut block = &*parts[0].block;
        let mut depth = 0;
        while let RichBlock::List { items, .. } = block {
            depth += 1;
            block = &items[0].blocks[0];
        }
        assert_eq!(depth, MAX_DEPTH);
        assert!(matches!(block, RichBlock::Paragraph(_)), "{block:?}");
    }

    #[test]
    fn a_table_past_max_columns_is_its_source_as_code() {
        let head = format!("|{}\n|{}\n|{}", " h |".repeat(MAX_COLUMNS + 1), " - |".repeat(MAX_COLUMNS + 1), " c |".repeat(MAX_COLUMNS + 1));
        let source = format!("before\n\n{head}\n\nafter");
        let parts = render(&source);
        assert_eq!(parts.len(), 3);
        let RichBlock::Code(code) = &*parts[1].block else { panic!("{parts:?}") };
        assert_eq!(code.label(), None);
        assert_eq!(code.copy_text().trim_end(), head);
        assert_eq!(kind_word(&parts[2].block), "paragraph");
        let fits = format!("|{}\n|{}", " h |".repeat(MAX_COLUMNS), " - |".repeat(MAX_COLUMNS));
        assert!(matches!(one(&fits), RichBlock::Table(table) if table.width() == MAX_COLUMNS));
    }

    /// Awkward inputs; every prefix of each must render.
    fn corpus() -> Vec<String> {
        vec![
            "```rust\nfn main() {\n".into(),
            "**unclosed *emphasis ~~strike `code".into(),
            "- ".repeat(100) + "x",
            "> ".repeat(100) + "x",
            "1. ".repeat(100) + "x",
            format!("|{}\n|{}\n|{}", " a |".repeat(100), " - |".repeat(100), " b |".repeat(100)),
            "| a | b |\n| - | - |\n| c".into(),
            "<div>\n<script>alert(1)</script>\n<b>x".into(),
            "a\0b\0\0[\0](\0)".into(),
            "line\r\n\r\n- item\r\n  more\r\n```\r\ncode\r\n".into(),
            "\tcode\n\t\tmore\n- a\tb".into(),
            "![img](".into(),
            "[a](b \"t".into(),
            "[x][y]\n\n[y]: <".into(),
            "&#0; &#xD800; &amp &nbsp; \\".into(),
            "> - [ ] task\n>   ```\n>   code".into(),
            "- a\n\n  > b\n  >\n  > ```\n  > c".into(),
            "# \n## #\nsetext\n===\n---\n***\n___".into(),
            "<https://a.example> <a@b.example> https://c.example/(x) [https://d](e)".into(),
            "é🎉 **ü** `ß` [ñ](https://ñ.example) ![ü](ü)".into(),
            "[^1]\n\n[^1]: note\n$x$ $$y$$ \"q\"".into(),
            "*a **b *c* d** e*".into(),
            "- a\n- b\n\n\n- c\n  1. d\n     - [x] e".into(),
        ]
    }

    /// OpenSpec change `agents-absorb-cost` decision 8: a reference used
    /// many times holds one target, which its tooltip shares.
    #[test]
    fn a_reference_used_many_times_shares_one_target() {
        let source = format!("{}\n\n[d]: https://example.com/docs", "[a][d] ".repeat(100));
        let inline = para(&source);
        let links = inline.links();
        assert_eq!(links.len(), 100);
        let first = links[0].target.as_ptr();
        for link in links {
            assert_eq!(link.target.as_ref(), "https://example.com/docs");
            assert_eq!(link.target.as_ptr(), first, "one target");
            let tooltip = link.tooltip.as_ref().expect("its text differs from its target");
            assert_eq!(tooltip.as_ptr(), first, "the tooltip is the target");
        }
    }

    #[test]
    fn every_prefix_of_awkward_input_renders() {
        for source in corpus() {
            for end in (0..=source.len()).filter(|end| source.is_char_boundary(*end)) {
                renders_cleanly(&source[..end]);
            }
        }
    }

    #[test]
    fn random_markdown_renders() {
        let alphabet: Vec<&str> = vec![
            "*", "_", "`", "~", "#", ">", "-", "+", "=", "|", ":", "[", "]", "(", ")", "!", "<", ">", "\\", "\n", "\n\n",
            " ", "  ", "\t", "1.", "a", "é", "&", ";", "```", "- [ ] ", "https://x.example/", "<b>", "\r\n", "\0", "🎉",
        ];
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..10_000 {
            let len = (next() % 40) as usize;
            let source: String = (0..len).map(|_| alphabet[(next() % alphabet.len() as u64) as usize]).collect();
            renders_cleanly(&source);
        }
    }

    fn here(windows: bool) -> impl Fn(&str) -> Plan {
        move |uri| plan(uri, "thishost", windows)
    }

    #[test]
    fn link_actions_follow_the_terminals_plan() {
        let linux = here(false);
        let action = |target: &str| link_action(target, linux(target));
        assert_eq!(action("https://example.com"), LinkAction::Open);
        assert_eq!(action("HTTPS://EXAMPLE.COM"), LinkAction::Open);
        assert_eq!(action("http://example.com"), LinkAction::Open);
        assert_eq!(action("mailto:dev@example.com"), LinkAction::Confirm);
        assert_eq!(action("ftp://example.com/x"), LinkAction::Confirm);
        assert_eq!(action("file:///tmp/x"), LinkAction::Confirm);
        assert_eq!(action("javascript:void"), LinkAction::Refuse(Refusal::Scheme("javascript".into())));
        assert_eq!(action("file://otherhost/share/x"), LinkAction::Refuse(Refusal::OtherHost("otherhost".into())));
        assert_eq!(action("no scheme"), LinkAction::Refuse(Refusal::NoScheme));
        let windows = here(true);
        let action = |target: &str| link_action(target, windows(target));
        assert_eq!(action("file:///C:/x"), LinkAction::Confirm, "a Reveal confirms");
        assert_eq!(action("file:///etc/hosts"), LinkAction::Refuse(Refusal::NoDrive));
        // Every plan variant, whatever the target says.
        assert_eq!(link_action("https://x", Plan::Open("https://x".into())), LinkAction::Open);
        assert_eq!(link_action("https://x", Plan::Reveal("C:\\x".into())), LinkAction::Open);
        assert_eq!(link_action("ftp://x", Plan::Open("ftp://x".into())), LinkAction::Confirm);
        assert_eq!(link_action("https://x", Plan::Refuse(Refusal::NoDrive)), LinkAction::Refuse(Refusal::NoDrive));
    }

    #[test]
    fn action_words() {
        let words: Vec<&str> = [
            LinkAction::Open,
            LinkAction::Confirm,
            LinkAction::Refuse(Refusal::NoScheme),
            LinkAction::Refuse(Refusal::Scheme("javascript".into())),
            LinkAction::Refuse(Refusal::OtherHost("h".into())),
            LinkAction::Refuse(Refusal::NoDrive),
        ]
        .iter()
        .map(action_word)
        .collect();
        assert_eq!(words, ["open", "confirm", "refuse:no-scheme", "refuse:scheme", "refuse:other-host", "refuse:no-drive"]);
    }

    #[test]
    fn the_dumps_kind_words() {
        let code = |label: Option<&str>| {
            RichBlock::Code(Code::new(label.map(|l| l.to_string().into()), "x\n".into()))
        };
        assert_eq!(kind_word(&code(Some("c++ \"x\""))), "code:c++x");
        assert_eq!(kind_word(&code(Some("C#"))), "code:C#");
        assert_eq!(kind_word(&code(Some("objective-c.v2_x"))), "code:objective-c.v2_x");
        assert_eq!(kind_word(&code(Some("\"é\""))), "code");
        assert_eq!(kind_word(&code(None)), "code");
        assert_eq!(kind_word(&RichBlock::Paragraph(Inline::default())), "paragraph");
        assert_eq!(kind_word(&RichBlock::Heading { level: HeadingLevel::H3, text: Inline::default() }), "heading:3");
        assert_eq!(kind_word(&RichBlock::List { kind: ListKind::Bullet, items: Vec::new() }), "list");
        assert_eq!(kind_word(&RichBlock::Quote(Vec::new())), "quote");
        assert_eq!(kind_word(&RichBlock::Table(Table::new(Vec::new(), Vec::new(), Vec::new()))), "table");
        assert_eq!(kind_word(&RichBlock::Rule), "rule");
        // A fence's info string as written gives the label's first word.
        assert_eq!(kinds("``` c++ \"x\"\ny\n```"), [pair("code:c++", "y\n")]);
    }

    #[test]
    fn the_dumps_shown_text() {
        assert_eq!(shown_text(&one("a *b* `c`")), "a b c");
        assert_eq!(shown_text(&one("```\n  x\n\ny\n```")), "  x\n\ny\n");
        assert_eq!(shown_text(&one("- a\n  - b\n    - c\n- d")), "- a\n  - b\n    - c\n- d");
        assert_eq!(shown_text(&one("7. a\n8. [x] b")), "7. a\n8. [x] b");
        assert_eq!(shown_text(&one("> a\n>\n> b")), "> a\n> b");
        assert_eq!(shown_text(&one("| a | b |\n| - | - |\n| 1 | 2 |")), "a | b\n1 | 2");
        assert_eq!(shown_text(&RichBlock::Rule), "");
        // The dump escapes quotes and line breaks with `{:?}`.
        let text = shown_text(&one("say \"hi\"  \nthere"));
        assert_eq!(format!("{text:?}"), "\"say \\\"hi\\\"\\nthere\"");
    }

    #[test]
    fn links_in_document_order_through_lists_quotes_and_tables() {
        let block = one("- [a](https://a.example)\n  > [b](https://b.example) https://c.example");
        let found: Vec<(&str, &str)> = block_links(&block).into_iter().map(|(link, text)| (link.target.as_ref(), text)).collect();
        assert_eq!(found, [("https://a.example", "a"), ("https://b.example", "b"), ("https://c.example", "https://c.example")]);
        let table = one("| [h](https://h.example) |\n| - |\n| https://r.example |");
        assert_eq!(block_links(&table).len(), 2);
    }

    #[test]
    fn the_last_code_block_at_any_depth() {
        assert_eq!(last_code(&one("```\na\n```")).map(Code::copy_text).as_deref(), Some("a\n"));
        assert_eq!(last_code(&one("- ```\n  a\n  ```\n- > ```\n  > b\n  > ```")).map(Code::copy_text).as_deref(), Some("b\n"));
        assert_eq!(last_code(&one("plain")), None);
    }

    // OpenSpec change `agents-markdown-long-blocks`, decision 2: long
    // top-level tables and lists in continuation parts.

    /// A table of `rows` body rows, `| r N | c N |`, its header `| a | b |`.
    fn long_table(rows: usize) -> String {
        let mut out = String::from("| a | b |\n| - | - |\n");
        for n in 1..=rows {
            out.push_str(&format!("| r {n} | c {n} |\n"));
        }
        out
    }

    /// The table a part draws.
    fn table_of(part: &Part) -> &Table {
        match &*part.block {
            RichBlock::Table(table) => table,
            other => panic!("not a table: {other:?}"),
        }
    }

    /// A list part's kind and number of items.
    fn list_of(part: &Part) -> (ListKind, usize) {
        match &*part.block {
            RichBlock::List { kind, items } => (*kind, items.len()),
            other => panic!("not a list: {other:?}"),
        }
    }

    #[test]
    fn a_long_table_renders_as_parts_of_fifty_rows() {
        let parts = render(&long_table(120));
        assert_eq!(parts.len(), 3, "{parts:#?}");
        let rows: Vec<usize> = parts.iter().map(|part| table_of(part).rows().len()).collect();
        assert_eq!(rows, [TABLE_ROWS, TABLE_ROWS, 20]);
        let pieces: Vec<Piece> = parts.iter().map(|part| table_of(part).piece()).collect();
        assert_eq!(pieces, [Piece::First, Piece::Middle, Piece::Last]);
        for part in &parts {
            let head: Vec<&str> = table_of(part).head().iter().map(|cell| cell.text().as_ref()).collect();
            assert_eq!(head, ["a", "b"], "every piece keeps the head, for its width");
        }
        assert_eq!(table_of(&parts[1]).rows()[0][0].text().as_ref(), "r 51");
        assert_eq!(parts.iter().map(|part| part.continues).collect::<Vec<_>>(), [false, true, true]);
        // At the bound, one part.
        let whole = render(&long_table(TABLE_ROWS));
        assert_eq!(whole.len(), 1);
        assert_eq!(table_of(&whole[0]).piece(), Piece::Whole);
        assert!(!whole[0].continues);
        assert_eq!(render(&long_table(TABLE_ROWS + 1)).len(), 2);
    }

    #[test]
    fn a_long_numbered_list_continues_its_numbers_across_parts() {
        let source: String = (0..120).map(|n| format!("{}. item {n}\n", n + 3)).collect();
        let parts = render(&source);
        let lists: Vec<(ListKind, usize)> = parts.iter().map(list_of).collect();
        assert_eq!(
            lists,
            [
                (ListKind::Numbered { start: 3 }, LIST_ITEMS),
                (ListKind::Numbered { start: 53 }, LIST_ITEMS),
                (ListKind::Numbered { start: 103 }, 20)
            ]
        );
        assert!(shown_text(&parts[1].block).starts_with("53. item 50\n"), "{}", shown_text(&parts[1].block));
        assert!(shown_text(&parts[2].block).ends_with("122. item 119"));
        assert_eq!(render(&source[..source.find("51. ").unwrap_or(0)]).len(), 1, "48 items: one part");
    }

    #[test]
    fn a_bullet_list_of_120_items_is_three_parts_of_the_same_kind() {
        let bullets: String = (0..120).map(|n| format!("- item {n}\n")).collect();
        let parts = render(&bullets);
        assert_eq!(parts.iter().map(list_of).collect::<Vec<_>>(), [(ListKind::Bullet, 50), (ListKind::Bullet, 50), (ListKind::Bullet, 20)]);
        let tasks: String = (0..120).map(|n| format!("- [{}] task {n}\n", if n % 2 == 0 { "x" } else { " " })).collect();
        let parts = render(&tasks);
        assert_eq!(parts.len(), 3);
        assert!(shown_text(&parts[1].block).starts_with("- [x] task 50\n- [ ] task 51"), "{}", shown_text(&parts[1].block));
    }

    #[test]
    fn continuation_parts_cover_the_block_in_order() {
        let list: String = (0..120).map(|n| format!("- item {n}\n")).collect();
        let source = format!("Before.\n\n{}\nBetween.\n\n{list}\nAfter.\n", long_table(120));
        let parts = render(&source);
        let whole = render_whole(&source);
        assert_eq!(whole.len(), 5, "{whole:#?}");
        assert_eq!(parts.len(), 9, "a paragraph, three table parts, a paragraph, three list parts, a paragraph");
        for (block, at) in [(&whole[1], 1), (&whole[3], 5)] {
            let run = &parts[at..at + 3];
            assert_eq!(run[0].range.start, block.range.start, "the first part starts with the block");
            assert_eq!(run[2].range.end, block.range.end, "the last ends with it");
            for pair in run.windows(2) {
                assert_eq!(pair[0].range.end, pair[1].range.start, "contiguous: {:?}", pair);
            }
            assert_eq!(run.iter().map(|part| part.continues).collect::<Vec<_>>(), [false, true, true]);
        }
        assert_eq!(&source[parts[2].range.clone()][..9], "| r 51 | ", "a part starts at its first row");
        assert_eq!(&source[parts[6].range.clone()][..9], "- item 50", "or its first item");
        for at in [0, 4, 8] {
            assert_eq!(parts[at], Part { continues: false, ..whole[at / 2].clone() }, "other blocks are as they were");
        }
    }

    #[test]
    fn a_growing_table_keeps_its_earlier_parts() {
        let whole_text = format!("Rows:\n\n{}", long_table(120));
        let whole = render(&whole_text);
        let head_end = "Rows:\n\n| a | b |\n| - | - |\n".len();
        let ends = whole_text.match_indices('\n').map(|(at, _)| at + 1).filter(|end| *end > head_end);
        for end in ends {
            let parts = render(&whole_text[..end]);
            let kept = parts.len().saturating_sub(2);
            assert_eq!(parts[..kept], whole[..kept], "the prefix to {end}");
            for part in &parts[1..] {
                assert_eq!(part.tables, [7], "the one table, by its start, which doesn't move as it grows");
            }
        }
    }

    #[test]
    fn a_nested_list_and_a_table_in_a_quote_stay_whole() {
        let nested: String = (0..120).map(|n| format!("  - inner {n}\n")).collect();
        let parts = render(&format!("- outer\n{nested}- last\n"));
        assert_eq!(parts.len(), 1, "a top-level list of two items");
        let quoted: String = long_table(120).lines().map(|line| format!("> {line}\n")).collect();
        let parts = render(&quoted);
        assert_eq!(parts.len(), 1);
        assert_eq!(kind_word(&parts[0].block), "quote");
        // A thought's or a tool text item's Markdown isn't split.
        assert_eq!(render_whole(&long_table(120)).len(), 1);
        assert_eq!(table_of(&render_whole(&long_table(120))[0]).piece(), Piece::Whole);
    }

    #[test]
    fn a_split_tables_shown_text_is_the_whole_tables() {
        let source = long_table(120);
        let joined = render(&source).iter().map(|part| shown_text(&part.block)).collect::<Vec<_>>().join("\n");
        assert_eq!(joined, shown_text(&render_whole(&source)[0].block));
        assert_eq!(joined.matches("a | b").count(), 1, "the head once");
        let list: String = (0..120).map(|n| format!("{}. item\n", n + 1)).collect();
        let joined = render(&list).iter().map(|part| shown_text(&part.block)).collect::<Vec<_>>().join("\n");
        assert_eq!(joined, shown_text(&render_whole(&list)[0].block));
    }

    #[test]
    fn a_continued_table_piece_lists_its_rows_links_only() {
        let mut source = String::from("| [h](https://h.example) | b |\n| - | - |\n");
        for n in 1..=120 {
            source.push_str(&format!("| r {n} | {} |\n", if n == 60 { "https://r.example" } else { "c" }));
        }
        let targets: Vec<String> = render(&source)
            .iter()
            .flat_map(|part| block_links(&part.block).into_iter().map(|(link, _)| link.target.to_string()).collect::<Vec<_>>())
            .collect();
        assert_eq!(targets, ["https://h.example", "https://r.example"]);
    }

    /// `debug-pointer-hook`: a part's place is its group as the dump
    /// numbers `part=P` (a long list's parts one group), and its items are
    /// counted on from the group's earlier parts'.
    #[test]
    fn a_long_lists_later_parts_count_their_items_on_from_its_first() {
        let mut source = String::from("See [a](https://a.example).\n\n");
        for n in 0..60 {
            source.push_str(&format!("- [l{n}](https://l.example/{n})\n"));
        }
        source.push_str("\n```\ncode\n```\n");
        let parts = render(&source);
        assert_eq!(parts.iter().map(|part| part.continues).collect::<Vec<_>>(), [false, false, true, false]);
        let places = part_places(&parts);
        let place = |group, codes, links, texts| PartPlace { group, codes, tables: 0, links, citations: 0, texts };
        // Each item is one text (`agents-chat-selection`).
        let places_wanted = [place(0, 0, 0, 0), place(1, 0, 0, 0), place(1, 0, LIST_ITEMS, LIST_ITEMS), place(2, 0, 0, 0)];
        assert_eq!(places, places_wanted);
        assert_eq!(code_count(&parts[3].block), 1);
        assert!(part_places(&[]).is_empty());
    }

    // OpenSpec change `agents-table-copy`, decision 1: the walk records
    // each table it draws as a grid.

    /// Each part's tables, as the line each starts at.
    fn tables_of<'a>(source: &'a str, parts: &[Part]) -> Vec<Vec<&'a str>> {
        let line = |start: &usize| source[*start..].lines().next().unwrap_or_default();
        parts.iter().map(|part| part.tables.iter().map(line).collect()).collect()
    }

    #[test]
    fn each_table_drawn_as_a_grid_is_recorded_in_document_order() {
        let source = "| a |\n| - |\n| 1 |\n\n> | q |\n> | - |\n> | 2 |\n\n- | l |\n  | - |\n  | 3 |\n- | m |\n  | - |\n  | 4 |\n\nplain\n";
        let parts = render(source);
        let found = tables_of(source, &parts);
        assert_eq!(found.len(), 4, "a table, a quote, a list, a paragraph: {parts:#?}");
        assert_eq!(found[0], ["| a |"]);
        assert_eq!(found[1].len(), 1, "the quoted table");
        assert!(found[1][0].contains("| q |"), "{found:?}");
        assert_eq!(found[2].len(), 2, "both tables of the list, in order: {found:?}");
        assert!(found[2][0].contains("| l |") && found[2][1].contains("| m |"), "{found:?}");
        assert!(found[3].is_empty(), "a paragraph holds none");
        for part in &parts {
            assert_eq!(part.tables.len(), table_count(&part.block), "{part:?}");
        }
    }

    #[test]
    fn a_table_past_the_column_limit_is_not_recorded() {
        let wide = |columns: usize| {
            let row = |cell: &str| format!("|{}\n", format!(" {cell} |").repeat(columns));
            format!("{}{}{}", row("h"), row("-"), row("x"))
        };
        let source = format!("{}\n| a |\n| - |\n| 1 |\n", wide(MAX_COLUMNS + 1));
        let parts = render(&source);
        assert_eq!(parts.len(), 2, "{parts:#?}");
        assert!(matches!(&*parts[0].block, RichBlock::Code(_)), "drawn as code");
        assert!(parts[0].tables.is_empty());
        assert_eq!(tables_of(&source, &parts)[1], ["| a |"]);
        let source = wide(MAX_COLUMNS);
        assert_eq!(render(&source)[0].tables.len(), 1, "exactly the limit is a grid");
    }

    #[test]
    fn every_part_of_a_long_table_holds_its_one_start() {
        let source = long_table(1000);
        let parts = render(&source);
        assert_eq!(parts.len(), 1000_usize.div_ceil(TABLE_ROWS));
        for part in &parts {
            assert_eq!(part.tables, [0], "{:?}", part.range);
        }
        // A thought keeps the table whole, with the same start.
        assert_eq!(render_whole(&source)[0].tables, [0]);
    }

    #[test]
    fn a_long_lists_tables_go_to_the_run_that_holds_them() {
        let mut source = String::new();
        for n in 0..(LIST_ITEMS + 10) {
            source.push_str(&format!("- item {n}\n"));
            if n == 3 || n == LIST_ITEMS + 5 {
                source.push_str(&format!("\n  | t{n} |\n  | - |\n  | x |\n\n"));
            }
        }
        let parts = render(&source);
        assert_eq!(parts.len(), 2, "{parts:#?}");
        let found = tables_of(&source, &parts);
        assert_eq!((found[0].len(), found[1].len()), (1, 1), "{found:?}");
        assert!(found[0][0].contains("| t3 |"), "{found:?}");
        assert!(found[1][0].contains(&format!("| t{} |", LIST_ITEMS + 5)), "{found:?}");
    }

    #[test]
    fn the_tables_of_a_group_are_counted_on_from_its_earlier_parts() {
        let mut source = String::new();
        for n in 0..(LIST_ITEMS + 10) {
            source.push_str(&format!("- item {n}\n"));
            if n == 3 || n == LIST_ITEMS + 5 {
                source.push_str(&format!("\n  | t{n} |\n  | - |\n  | x |\n\n"));
            }
        }
        let places = part_places(&render(&source));
        assert_eq!(places.iter().map(|place| place.tables).collect::<Vec<_>>(), [0, 1]);
        // A long table's buttons are under its last piece, so no piece
        // before it adds one, and the table after it starts its group.
        let places = part_places(&render(&format!("{}\n| z |\n| - |\n| 1 |\n", long_table(120))));
        assert_eq!(places.iter().map(|place| (place.group, place.tables)).collect::<Vec<_>>(), [(0, 0), (0, 0), (0, 0), (1, 0)]);
    }

    /// The buttons are under a whole table's and a split table's last
    /// piece, counted at any depth.
    #[test]
    fn the_tables_with_buttons_are_the_whole_ones_and_the_last_pieces() {
        let parts = render(&long_table(120));
        let counts: Vec<usize> = parts.iter().map(|part| table_count(&part.block)).collect();
        assert_eq!(counts, [0, 0, 1], "the first and the middle have none, the last has them: {parts:#?}");
        assert_eq!(render_whole(&long_table(120)).iter().map(|part| table_count(&part.block)).collect::<Vec<_>>(), [1]);
        let nested = render("- | l |\n  | - |\n  | 3 |\n\n> | q |\n> | - |\n> | 2 |\n");
        assert_eq!(nested.iter().map(|part| table_count(&part.block)).collect::<Vec<_>>(), [1, 1]);
    }

    /// Streaming a message in chunks gives the tables a whole render gives.
    #[test]
    fn streaming_a_table_in_chunks_ends_with_the_whole_texts_tables() {
        let source = format!("Intro.\n\n{}\n> | q |\n> | - |\n> | 2 |\n", long_table(130));
        let whole = render(&source);
        let mut at = 0;
        while at < source.len() {
            at = (at + 7).min(source.len());
            while !source.is_char_boundary(at) {
                at += 1;
            }
            let prefix = &source[..at];
            for part in render(prefix) {
                for start in &part.tables {
                    assert!(*start < prefix.len(), "a start inside the text so far: {start} of {at}");
                }
            }
        }
        assert_eq!(render(&source), whole);
        assert_eq!(whole.iter().map(|part| part.tables.len()).sum::<usize>(), whole.len() - 1, "a table per part, none in the intro");
    }

    // `table_at`: the cells as written.

    /// The one table of `source`, read.
    fn read(source: &str) -> SourceTable {
        let parts = render(source);
        let start = parts.iter().find_map(|part| part.tables.first().copied()).expect("a table");
        table_at(source, start).expect("the table")
    }

    fn sources(cells: &[SourceCell]) -> Vec<&str> {
        cells.iter().map(|cell| cell.source.as_str()).collect()
    }

    #[test]
    fn table_at_reads_each_cell_as_the_agent_wrote_it() {
        let table = read("| name | size |\n| :--- | ---: |\n| **a** \\| b | `1 | 2` |\n|  | x |\n| short |\n| long | row | extra |\n");
        assert_eq!(table.aligns, [Align::Left, Align::Right]);
        assert_eq!(sources(&table.head), ["name", "size"]);
        assert_eq!(sources(&table.rows[0]), ["**a** \\| b", "`1"], "an unescaped pipe in code ends the cell");
        assert_eq!(sources(&table.rows[1]), ["", "x"], "an empty cell");
        assert_eq!(sources(&table.rows[2]), ["short", ""], "a short row is padded");
        assert_eq!(sources(&table.rows[3]), ["long", "row"], "an extra cell is dropped");
        assert_eq!(table.rows.len(), 4);
    }

    /// The HTML of the one table of `source` (`table_copy::table_html`).
    fn html_of(source: &str) -> String {
        crate::agent::table_copy::table_html(&read(source))
    }

    /// The `href` values of `html`'s `a` elements.
    fn hrefs(html: &str) -> Vec<&str> {
        html.split("<a href=\"").skip(1).map(|rest| rest.split('"').next().unwrap_or_default()).collect()
    }

    /// A bare URL in a cell, which the conversation draws as a link, is a
    /// link in the HTML, behind the same scheme rule as `[text](url)`.
    #[test]
    fn a_bare_url_in_a_cell_is_a_link_in_the_html() {
        let html = html_of("| u |\n| - |\n| https://example.com/x?a=1&b=2 |\n| see https://e.example/y, then **bold** |\n| `https://code.example` |\n| [t](https://l.example) https://after.example |\n");
        assert_eq!(
            hrefs(&html),
            ["https://example.com/x?a=1&amp;b=2", "https://e.example/y", "https://l.example", "https://after.example"],
            "{html}"
        );
        assert!(html.contains("<td><a href=\"https://example.com/x?a=1&amp;b=2\">https://example.com/x?a=1&amp;b=2</a></td>"), "{html}");
        assert!(html.contains("<td>see <a href=\"https://e.example/y\">https://e.example/y</a>, then <strong>bold</strong></td>"), "{html}");
        assert!(html.contains("<td><code>https://code.example</code></td>"), "code stays code: {html}");
        // As on screen: not in the head's link text either way, and an email
        // is mailto.
        let html = html_of("| mail me at a@b.example or https://x.example |\n| - |\n");
        assert!(hrefs(&html).iter().all(|href| href.starts_with("https://") || href.starts_with("mailto:")), "{html}");
    }

    /// A reference link's label is kept as written in the Markdown, its
    /// definition (elsewhere in the message) left behind, and the HTML
    /// holds the link.
    #[test]
    fn a_reference_link_copies_as_written_and_as_a_link() {
        let source = "| h |\n| - |\n| [docs][d] |\n\n[d]: https://e.example/d\n";
        assert_eq!(crate::agent::table_copy::table_markdown(&read(source)), "| h |\n| --- |\n| [docs][d] |\n");
        assert!(html_of(source).contains("<td><a href=\"https://e.example/d\">docs</a></td>"));
    }

    /// Hostile bare URLs: only `http`, `https`, and `mailto` become an `a`,
    /// and nothing in or after the URL becomes markup.
    #[test]
    fn hostile_bare_urls_stay_text_or_safe_links() {
        let cells = [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "ssh://host.example/",
            "vbscript:msgbox(1)",
            "HTTPS://UP.EXAMPLE/X",
            "https://e.example/\"onmouseover=\"alert(1)",
            "https://e.example/?a=<script>x</script>&b='c'",
            "http://e.example/<img src=x onerror=alert(1)>",
            "https://e.example/&quot;&gt;&lt;script&gt;",
            "https://e.example/\u{202e}evil",
            "https://e.example/a\u{0}b",
            "http:javascript:alert(1)",
            "see javascript:alert(1) and https://ok.example/",
        ];
        for cell in cells {
            let html = html_of(&format!("| c |\n| - |\n| {} |\n", cell.replace('|', "\\|")));
            assert!(!html.contains("<script") && !html.contains("<img"), "{cell}: {html}");
            for href in hrefs(&html) {
                let lower = href.to_ascii_lowercase();
                assert!(
                    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:"),
                    "{cell}: a link to {href}: {html}"
                );
                assert!(!href.contains('"') && !href.contains('<') && !href.contains('>'), "{cell}: {href}: {html}");
            }
            // Every element with an attribute is an `a` with an href alone.
            for tag in html.split('<').skip(1) {
                let tag = tag.split('>').next().unwrap_or_default();
                if tag.contains(' ') {
                    assert!(tag.starts_with("a href=\"") && tag.matches('"').count() == 2, "{cell}: <{tag}>: {html}");
                }
            }
        }
    }

    /// Only the spaces and tabs a table's pipes are padded with are trimmed:
    /// a no-break or wide space at a cell's edge is the cell's.
    #[test]
    fn table_at_keeps_no_break_and_wide_spaces_at_a_cells_edges() {
        let table = read("| \u{a0}sub | x\u{3000} |\n| - | - |\n| \u{a0} | 1\t |\n");
        assert_eq!(sources(&table.head), ["\u{a0}sub", "x\u{3000}"]);
        assert_eq!(sources(&table.rows[0]), ["\u{a0}", "1"], "spaces and tabs go");
    }

    #[test]
    fn table_at_reads_a_table_in_a_quote_and_a_list_without_their_markers() {
        let table = read("> | a | b |\n> | - | - |\n> | 1 | 2 |\n");
        assert_eq!((sources(&table.head), sources(&table.rows[0])), (vec!["a", "b"], vec!["1", "2"]));
        let table = read("- | a | b |\n  | - | - |\n  | 1 | 2 |\n");
        assert_eq!((sources(&table.head), sources(&table.rows[0])), (vec!["a", "b"], vec!["1", "2"]));
        let table = read("1. > | a |\n   > | - |\n   > | 1 |\n");
        assert_eq!((sources(&table.head), sources(&table.rows[0])), (vec!["a"], vec!["1"]));
    }

    #[test]
    fn table_at_finds_the_table_by_its_start_and_only_then() {
        let source = "| a |\n| - |\n| 1 |\n\ntext\n\n| b |\n| - |\n| 2 |\n";
        let parts = render(source);
        let (first, second) = (parts[0].tables[0], parts[2].tables[0]);
        assert_eq!(sources(&table_at(source, first).unwrap().head), ["a"]);
        assert_eq!(sources(&table_at(source, second).unwrap().head), ["b"]);
        assert_eq!(table_at(source, 1), None, "inside a table, not at its start");
        assert_eq!(table_at(source, source.len()), None, "the text's end");
        assert_eq!(table_at("no table", 0), None);
        assert_eq!(table_at("", 0), None);
        assert_eq!(table_at(source, 1000), None, "a start past the text");
        // Text that has grown since the start was recorded: the last table
        // reads to its end now, the first as it was.
        let grown = format!("{source}| 3 |\n");
        assert_eq!(table_at(&grown, first).map(|table| table.rows.len()), Some(1));
        assert_eq!(table_at(&grown, second).map(|table| table.rows.len()), Some(2), "the last table's new row is in it");
    }

    #[test]
    fn table_at_reads_inline_content_flat() {
        let table = read(
            "| h |\n| - |\n| **b** *i* ~~s~~ `c` [l](https://x.example) ![alt *x*](p.png) a<br>b <br/><BR /><i>x</i> |\n",
        );
        let items = &table.rows[0][0].items;
        let text = |s: &str| CellItem::Text(s.to_string());
        let wrapped = |wrap: Wrap, inner: &str| [CellItem::Start(wrap), text(inner), CellItem::End];
        let mut want = Vec::new();
        want.extend(wrapped(Wrap::Strong, "b"));
        want.push(text(" "));
        want.extend(wrapped(Wrap::Emphasis, "i"));
        want.push(text(" "));
        want.extend(wrapped(Wrap::Strike, "s"));
        want.extend([text(" "), CellItem::Code("c".into()), text(" ")]);
        want.extend(wrapped(Wrap::Link("https://x.example".into()), "l"));
        want.extend([text(" "), text("alt x"), text(" "), text("a"), CellItem::Break, text("b "), CellItem::Break, CellItem::Break]);
        want.extend([text("<i>"), text("x"), text("</i>")]);
        // Adjacent text events are separate items; only their concatenation matters.
        let merge = |items: &[CellItem]| {
            let mut out: Vec<CellItem> = Vec::new();
            for item in items {
                match (out.last_mut(), item) {
                    (Some(CellItem::Text(last)), CellItem::Text(more)) => last.push_str(more),
                    _ => out.push(item.clone()),
                }
            }
            out
        };
        assert_eq!(merge(items), merge(&want));
    }

    #[test]
    fn table_at_reads_one_table_of_a_thousand_rows() {
        let source = long_table(1000);
        let table = read(&source);
        assert_eq!(table.rows.len(), 1000);
        assert_eq!(sources(&table.rows[999]), ["r 1000", "c 1000"]);
    }
}
