//! The code an agent zone's blocks show, as the highlighter names it
//! (OpenSpec change `agents-code-highlighting`, design decisions 4, 7 and 10).
//!
//! Which block's code is highlighted, under which [`CodeKey`], in which
//! language, is decided here, once, for the two users that must agree: the
//! zone asking for highlights after a splice (`wants`), and the zone drawing
//! a block, which reads the highlights back under the same keys. Both walk a
//! response's code blocks with the order [`brindle_ui::code_blocks`] gives,
//! the one `Response::code_highlights` numbers them by.
//!
//! - A fence names its language with its first word; indented code and an
//!   unknown word name none, and are drawn plain.
//! - Command output, a tool's title, raw values and reviews are never
//!   highlighted: nothing here names them (design decision 7).
//!
//! Pure: values in, values out (`fcis R1`–`R3`).

use std::ops::Range;

use brindle_ui::{Code, CodeHighlight, RichBlock, code_blocks};
use gpui::SharedString;

use super::list::blocks::{Block, BlockBody, ShownPart, Splice};
use crate::agent::highlight::cache::{CodeKey, List, Side};
use crate::agent::highlight::engine::MAX_SPANS;
use crate::agent::highlight::language::{Language, language_for_fence, language_for_path};
use crate::agent::highlight::sides::{Sides, diff_sides, row_highlights};
use crate::agent::tool::DetailPart;
use crate::agent::transcript::{EntryId, FileChange};

/// One code text to highlight: where it is named, its language and the text
/// the block draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeSlot {
    pub key: CodeKey,
    pub language: Language,
    pub text: SharedString,
}

/// What a response's code blocks belong to, which decides their keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// One part of an agent message, starting at byte `start` of its text:
    /// a part that is one fence is keyed by its start, one that holds
    /// fences (a list, a quote) by it and the fence's place in it.
    Message { start: usize },
    /// A thought: all its blocks, each fence by its place.
    Thought { start: usize },
    /// A tool call's text item.
    Tool { item: usize },
}

/// The slot of each code block `blocks` draw, in [`code_blocks`]' order:
/// `None` for one that names no language.
pub fn response_slots<'a>(list: List, entry: EntryId, scope: Scope, blocks: impl IntoIterator<Item = &'a RichBlock>) -> Vec<Option<CodeSlot>> {
    let blocks: Vec<&RichBlock> = blocks.into_iter().collect();
    let alone = matches!((scope, blocks.as_slice()), (Scope::Message { .. }, [RichBlock::Code(_)]));
    code_blocks(blocks.iter().copied())
        .into_iter()
        .enumerate()
        .map(|(index, code)| {
            let language = fence_language(code)?;
            let key = match scope {
                Scope::Message { start } if alone => CodeKey::Message { list, entry, start },
                Scope::Message { start } | Scope::Thought { start } => CodeKey::Nested { list, entry, start, index },
                Scope::Tool { item } => CodeKey::ToolText { list, entry, item, start: 0, index },
            };
            Some(CodeSlot { key, language, text: code.shown().clone() })
        })
        .collect()
}

/// The language a fenced block names by its label.
fn fence_language(code: &Code) -> Option<Language> {
    language_for_fence(code.label()?.as_ref())
}

