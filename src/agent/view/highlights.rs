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
//!   expression engine in C cannot be interrupted inside a line, and a zone
//!   may hold any number of hostile fences, so the [`Highlighter`] global
//!   hands out one turn. Each job ends between two lines after a quarter of
//!   a second, and the zone that ends one asks again at the back of the line,
//!   so every zone, and every key a zone shows, gets its turn. A zone that
//!   closes stops its job between two lines and leaves the line; the turn is
//!   held until the job ends, whether or not its zone is still there.
//! - **A job is made at its turn** from the text as it is then, so a text
//!   that moved on while the zone waited is never tokenized as it was.
//! - **What is shown** is worked out from the items in view of the
//!   conversation that shows ([`InView`]) and the sheet, after a scroll and
//!   after a splice: code that appears in a block already in view is shown
//!   too.
//! - **A redraw is handed a bounded number of spans** (`highlight::drawn`),
//!   and only the rows of a file change whose highlight a job changed are
//!   built again.
//!
//! Without the [`Highlighter`] global (a test window that does not
//! highlight) nothing is asked for and every block draws plain.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use brindle_ui::CodeHighlight;
use gpui::{App, EntityId, Global};

use super::*;
use crate::agent::highlight::cache::{Clock, CodeKey, Finished, HighlightCache, List, Side, State, Want};
use crate::agent::highlight::clock::ThreadClock;
use crate::agent::highlight::drawn::Drawn;
use crate::agent::highlight::engine::Grammars;
use crate::agent::highlight::language::{Language, language_for_fence, language_for_path};
use crate::agent::highlight::turns::{Asked, Turns};
use crate::agent::model::{DiffSlot, CodeSlot, Splice, block_slots, diff_items, part_slots, touched_blocks};
use crate::agent::transcript::{AttachmentId, FileChange};

/// Starts a job's clock, on the thread that runs the job.
type StartClock = fn() -> Box<dyn Clock>;

