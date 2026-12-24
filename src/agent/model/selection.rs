//! The conversation's selection (OpenSpec change `agents-chat-selection`,
//! decisions 1, 5, 6 and 8): two points held by identity (an entry, its
//! drawn part, a text in the part's walk and a byte offset), what a press,
//! a drag and a release do to them, the range each drawn block paints,
//! what a copy gives, and how the selection follows the list as it
//! changes.
//!
//! Pure: it reads the list's blocks it is given and nothing else, and
//! writes nothing anywhere (a release copies nothing, decision 11).

use std::ops::Range;

use brindle_ui::{LeafKind, TextLeaf, leaf_copy_text, text_leaves};
use gpui::SharedString;
use brindle_ui::primitives::text_selection::{floor_char, word_bounds};

pub use brindle_ui::Granularity;

use super::{Block, BlockBody};
use crate::agent::transcript::EntryId;

/// Where a selected text is drawn (OpenSpec change
/// `agents-user-bubble-one-part`, decision 6): in the conversation, or in
/// the zone's sheet, which shows a user message whole as one text. The zone
/// has one selection, so it is in one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    Chat,
    Sheet,
}

/// A place in the conversation: entry `entry`'s drawn part `part`, the
/// part's text `text` in its walk order ([`block_leaves`]), and a byte
/// offset in that text; or, in `place` [`Place::Sheet`], in the text of the
/// sheet's message (part and text 0). Points order as the conversation
/// reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChatPoint {
    pub place: Place,
    pub entry: EntryId,
    pub part: usize,
    pub text: usize,
    pub offset: usize,
}

impl ChatPoint {
    fn at(self, offset: usize) -> ChatPoint {
        ChatPoint { offset, ..self }
    }
}

/// The conversation's selection. A drag reaches across the texts of the
/// entry it started in, never past it (decision 1, steps 1 and 2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChatSelection {
    #[default]
    None,
    /// Between a press and its release: `anchor` and `head` are the ends
    /// shown, `by` how the head snaps, and `word` the text the press took
    /// (the point twice for a single press, a double click's word), which
    /// the anchor keeps whichever way the head goes.
    Dragging { anchor: ChatPoint, head: ChatPoint, by: Granularity, word: (ChatPoint, ChatPoint) },
    /// Released, and never empty.
    Made { anchor: ChatPoint, head: ChatPoint },
}

/// The texts block `body` draws, in walk order: a user message's part is
/// one, an agent message's part and an open thought are their response's
/// ([`text_leaves`]), and nothing else is text (a closed thought draws
/// none).
pub fn block_leaves(body: &BlockBody) -> Vec<TextLeaf> {
    match body {
        BlockBody::UserText { text, chips, .. } => vec![TextLeaf {
            index: 0,
            text: text.clone(),
            kind: LeafKind::Paragraph,
            item: None,
            quote: 0,
            chips: chips.iter().map(|chip| chip.label.clone()).collect(),
        }],
        BlockBody::AgentPart { block, .. } => text_leaves([block.as_ref()]),
        BlockBody::Thought { blocks, open: true } => text_leaves(blocks.iter().map(|block| block.as_ref())),
        BlockBody::Thought { open: false, .. }
        | BlockBody::Tool { .. }
        | BlockBody::Permission { .. }
        | BlockBody::Notice { .. }
        | BlockBody::Question { .. }
        | BlockBody::Failure { .. }
        | BlockBody::Compaction { .. }
        | BlockBody::Relayed { .. }
        | BlockBody::Commentary { .. }
        | BlockBody::Sent { .. }
        | BlockBody::Subagent { .. }
        | BlockBody::SubagentMessage { .. }
        | BlockBody::Steps { .. } => Vec::new(),
    }
}

/// Whether `body` draws texts that can be selected.
fn has_texts(body: &BlockBody) -> bool {
    match body {
        BlockBody::UserText { .. } | BlockBody::AgentPart { .. } | BlockBody::Thought { open: true, .. } => true,
        BlockBody::Thought { open: false, .. }
        | BlockBody::Tool { .. }
        | BlockBody::Permission { .. }
        | BlockBody::Notice { .. }
        | BlockBody::Question { .. }
        | BlockBody::Failure { .. }
        | BlockBody::Compaction { .. }
        | BlockBody::Relayed { .. }
        | BlockBody::Commentary { .. }
        | BlockBody::Sent { .. }
        | BlockBody::Subagent { .. }
        | BlockBody::SubagentMessage { .. }
        | BlockBody::Steps { .. } => false,
    }
}