/// The slots of a message part's or a thought's code blocks: none for any
/// other block.
pub fn block_slots(list: List, block: &Block) -> Vec<Option<CodeSlot>> {
    match &block.body {
        BlockBody::AgentPart { block: rich, .. } => {
            response_slots(list, block.entry, Scope::Message { start: block.start }, [&**rich])
        }
        BlockBody::Thought { blocks, .. } => {
            response_slots(list, block.entry, Scope::Thought { start: block.start }, blocks.iter().map(|rich| &**rich))
        }
        BlockBody::UserText { .. }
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

/// The slots of a tool call's detail part: its text item's fences; none for
/// any other part (a diff is [`DiffSlot`]'s, and output is never
/// highlighted).
pub fn part_slots(list: List, shown: &ShownPart) -> Vec<Option<CodeSlot>> {
    match &shown.part {
        DetailPart::Text { item } => response_slots(list, shown.entry, Scope::Tool { item: *item }, shown.text.iter().map(|rich| &**rich)),
        DetailPart::Title { .. }
        | DetailPart::Report { .. }
        | DetailPart::Diff { .. }
        | DetailPart::Output { .. }
        | DetailPart::Locations { .. }
        | DetailPart::Raw { .. }
        | DetailPart::Input { .. }
        | DetailPart::InputLength { .. }
        | DetailPart::FromRequest { .. }
        | DetailPart::Mark { .. } => Vec::new(),
    }
}

/// The blocks a run of splices touched, as ranges of the list as it is after
/// them: each splice's new blocks, moved by the splices after it (a block
/// inserted above moves them down) and widened where a later splice
/// replaced some of them. A range may reach past the list (the splices of a
/// shorter list than the one drawn); the reader clamps it.
pub fn touched_blocks(splices: &[Splice]) -> Vec<Range<usize>> {
    let mut touched: Vec<Range<usize>> = Vec::new();
    for splice in splices {
        let delta = splice.count as isize - splice.range.len() as isize;
        let moved = |at: usize| (at as isize + delta).max(0) as usize;
        for range in &mut touched {
            if splice.range.end <= range.start {
                *range = moved(range.start)..moved(range.end);
            } else if splice.range.start < range.end {
                // Some of it was replaced: what stays and what came is touched.
                *range = range.start.min(splice.range.start)..moved(range.end).max(splice.range.start + splice.count);
            }
        }
        touched.push(splice.range.start..splice.range.start + splice.count);
    }
    touched
}

/// The diff items `parts` draw: each one's entry and item.
pub fn diff_items<'a>(parts: impl IntoIterator<Item = &'a ShownPart>) -> Vec<(EntryId, usize)> {
    parts
        .into_iter()
        .filter_map(|shown| match &shown.part {
            DetailPart::Diff { item, .. } => Some((shown.entry, *item)),
            DetailPart::Title { .. }
            | DetailPart::Text { .. }
            | DetailPart::Report { .. }
            | DetailPart::Output { .. }
            | DetailPart::Locations { .. }
            | DetailPart::Raw { .. }
            | DetailPart::Input { .. }
            | DetailPart::InputLength { .. }
            | DetailPart::FromRequest { .. }
            | DetailPart::Mark { .. } => None,
        })
        .collect()
}

/// A tool call's file change, as it is highlighted: in the language its path
/// names, each hunk as the old and the new text it is made of (design
/// decision 10). Whole, whatever part of it a block draws, so a permission
/// request's cut copy and the call's sheet share its keys and its spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffSlot {
    pub list: List,
    pub entry: EntryId,
    pub item: usize,
    pub language: Language,
    pub sides: Sides,
}

impl DiffSlot {
    /// `change`, if its path names a language.
    pub fn new(list: List, entry: EntryId, item: usize, change: &FileChange) -> Option<Self> {
        let language = language_for_path(&change.path)?;
        Some(Self { list, entry, item, language, sides: diff_sides(&change.hunks) })
    }

    /// The keys [`DiffSlot::new`] would give `change`, without taking its
    /// text apart: what is shown is asked with every splice.
    pub fn keys_of(list: List, entry: EntryId, item: usize, change: &FileChange) -> impl Iterator<Item = CodeKey> + use<> {
        let hunks = if language_for_path(&change.path).is_some() { change.hunks.len() } else { 0 };
        side_keys(list, entry, item, hunks)
    }

    /// The key of each side of each hunk, in the order of [`DiffSlot::slots`].
    pub fn keys(&self) -> impl Iterator<Item = CodeKey> + use<> {
        side_keys(self.list, self.entry, self.item, self.sides.hunks.len())
    }

    /// The key of one side of one hunk.
    pub fn key(&self, hunk: usize, side: Side) -> CodeKey {
        CodeKey::Diff { list: self.list, entry: self.entry, item: self.item, hunk, side }
    }

    /// The slot of each side of each hunk, hunk by hunk, old side first.
    pub fn slots(&self) -> Vec<CodeSlot> {
        self.sides
            .hunks
            .iter()
            .enumerate()
            .flat_map(|(hunk, sides)| {
                [Side::Old, Side::New].map(|side| CodeSlot { key: self.key(hunk, side), language: self.language, text: sides.text(side).to_string().into() })
            })
            .collect()
    }

