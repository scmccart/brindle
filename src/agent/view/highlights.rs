//! The zone's code highlighting, the shell around the pure parts (OpenSpec
//! change `agents-code-highlighting`, design decisions 3, 4 and 12).
//!
//! The decisions are not here: which code a block shows, under which key and
//! in which language, is `model::code`; what is cached, in which order and
//! within which bounds, is `highlight::cache`; whose turn it is, is
//! `highlight::turns` (`fcis R1`, `R2`). This file gathers what the zone
//! shows after a splice, a sheet change or a scroll, asks for a turn, runs a
//! job on the background executor, applies what comes back and draws what is
//! ready:
//!
//! - **Nothing on the UI thread** (`process R13`, `R14`): the entity only
//!   notes what it shows and starts a task; [`AgentView`]'s `render` reads
//!   [`Highlighting::lights`] and the like, which clone a finished highlight.
//!   Code is drawn plain until its job comes back, so height never changes.
//! - **One job at a time in the whole app**, whatever the zones: a regular
//!   expression engine in C cannot be interrupted, and a hostile fence can
//!   hold it for seconds, so the [`Highlighter`] global hands out one turn.
//!   Each job is at most 64 KiB, and the zone that ends one asks again at the
//!   back of the line, so every zone, and every key a zone shows, gets its
//!   turn; a zone showing its code goes before one that does not. The turn
//!   is held until the job ends, whether or not its zone is still there,
//!   because the job cannot be stopped; a job that has not started when its
//!   zone closes is dropped, and a zone that closes while it waits is
//!   skipped.
//! - **A job is made at its turn** from the text as it is then, so a text
//!   that moved on while the zone waited is never tokenized as it was.
//!
//! Without the [`Highlighter`] global (a test window that does not
//! highlight) nothing is asked for and every block draws plain.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use brindle_ui::CodeHighlight;
use gpui::{App, EntityId, Global};

use super::*;
use crate::agent::highlight::cache::{CodeKey, Finished, HighlightCache, List, State, Want};
use crate::agent::highlight::engine::Grammars;
use crate::agent::highlight::language::{Language, language_for_fence, language_for_path};
use crate::agent::highlight::turns::{Asked, Turns};
use crate::agent::model::{DiffSlot, CodeSlot, Splice, block_slots, diff_items, part_slots, touched_blocks};
use crate::agent::transcript::AttachmentId;

/// The app's one highlighting state, set in `main.rs` before a window opens
/// (`ports R11`): the grammars (decoded by the first job, on the background
/// executor) and the turn every zone's job waits for.
pub struct Highlighter {
    grammars: Grammars,
    turns: Turns<EntityId>,
    /// The zones in line for the turn, to be woken when it is theirs.
    wake: HashMap<EntityId, WeakEntity<AgentView>>,
    /// What the tests count to show that one job runs at a time.
    #[cfg(test)]
    meter: Meter,
}

/// The jobs started, in order by zone, how many are out now and the most
/// at once.
#[cfg(test)]
#[derive(Default)]
pub struct Meter {
    pub started: Vec<EntityId>,
    pub out: usize,
    pub peak: usize,
}

impl Global for Highlighter {}

impl Highlighter {
    pub fn new() -> Self {
        Self {
            grammars: Grammars::new(),
            turns: Turns::new(),
            wake: HashMap::new(),
            #[cfg(test)]
            meter: Meter::default(),
        }
    }

    /// The jobs counted so far.
    #[cfg(test)]
    pub fn meter(&self) -> &Meter {
        &self.meter
    }

    /// Whether the grammars have been decoded.
    #[cfg(test)]
    pub fn grammars_ready(&self) -> bool {
        self.grammars.is_ready()
    }

    #[cfg_attr(not(test), expect(unused_variables))]
    fn begin(&mut self, zone: EntityId) {
        #[cfg(test)]
        {
            self.meter.started.push(zone);
            self.meter.out += 1;
            self.meter.peak = self.meter.peak.max(self.meter.out);
        }
    }