/// Entry `entry`'s blocks that draw texts, in order.
fn text_blocks(blocks: &[Block], entry: EntryId) -> impl Iterator<Item = &Block> {
    let start = blocks.partition_point(|block| block.entry < entry);
    blocks[start..].iter().take_while(move |block| block.entry == entry).filter(|block| has_texts(&block.body))
}

/// The texts of entry `entry`'s part `part`, when it draws any (a step
/// group's summary shares its first step's part number, and draws none).
fn part_leaves(blocks: &[Block], entry: EntryId, part: usize) -> Option<Vec<TextLeaf>> {
    text_blocks(blocks, entry).find(|block| block.part == part).map(|block| block_leaves(&block.body))
}

/// The string of the text `point` names, if the list draws it.
fn text_of(blocks: &[Block], point: &ChatPoint) -> Option<SharedString> {
    part_leaves(blocks, point.entry, point.part)?.get(point.text).map(|leaf| leaf.text.clone())
}

/// The first point of entry `entry`'s texts in `place`, and the last.
fn entry_ends(blocks: &[Block], entry: EntryId, place: Place) -> Option<(ChatPoint, ChatPoint)> {
    let mut texts = text_blocks(blocks, entry).filter_map(|block| {
        let leaves = block_leaves(&block.body);
        let last = leaves.last()?;
        Some((block.part, leaves.len() - 1, last.text.len()))
    });
    let (first_part, ..) = texts.next()?;
    let first = ChatPoint { place, entry, part: first_part, text: 0, offset: 0 };
    let (part, text, len) = texts.last().unwrap_or_else(|| {
        let leaves = part_leaves(blocks, entry, first_part).unwrap_or_default();
        (first_part, leaves.len().saturating_sub(1), leaves.last().map_or(0, |leaf| leaf.text.len()))
    });
    Some((first, ChatPoint { place, entry, part, text, offset: len }))
}

/// `at` held within `anchor`'s entry: a point in an earlier entry at the
/// entry's first text's start, one in a later entry at its last text's
/// end.
fn clamp(at: ChatPoint, anchor: &ChatPoint, blocks: &[Block]) -> ChatPoint {
    if at.entry == anchor.entry {
        return at;
    }
    match entry_ends(blocks, anchor.entry, anchor.place) {
        Some((first, _)) if at < *anchor => first,
        Some((_, last)) => last,
        None => *anchor,
    }
}

/// `at`'s offset snapped by `by` within its text, toward its end or not;
/// floored to a char boundary when its text isn't drawn.
fn snapped(at: ChatPoint, by: Granularity, toward_end: bool, blocks: &[Block]) -> ChatPoint {
    match text_of(blocks, &at) {
        Some(text) => at.at(by.snap(&text, at.offset, toward_end)),
        None => at,
    }
}

impl ChatSelection {
    /// A primary press on a text at `at` with `clicks` and `shift`
    /// (decision 10): with shift and a selection, its head moves to the
    /// point, the anchor kept; else a drag starts at the point, or on the
    /// word under it for a double click (a count above two acting as two).
    pub fn press(&mut self, at: ChatPoint, clicks: usize, shift: bool, blocks: &[Block]) {
        let at = match text_of(blocks, &at) {
            Some(text) => at.at(floor_char(&text, at.offset)),
            None => at,
        };
        // A press in the other place than the selection's is a new one.
        if shift && let Some(anchor) = self.anchor().filter(|anchor| anchor.place == at.place) {
            let head = clamp(at, &anchor, blocks);
            *self = ChatSelection::Dragging { anchor, head, by: Granularity::Char, word: (anchor, anchor) };
            return;
        }
        let by = Granularity::from_clicks(clicks);
        let word = match (by, text_of(blocks, &at)) {
            (Granularity::Word, Some(text)) => {
                let word = word_bounds(&text, at.offset);
                (at.at(word.start), at.at(word.end))
            }
            (Granularity::Word | Granularity::Char, _) => (at, at),
        };
        *self = ChatSelection::Dragging { anchor: word.0, head: word.1, by, word };
    }