    /// One optional highlight for each row the change draws, from the
    /// highlights `get` gives each side's key and text. A change has as many
    /// spans as one text may ([`MAX_SPANS`]), however many hunks it has: the
    /// rows past them are plain.
    pub fn rows(&self, get: impl Fn(&CodeKey, &str) -> Option<CodeHighlight>) -> Vec<Option<CodeHighlight>> {
        let mut rows = row_highlights(&self.sides, |hunk, side| get(&self.key(hunk, side), self.sides.hunks.get(hunk)?.text(side)));
        let mut spans = 0;
        for row in &mut rows {
            spans += row.as_ref().map_or(0, |row| row.spans().len());
            if spans > MAX_SPANS {
                *row = None;
            }
        }
        rows
    }
}

/// The key of each side of each of a change's `hunks` hunks, hunk by hunk,
/// old side first.
fn side_keys(list: List, entry: EntryId, item: usize, hunks: usize) -> impl Iterator<Item = CodeKey> + use<> {
    (0..hunks).flat_map(move |hunk| [Side::Old, Side::New].map(move |side| CodeKey::Diff { list, entry, item, hunk, side }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brindle_ui::Inline;

    use super::*;
    use crate::agent::tool::{DiffHead, DiffRow};
    use crate::agent::transcript::{DiffLine, FileOp, Hunk};

    fn code(label: Option<&str>, text: &str) -> RichBlock {
        RichBlock::Code(Code::new(label.map(|label| label.to_string().into()), text.to_string()))
    }

    fn paragraph(text: &str) -> RichBlock {
        RichBlock::Paragraph(Inline::plain(text.to_string()))
    }

    const ENTRY: EntryId = EntryId(7);

    #[test]
    fn a_part_that_is_one_fence_is_keyed_by_its_start() {
        let slots = response_slots(List::Main, ENTRY, Scope::Message { start: 12 }, [&code(Some("rust"), "fn a() {}\n")]);
        assert_eq!(slots.len(), 1);
        let slot = slots[0].as_ref().unwrap();
        assert_eq!(slot.key, CodeKey::Message { list: List::Main, entry: ENTRY, start: 12 });
        assert_eq!(slot.language, Language::Rust);
        assert_eq!(slot.text.as_ref(), "fn a() {}", "the text drawn, without its last line break");
    }

    #[test]
    fn fences_in_a_quote_or_a_list_are_keyed_by_their_place_and_follow_the_components_order() {
        let quote = RichBlock::Quote(vec![paragraph("p"), code(Some("py"), "a = 1"), code(None, "plain"), code(Some("sh"), "ls")]);
        let slots = response_slots(List::Main, ENTRY, Scope::Message { start: 3 }, [&quote]);
        // One entry for each code block the component counts, in its order; none for no language.
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0].as_ref().map(|slot| (slot.key, slot.language)), Some((CodeKey::Nested { list: List::Main, entry: ENTRY, start: 3, index: 0 }, Language::Python)));
        assert!(slots[1].is_none());
        assert_eq!(slots[2].as_ref().map(|slot| slot.key), Some(CodeKey::Nested { list: List::Main, entry: ENTRY, start: 3, index: 2 }));
        // The same entry in the other conversation is another key.
        let sub = response_slots(List::Subagent(crate::agent::transcript::ThreadId(1)), ENTRY, Scope::Message { start: 3 }, [&quote]);
        assert_ne!(sub[0].as_ref().unwrap().key, slots[0].as_ref().unwrap().key);
    }

    #[test]
    fn a_thoughts_top_level_fence_is_nested_and_a_tool_texts_has_its_item() {
        let blocks = [paragraph("t"), code(Some("json"), "{}")];
        let thought = response_slots(List::Main, ENTRY, Scope::Thought { start: 0 }, blocks.iter());
        assert_eq!(thought[0].as_ref().map(|slot| slot.key), Some(CodeKey::Nested { list: List::Main, entry: ENTRY, start: 0, index: 0 }));
        let tool = response_slots(List::Main, ENTRY, Scope::Tool { item: 2 }, blocks.iter());
        assert_eq!(tool[0].as_ref().map(|slot| slot.key), Some(CodeKey::ToolText { list: List::Main, entry: ENTRY, item: 2, start: 0, index: 0 }));
    }

    #[test]
    fn no_word_and_unknown_words_and_console_name_no_language() {
        for label in [None, Some("brainfudge"), Some("console"), Some("terminal"), Some("mermaid"), Some("")] {
            let slots = response_slots(List::Main, ENTRY, Scope::Message { start: 0 }, [&code(label, "x")]);
            assert_eq!(slots, [None], "{label:?}");
        }
        // Math is LaTeX source meanwhile; its alias is the design's.
        let math = response_slots(List::Main, ENTRY, Scope::Message { start: 0 }, [&code(Some("math"), "\\frac{a}{b}")]);
        assert_eq!(math[0].as_ref().map(|slot| slot.language), Some(Language::Latex));
    }

    fn hunk(lines: &[&str]) -> Hunk {
        let lines = lines
            .iter()
            .map(|line| match line.split_at(1) {
                ("+", text) => DiffLine::Added(text.into()),
                ("-", text) => DiffLine::Removed(text.into()),
                (_, text) => DiffLine::Context(text.into()),
            })
            .collect();
        Hunk { old_start: 1, new_start: 1, lines }
    }

    fn change(path: &str, hunks: Vec<Hunk>) -> FileChange {
        FileChange { op: FileOp::Modify, path: path.into(), hunks, omitted: 0 }
    }

    #[test]
    fn a_diff_is_keyed_by_hunk_and_side_and_follows_its_paths_language() {
        let slot = DiffSlot::new(List::Main, ENTRY, 1, &change("/p/main.rs", vec![hunk(&["-let a = 1;", "+let a = 2;"]), hunk(&[" x", "+y"])])).unwrap();
        assert_eq!(slot.language, Language::Rust);
        let slots = slot.slots();
        assert_eq!(slots.len(), 4);
        assert_eq!(slots[0].key, CodeKey::Diff { list: List::Main, entry: ENTRY, item: 1, hunk: 0, side: Side::Old });
        assert_eq!(slots[0].text.as_ref(), "let a = 1;\n");
        assert_eq!(slots[1].text.as_ref(), "let a = 2;\n");
        assert_eq!(slots[3].key, CodeKey::Diff { list: List::Main, entry: ENTRY, item: 1, hunk: 1, side: Side::New });
        assert_eq!(slots[3].text.as_ref(), "x\ny\n");
        // The keys alone are the slots' own, in their order.
        let whole = change("/p/main.rs", vec![hunk(&["-let a = 1;", "+let a = 2;"]), hunk(&[" x", "+y"])]);
        assert!(DiffSlot::keys_of(List::Main, ENTRY, 1, &whole).eq(slots.iter().map(|slot| slot.key)));
        assert!(slot.keys().eq(slots.iter().map(|slot| slot.key)));
        assert_eq!(DiffSlot::keys_of(List::Main, ENTRY, 1, &change("/p/notes.xyz", vec![hunk(&["+a"])])).count(), 0);
        // An unknown extension names no language.
        assert!(DiffSlot::new(List::Main, ENTRY, 1, &change("/p/notes.xyz", vec![hunk(&["+a"])])).is_none());
        assert!(DiffSlot::new(List::Main, ENTRY, 1, &change("/p/Dockerfile", vec![hunk(&["+FROM a"])])).is_some());
    }

    #[test]
    fn a_diffs_rows_come_from_the_highlight_of_their_side() {
        let slot = DiffSlot::new(List::Main, ENTRY, 0, &change("a.rs", vec![hunk(&["-let a;", "+let b;"])])).unwrap();
        let asked = std::cell::RefCell::new(Vec::new());
        let rows = slot.rows(|key, text| {
            asked.borrow_mut().push((*key, text.to_string()));
            let CodeKey::Diff { side: Side::New, .. } = key else { return None };
            CodeHighlight::new(text.to_string(), [(0..3, brindle_ui::CodeToken::Keyword)])
        });
        assert_eq!(rows.len(), 2);
        assert!(rows[0].is_none(), "the removed row's side has none");
        assert_eq!(rows[1].as_ref().map(|row| row.spans().to_vec()), Some(vec![(0..3, brindle_ui::CodeToken::Keyword)]));
        // Each side is asked for with its whole text.
        assert!(asked.borrow().iter().any(|(_, text)| text == "let b;\n"));
    }

    /// Each side of each hunk may have a whole text's spans; the change's
    /// rows have no more than one text's between them.
    #[test]
    fn a_change_of_many_dense_hunks_has_the_spans_of_one_text() {
        let line = "x ".repeat(4_000);
        let slot = DiffSlot::new(List::Main, ENTRY, 0, &change("a.rs", vec![hunk(&[&format!("+{line}")]); 12])).unwrap();
        let rows = slot.rows(|_, text| CodeHighlight::new(text.to_string(), (0..4_000).map(|n| (2 * n..2 * n + 1, brindle_ui::CodeToken::Keyword))));
        assert_eq!(rows.len(), 12);
        let coloured = rows.iter().take_while(|row| row.is_some()).count();
        assert_eq!(coloured, MAX_SPANS / 4_000, "the first rows, as many as fit");
        assert!(rows[coloured..].iter().all(Option::is_none), "the rest plain");
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn splices_touch_the_blocks_they_brought_moved_by_the_splices_after_them() {
        let splice = |from: usize, to: usize, count| Splice { range: from..to, count };
        // One block replaced at the end, as a stream does.
        assert_eq!(touched_blocks(&[splice(7, 8, 1)]), [7..8]);
        // Blocks added at the end.
        assert_eq!(touched_blocks(&[splice(7, 7, 3)]), [7..10]);
        // A later splice above moves an earlier one down by what it added.
        assert_eq!(touched_blocks(&[splice(7, 8, 1), splice(2, 2, 3)]), [10..11, 2..5]);
        // And up by what it removed.
        assert_eq!(touched_blocks(&[splice(7, 8, 1), splice(0, 4, 1)]), [4..5, 0..1]);
        // A later splice inside an earlier one's blocks widens it.
        assert_eq!(touched_blocks(&[splice(5, 7, 2), splice(6, 6, 2)]), [5..9, 6..8]);
        // A later splice over some of an earlier one's blocks still touches all of them.
        assert_eq!(touched_blocks(&[splice(5, 8, 3), splice(4, 6, 1)]), [4..7, 4..5]);
        assert!(touched_blocks(&[]).is_empty());
        // Removals touch nothing new.
        assert_eq!(touched_blocks(&[splice(3, 6, 0)]), [3..3]);
    }

    #[test]
    fn a_block_of_each_other_kind_has_no_code() {
        let block = |body| Block { entry: ENTRY, part: 0, start: 0, last: true, body, inset: super::super::list::blocks::Inset::None };
        let plain = block(BlockBody::Notice { level: crate::agent::transcript::NoticeLevel::Info, text: "a".into() });
        assert!(block_slots(List::Main, &plain).is_empty());
        let part = block(BlockBody::AgentPart { block: Arc::new(code(Some("rust"), "fn a() {}")), continues: false });
        assert_eq!(block_slots(List::Main, &part).len(), 1);
        let thought = block(BlockBody::Thought { blocks: Arc::from([Arc::new(code(Some("rust"), "fn a() {}")), Arc::new(paragraph("x"))]), open: true });
        assert_eq!(block_slots(List::Main, &thought).len(), 1);
    }

    #[test]
    fn output_titles_and_raw_values_are_never_highlighted() {
        let text = |entry, item| ShownPart {
            entry,
            part: DetailPart::Text { item },
            text: Arc::from([Arc::new(code(Some("rust"), "fn a() {}"))]),
        };
        assert_eq!(part_slots(List::Main, &text(ENTRY, 3)).len(), 1);
        let output = ShownPart {
            entry: ENTRY,
            part: DetailPart::Output {
                item: 0,
                head: crate::agent::tool::OutputHead::new(None, None),
                code: Code::new(Some("cat src/main.rs".into()), "fn main() {}".to_string()),
                more: false,
            },
            text: Arc::from([]),
        };
        assert!(part_slots(List::Main, &output).is_empty());
        let raw = ShownPart { entry: ENTRY, part: DetailPart::Raw { which: crate::agent::tool::Raw::Input, code: Code::new(None, "{}".to_string()) }, text: Arc::from([]) };
        assert!(part_slots(List::Main, &raw).is_empty());
        let diff = ShownPart {
            entry: ENTRY,
            part: DetailPart::Diff {
                item: 4,
                head: DiffHead { op: "Modified".into(), path: "a.rs".into(), from: None },
                rows: Arc::<[DiffRow]>::from([]),
                more: false,
            },
            text: Arc::from([]),
        };
        assert_eq!(diff_items([&text(ENTRY, 0), &output, &diff]), [(ENTRY, 4)]);
    }
}