    fn end(&mut self) {
        #[cfg(test)]
        {
            self.meter.out = self.meter.out.saturating_sub(1);
        }
    }

    /// A zone that is closing leaves the line for the turn (one that holds it
    /// keeps it until its job ends, which cannot be stopped sooner).
    pub fn leave(&mut self, zone: EntityId) {
        self.turns.withdraw(zone);
        self.wake.remove(&zone);
    }

    /// The turn goes on from `from`: the next zone in line that is still
    /// there, with its handle; zones that are gone are passed over.
    fn pass(&mut self, from: EntityId) -> Option<WeakEntity<AgentView>> {
        let mut from = from;
        loop {
            let next = self.turns.done(from)?;
            match self.wake.remove(&next) {
                Some(weak) => return Some(weak),
                None => from = next,
            }
        }
    }
}

impl Default for Highlighter {
    fn default() -> Self {
        Self::new()
    }
}

/// `from` ended its job or gave up its turn: the next zone in line runs its
/// job. A zone that is gone, or that has nothing left, passes it on.
fn pass_turn(from: EntityId, cx: &mut App) {
    let mut from = from;
    while let Some(weak) = cx.global_mut::<Highlighter>().pass(from) {
        if weak.update(cx, |view, cx| view.run_turn(cx)).is_ok() {
            return;
        }
        // The zone is gone: its turn is skipped.
        from = weak.entity_id();
    }
}

/// Where a zone is in the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    /// Not asked, or between jobs.
    Idle,
    /// In line for the turn.
    Queued,
    /// Its job is out.
    Running,
}

/// A file change shown whole, with the highlight of each of its rows.
type DiffLights = (DiffSlot, Arc<[Option<CodeHighlight>]>);

/// What a zone has highlighted and what it still shows of it.
pub(super) struct Highlighting {
    cache: HighlightCache,
    /// The file changes shown, whole, with the highlight of each of their
    /// rows (`rows`, kept so a draw clones one `Arc`).
    diffs: HashMap<(List, EntryId, usize), DiffLights>,
    /// The keys of the blocks in view, and of the sheet's parts and open
    /// attachment: what a job takes first.
    in_view: HashSet<CodeKey>,
    sheet: HashSet<CodeKey>,
    /// The open attachment's key and the length of its text when it was last
    /// noted.
    attached: Option<(AttachmentId, usize)>,
    turn: Turn,
}

impl Highlighting {
    pub(super) fn new() -> Self {
        Self {
            cache: HighlightCache::new(),
            diffs: HashMap::new(),
            in_view: HashSet::new(),
            sheet: HashSet::new(),
            attached: None,
            turn: Turn::Idle,
        }
    }

    /// The zone is closing: its job that is out ends between two lines, and
    /// one that has not started ends at once.
    pub(super) fn close(&self) {
        self.cache.stop_job();
    }

    /// What the zone shows now: texts to highlight, and file changes (each
    /// as its sides' texts). Nothing is started.
    fn note(&mut self, mut slots: Vec<CodeSlot>, diffs: Vec<DiffSlot>) {
        let ids: Vec<_> = diffs.iter().map(|diff| (diff.list, diff.entry, diff.item)).collect();
        for diff in diffs {
            slots.extend(diff.slots());
            self.diffs.insert((diff.list, diff.entry, diff.item), (diff, Arc::from([])));
        }
        let wants: Vec<Want> = slots.iter().map(|slot| Want { key: slot.key, language: slot.language, text: &slot.text }).collect();
        self.cache.note(&wants);
        for id in ids {
            self.rebuild_rows(Some(id));
        }
    }

    /// The rows' highlights of one file change, or of all of them.
    fn rebuild_rows(&mut self, only: Option<(List, EntryId, usize)>) {
        let cache = &self.cache;
        for (id, (diff, rows)) in &mut self.diffs {
            if only.is_some_and(|only| only != *id) {
                continue;
            }
            *rows = diff.rows(|key, text| cache.get(key, text)).into();
        }
    }