/// The app's one highlighting state, set in `main.rs` before a window opens
/// (`ports R11`): the grammars (decoded by the first job, on the background
/// executor) and the turn every zone's job waits for.
pub struct Highlighter {
    grammars: Grammars,
    clock: StartClock,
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
        Self::with_clock(|| Box::new(ThreadClock::start()))
    }

    /// One whose jobs run by the clock `clock` starts, as a test sets it.
    pub fn with_clock(clock: StartClock) -> Self {
        Self {
            grammars: Grammars::new(),
            clock,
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
    /// keeps it until its job ends, at the end of the line it is on).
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

/// A file change's item in a log.
type DiffId = (List, EntryId, usize);

/// A file change shown, whole.
struct DiffLights {
    slot: DiffSlot,
    /// The highlight of each of its rows, kept so a draw clones one `Arc`.
    rows: Arc<[Option<CodeHighlight>]>,
    /// How many spans the rows have.
    spans: usize,
}

/// The items in view of each of the zone's two conversations, as their
/// scrollers last said: refreshed by a frame that changed them, and read
/// again after a splice, which may change what is at the same place.
#[derive(Debug, Default)]
struct InView {
    main: Range<usize>,
    subagent: Range<usize>,
}

impl InView {
    fn of(&mut self, which: Which) -> &mut Range<usize> {
        match which {
            Which::Main => &mut self.main,
            Which::Subagent => &mut self.subagent,
        }
    }
}

/// What a zone has highlighted and what it still shows of it.
pub(super) struct Highlighting {
    cache: HighlightCache,
    /// Which session's log the keys are of (`ChatModel::log`).
    log: u64,
    /// The file changes the sheet or a pending request shows.
    diffs: HashMap<DiffId, DiffLights>,
    in_view: InView,
    /// The keys of the sheet's parts and of the open attachment. With those
    /// of the blocks in view they are what a job takes first.
    sheet: HashSet<CodeKey>,
    /// The open attachment's key and the length of its text when it was last
    /// noted.
    attached: Option<(AttachmentId, usize)>,
    turn: Turn,
    /// What the redraw under way has been handed.
    drawn: RefCell<Drawn>,
    /// How many rows of file changes were built.
    #[cfg(test)]
    rows_rebuilt: usize,
}

impl Highlighting {
    pub(super) fn new() -> Self {
        Self {
            cache: HighlightCache::new(),
            log: 0,
            diffs: HashMap::new(),
            in_view: InView::default(),
            sheet: HashSet::new(),
            attached: None,
            turn: Turn::Idle,
            drawn: RefCell::default(),
            #[cfg(test)]
            rows_rebuilt: 0,
        }
    }

    /// A redraw of the zone begins.
    pub(super) fn begin_draw(&mut self) {
        self.drawn = RefCell::default();
    }

    /// Another session's entries took the zone's place: nothing held by an
    /// entry's number is theirs.
    fn start_over(&mut self, log: u64) {
        self.log = log;
        self.cache.start_over();
        self.diffs.clear();
        self.sheet.clear();
        self.attached = None;
    }

    /// The zone is closing: its job that is out ends between two lines, and
    /// one that has not started ends at once.
    pub(super) fn close(&self) {
        self.cache.stop_job();
    }

    /// What the zone shows now: texts to highlight, and file changes (each
    /// as its sides' texts). Nothing is started.
    fn note(&mut self, mut slots: Vec<CodeSlot>, diffs: Vec<DiffSlot>) {
        let mut moved = Vec::new();
        for slot in diffs {
            slots.extend(slot.slots());
            let id = (slot.list, slot.entry, slot.item);
            // A change noted again as it was keeps its rows.
            if self.diffs.get(&id).is_none_or(|held| held.slot != slot) {
                self.diffs.insert(id, DiffLights { slot, rows: Arc::from([]), spans: 0 });
                moved.push(id);
            }
        }
        let wants: Vec<Want> = slots.iter().map(|slot| Want { key: slot.key, language: slot.language, text: &slot.text }).collect();
        self.cache.note(&wants);
        self.rebuild_rows(moved);
    }

    /// The rows' highlights of the file changes `ids`.
    fn rebuild_rows(&mut self, ids: impl IntoIterator<Item = DiffId>) {
        for id in ids {
            let Some(held) = self.diffs.get_mut(&id) else { continue };
            held.rows = held.slot.rows(|key, text| self.cache.get(key, text)).into();
            held.spans = held.rows.iter().flatten().map(|row| row.spans().len()).sum();
            #[cfg(test)]
            {
                self.rows_rebuilt += held.rows.len();
            }
        }
    }

    /// A job's result: whether anything drawn changed. The next job is made
    /// at the zone's turn.
    fn settle(&mut self, finished: Finished) -> bool {
        let changed = self.cache.settle(finished);
        let diffs: HashSet<DiffId> = changed.iter().filter_map(diff_of).collect();
        self.rebuild_rows(diffs);
        !changed.is_empty()
    }

    /// Whether `key` has been noted: the cache holds it, or the file change
    /// it is of is held (a change the cache has no room for is not taken
    /// apart again with every splice).
    fn noted(&self, key: &CodeKey) -> bool {
        self.cache.holds(key) || diff_of(key).is_some_and(|id| self.diffs.contains_key(&id))
    }

    /// The highlight of `text` under `key`, unless this redraw has all the
    /// spans it is handed.
    fn light(&self, key: &CodeKey, text: &str) -> Option<CodeHighlight> {
        let light = self.cache.get(key, text)?;
        self.drawn.borrow_mut().take(*key, light.spans().len()).then_some(light)
    }

    /// The highlight of each code block of a response, in its order: `None`
    /// for one that is plain.
    pub(super) fn lights(&self, slots: &[Option<CodeSlot>]) -> Option<Arc<[Option<CodeHighlight>]>> {
        if self.cache.is_empty() || slots.iter().all(Option::is_none) {
            return None;
        }
        Some(slots.iter().map(|slot| slot.as_ref().and_then(|slot| self.light(&slot.key, &slot.text))).collect())
    }

    /// The highlight of each row of the file change `id`, from its first.
    fn rows(&self, id: DiffId) -> Option<Arc<[Option<CodeHighlight>]>> {
        let held = self.diffs.get(&id).filter(|held| !held.rows.is_empty())?;
        let (list, entry, item) = id;
        let whole = CodeKey::Diff { list, entry, item, hunk: 0, side: Side::Old };
        self.drawn.borrow_mut().take(whole, held.spans).then(|| held.rows.clone())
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

/// The list a conversation `which` is, as a key names it: `None` for the
/// shown subagent's while none shows.
fn list_of(model: &ChatModel, which: Which) -> Option<List> {
    match which {
        Which::Main => Some(List::Main),
        Which::Subagent => model.shown().thread().map(List::Subagent),
    }
}

/// The file change `key` is a side of.
fn diff_of(key: &CodeKey) -> Option<DiffId> {
    match key {
        CodeKey::Diff { list, entry, item, .. } => Some((*list, *entry, *item)),
        CodeKey::Message { .. } | CodeKey::Nested { .. } | CodeKey::ToolText { .. } | CodeKey::Attachment { .. } => None,
    }
}

/// Item `item` of `entry` of `list`, a file change, whole.
fn change_of(model: &ChatModel, (list, entry, item): DiffId) -> Option<&FileChange> {
    match list {
        List::Main => model.tool_change_of(Which::Main, entry, item),
        List::Subagent(_) => model.tool_change_of(Which::Subagent, entry, item),
        List::Ask(thread) => model.ask_change(thread, entry, item),
    }
}

/// The blocks at `range` of the items of conversation `which` (clamped to
/// those there are), each with the list its code is named in: the list's own
/// blocks, then, in the main conversation, the subagents' requests.
fn blocks_at(model: &ChatModel, which: Which, range: Range<usize>) -> Vec<(List, &Block)> {
    let blocks = model.blocks_of(which);
    let clamp = |range: Range<usize>, len: usize| range.start.min(len)..range.end.min(len);
    let list = list_of(model, which);
    let own = list.into_iter().flat_map(|list| blocks.get(clamp(range.clone(), blocks.len())).unwrap_or_default().iter().map(move |block| (list, block)));
    let asks = match which {
        Which::Main => model.ask_rows(),
        Which::Subagent => &[],
    };
    let after = range.start.saturating_sub(blocks.len())..range.end.saturating_sub(blocks.len());
    let asks = asks.get(clamp(after, asks.len())).unwrap_or_default();
    own.chain(asks.iter().map(|row| (List::Ask(row.thread), &row.block))).collect()
}

/// A pending request's detail parts: none for any other block.
fn detail_of(block: &Block) -> &[ShownPart] {
    match &block.body {
        BlockBody::Permission { detail, .. } => detail,
        BlockBody::AgentPart { .. }
        | BlockBody::Thought { .. }
        | BlockBody::UserText { .. }
        | BlockBody::Tool { .. }
        | BlockBody::Notice { .. }
        | BlockBody::Question { .. }
        | BlockBody::Failure { .. }
        | BlockBody::Compaction { .. }
        | BlockBody::Relayed { .. }
        | BlockBody::Commentary { .. }
        | BlockBody::Sent { .. }
        | BlockBody::Steps { .. } => &[],
    }
}

/// The texts `blocks` draw: their own fences', and their detail parts'.
fn slots_in(blocks: &[(List, &Block)]) -> Vec<CodeSlot> {
    let of = |(list, block): &(List, &Block)| {
        let parts = detail_of(block).iter().flat_map(|shown| part_slots(*list, shown));
        block_slots(*list, block).into_iter().chain(parts).flatten().collect::<Vec<_>>()
    };
    blocks.iter().flat_map(of).collect()
}

/// The file changes `blocks` draw.
fn diffs_in(blocks: &[(List, &Block)]) -> HashSet<DiffId> {
    blocks.iter().flat_map(|(list, block)| diff_items(detail_of(block)).into_iter().map(|(entry, item)| (*list, entry, item))).collect()
}

/// The slots of the file changes `ids`, each of a language.
fn diff_slots(model: &ChatModel, ids: impl IntoIterator<Item = DiffId>) -> Vec<DiffSlot> {
    ids.into_iter().filter_map(|id| DiffSlot::new(id.0, id.1, id.2, change_of(model, id)?)).collect()
}

impl AgentView {
    /// The highlights `block` is drawn with: nothing for a block that has no
    /// code, or none highlighted yet.
    pub(super) fn block_lights(&self, which: Which, block: &Block, cx: &App) -> BlockLights {
        match list_of(self.agent.read(cx).model(), which) {
            Some(list) => self.lights_in(list, block),
            None => BlockLights::default(),
        }
    }

    /// The highlights each part of a subagent's request in the main
    /// conversation is drawn with, in their order.
    pub(super) fn ask_lights(&self, row: &AskRow) -> Vec<PartLights> {
        self.lights_in(List::Ask(row.thread), &row.block).parts
    }

    fn lights_in(&self, list: List, block: &Block) -> BlockLights {
        match &block.body {
            BlockBody::AgentPart { .. } | BlockBody::Thought { .. } => {
                BlockLights { codes: self.highlighting.lights(&block_slots(list, block)), parts: Vec::new() }
            }
            BlockBody::Permission { detail, .. } => {
                BlockLights { codes: None, parts: detail.iter().map(|shown| self.lights_of(list, shown)).collect() }
            }
            BlockBody::UserText { .. }
            | BlockBody::Tool { .. }
            | BlockBody::Notice { .. }
            | BlockBody::Question { .. }
            | BlockBody::Failure { .. }
            | BlockBody::Compaction { .. }
            | BlockBody::Relayed { .. }
            | BlockBody::Commentary { .. }
            | BlockBody::Sent { .. }
            | BlockBody::Steps { .. } => BlockLights::default(),
        }
    }

    /// The highlights a tool call's detail part is drawn with in the sheet,
    /// which is of the conversation that shows.
    pub(super) fn part_lights(&self, shown: &ShownPart, cx: &App) -> PartLights {
        let model = self.agent.read(cx).model();
        list_of(model, model.shown_which()).map_or(PartLights::Plain, |list| self.lights_of(list, shown))
    }

    fn lights_of(&self, list: List, shown: &ShownPart) -> PartLights {
        match &shown.part {
            DetailPart::Text { .. } => match self.highlighting.lights(&part_slots(list, shown)) {
                Some(lights) => PartLights::Text(lights),
                None => PartLights::Plain,
            },
            DetailPart::Diff { item, .. } => match self.highlighting.rows((list, shown.entry, *item)) {
                Some(rows) => PartLights::Diff(rows),
                None => PartLights::Plain,
            },
            DetailPart::Title { .. }
            | DetailPart::Report { .. }
            | DetailPart::Output { .. }
            | DetailPart::Locations { .. }
            | DetailPart::Raw { .. }
            | DetailPart::Input { .. }
            | DetailPart::InputLength { .. }
            | DetailPart::FromRequest { .. }
            | DetailPart::Mark { .. } => PartLights::Plain,
        }
    }

    /// The highlight of the open attachment's text, when it is highlighted:
    /// over its shown text (without its last line break).
    pub(super) fn attachment_lights(&self, id: AttachmentId, text: &str) -> Option<CodeHighlight> {
        self.highlighting.light(&CodeKey::Attachment { id }, shown_text(text))
    }

    /// The dump of the shown conversation with its `--- highlight` lines
    /// (`docs/reference/debug-hooks.md`): after each code block's `--- block`
    /// line, each diff item's `--- item` line and the open attachment's
    /// `--- attached` line, the language it is highlighted in (`none` for a
    /// plain one) and how far it has got (`plain`, `pending`, `done`, `cut`).
    pub fn annotate_dump(&self, dump: &str, cx: &App) -> String {
        let model = self.agent.read(cx).model();
        let which = model.shown_which();
        let Some(list) = list_of(model, which) else { return dump.to_string() };
        let word =|slot: &Option<CodeSlot>| match slot {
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
                | BlockBody::Sent { .. }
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

    /// The flag that tells the job that is out to stop.
    #[cfg(test)]
    pub(crate) fn job_stop(&self) -> Option<Arc<std::sync::atomic::AtomicBool>> {
        self.highlighting.cache.stop_flag()
    }

    /// How many spans the last redraw was handed.
    #[cfg(test)]
    pub(crate) fn drawn_spans(&self) -> usize {
        self.highlighting.drawn.borrow().spans()
    }

    /// How many rows of file changes were built.
    #[cfg(test)]
    pub(crate) fn rows_rebuilt(&self) -> usize {
        self.highlighting.rows_rebuilt
    }

    /// Splices changed items of conversation `which`: the zone notes the code
    /// of the blocks they brought, and of what is in view now, and forgets
    /// the code of the blocks that left.
    pub(super) fn highlight_splices(&mut self, which: Which, splices: &[Splice], cx: &mut Context<Self>) {
        if !cx.has_global::<Highlighter>() {
            return;
        }
        let log = self.agent.read(cx).model().log();
        if log != self.highlighting.log {
            self.highlighting.start_over(log);
        }
        // Said before noted: a full cache makes room for what is shown.
        let in_view = self.show_code(cx);
        self.note_blocks(which, touched_blocks(splices), cx);
        self.note_missing(&in_view, cx);
        if splices.iter().any(|splice| splice.count < splice.range.len()) {
            self.forget_highlights(cx);
        }
        self.ask_turn(cx);
    }

    /// The items of conversation `which` in view changed to `in_view`: their
    /// code is what a job takes first, and is noted if it is not (a
    /// conversation just opened has had no splice).
    pub(super) fn highlight_view(&mut self, which: Which, in_view: Range<usize>, cx: &mut Context<Self>) {
        if !cx.has_global::<Highlighter>() {
            return;
        }
        *self.highlighting.in_view.of(which) = in_view;
        let in_view = self.show_code(cx);
        self.note_missing(&in_view, cx);
        self.ask_turn(cx);
    }

    /// The conversation that shows changed, or its list started over empty:
    /// the code of what is gone is forgotten, and what is in view of the one
    /// that shows is what is shown.
    pub(super) fn highlight_shown(&mut self, cx: &mut Context<Self>) {
        self.forget_highlights(cx);
        self.highlight_view(Which::Subagent, 0..0, cx);
    }

    /// The blocks in view of the conversation that shows.
    fn blocks_in_view<'a>(&self, model: &'a ChatModel) -> Vec<(List, &'a Block)> {
        let which = model.shown_which();
        let range = match which {
            Which::Main => &self.highlighting.in_view.main,
            Which::Subagent => &self.highlighting.in_view.subagent,
        };
        blocks_at(model, which, range.clone())
    }

    /// The keys of the code in view.
    fn keys_in_view(&self, cx: &App) -> HashSet<CodeKey> {
        let model = self.agent.read(cx).model();
        let blocks = self.blocks_in_view(model);
        let sides = diffs_in(&blocks).into_iter().filter_map(|id| Some(DiffSlot::keys_of(id.0, id.1, id.2, change_of(model, id)?)));
        let mut keys: HashSet<CodeKey> = sides.flatten().collect();
        keys.extend(slots_in(&blocks).into_iter().map(|slot| slot.key));
        keys
    }

    /// Tells the cache which keys are shown, those in view, which are given,
    /// and the sheet's.
    fn show_code(&mut self, cx: &App) -> HashSet<CodeKey> {
        let in_view = self.keys_in_view(cx);
        self.highlighting.cache.show(&in_view.union(&self.highlighting.sheet).copied().collect());
        in_view
    }

    /// Notes the code in view when some of its keys, `in_view`, aren't: it
    /// was never noted, or there was no room for it while it was out of view.
    fn note_missing(&mut self, in_view: &HashSet<CodeKey>, cx: &App) {
        if in_view.iter().all(|key| self.highlighting.noted(key)) {
            return;
        }
        let model = self.agent.read(cx).model();
        let blocks = self.blocks_in_view(model);
        let (slots, diffs) = (slots_in(&blocks), diff_slots(model, diffs_in(&blocks)));
        self.highlighting.note(slots, diffs);
    }

    /// The sheet changed, or its text did: the code of its parts and of the
    /// open attachment is noted and is shown.
    pub(super) fn highlight_sheet(&mut self, cx: &mut Context<Self>) {
        if !cx.has_global::<Highlighter>() {
            return;
        }
        let (mut slots, ids) = self.sheet_code(cx);
        let diffs = diff_slots(self.agent.read(cx).model(), ids);
        let mut keys: HashSet<CodeKey> = slots.iter().map(|slot| slot.key).chain(diffs.iter().flat_map(DiffSlot::keys)).collect();
        // The open attachment's text.
        let attached = self.attachment_slot(cx);
        self.highlighting.attached = attached.as_ref().map(|(id, len, _)| (*id, *len));
        if let Some((_, _, slot)) = attached {
            keys.insert(slot.key);
            slots.push(slot);
        }
        let before = std::mem::replace(&mut self.highlighting.sheet, keys);
        // What the sheet showed and nothing shows any more goes with it.
        if !before.is_subset(&self.highlighting.sheet) {
            self.forget_highlights(cx);
        }
        self.show_code(cx);
        self.highlighting.note(slots, diffs);
        self.ask_turn(cx);
    }

    /// The fences the sheet's parts draw, and the file changes.
    fn sheet_code(&self, cx: &App) -> (Vec<CodeSlot>, HashSet<DiffId>) {
        let model = self.agent.read(cx).model();
        let Some(list) = list_of(model, model.shown_which()) else { return Default::default() };
        let parts: Vec<&ShownPart> = self
            .sheet_items
            .iter()
            .filter_map(|item| match item {
                SheetItem::Part(shown) => Some(shown),
                SheetItem::Text(_) | SheetItem::Message(..) => None,
            })
            .collect();
        let slots = parts.iter().flat_map(|shown| part_slots(list, shown)).flatten().collect();
        (slots, diff_items(parts).into_iter().map(|(entry, item)| (list, entry, item)).collect())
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

    /// Notes the code of the items in `ranges` of conversation `which`.
    fn note_blocks(&mut self, which: Which, ranges: Vec<Range<usize>>, cx: &App) {
        let model = self.agent.read(cx).model();
        let blocks: Vec<(List, &Block)> = ranges.into_iter().flat_map(|range| blocks_at(model, which, range)).collect();
        let (slots, diffs) = (slots_in(&blocks), diff_slots(model, diffs_in(&blocks)));
        self.highlighting.note(slots, diffs);
    }

    /// Something left what the zone shows: the code that no block, request,
    /// sheet or open attachment draws any more is forgotten.
    fn forget_highlights(&mut self, cx: &App) {
        let model = self.agent.read(cx).model();
        let blocks: Vec<(List, &Block)> = [Which::Main, Which::Subagent].into_iter().flat_map(|which| blocks_at(model, which, 0..usize::MAX)).collect();
        let (sheet, sheet_diffs) = self.sheet_code(cx);
        let mut diffs = diffs_in(&blocks);
        diffs.extend(sheet_diffs);
        let mut keys: HashSet<CodeKey> = slots_in(&blocks).into_iter().chain(sheet).map(|slot| slot.key).collect();
        if let Some((id, _)) = self.highlighting.attached {
            keys.insert(CodeKey::Attachment { id });
        }
        self.highlighting.diffs.retain(|id, _| diffs.contains(id));
        keys.extend(self.highlighting.diffs.values().flat_map(|held| held.slot.keys()));
        self.highlighting.cache.retain(&keys);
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
        let clock = highlighter.clock;
        // The clock starts with the job, on the thread that runs it.
        let task = cx.background_spawn(async move { job.run(&grammars, clock().as_ref()) });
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