    /// The pointer moved to `at` while a drag is held: the head follows,
    /// snapped by the drag's granularity and held within the anchor's
    /// entry, the anchor at the pressed word's far side. Whether anything
    /// changed (a move that doesn't redraws nothing).
    pub fn drag_to(&mut self, at: ChatPoint, blocks: &[Block]) -> bool {
        let ChatSelection::Dragging { anchor, head, by, word } = self else { return false };
        let at = clamp(at, &word.0, blocks);
        let (new_anchor, new_head) = if at >= word.0 {
            (word.0, snapped(at, *by, true, blocks).max(word.1))
        } else {
            (word.1, snapped(at, *by, false, blocks))
        };
        let changed = (*anchor, *head) != (new_anchor, new_head);
        *anchor = new_anchor;
        *head = new_head;
        changed
    }

    /// The button came up: a drag that selected something is made, one
    /// that didn't leaves nothing. It writes nothing anywhere (decision
    /// 11). Whether anything changed.
    pub fn release(&mut self) -> bool {
        let next = match self {
            ChatSelection::Dragging { anchor, head, .. } if anchor != head => {
                ChatSelection::Made { anchor: *anchor, head: *head }
            }
            ChatSelection::Dragging { .. } => ChatSelection::None,
            ChatSelection::Made { .. } | ChatSelection::None => return false,
        };
        *self = next;
        true
    }

    /// A press that started no selection, or the list it was in went:
    /// whether there was one.
    pub fn clear(&mut self) -> bool {
        !matches!(std::mem::take(self), ChatSelection::None)
    }

    /// Whether a drag is held.
    pub fn dragging(&self) -> bool {
        matches!(self, ChatSelection::Dragging { .. })
    }

    /// While a drag is held, the first and last points it can reach (its
    /// entry's first text's start and last text's end): the edge scroll
    /// stops once the one it goes toward is in view (decision 9).
    pub fn reach_ends(&self, blocks: &[Block]) -> Option<(ChatPoint, ChatPoint)> {
        let ChatSelection::Dragging { word, .. } = self else { return None };
        entry_ends(blocks, word.0.entry, word.0.place)
    }

    /// Where the selection is, while there is one.
    pub fn place(&self) -> Option<Place> {
        self.anchor().map(|anchor| anchor.place)
    }

    /// Drops the selection when it is in the sheet's text (a sheet closing
    /// or giving way to another): whether it did.
    pub fn clear_sheet(&mut self) -> bool {
        self.place() == Some(Place::Sheet) && self.clear()
    }

    /// The range the sheet's message `entry`, `len` bytes long, paints as
    /// selected: the selection's ends in that text, clamped to it.
    pub fn sheet_range(&self, entry: EntryId, len: usize) -> Option<Range<usize>> {
        let (start, end) = self.ends().filter(|(start, end)| start != end)?;
        (start.place == Place::Sheet && start.entry == entry).then(|| start.offset.min(len)..end.offset.min(len))
    }

    /// Whether the selection covers anything (a drag that hasn't moved
    /// doesn't).
    pub fn is_empty(&self) -> bool {
        self.ends().is_none_or(|(start, end)| start == end)
    }

    /// The anchor, while there is a selection.
    pub fn anchor(&self) -> Option<ChatPoint> {
        match self {
            ChatSelection::Dragging { anchor, .. } | ChatSelection::Made { anchor, .. } => Some(*anchor),
            ChatSelection::None => None,
        }
    }

    /// The two ends in reading order, while there is a selection.
    pub fn ends(&self) -> Option<(ChatPoint, ChatPoint)> {
        match self {
            ChatSelection::Dragging { anchor, head, .. } | ChatSelection::Made { anchor, head } => {
                Some(if anchor <= head { (*anchor, *head) } else { (*head, *anchor) })
            }
            ChatSelection::None => None,
        }
    }

    /// The range each text of `block`, drawn in the conversation, paints as
    /// selected, by its index in the block's walk: empty for a block the
    /// selection doesn't touch.
    pub fn slices(&self, block: &Block) -> Vec<(usize, Range<usize>)> {
        self.slices_in(Place::Chat, block)
    }