    /// A job's result: whether anything drawn changed. What the cache would
    /// start next is not started: the next job is made at the zone's turn.
    fn settle(&mut self, finished: Finished) -> bool {
        let changed = self.cache.settle(finished);
        if changed {
            self.rebuild_rows(None);
        }
        changed
    }

    /// Tells the cache which keys are shown.
    fn show(&mut self) {
        let shown: HashSet<CodeKey> = self.in_view.union(&self.sheet).copied().collect();
        self.cache.show(&shown);
    }

    /// The highlight of each code block of a response, in its order: `None`
    /// for one that is plain.
    pub(super) fn lights(&self, slots: &[Option<CodeSlot>]) -> Option<Arc<[Option<CodeHighlight>]>> {
        if self.cache.is_empty() || slots.iter().all(Option::is_none) {
            return None;
        }
        Some(slots.iter().map(|slot| slot.as_ref().and_then(|slot| self.cache.get(&slot.key, &slot.text))).collect())
    }

    /// How far `key`'s highlight of `text` has got (the dump's `state=`).
    pub(super) fn state(&self, key: &CodeKey, text: &str) -> State {
        self.cache.state(key, text)
    }
}

/// What a block's code is drawn with.
#[derive(Clone, Default)]
pub(super) struct BlockLights {
    /// A message part's or a thought's code blocks, in `code_blocks`' order.
    pub codes: Option<Arc<[Option<CodeHighlight>]>>,
    /// A pending permission request's detail parts, in their order.
    pub parts: Vec<PartLights>,
}

/// What one part of a tool call's detail is drawn with.
#[derive(Clone, Default)]
pub(super) enum PartLights {
    #[default]
    Plain,
    /// A text item's code blocks, in `code_blocks`' order.
    Text(Arc<[Option<CodeHighlight>]>),
    /// A file change's rows, from its first.
    Diff(Arc<[Option<CodeHighlight>]>),
}

/// The list a conversation `which` is, as a key names it.
fn list_of(which: Which) -> List {
    match which {
        Which::Main => List::Main,
        Which::Subagent => List::Subagent,
    }
}

impl AgentView {
    /// The highlights `block` is drawn with: nothing for a block that has no
    /// code, or none highlighted yet.
    pub(super) fn block_lights(&self, which: Which, block: &Block) -> BlockLights {
        let list = list_of(which);
        match &block.body {
            BlockBody::AgentPart { .. } | BlockBody::Thought { .. } => {
                BlockLights { codes: self.highlighting.lights(&block_slots(list, block)), parts: Vec::new() }
            }
            BlockBody::Permission { detail, .. } => {
                BlockLights { codes: None, parts: detail.iter().map(|shown| self.part_lights(which, shown)).collect() }
            }
            BlockBody::UserText { .. }
            | BlockBody::Tool { .. }
            | BlockBody::Notice { .. }
            | BlockBody::Question { .. }
            | BlockBody::Failure { .. }
            | BlockBody::Compaction { .. }
            | BlockBody::Relayed { .. }
            | BlockBody::Commentary { .. }
            | BlockBody::Steps { .. } => BlockLights::default(),
        }
    }

    /// The highlights a tool call's detail part is drawn with, in the list
    /// `which`.
    pub(super) fn part_lights(&self, which: Which, shown: &ShownPart) -> PartLights {
        let list = list_of(which);
        match &shown.part {
            DetailPart::Text { .. } => match self.highlighting.lights(&part_slots(list, shown)) {
                Some(lights) => PartLights::Text(lights),
                None => PartLights::Plain,
            },
            DetailPart::Diff { item, .. } => match self.highlighting.diffs.get(&(list, shown.entry, *item)) {
                Some((_, rows)) if !rows.is_empty() => PartLights::Diff(rows.clone()),
                Some(_) | None => PartLights::Plain,
            },
            DetailPart::Title { .. }
            | DetailPart::Report { .. }
            | DetailPart::Output { .. }
            | DetailPart::Locations { .. }
            | DetailPart::Raw { .. }
            | DetailPart::Mark { .. } => PartLights::Plain,
        }
    }