    /// [`ChatSelection::slices`] of a block drawn in `place`.
    fn slices_in(&self, place: Place, block: &Block) -> Vec<(usize, Range<usize>)> {
        let Some((start, end)) = self.ends().filter(|(start, end)| start != end && start.place == place) else {
            return Vec::new();
        };
        let here = (block.entry, block.part);
        if here < (start.entry, start.part) || here > (end.entry, end.part) || !has_texts(&block.body) {
            return Vec::new();
        }
        block_leaves(&block.body)
            .iter()
            .enumerate()
            .filter_map(|(index, leaf)| {
                let len = leaf.text.len();
                let point = |offset| ChatPoint { place, entry: block.entry, part: block.part, text: index, offset };
                let from = if start > point(0) { start.offset } else { 0 };
                let to = if end < point(len) { end.offset } else { len };
                (start <= point(len) && end >= point(0) && from < to).then_some((index, from..to))
            })
            .collect()
    }

    /// What a copy gives (decision 6): the shown text of the selection, its
    /// texts joined as [`leaf_copy_text`] joins them within a part, a part
    /// after a blank line (a long table's or list's continuing part after a
    /// line break); `None` with nothing selected. Built from the list, never
    /// from what was painted.
    pub fn copy_text(&self, blocks: &[Block]) -> Option<String> {
        let (start, end) = self.ends().filter(|(start, end)| start != end)?;
        let mut out = String::new();
        for block in text_blocks(blocks, start.entry).filter(|block| block.part >= start.part && block.part <= end.part) {
            let ranges = self.slices_in(start.place, block);
            if ranges.is_empty() {
                continue;
            }
            if !out.is_empty() {
                let continues = matches!(block.body, BlockBody::AgentPart { continues: true, .. });
                out.push_str(if continues { "\n" } else { "\n\n" });
            }
            out.push_str(&leaf_copy_text(&block_leaves(&block.body), &ranges));
        }
        (!out.is_empty()).then_some(out)
    }

    /// Keeps the selection valid after the list changed (decision 8): an
    /// end whose entry the list no longer draws drops the selection; one
    /// whose part or text it no longer draws goes to the end of the entry's
    /// last text; an offset past its text's end is clamped to it, on a char
    /// boundary. A made selection left empty goes. Whether anything
    /// changed.
    pub fn follow(&mut self, blocks: &[Block]) -> bool {
        let before = self.clone();
        let moved = |point: &mut ChatPoint| -> bool {
            // The sheet's text isn't among the list's blocks: it closes, and
            // takes its selection, when its entry leaves.
            if point.place == Place::Sheet {
                return true;
            }
            match text_of(blocks, point) {
                Some(text) => {
                    point.offset = floor_char(&text, point.offset);
                    true
                }
                None => match entry_ends(blocks, point.entry, point.place) {
                    Some((_, last)) => {
                        *point = last;
                        true
                    }
                    None => false,
                },
            }
        };
        let kept = match self {
            ChatSelection::None => true,
            ChatSelection::Made { anchor, head } => moved(anchor) && moved(head) && anchor != head,
            ChatSelection::Dragging { anchor, head, word, .. } => {
                moved(anchor) && moved(head) && moved(&mut word.0) && moved(&mut word.1)
            }
        };
        if !kept {
            *self = ChatSelection::None;
        }
        *self != before
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brindle_ui::{Code, Inline, ListItem, ListKind, RichBlock};

    use super::*;
    use crate::agent::model::{Inset, UserShown};

    fn user(entry: u64, part: usize, text: &str) -> Block {
        Block {
            entry: EntryId(entry),
            part,
            start: 0,
            last: true,
            body: BlockBody::UserText { text: text.to_string().into(), shown: UserShown::Whole, attached: Vec::new(), chips: Vec::new() },
            inset: Inset::None,
        }
    }

    fn agent(entry: u64, part: usize, block: RichBlock, continues: bool) -> Block {
        Block {
            entry: EntryId(entry),
            part,
            start: 0,
            last: true,
            body: BlockBody::AgentPart { block: Arc::new(block), continues },
            inset: Inset::None,
        }
    }

    fn paragraph(text: &str) -> RichBlock {
        RichBlock::Paragraph(Inline::plain(text.to_string()))
    }

    fn point(entry: u64, part: usize, text: usize, offset: usize) -> ChatPoint {
        ChatPoint { place: Place::Chat, entry: EntryId(entry), part, text, offset }
    }

    /// A user message, then an agent message of a paragraph, a list of two
    /// items and a code block.
    fn conversation() -> Vec<Block> {
        let list = RichBlock::List {
            kind: ListKind::Bullet,
            items: vec![
                ListItem { task: None, blocks: vec![paragraph("first item")] },
                ListItem { task: None, blocks: vec![paragraph("second item")] },
            ],
        };
        vec![
            user(1, 0, "hello there"),
            agent(2, 0, paragraph("The quick brown fox."), false),
            agent(2, 1, list, false),
            agent(2, 2, RichBlock::Code(Code::new(Some("sh".into()), "cargo build\n".into())), false),
        ]
    }

    fn made(selection: &ChatSelection) -> Option<(ChatPoint, ChatPoint)> {
        match selection {
            ChatSelection::Made { anchor, head } => Some((*anchor, *head)),
            ChatSelection::None | ChatSelection::Dragging { .. } => None,
        }
    }

    #[test]
    fn a_press_and_drag_selects_by_characters_and_the_release_makes_it() {
        let blocks = conversation();
        let mut selection = ChatSelection::None;
        selection.press(point(2, 0, 0, 4), 1, false, &blocks);
        assert!(selection.dragging() && selection.is_empty());
        assert!(selection.drag_to(point(2, 0, 0, 9), &blocks));
        assert!(!selection.drag_to(point(2, 0, 0, 9), &blocks), "a move that changes nothing");
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("quick"));
        assert!(selection.release());
        assert_eq!(made(&selection), Some((point(2, 0, 0, 4), point(2, 0, 0, 9))));
        // A drag back past the anchor.
        selection.press(point(2, 0, 0, 9), 1, false, &blocks);
        selection.drag_to(point(2, 0, 0, 4), &blocks);
        selection.release();
        assert_eq!(selection.ends(), Some((point(2, 0, 0, 4), point(2, 0, 0, 9))));
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("quick"));
    }

    #[test]
    fn a_press_released_where_it_went_down_leaves_nothing() {
        let blocks = conversation();
        let mut selection = ChatSelection::Made { anchor: point(1, 0, 0, 0), head: point(1, 0, 0, 5) };
        selection.press(point(2, 0, 0, 3), 1, false, &blocks);
        assert!(selection.release());
        assert_eq!(selection, ChatSelection::None);
        assert_eq!(selection.copy_text(&blocks), None);
        assert!(!selection.release(), "nothing to release");
    }

    #[test]
    fn a_double_click_takes_the_word_and_a_drag_extends_by_words() {
        let blocks = conversation();
        let mut selection = ChatSelection::None;
        selection.press(point(2, 0, 0, 6), 2, false, &blocks);
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("quick"));
        selection.drag_to(point(2, 0, 0, 12), &blocks);
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("quick brown"), "to the end of the word under the head");
        selection.drag_to(point(2, 0, 0, 1), &blocks);
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("The quick"), "back past it, the word kept whole");
        selection.release();
        assert!(made(&selection).is_some());
    }

    #[test]
    fn a_third_click_acts_as_a_double() {
        let blocks = conversation();
        let (mut two, mut three) = (ChatSelection::None, ChatSelection::None);
        two.press(point(2, 0, 0, 11), 2, false, &blocks);
        three.press(point(2, 0, 0, 11), 3, false, &blocks);
        assert_eq!(two, three);
        assert_eq!(three.copy_text(&blocks).as_deref(), Some("brown"));
    }

    #[test]
    fn a_shift_press_moves_the_head_and_keeps_the_anchor() {
        let blocks = conversation();
        let mut selection = ChatSelection::Made { anchor: point(2, 0, 0, 4), head: point(2, 0, 0, 9) };
        selection.press(point(2, 0, 0, 15), 1, true, &blocks);
        selection.release();
        assert_eq!(made(&selection), Some((point(2, 0, 0, 4), point(2, 0, 0, 15))));
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("quick brown"));
        // With nothing selected, a shift press is a press.
        let mut none = ChatSelection::None;
        none.press(point(2, 0, 0, 4), 1, true, &blocks);
        assert_eq!(none.anchor(), Some(point(2, 0, 0, 4)));
    }

    #[test]
    fn a_drag_never_leaves_the_anchors_entry() {
        let blocks = conversation();
        let mut selection = ChatSelection::None;
        selection.press(point(2, 0, 0, 16), 1, false, &blocks);
        selection.drag_to(point(2, 1, 0, 5), &blocks);
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("fox.\n\n• first"), "into the next part");
        selection.drag_to(point(3, 0, 0, 2), &blocks);
        let (_, end) = selection.ends().unwrap();
        assert_eq!(end, point(2, 2, 0, "cargo build".len()), "a later entry: the entry's last text's end");
        selection.drag_to(point(1, 0, 0, 2), &blocks);
        let (start, _) = selection.ends().unwrap();
        assert_eq!(start, point(2, 0, 0, 0), "an earlier entry: the entry's first text's start");
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("The quick brown "));
    }

    #[test]
    fn the_slices_are_each_texts_covered_range() {
        let blocks = conversation();
        let selection = ChatSelection::Made { anchor: point(2, 2, 0, 5), head: point(2, 0, 0, 16) };
        assert_eq!(selection.slices(&blocks[0]), [], "another entry");
        assert_eq!(selection.slices(&blocks[1]), [(0, 16..20)]);
        assert_eq!(selection.slices(&blocks[2]), [(0, 0..10), (1, 0..11)], "both items whole");
        assert_eq!(selection.slices(&blocks[3]), [(0, 0..5)]);
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("fox.\n\n• first item\n• second item\n\ncargo"));
        let whole = ChatSelection::Made { anchor: point(2, 2, 0, 0), head: point(2, 2, 0, 11) };
        assert_eq!(whole.copy_text(&blocks).as_deref(), Some("cargo build\n"), "code with its last line break");
        assert_eq!(ChatSelection::None.slices(&blocks[1]), []);
    }

    #[test]
    fn a_user_text_is_one_text_and_a_closed_thought_none() {
        let blocks = conversation();
        let selection = ChatSelection::Made { anchor: point(1, 0, 0, 0), head: point(1, 0, 0, 5) };
        assert_eq!(selection.slices(&blocks[0]), [(0, 0..5)]);
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("hello"));
        let thought = |open| BlockBody::Thought { blocks: Arc::from([Arc::new(paragraph("hmm"))]), open };
        assert_eq!(block_leaves(&thought(true)).len(), 1);
        assert!(block_leaves(&thought(false)).is_empty());
    }

    /// `agents-prompt-paste-attachment` decision 7: a selection that runs
    /// over a chip copies the chip's label in its place.
    #[test]
    fn a_selection_over_a_chip_copies_its_label() {
        use crate::agent::model::list::blocks::PlacedChip;
        let token = brindle_ui::TOKEN_CHAR;
        let text = format!("look at {token} and fix it");
        let mut block = user(1, 0, &text);
        block.body = BlockBody::UserText {
            text: text.clone().into(),
            shown: UserShown::Whole,
            attached: Vec::new(),
            chips: vec![PlacedChip { index: 0, label: "pasted text \u{b7} 21 KiB".into() }],
        };
        let all = ChatSelection::Made { anchor: point(1, 0, 0, 0), head: point(1, 0, 0, text.len()) };
        assert_eq!(all.copy_text(&[block.clone()]).as_deref(), Some("look at pasted text \u{b7} 21 KiB and fix it"));
        let from = text.find(token).unwrap();
        let part = ChatSelection::Made { anchor: point(1, 0, 0, from), head: point(1, 0, 0, from + token.len_utf8() + 4) };
        assert_eq!(part.copy_text(&[block]).as_deref(), Some("pasted text \u{b7} 21 KiB and"));
    }

    #[test]
    fn a_streaming_append_keeps_the_selection() {
        let mut blocks = conversation();
        let mut selection = ChatSelection::Made { anchor: point(2, 0, 0, 4), head: point(2, 0, 0, 9) };
        blocks.push(agent(2, 3, paragraph("More text."), false));
        assert!(!selection.follow(&blocks));
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("quick"));
    }

    #[test]
    fn a_rerender_into_fewer_texts_moves_an_end_to_the_entrys_last_text() {
        let mut blocks = conversation();
        let mut selection = ChatSelection::Made { anchor: point(2, 0, 0, 4), head: point(2, 2, 0, 5) };
        blocks.truncate(2);
        assert!(selection.follow(&blocks));
        assert_eq!(made(&selection), Some((point(2, 0, 0, 4), point(2, 0, 0, 20))));
        // A text that got shorter clamps the offset to a char boundary.
        let mut blocks = vec![agent(2, 0, paragraph("The qu\u{e9}"), false)];
        let mut selection = ChatSelection::Made { anchor: point(2, 0, 0, 0), head: point(2, 0, 0, 18) };
        selection.follow(&blocks);
        assert_eq!(selection.ends().map(|(_, end)| end.offset), Some(8));
        // Shorter still, down to the anchor: an empty made selection goes.
        blocks[0] = agent(2, 0, paragraph(""), false);
        selection.follow(&blocks);
        assert_eq!(selection, ChatSelection::None);
    }

    #[test]
    fn an_entry_that_leaves_drops_the_selection() {
        let mut blocks = conversation();
        let mut selection = ChatSelection::Made { anchor: point(2, 0, 0, 4), head: point(2, 0, 0, 9) };
        blocks.retain(|block| block.entry != EntryId(2));
        assert!(selection.follow(&blocks));
        assert_eq!(selection, ChatSelection::None);
        // A drag in progress too.
        let blocks = conversation();
        let mut dragging = ChatSelection::None;
        dragging.press(point(1, 0, 0, 1), 1, false, &blocks);
        assert!(dragging.follow(&blocks[1..]));
        assert_eq!(dragging, ChatSelection::None);
    }

    #[test]
    fn a_drag_in_progress_follows_and_keeps_going() {
        let mut blocks = conversation();
        let mut selection = ChatSelection::None;
        selection.press(point(2, 0, 0, 4), 1, false, &blocks);
        selection.drag_to(point(2, 0, 0, 9), &blocks);
        blocks.push(agent(2, 3, paragraph("More."), false));
        assert!(!selection.follow(&blocks));
        assert!(selection.dragging());
        assert!(selection.drag_to(point(2, 0, 0, 15), &blocks));
    }

    fn in_sheet(offset: usize) -> ChatPoint {
        ChatPoint { place: Place::Sheet, ..point(1, 0, 0, offset) }
    }

    /// OpenSpec change `agents-user-bubble-one-part`, decision 6: a press
    /// in the sheet's text starts a selection there, which paints and
    /// copies from the sheet's text alone and which the list's changes
    /// leave be.
    #[test]
    fn a_selection_in_the_sheet_is_the_sheets_alone() {
        let chat = conversation();
        let sheet = vec![user(1, 0, "the whole message, long\nlong\nlong")];
        let mut selection = ChatSelection::Made { anchor: point(2, 0, 0, 4), head: point(2, 0, 0, 9) };
        selection.press(in_sheet(4), 1, false, &sheet);
        selection.drag_to(in_sheet(9), &sheet);
        selection.release();
        assert_eq!(selection.place(), Some(Place::Sheet), "the press took the chat's selection");
        assert_eq!(selection.copy_text(&sheet).as_deref(), Some("whole"));
        assert_eq!(selection.sheet_range(EntryId(1), 33), Some(4..9));
        assert_eq!(selection.sheet_range(EntryId(2), 33), None, "another message's");
        assert_eq!(selection.slices(&chat[0]), [], "the chat's user text isn't painted for it");
        assert!(!selection.follow(&chat), "the list's changes leave it be");
        assert_eq!(selection.ends(), Some((in_sheet(4), in_sheet(9))));
        // A shift press in the chat starts a new selection there.
        selection.press(point(2, 0, 0, 3), 1, true, &chat);
        assert_eq!(selection.place(), Some(Place::Chat));
        assert_eq!(selection.anchor(), Some(point(2, 0, 0, 3)));
        // Closing the sheet drops a selection in it, and only that one.
        assert!(!selection.clear_sheet());
        selection.clear();
        selection.press(in_sheet(0), 1, false, &sheet);
        selection.drag_to(in_sheet(3), &sheet);
        assert!(selection.clear_sheet());
        assert_eq!(selection, ChatSelection::None);
    }

    #[test]
    fn clear_says_whether_there_was_one() {
        let mut selection = ChatSelection::Made { anchor: point(1, 0, 0, 0), head: point(1, 0, 0, 5) };
        assert!(selection.clear());
        assert!(!selection.clear());
    }

    /// Entry `entry` of agent Markdown `source`, cut into parts as the list
    /// cuts it.
    fn message(entry: u64, source: &str) -> Vec<Block> {
        crate::agent::markdown::render(source)
            .into_iter()
            .enumerate()
            .map(|(part, rendered)| agent(entry, part, Arc::unwrap_or_clone(rendered.block), rendered.continues))
            .collect()
    }

    /// The selection from `from` to `to`, made by a press, a drag and a
    /// release reaching the entry (step 2).
    fn dragged(blocks: &[Block], from: ChatPoint, to: ChatPoint) -> ChatSelection {
        let mut selection = ChatSelection::None;
        selection.press(from, 1, false, blocks);
        selection.drag_to(to, blocks);
        selection.release();
        selection
    }

    /// Task 4.2, the spec's "A list keeps its markers": a bulleted list
    /// copies each item after its marker, one a line.
    #[test]
    fn a_list_copies_with_its_markers() {
        let blocks = message(2, "- one\n- two\n");
        let selection = dragged(&blocks, point(2, 0, 0, 0), point(2, 0, 1, 3));
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("\u{2022} one\n\u{2022} two"));
    }

    /// Task 4.2, the spec's "A table row": a row's cells are joined by a
    /// tab; rows by a line break.
    #[test]
    fn a_table_copies_cells_by_tabs_and_rows_by_lines() {
        let blocks = message(2, "| h | i |\n|---|---|\n| a | b |\n| c | d |\n");
        // Texts in walk order: h, i, a, b, c, d.
        let row = dragged(&blocks, point(2, 0, 2, 0), point(2, 0, 3, 1));
        assert_eq!(row.copy_text(&blocks).as_deref(), Some("a\tb"));
        let whole = dragged(&blocks, point(2, 0, 0, 0), point(2, 0, 5, 1));
        assert_eq!(whole.copy_text(&blocks).as_deref(), Some("h\ti\na\tb\nc\td"));
    }

    /// Task 4.2, the spec's "A paragraph and a code block": a blank line
    /// between them, the code as it is.
    #[test]
    fn a_paragraph_and_a_code_block_copy_with_a_blank_line_between() {
        let blocks = message(2, "Run:\n\n```\ncargo test\n```\n");
        assert_eq!(blocks.len(), 2, "two parts");
        let selection = dragged(&blocks, point(2, 0, 0, 0), point(2, 1, 0, "cargo test".len()));
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("Run:\n\ncargo test\n"));
    }

    /// Task 4.2: a selection that starts mid-item copies that item's rest
    /// without its marker, and the items after it with theirs.
    #[test]
    fn a_selection_starting_mid_item_copies_no_marker_for_it() {
        let blocks = message(2, "1. first item\n2. second item\n");
        let selection = dragged(&blocks, point(2, 0, 0, 6), point(2, 0, 1, 6));
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("item\n2. second"));
    }

    /// Task 4.2: a long table's continuing part follows the part before it
    /// on the next line, as one table's rows.
    #[test]
    fn a_long_tables_parts_copy_as_one_table() {
        let mut source = String::from("| h |\n|---|\n");
        for n in 0..crate::agent::markdown::TABLE_ROWS + 1 {
            source.push_str(&format!("| r{n} |\n"));
        }
        let blocks = message(2, &source);
        assert_eq!(blocks.len(), 2, "the table in two parts");
        let last = crate::agent::markdown::TABLE_ROWS;
        let leaves = block_leaves(&blocks[0].body).len();
        let selection = dragged(&blocks, point(2, 0, leaves - 1, 0), point(2, 1, 0, format!("r{last}").len()));
        assert_eq!(selection.copy_text(&blocks), Some(format!("r{}\nr{last}", last - 1)));
    }

    /// Decision 9: the ends a held drag can reach, which its edge scroll
    /// stops at; none once released.
    #[test]
    fn the_reach_ends_are_the_anchors_entrys() {
        let blocks = conversation();
        let mut selection = ChatSelection::None;
        selection.press(point(2, 1, 0, 2), 1, false, &blocks);
        assert_eq!(selection.reach_ends(&blocks), Some((point(2, 0, 0, 0), point(2, 2, 0, "cargo build".len()))));
        selection.press(point(1, 0, 0, 2), 1, false, &blocks);
        assert_eq!(selection.reach_ends(&blocks), Some((point(1, 0, 0, 0), point(1, 0, 0, "hello there".len()))));
        selection.drag_to(point(2, 1, 0, 5), &blocks);
        selection.release();
        assert_eq!(selection.reach_ends(&blocks), None);
    }

    #[test]
    fn an_offset_off_a_char_boundary_is_floored() {
        let blocks = vec![user(1, 0, "caf\u{e9} au lait")];
        let mut selection = ChatSelection::None;
        selection.press(point(1, 0, 0, 4), 1, false, &blocks);
        assert_eq!(selection.anchor(), Some(point(1, 0, 0, 3)));
        selection.drag_to(point(1, 0, 0, 5), &blocks);
        assert_eq!(selection.copy_text(&blocks).as_deref(), Some("\u{e9}"));
    }
}