    /// The highlight of the open attachment's text, when it is highlighted:
    /// over its shown text (without its last line break).
    pub(super) fn attachment_lights(&self, id: AttachmentId, text: &str) -> Option<CodeHighlight> {
        self.highlighting.cache.get(&CodeKey::Attachment { id }, shown_text(text))
    }

    /// The dump of the shown conversation with its `--- highlight` lines
    /// (`docs/reference/debug-hooks.md`): after each code block's `--- block`
    /// line, each diff item's `--- item` line and the open attachment's
    /// `--- attached` line, the language it is highlighted in (`none` for a
    /// plain one) and how far it has got (`plain`, `pending`, `done`, `cut`).
    pub fn annotate_dump(&self, dump: &str, cx: &App) -> String {
        let model = self.agent.read(cx).model();
        let which = model.shown_which();
        let list = list_of(which);
        let word = |slot: &Option<CodeSlot>| match slot {
            Some(slot) => (slot.language.name(), state_word(self.highlighting.state(&slot.key, &slot.text))),
            None => ("none", "plain".to_string()),
        };
        // What each drawn message part's code blocks are, and a thought's in
        // order (the dump numbers a thought's blocks as parts of their own).
        let mut parts: HashMap<(u64, usize), Vec<(&'static str, String)>> = HashMap::new();
        let mut thoughts: HashMap<u64, std::collections::VecDeque<(&'static str, String)>> = HashMap::new();
        for block in model.blocks_of(which) {
            let slots = block_slots(list, block);
            match &block.body {
                BlockBody::AgentPart { .. } => parts.entry((block.entry.0, block.part)).or_default().extend(slots.iter().map(&word)),
                BlockBody::Thought { .. } => thoughts.entry(block.entry.0).or_default().extend(slots.iter().map(&word)),
                BlockBody::UserText { .. }
                | BlockBody::Tool { .. }
                | BlockBody::Permission { .. }
                | BlockBody::Notice { .. }
                | BlockBody::Question { .. }
                | BlockBody::Failure { .. }
                | BlockBody::Compaction { .. }
                | BlockBody::Relayed { .. }
                | BlockBody::Steps { .. }
                | BlockBody::Commentary { .. } => {}
            }
        }
        let open = model.open_attachment();
        let mut out = String::with_capacity(dump.len());
        for line in dump.split_inclusive('\n') {
            out.push_str(line);
            let entry = field(line, "entry=");
            if line.starts_with("--- block ") {
                let (Some(entry), Some(part)) = (entry, field(line, "part=")) else { continue };
                // The words after `kind=code:` name a fence of a block of its own.
                let fence = line.split_once(" kind=code:").map(|(_, rest)| rest.split(' ').next().unwrap_or_default());
                let found = parts.remove(&(entry, usize::try_from(part).unwrap_or(usize::MAX))).unwrap_or_default();
                let found = match (fence, found.as_slice()) {
                    (Some(_), [one]) => vec![(None, one.clone())],
                    (Some(word), []) => match thoughts.get_mut(&entry).and_then(std::collections::VecDeque::pop_front) {
                        Some(one) => vec![(None, one)],
                        None => vec![(None, (language_for_fence(word).map_or("none", Language::name), "plain".to_string()))],
                    },
                    _ => found.into_iter().enumerate().map(|(index, one)| (Some(index), one)).collect(),
                };
                for (index, (language, state)) in found {
                    let index = index.map(|index| format!(" index={index}")).unwrap_or_default();
                    out.push_str(&format!("--- highlight entry={entry} part={part}{index} language={language} state={state}\n"));
                }
            } else if line.starts_with("--- item ") && line.contains(" kind=diff ") {
                let (Some(entry), Some(item)) = (entry, field(line, "index=")) else { continue };
                let (entry, item) = (EntryId(entry), usize::try_from(item).unwrap_or(usize::MAX));
                let diff = model.tool_change_of(which, entry, item).and_then(|change| DiffSlot::new(list, entry, item, change));
                let (language, state) = match &diff {
                    Some(diff) => {
                        let states: Vec<State> = diff.slots().iter().map(|slot| self.highlighting.state(&slot.key, &slot.text)).collect();
                        let cut = states.iter().find(|state| matches!(state, State::Cut(_)));
                        let state = cut.or_else(|| states.iter().find(|state| **state == State::Pending)).or(states.first());
                        (diff.language.name(), state.map_or("plain".to_string(), |state| state_word(*state)))
                    }
                    None => ("none", "plain".to_string()),
                };
                out.push_str(&format!("--- highlight entry={} item={item} language={language} state={state}\n", entry.0));
            } else if line.starts_with("--- attached ")
                && let (Some(entry), Some(index)) = (entry, field(line, "index="))
                && let Some((open_entry, open_index, _, AttachedState::Text { .. })) = open
                && (open_entry.0, open_index as u64) == (entry, index)
                && let Some((_, _, slot)) = self.attachment_slot(cx)
            {
                let state = state_word(self.highlighting.state(&slot.key, &slot.text));
                out.push_str(&format!("--- highlight entry={entry} attachment={index} language={} state={state}\n", slot.language.name()));
            }
        }
        out
    }

    /// How many texts the zone holds highlights for.
    #[cfg(test)]
    pub(crate) fn highlighting_len(&self) -> usize {
        self.highlighting.cache.len() + self.highlighting.diffs.len()
    }

    /// How far a key's highlight has got (the dump's `state=`).
    #[cfg(test)]
    pub(crate) fn highlight_state(&self, key: &CodeKey, text: &str) -> State {
        self.highlighting.state(key, text)
    }

    /// The blocks `ranges` of list `which` are new or changed (a splice): the
    /// zone notes their code and, when blocks left, forgets the code of what
    /// is gone.
    pub(super) fn highlight_splices(&mut self, which: Which, splices: &[Splice], cx: &mut Context<Self>) {
        if !cx.has_global::<Highlighter>() {
            return;
        }
        let ranges = touched_blocks(splices);
        self.note_blocks(which, &ranges, false, cx);
        if splices.iter().any(|splice| splice.count < splice.range.len()) {
            self.forget_highlights(cx);
        }
        self.ask_turn(cx);
    }

    /// The items of the conversation in view changed to `in_view`: their
    /// code is noted (a conversation just opened has had no splice) and is
    /// what a job takes first.
    pub(super) fn highlight_view(&mut self, in_view: Range<usize>, cx: &mut Context<Self>) {
        if !cx.has_global::<Highlighter>() {
            return;
        }
        self.note_blocks(Which::Main, std::slice::from_ref(&in_view), true, cx);
        self.ask_turn(cx);
    }

    /// The sheet changed, or its text did: the code of its parts and of the
    /// open attachment is noted and is shown.
    pub(super) fn highlight_sheet(&mut self, cx: &mut Context<Self>) {
        if !cx.has_global::<Highlighter>() {
            return;
        }
        let which = self.agent.read(cx).model().shown_which();
        let list = list_of(which);
        let parts: Vec<&ShownPart> = self
            .sheet_items
            .iter()
            .filter_map(|item| match item {
                SheetItem::Part(shown) => Some(shown),
                SheetItem::Text(_) | SheetItem::Message(..) => None,
            })
            .collect();
        let mut slots: Vec<CodeSlot> = parts.iter().flat_map(|shown| part_slots(list, shown)).flatten().collect();
        let diffs = self.diff_slots(which, &parts, cx);
        let mut keys: HashSet<CodeKey> = slots.iter().map(|slot| slot.key).chain(diffs.iter().flat_map(DiffSlot::keys)).collect();
        // The open attachment's text.
        let attached = self.attachment_slot(cx);
        self.highlighting.attached = attached.as_ref().map(|(id, len, _)| (*id, *len));
        if let Some((_, _, slot)) = attached {
            keys.insert(slot.key);
            slots.push(slot);
        }
        self.highlighting.sheet = keys;
        self.highlighting.show();
        self.highlighting.note(slots, diffs);
        self.ask_turn(cx);
    }

    /// Whether the open attachment's text changed since it was last noted:
    /// the sheet notes it again then.
    pub(super) fn attachment_changed(&self, cx: &App) -> bool {
        let now = self.open_attachment_text(cx).map(|(id, text)| (id, text.len()));
        now != self.highlighting.attached
    }

    /// The open text attachment's id and text.
    fn open_attachment_text<'a>(&self, cx: &'a App) -> Option<(AttachmentId, &'a str)> {
        let model = self.agent.read(cx).model();
        let (_, _, attachment, state) = model.open_attachment()?;
        match (attachment, state) {
            (Attachment::Text { id, .. }, AttachedState::Text { text, .. }) => Some((*id, text.as_str())),
            (Attachment::Text { .. } | Attachment::Image { .. } | Attachment::Link { .. }, _) => None,
        }
    }

    /// The slot of the open attachment's text, with its id and the length of
    /// its text: highlighted by the language its name names.
    fn attachment_slot(&self, cx: &App) -> Option<(AttachmentId, usize, CodeSlot)> {
        let (id, text) = self.open_attachment_text(cx)?;
        let model = self.agent.read(cx).model();
        let name = match model.open_attachment()?.2 {
            Attachment::Text { name, .. } | Attachment::Image { name, .. } | Attachment::Link { name, .. } => name.as_str(),
        };
        let language = language_for_path(name)?;
        Some((id, text.len(), CodeSlot { key: CodeKey::Attachment { id }, language, text: shown_text(text).to_string().into() }))
    }

    /// The file changes the detail `parts` draw, whole.
    fn diff_slots(&self, which: Which, parts: &[&ShownPart], cx: &App) -> Vec<DiffSlot> {
        let model = self.agent.read(cx).model();
        diff_items(parts.iter().copied())
            .into_iter()
            .filter_map(|(entry, item)| DiffSlot::new(list_of(which), entry, item, model.tool_change_of(which, entry, item)?))
            .collect()
    }

    /// Notes the code of the blocks in `ranges` of list `which` (clamped to
    /// the blocks there are), and gives the keys it found.
    fn note_blocks(&mut self, which: Which, ranges: &[Range<usize>], in_view: bool, cx: &mut Context<Self>) -> HashSet<CodeKey> {
        let list = list_of(which);
        let (slots, diffs) = {
            let model = self.agent.read(cx).model();
            let blocks = model.blocks_of(which);
            let mut slots = Vec::new();
            let mut parts: Vec<&ShownPart> = Vec::new();
            for block in ranges.iter().flat_map(|range| blocks.get(range.start.min(blocks.len())..range.end.min(blocks.len())).unwrap_or_default()) {
                slots.extend(block_slots(list, block).into_iter().flatten());
                if let BlockBody::Permission { detail, .. } = &block.body {
                    slots.extend(detail.iter().flat_map(|shown| part_slots(list, shown)).flatten());
                    parts.extend(detail.iter());
                }
            }
            (slots, self.diff_slots(which, &parts, cx))
        };
        let keys: HashSet<CodeKey> = slots.iter().map(|slot| slot.key).chain(diffs.iter().flat_map(DiffSlot::keys)).collect();
        if in_view {
            // Said before noted: a full cache takes in what is shown.
            self.highlighting.in_view.clone_from(&keys);
            self.highlighting.show();
        }
        self.highlighting.note(slots, diffs);
        keys
    }

    /// Blocks left the list: what no block, sheet or open attachment shows
    /// any more is forgotten.
    pub(super) fn forget_highlights(&mut self, cx: &mut Context<Self>) {
        let mut keys: HashSet<CodeKey> = HashSet::new();
        let mut diffs: HashSet<(List, EntryId, usize)> = HashSet::new();
        {
            let model = self.agent.read(cx).model();
            for which in [Which::Main, Which::Subagent] {
                let list = list_of(which);
                for block in model.blocks_of(which) {
                    keys.extend(block_slots(list, block).into_iter().flatten().map(|slot| slot.key));
                    if let BlockBody::Permission { detail, .. } = &block.body {
                        keys.extend(detail.iter().flat_map(|shown| part_slots(list, shown)).flatten().map(|slot| slot.key));
                        diffs.extend(diff_items(detail.iter()).into_iter().map(|(entry, item)| (list, entry, item)));
                    }
                }
            }
            let list = list_of(model.shown_which());
            for item in &self.sheet_items {
                if let SheetItem::Part(shown) = item {
                    keys.extend(part_slots(list, shown).into_iter().flatten().map(|slot| slot.key));
                    diffs.extend(diff_items([shown]).into_iter().map(|(entry, item)| (list, entry, item)));
                }
            }
        }
        if let Some((id, _)) = self.highlighting.attached {
            keys.insert(CodeKey::Attachment { id });
        }
        self.highlighting.diffs.retain(|id, _| diffs.contains(id));
        keys.extend(self.highlighting.diffs.values().flat_map(|(diff, _)| diff.keys()));
        self.highlighting.cache.retain(&keys);
        self.highlighting.in_view.retain(|key| keys.contains(key));
        self.highlighting.sheet.retain(|key| keys.contains(key));
    }

    /// Asks for the turn when the zone has something to tokenize and does
    /// not hold or wait for one already (a zone in line asks again, which
    /// moves it up when its code came into view).
    fn ask_turn(&mut self, cx: &mut Context<Self>) {
        if self.highlighting.turn == Turn::Running || !cx.has_global::<Highlighter>() {
            return;
        }
        if !self.highlighting.cache.has_work() {
            return;
        }
        let (id, shown, weak) = (cx.entity_id(), self.highlighting.cache.shown_waiting(), cx.weak_entity());
        let highlighter = cx.global_mut::<Highlighter>();
        match highlighter.turns.ask(id, shown) {
            Asked::Granted => self.run_turn(cx),
            Asked::Waiting => {
                highlighter.wake.insert(id, weak);
                self.highlighting.turn = Turn::Queued;
            }
        }
    }

    /// The turn is the zone's: the job for what it shows now runs on the
    /// background executor, and its result is applied here. The turn is
    /// given up when the job ends, whether or not the zone is still there.
    fn run_turn(&mut self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        let Some(job) = self.highlighting.cache.job() else {
            self.highlighting.turn = Turn::Idle;
            pass_turn(id, cx);
            return;
        };
        self.highlighting.turn = Turn::Running;
        let highlighter = cx.global_mut::<Highlighter>();
        highlighter.begin(id);
        let grammars = highlighter.grammars.clone();
        let task = cx.background_spawn(async move { job.run(&grammars) });
        cx.spawn(async move |this, cx| {
            let finished = task.await;
            let applied = this.update(cx, |view, cx| view.job_ended(finished, cx));
            if applied.is_err() {
                // The zone is gone: its job is over, and the turn goes on.
                cx.update(|cx| {
                    cx.global_mut::<Highlighter>().end();
                    pass_turn(id, cx);
                });
            }
        })
        .detach();
    }

    /// The zone's job ended: its result is taken, the turn passes to the next
    /// zone in line, and what is left to do asks again behind it.
    fn job_ended(&mut self, finished: Finished, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        let changed = self.highlighting.settle(finished);
        self.highlighting.turn = Turn::Idle;
        cx.global_mut::<Highlighter>().end();
        pass_turn(id, cx);
        if changed {
            cx.notify();
        }
        self.ask_turn(cx);
    }
}

/// The dump's `state=` value: the word, and for a cut text why (`cut cut=time`).
fn state_word(state: State) -> String {
    match state {
        State::Cut(cut) => format!("{} cut={}", state.name(), cut.name()),
        State::Plain | State::Pending | State::Done => state.name().to_string(),
    }
}

/// The number after `name` (`entry=`) in a dump line.
fn field(line: &str, name: &str) -> Option<u64> {
    let rest = line.split_once(name)?.1;
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// An attachment's text as a code block shows it: without its last line
/// break (`Code::new`).
fn shown_text(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
}
