//! The conversation list of an agent zone (OpenSpec change
//! `agents-model-state-ownership`, decision 3): the zone's copy of the
//! entries, their renders and blocks, the step groups, the facts kept as
//! copies are applied, and the attachment rows. Its fields are private to
//! this module and its children, so every per-entry record follows the
//! entries through the list's own methods: a trim, a reset and a new log
//! drop them together (decision 2).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use brindle_ui::TableFormat;
use gpui::SharedString;

use crate::agent::markdown::{self, Part};
use crate::agent::transcript::{BackgroundTask, Child, ChildState, Entry, EntryId, ThreadId};
use crate::config::Transcript;

use super::asks::AskRow;
use super::attach::{AttachedState, Bytes};
use super::attention::{WorkingRow, working_row};
use super::failure::ZoneNow;
use super::notices::{Details, notice_hidden};
use super::phase::Session;
use super::startup::{Start, StepRow, startup_rows};
use super::selection::{ChatPoint, ChatSelection, Place};
use super::{Block, BlockBody, ChatModel, RenderStats, Splice, TailItem, ToolSheet, UserShown, Which, suggestion};
use blocks::{Rich, StepDraw};
use change::{Due, Mark, Undrawn};
use facts::Facts;

pub(super) mod blocks;
pub(super) mod change;
pub(super) mod facts;
pub(super) mod steps;

/// The conversation's list.
#[derive(Debug, Clone, Default)]
pub(super) struct ChatList {
    /// The session's profile's name, which a rule of its list is named by.
    profile: String,
    /// The zone's copy of the kept entries, in id order.
    entries: Vec<(EntryId, Entry)>,
    /// The rendered parts of the agent messages and thoughts in `entries`
    /// (`types R10`): refreshed when one is appended to or replaced,
    /// rebuilt on a reset, dropped with a trimmed entry.
    rendered: BTreeMap<EntryId, Vec<Part>>,
    /// The renderer panicked once (logged once).
    render_failed: bool,
    /// How much the zone rendered, logged when it is left.
    stats: RenderStats,
    blocks: Vec<Block>,
    /// Thoughts the user opened or closed.
    toggled: BTreeMap<EntryId, bool>,
    /// The thought drawn open on its own: the latest entry while a turn
    /// runs.
    auto_open: Option<EntryId>,
    /// How each step of a grouped run is drawn (OpenSpec change
    /// `agents-tool-steps`, decision 2), as its blocks are now.
    steps: BTreeMap<EntryId, StepDraw>,
    /// Each grouped run's key, whether it is open and its summary's
    /// title, for the dump.
    step_heads: BTreeMap<EntryId, (bool, SharedString)>,
    /// The newest grouped run is live: its summary stands for the working
    /// row (decision 3).
    steps_live: bool,
    /// Some drawn group's summary spins, held live by the turn or by a
    /// running subagent.
    steps_moving: bool,
    /// The tool calls drawn as a Messaged line now, so a call that becomes
    /// or stops being one is spliced for its item's new height
    /// (`agents-subagent-spawn-line` review N2 and N5).
    messaged_drawn: BTreeSet<EntryId>,
    /// The commentary messages drawn as steps (OpenSpec change
    /// `agents-air-codex`, decision 4), as their blocks are now.
    commentary_steps: BTreeSet<EntryId>,
    /// Step groups the user opened or closed, by key.
    steps_toggled: BTreeMap<EntryId, bool>,
    /// The rendered Markdown of tool calls' text items, by entry and item;
    /// the source stays in the entry (OpenSpec change `agents-absorb-cost`,
    /// decision 8).
    texts: BTreeMap<(EntryId, usize), Rich>,
    /// The latest user message, the pending permissions and the tool calls
    /// still running, kept as copies are applied (decision 7).
    facts: Facts,
    /// What the updates since the last draw changed (decision 4).
    undrawn: Undrawn,
    /// What the list holds after the blocks (the working row or the startup
    /// steps), as the last draw left it.
    drawn_tail: Vec<TailItem>,
    /// The user entries' kept-attachment rows not closed, by entry and
    /// attachment (decision 9): only an open row holds its bytes.
    rows: BTreeMap<(EntryId, usize), AttachedState>,
    /// The bytes of each row still loading, as its pieces arrive.
    fetched: BTreeMap<(EntryId, usize), Vec<u8>>,
    /// The selection in this list's texts (OpenSpec change
    /// `agents-chat-selection`, decision 5): it follows the blocks, and a
    /// reset and a new log drop it.
    selection: ChatSelection,
    /// The user message whose sheet is open, its whole text held once as a
    /// shared string (OpenSpec change `agents-user-bubble-one-part`,
    /// decision 6), so the sheet, a selection in it and a copy of it share
    /// one allocation instead of copying a pasted megabyte at each step.
    /// Taken by [`ChatList::hold_whole`], kept in step as copies are
    /// applied.
    whole: Option<(EntryId, SharedString)>,
    /// Which session's log the entries are of ([`LogCount`]).
    log: LogCount,
}

/// How many sessions' logs a list has held (OpenSpec change
/// `agents-code-highlighting`): another session's entries take the same
/// numbers (`agents-client-state-fixes`, decision 9), so what is kept by an
/// entry's number outside the list is of one log. A replay of the same
/// session, and a clear, whose numbers carry on, are the same log.
#[derive(Debug, Clone, Copy, Default)]
struct LogCount {
    logs: u64,
    /// A new session began, and its first entries have not come: the ones
    /// held are still the old log's.
    due: bool,
}

/// What the list reads of the rest of the zone as it draws: the session's
/// facts, the start's steps and which notices are drawn. The chat model
/// builds it for each call, so it is never kept.
pub(super) struct Context<'a> {
    pub session: &'a Session,
    /// The profile's name, which the agent's own turn's row shows.
    pub profile: &'a str,
    pub start: Option<&'a Start>,
    pub transcript: Transcript,
    pub details: Details,
    /// The session's subagents and background tasks, and the conversation
    /// the list is (`None`: the main one), which a subagent's or a
    /// backgrounded call's line reads (OpenSpec change
    /// `agents-air-background-work`, decisions 6 and 7).
    pub children: &'a [Child],
    pub tasks: &'a [BackgroundTask],
    pub thread: Option<ThreadId>,
    /// The subagents' pending requests the main conversation draws after
    /// its last entry, oldest first (`agents-breadcrumb-menus`, decision
    /// 4); none in a subagent's own list, which shows its own.
    pub asked: &'a [AskRow],
}

impl<'a> Context<'a> {
    /// What the main conversation's list reads of the zone: its session,
    /// its profile's name, its start, its notice settings, and the
    /// session's subagents and tasks.
    pub(super) fn of(
        session: &'a Session,
        profile: &'a str,
        start: Option<&'a Start>,
        (transcript, details): (Transcript, Details),
        (children, tasks, asked): (&'a [Child], &'a [BackgroundTask], &'a [AskRow]),
    ) -> Self {
        Self { session, profile, start, transcript, details, children, tasks, thread: None, asked }
    }

    /// Whether tool entry `id` of this list started a subagent that still
    /// runs: it keeps its step group live (decision 6).
    pub fn child_runs(&self, id: EntryId) -> bool {
        self.reports() && self.children.iter().any(|child| child.parent == self.thread && child.call == Some(id) && child.state.is_live())
    }
}

impl Context<'_> {
    /// Whether the session can still report on a subagent: its agent's
    /// phase is live and it is open. Once it is lost, broken, or ended, no
    /// event will end a record that still reads running, so nothing holds a
    /// group live or works for it; a respawn that finds it running brings
    /// it back (`agents-subagent-spawn-line` review S5).
    pub fn reports(&self) -> bool {
        self.session.reports()
    }

    /// Whether `entry` is a notice the zone doesn't draw.
    pub fn hides(&self, entry: &Entry) -> bool {
        notice_hidden(entry, self.transcript, self.details)
    }

    /// The working row, while a turn runs (`asks`: the requests and
    /// questions waiting on the person).
    /// A subagent's list's is `Working…` while the subagent runs and
    /// nothing in it waits on the person (OpenSpec change
    /// `agents-air-background-work`).
    pub fn working(&self, asks: usize) -> Option<WorkingRow> {
        match self.thread {
            // A subagent's request in the main conversation waits on the
            // person as the main one's own do.
            None => working_row(self.session, self.profile, asks + self.asked.len(), self.tasks),
            Some(thread) => {
                let child = self.children.iter().find(|child| child.thread == thread)?;
                (self.reports() && child.state == ChildState::Running && asks == 0).then_some(WorkingRow::Working)
            }
        }
    }

    /// The startup block's steps, with no seconds.
    pub fn startup(&self) -> Vec<StepRow> {
        self.start.map_or_else(Vec::new, |start| startup_rows(Some(start), self.session, start.opened()))
    }

    /// What the failure alerts' actions read of the zone now.
    /// A subagent's list offers no failure's action: its conversation
    /// takes no prompt.
    pub fn zone(&self) -> ZoneNow {
        match self.thread {
            None => ZoneNow { running: self.session.turn_running(), ready: suggestion::agent_ready(self.session.phase()) },
            Some(_) => ZoneNow { running: false, ready: false },
        }
    }
}

impl ChatList {
    /// An empty list for a session of `profile`.
    pub(super) fn of(profile: &str) -> Self {
        Self { profile: profile.to_owned(), ..Self::default() }
    }

    /// The profile has another name now: lines drawn from here on say it.
    pub(super) fn set_profile(&mut self, profile: &str) {
        self.profile = profile.to_owned();
    }

    /// The zone's copy of the kept entries, in id order.
    pub(super) fn entries(&self) -> &[(EntryId, Entry)] {
        &self.entries
    }

    /// Entry `id`'s rendered parts.
    #[cfg(test)]
    pub(super) fn rendered(&self, id: EntryId) -> Option<&[Part]> {
        self.rendered.get(&id).map(Vec::as_slice)
    }

    /// The entries that have rendered parts, in id order.
    #[cfg(test)]
    pub(super) fn rendered_ids(&self) -> Vec<EntryId> {
        self.rendered.keys().copied().collect()
    }

    pub(super) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The selection in this list's texts.
    pub(super) fn selection(&self) -> &ChatSelection {
        &self.selection
    }

    /// The blocks a selection in `place` reads, for entry `entry`: the
    /// list's own, or, in the sheet, the one that stands for the user
    /// message the sheet shows whole ([`blocks::sheet_block`]).
    fn selecting<'a>(blocks: &'a [Block], whole: Option<&(EntryId, SharedString)>, place: Place, entry: EntryId) -> Cow<'a, [Block]> {
        match place {
            Place::Chat => Cow::Borrowed(blocks),
            Place::Sheet => Cow::Owned(blocks::sheet_block(whole, entry).into_iter().collect()),
        }
    }

    /// Holds user message `entry`'s whole text for its sheet, or nothing
    /// for `None`, or when this list has no such message.
    pub(super) fn hold_whole(&mut self, entry: Option<EntryId>) {
        self.whole = entry.and_then(|id| self.whole_of(id));
    }

    /// User message `id`'s whole text, as one shared string, its placed
    /// attachments as their labels.
    fn whole_of(&self, id: EntryId) -> Option<(EntryId, SharedString)> {
        let at = self.entries.binary_search_by_key(&id, |(own, _)| *own).ok()?;
        match &self.entries[at].1 {
            // A placed attachment reads as its label in its place, as the
            // bubble's chip and a copy of it give it.
            Entry::User { text, attachments, .. } if attachments.iter().any(|attachment| attachment.at().is_some()) => {
                Some((id, blocks::labelled_text(text, attachments).into()))
            }
            Entry::User { text, .. } => Some((id, text.clone().into())),
            Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// The whole text of the user message whose sheet is open, when it is
    /// `id`: a clone of the shared string, not a copy of the text.
    pub(super) fn whole_text(&self, id: EntryId) -> Option<SharedString> {
        self.whole.as_ref().filter(|(held, _)| *held == id).map(|(_, text)| text.clone())
    }

    /// A press on a text at `at` ([`ChatSelection::press`]).
    fn select_press(&mut self, at: ChatPoint, clicks: usize, shift: bool) {
        let blocks = Self::selecting(&self.blocks, self.whole.as_ref(), at.place, at.entry);
        self.selection.press(at, clicks, shift, &blocks);
    }

    /// The drag moved to `at`: whether the selection changed.
    fn select_drag(&mut self, at: ChatPoint) -> bool {
        let blocks = Self::selecting(&self.blocks, self.whole.as_ref(), at.place, at.entry);
        self.selection.drag_to(at, &blocks)
    }

    /// Drops the selection: whether there was one.
    pub(super) fn clear_selection(&mut self) -> bool {
        self.selection.clear()
    }

    /// Drops the selection when it is in the sheet's text: whether it was.
    pub(super) fn clear_sheet_selection(&mut self) -> bool {
        self.selection.clear_sheet()
    }

    /// While a drag is held, the first and last points it can reach.
    fn selection_reach(&self) -> Option<(ChatPoint, ChatPoint)> {
        let ChatSelection::Dragging { word, .. } = &self.selection else { return None };
        let blocks = Self::selecting(&self.blocks, self.whole.as_ref(), word.0.place, word.0.entry);
        self.selection.reach_ends(&blocks)
    }

    /// What a copy gives of the selection, wherever it is.
    pub(super) fn selection_text(&self) -> Option<String> {
        let anchor = self.selection.anchor()?;
        let blocks = Self::selecting(&self.blocks, self.whole.as_ref(), anchor.place, anchor.entry);
        self.selection.copy_text(&blocks)
    }

    /// The facts kept as copies are applied.
    pub(super) fn facts(&self) -> &Facts {
        &self.facts
    }

    /// How much the zone has rendered so far.
    pub(super) fn render_stats(&self) -> RenderStats {
        self.stats
    }

    /// A render outside the list failed (a plan's Markdown): whether it is
    /// the zone's first, which is logged once.
    pub(super) fn first_render_failure(&mut self) -> bool {
        !std::mem::replace(&mut self.render_failed, true)
    }

    /// The row of user entry `entry`'s attachment `index`, as it is drawn.
    pub(super) fn row_state(&self, entry: EntryId, index: usize) -> &AttachedState {
        self.rows.get(&(entry, index)).unwrap_or(&AttachedState::Closed)
    }

    /// The images the open rows show.
    pub(super) fn row_images(&self) -> impl Iterator<Item = &Bytes> {
        self.rows.values().filter_map(|state| match state {
            AttachedState::Image(bytes) => Some(bytes),
            AttachedState::Closed
            | AttachedState::Loading { .. }
            | AttachedState::Text { .. }
            | AttachedState::Gone(_)
            | AttachedState::Undrawable => None,
        })
    }

    /// Row `(entry, index)` shows `state`, redrawn with the next draw; its
    /// bytes so far are kept only while it is loading.
    pub(super) fn set_row(&mut self, entry: EntryId, index: usize, state: AttachedState) {
        if !matches!(state, AttachedState::Loading { .. }) {
            self.fetched.remove(&(entry, index));
        }
        self.rows.insert((entry, index), state);
        self.undrawn.mark(entry, Mark::Changed);
    }

    /// Closes row `(entry, index)`, dropping its bytes: whether it was
    /// open.
    pub(super) fn close_row(&mut self, entry: EntryId, index: usize) -> bool {
        self.fetched.remove(&(entry, index));
        let open = self.rows.remove(&(entry, index)).is_some();
        if open {
            self.undrawn.mark(entry, Mark::Changed);
        }
        open
    }

    /// Closes every attachment row, dropping its bytes.
    pub(super) fn close_rows(&mut self) {
        let open: Vec<(EntryId, usize)> = self.rows.keys().copied().collect();
        for (entry, index) in open {
            self.close_row(entry, index);
        }
    }

    /// The bytes row `(entry, index)` holds so far.
    pub(super) fn fetched_len(&self, entry: EntryId, index: usize) -> u64 {
        self.fetched.get(&(entry, index)).map_or(0, |bytes| bytes.len() as u64)
    }

    /// Adds `data` to the bytes of loading row `(entry, index)`: how many
    /// it holds now.
    pub(super) fn fetch(&mut self, entry: EntryId, index: usize, data: &[u8]) -> u64 {
        let bytes = self.fetched.entry((entry, index)).or_default();
        bytes.extend_from_slice(data);
        bytes.len() as u64
    }

    /// Takes the bytes row `(entry, index)` loaded.
    pub(super) fn take_fetched(&mut self, entry: EntryId, index: usize) -> Vec<u8> {
        self.fetched.remove(&(entry, index)).unwrap_or_default()
    }

    /// Drops the bytes row `(entry, index)` loaded so far.
    pub(super) fn drop_fetched(&mut self, entry: EntryId, index: usize) {
        self.fetched.remove(&(entry, index));
    }

    /// No row holds bytes.
    #[cfg(test)]
    pub(super) fn nothing_fetched(&self) -> bool {
        self.fetched.is_empty()
    }

    /// Entry `id`'s place in the list changed: drawn again with the next
    /// draw.
    pub(super) fn mark_changed(&mut self, id: EntryId) {
        self.undrawn.mark(id, Mark::Changed);
    }

    /// The `--- block` line of each of entry `id`'s top-level blocks, in
    /// order, each followed by a `--- link` line per link in it. A long
    /// table's or list's parts are one block (OpenSpec change
    /// `agents-markdown-long-blocks`, decision 5): the first part's kind,
    /// the parts' texts joined, all their links.
    pub(super) fn part_lines(&self, id: EntryId, plan: &dyn Fn(&str) -> crate::links::Plan) -> String {
        let mut out = String::new();
        let mut groups: Vec<Vec<&Part>> = Vec::new();
        for part in self.rendered.get(&id).into_iter().flatten() {
            match groups.last_mut() {
                Some(group) if part.continues => group.push(part),
                Some(_) | None => groups.push(vec![part]),
            }
        }
        for (index, group) in groups.iter().enumerate() {
            let kind = markdown::kind_word(&group[0].block);
            let text = group.iter().map(|part| markdown::shown_text(&part.block)).collect::<Vec<_>>().join("\n");
            out.push_str(&format!("--- block entry={id} part={index} kind={kind} {text:?}\n"));
            for (link, text) in group.iter().flat_map(|part| markdown::block_links(&part.block)) {
                let action = markdown::link_action(&link.target, plan(&link.target));
                out.push_str(&format!(
                    "--- link entry={id} part={index} target={:?} text={text:?} action={}\n",
                    link.target.as_ref(),
                    markdown::action_word(&action)
                ));
            }
            // Its citations after its links (`agents-ui-reference-gaps`).
            for (citation, text) in group.iter().flat_map(|part| markdown::block_citations(&part.block)) {
                let action = markdown::link_action(&citation.target, plan(&citation.target));
                let title = citation.title.as_ref().map(|t| format!(" title={:?}", t.as_ref())).unwrap_or_default();
                let description =
                    citation.description.as_ref().map(|d| format!(" description={:?}", d.as_ref())).unwrap_or_default();
                out.push_str(&format!(
                    "--- citation entry={id} part={index} target={:?} text={text:?}{title}{description} action={}\n",
                    citation.target.as_ref(),
                    markdown::action_word(&action)
                ));
            }
        }
        out
    }
}

/// The chat model's side of the list: what it reads of the zone, and the
/// public calls the view makes, each one the list's.
impl ChatModel {
    /// What the list reads of the zone now.
    pub(super) fn list_context(&self) -> Context<'_> {
        let background = (self.threads.children(), self.threads.tasks(), self.threads.ask_rows());
        Context::of(&self.session, &self.profile, self.start.as_ref(), (self.transcript, self.details), background)
    }

    /// The list, to change, with what it reads of the zone.
    pub(super) fn list_in_context(&mut self) -> (&mut ChatList, Context<'_>) {
        let background = (self.threads.children(), self.threads.tasks(), self.threads.ask_rows());
        let context = Context::of(&self.session, &self.profile, self.start.as_ref(), (self.transcript, self.details), background);
        (&mut self.list, context)
    }

    /// Held entry `id`.
    pub(super) fn held(&self, id: EntryId) -> Option<&Entry> {
        self.list.held(id)
    }

    #[cfg(test)]
    pub(super) fn thought_open(&self, id: EntryId) -> bool {
        self.list.thought_open(id)
    }

    pub fn blocks(&self) -> &[Block] {
        self.list.blocks()
    }

    /// How much the zone has rendered so far.
    pub fn render_stats(&self) -> RenderStats {
        self.list.render_stats()
    }

    /// The conversation list's items: the blocks, then the working row
    /// while it shows (OpenSpec change `agents-zone-focus-and-scroll`,
    /// decision 5).
    pub fn item_count(&self) -> usize {
        self.list.item_count(&self.list_context())
    }

    /// The items after the blocks as they should be now: the working row,
    /// or the startup block's steps.
    pub fn tail_now(&self) -> Vec<TailItem> {
        self.list.tail_now(&self.list_context())
    }

    /// The list's change for the items after the blocks since the list last
    /// had them: the shell calls it once the start's times were stamped,
    /// which can add or finish a step.
    pub fn retail(&mut self) -> Option<Splice> {
        let (list, context) = self.list_in_context();
        list.working(&context)
    }

    /// Draws what the updates marked ([`change`]'s draw).
    pub fn draw(&mut self, due: Due) -> Vec<Splice> {
        let (list, context) = self.list_in_context();
        list.draw(due, &context)
    }

    /// Whether a settled draw left entries for the next whole one.
    pub fn draw_left(&self) -> bool {
        self.list.draw_left()
    }

    // The sheet belongs to the conversation shown (OpenSpec change
    // `agents-air-background-work`): what it reads, the shown list's.

    /// Compaction entry `entry`'s summary, for its sheet; `None` when it
    /// has none.
    pub fn compaction_summary(&self, entry: EntryId) -> Option<&str> {
        self.shown_list().compaction_summary(entry)
    }

    /// What content item `item` of tool entry `entry` copies.
    pub fn tool_copy_text(&self, entry: EntryId, item: usize) -> Option<String> {
        self.shown_list().tool_copy_text(entry, item)
    }

    /// Tool entry `entry`'s sheet; a background task's call says so, naming
    /// the conversation that started it.
    pub fn tool_sheet(&self, entry: EntryId) -> Option<ToolSheet> {
        self.shown_list().tool_sheet(entry, self.call_task_words(entry))
    }

    /// Commentary `entry`'s whole text, for its sheet.
    pub fn commentary_text(&self, entry: EntryId) -> Option<&str> {
        self.shown_list().commentary_text(entry)
    }

    /// Relayed entry `entry`'s whole text, for its sheet.
    pub fn relayed_text(&self, entry: EntryId) -> Option<&str> {
        self.shown_list().relayed_text(entry)
    }

    /// The step groups: each one's key, whether it is open, and its
    /// summary's title, in order.
    pub fn step_groups(&self) -> impl Iterator<Item = (EntryId, bool, &SharedString)> {
        self.list.step_groups()
    }

    // The toggles act on the conversation shown, whose scroller takes
    // their splices ([`ChatModel::shown_which`]).

    /// A step group's summary pressed: opens or closes group `key`.
    pub fn toggle_step_group(&mut self, key: EntryId) -> Vec<Splice> {
        self.in_shown(|list, context| list.toggle_step_group(key, context))
    }

    /// `toggle_agent_steps`: opens every step group when one is closed,
    /// else closes them all.
    pub fn toggle_steps(&mut self) -> Vec<Splice> {
        self.in_shown(|list, context| list.toggle_steps(context))
    }

    /// The thought trigger: opens or closes thought `id`.
    pub fn toggle_thought(&mut self, id: EntryId) -> Vec<Splice> {
        self.in_shown(|list, context| list.toggle_thought(id, context))
    }

    /// `toggle_agent_thoughts`: opens every thought when one is closed,
    /// else closes them all.
    pub fn toggle_thoughts(&mut self) -> Vec<Splice> {
        self.in_shown(|list, context| list.toggle_thoughts(context))
    }

    /// The block of the conversation shown a pending permission request's
    /// buttons are drawn in.
    pub fn permission_block(&self, entry: EntryId) -> Option<usize> {
        self.shown_list().permission_block(entry)
    }

    /// The user messages of the conversation shown whose bubble is trimmed
    /// (OpenSpec change `agents-user-bubble-one-part`, decision 6), in
    /// order: each has a `Show whole message` button, a focus stop.
    pub fn trimmed_messages(&self) -> Vec<EntryId> {
        self.shown_list()
            .blocks()
            .iter()
            .filter(|block| matches!(&block.body, BlockBody::UserText { shown: UserShown::Trimmed { .. }, .. }))
            .map(|block| block.entry)
            .collect()
    }

    /// The block waiting question `entry`'s card is drawn in.
    pub fn question_block(&self, entry: EntryId) -> Option<usize> {
        self.list.question_block(entry)
    }

    /// `copy_last_agent_message`: the latest agent message's text.
    pub fn last_agent_message(&self) -> Option<String> {
        self.list.last_agent_message()
    }

    /// `copy_last_code_block`: the last code block's text.
    pub fn last_code_block(&self) -> Option<String> {
        self.list.last_code_block()
    }

    /// A table's copy in `format`: the `index`-th table of entry `id` of
    /// list `which` (an entry's number means its own in each conversation),
    /// rendered part `part` (a message's part or a thought's block), as the
    /// agent wrote it (OpenSpec change `agents-table-copy`). `None` for a
    /// table the entry no longer has.
    pub fn table_copy(&self, which: Which, id: EntryId, part: usize, index: usize, format: TableFormat) -> Option<String> {
        let list = self.list_of(which);
        let start = list.table_start(id, part, index)?;
        list.table_text(id, start, format)
    }

    /// `copy_last_table_markdown` and `copy_last_table_html`: the last
    /// table of the latest agent message that has one, in `format`.
    pub fn last_table_copy(&self, format: TableFormat) -> Option<String> {
        let (id, start) = self.list.last_table()?;
        self.list.table_text(id, start, format)
    }

    /// Entry `id`'s rendered parts' places in the dump's numbering.
    pub fn part_places(&self, id: EntryId) -> Vec<markdown::PartPlace> {
        self.list.part_places(id)
    }

    /// An entry's whole text, for a message's copy button.
    pub fn message_text(&self, id: EntryId) -> Option<&str> {
        self.list.message_text(id)
    }

    /// An entry's text for a message's copy button, a placed attachment as
    /// its label in its place.
    pub fn message_copy(&self, id: EntryId) -> Option<String> {
        self.list.message_copy(id)
    }

    // The conversation's selection (OpenSpec change `agents-chat-selection`,
    // decision 5): each list holds its own, and the view's pointer goes to
    // the list it draws.

    /// The selection in list `which`.
    pub fn selection_of(&self, which: Which) -> &ChatSelection {
        self.list_of(which).selection()
    }

    /// A press on a text of list `which` at `at`, with `clicks` and
    /// `shift`: a drag starts there, or a made selection's head moves.
    pub fn select_press(&mut self, which: Which, at: ChatPoint, clicks: usize, shift: bool) {
        if let Some(list) = self.list_of_mut(which) {
            list.select_press(at, clicks, shift);
        }
    }

    /// The drag in list `which` moved to `at`: whether its selection
    /// changed, so the view draws again only then.
    pub fn select_drag(&mut self, which: Which, at: ChatPoint) -> bool {
        self.list_of_mut(which).is_some_and(|list| list.select_drag(at))
    }

    /// The drag in list `which` ended: whether its selection changed. It
    /// writes nothing anywhere (decision 11).
    pub fn select_release(&mut self, which: Which) -> bool {
        self.list_of_mut(which).is_some_and(|list| list.selection.release())
    }

    /// Drops list `which`'s selection: whether there was one.
    pub fn clear_selection(&mut self, which: Which) -> bool {
        self.list_of_mut(which).is_some_and(ChatList::clear_selection)
    }

    /// While a drag is held in list `which`, the first and last points it
    /// can reach ([`ChatSelection::reach_ends`]).
    pub fn selection_reach(&self, which: Which) -> Option<(ChatPoint, ChatPoint)> {
        self.list_of(which).selection_reach()
    }

    /// What `Copy` gives from list `which` (decision 6): its selection's
    /// shown text, `None` with nothing selected.
    pub fn selection_text(&self, which: Which) -> Option<String> {
        self.list_of(which).selection_text()
    }

    /// The whole text of user message `entry` of list `which` while its
    /// sheet is open, one shared string held by the list.
    pub fn sheet_message(&self, which: Which, entry: EntryId) -> Option<SharedString> {
        self.list_of(which).whole_text(entry)
    }

    /// The range the sheet's text paints as selected, when list `which`'s
    /// selection is in the sheet's message `entry` (a text `len` bytes
    /// long).
    pub fn sheet_selection(&self, which: Which, entry: EntryId, len: usize) -> Option<std::ops::Range<usize>> {
        self.list_of(which).selection().sheet_range(entry, len)
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::shared::Changes;
    use crate::agent::transcript::{Attachment, AttachmentId, Entry, ImageType};

    use super::super::harness::*;
    use super::change::Copied;
    use super::*;

    /// A list holding `entries`, as a reset takes them.
    fn list_of(entries: Vec<(u64, Entry)>) -> ChatList {
        let mut list = ChatList::default();
        let copies = entries.into_iter().map(|(id, entry)| (EntryId(id), Copied::New(entry))).collect();
        list.absorb(&Changes { reset: true, ..Changes::default() }, copies);
        list
    }

    /// What an unstarted zone gives the list.
    fn quiet(session: &Session) -> Context<'_> {
        Context::of(session, "Claude", None, (Transcript::Normal, Details::AsSetting), (&[], &[], &[]))
    }

    fn with_image(text: &str) -> Entry {
        let attachment =
            Attachment::Image { id: AttachmentId(7), kind: ImageType::Png, bytes: 64, name: "shot.png".into(), at: None };
        Entry::User { text: text.into(), attachments: vec![attachment], point: None, steered: false }
    }

    #[test]
    fn a_trim_drops_every_per_entry_record_through_its_id() {
        let mut list = list_of(vec![(1, with_image("one")), (2, agent("two")), (3, thought("three")), (4, agent("four"))]);
        let held = |id: u64| EntryId(id);
        list.rendered.insert(held(2), Vec::new());
        list.texts.insert((held(2), 0), std::sync::Arc::from([]));
        list.toggled.insert(held(3), true);
        list.steps_toggled.insert(held(2), true);
        list.steps.insert(held(3), StepDraw::default());
        list.set_row(held(1), 0, AttachedState::Loading { got: 1, total: 64 });
        list.fetch(held(1), 0, &[1]);
        list.absorb(&Changes { trimmed_through: Some(held(3)), ..Changes::default() }, Vec::new());
        assert_eq!(list.entries.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [held(4)]);
        assert!(list.rendered.keys().all(|id| *id > held(3)), "renders");
        assert!(list.texts.is_empty(), "text renders");
        assert!(list.toggled.is_empty(), "thought toggles");
        assert!(list.steps_toggled.is_empty(), "step toggles");
        assert!(list.steps.is_empty(), "steps");
        assert!(list.rows.is_empty(), "rows");
        assert!(list.fetched.is_empty(), "fetched bytes");
        assert_eq!(list.facts, Facts::read(&list.entries), "facts");
    }

    #[test]
    fn a_new_log_forgets_the_toggles_and_the_attachment_rows() {
        let mut list = list_of(vec![(1, with_image("one")), (2, thought("two"))]);
        list.toggled.insert(EntryId(2), true);
        list.steps_toggled.insert(EntryId(2), false);
        list.auto_open = Some(EntryId(2));
        list.set_row(EntryId(1), 0, AttachedState::Loading { got: 1, total: 64 });
        list.fetch(EntryId(1), 0, &[1]);
        let session = Session::new();
        list.new_log(&quiet(&session));
        assert!(list.toggled.is_empty() && list.steps_toggled.is_empty(), "toggles");
        assert_eq!(list.auto_open, None);
        assert!(list.rows.is_empty() && list.fetched.is_empty(), "rows and their bytes");
        assert_eq!(list.entries.len(), 2, "the entries stay until the new log replaces them");
    }

    #[test]
    fn a_rows_fetched_bytes_go_with_its_row() {
        let mut list = list_of(vec![(1, with_image("one"))]);
        list.set_row(EntryId(1), 0, AttachedState::Loading { got: 0, total: 64 });
        assert_eq!(list.fetch(EntryId(1), 0, &[1, 2]), 2);
        list.set_row(EntryId(1), 0, AttachedState::Loading { got: 2, total: 64 });
        assert_eq!(list.fetched_len(EntryId(1), 0), 2, "kept while it loads");
        list.set_row(EntryId(1), 0, AttachedState::Undrawable);
        assert_eq!(list.fetched_len(EntryId(1), 0), 0, "dropped once it shows");
        list.set_row(EntryId(1), 0, AttachedState::Loading { got: 0, total: 64 });
        list.fetch(EntryId(1), 0, &[1]);
        assert!(list.close_row(EntryId(1), 0));
        assert!(list.fetched.is_empty(), "dropped with its row");
        list.set_row(EntryId(1), 0, AttachedState::Loading { got: 0, total: 64 });
        list.fetch(EntryId(1), 0, &[1]);
        list.close_rows();
        assert!(list.rows.is_empty() && list.fetched.is_empty());
    }

    /// A point in text 0 of entry `entry`'s part `part`.
    fn at(entry: u64, part: usize, offset: usize) -> ChatPoint {
        ChatPoint { place: Place::Chat, entry: EntryId(entry), part, text: 0, offset }
    }

    /// Selects `from..to` in entry `entry`'s part `part`, through the
    /// model's press, drag and release.
    fn select(zone: &mut Zone, which: Which, (entry, part): (u64, usize), from: usize, to: usize) {
        zone.model.select_press(which, at(entry, part, from), 1, false);
        zone.model.select_drag(which, at(entry, part, to));
        zone.model.select_release(which);
    }

    /// OpenSpec change `agents-chat-selection` task 3.2: text appended to a
    /// streaming message keeps a selection in it, a part and a new part
    /// after it alike.
    #[test]
    fn a_streaming_append_keeps_the_selection() {
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), added(2, agent("The quick brown fox."))]);
        select(&mut zone, Which::Main, (2, 0), 4, 9);
        assert_eq!(zone.model.selection_text(Which::Main).as_deref(), Some("quick"));
        zone.feed(&[Event::Appended { id: EntryId(2), text: " Jumps.".into() }]);
        zone.feed(&[Event::Appended { id: EntryId(2), text: "\n\nA new part.".into() }]);
        assert_eq!(zone.model.blocks().iter().filter(|block| block.entry == EntryId(2)).count(), 2);
        assert_eq!(zone.model.selection_text(Which::Main).as_deref(), Some("quick"));
    }

    /// Task 3.2: a part re-rendered into fewer texts moves an end in a text
    /// that went to the end of the entry's last text.
    #[test]
    fn a_rerender_into_fewer_texts_moves_the_end() {
        let session = Session::new();
        let context = quiet(&session);
        let mut list = list_of(vec![(1, user("hi")), (2, agent("One two.\n\n| a | b |\n|---|---|\n| c | d |"))]);
        list.draw(Due::All, &context);
        list.selection = ChatSelection::Made {
            anchor: at(2, 0, 4),
            head: ChatPoint { place: Place::Chat, entry: EntryId(2), part: 1, text: 3, offset: 1 },
        };
        let whole = Copied::Whole(agent("One two."));
        list.absorb(&Changes::default(), vec![(EntryId(2), whole)]);
        list.draw(Due::All, &context);
        assert_eq!(list.selection.ends(), Some((at(2, 0, 4), at(2, 0, 8))));
        assert_eq!(list.selection.copy_text(&list.blocks).as_deref(), Some("two."));
    }

    /// Task 3.2: a trim that takes the selected entry drops the selection;
    /// one that takes only earlier entries keeps it.
    #[test]
    fn a_trim_drops_a_selection_in_an_entry_it_takes() {
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("one")), added(2, agent("two words")), added(3, user("three words"))]);
        select(&mut zone, Which::Main, (3, 0), 0, 5);
        zone.feed(&[Event::Trimmed { through: EntryId(1), dropped: 1 }]);
        assert_eq!(zone.model.selection_text(Which::Main).as_deref(), Some("three"), "an earlier entry went");
        select(&mut zone, Which::Main, (2, 0), 0, 3);
        zone.feed(&[Event::Trimmed { through: EntryId(2), dropped: 1 }]);
        assert_eq!(*zone.model.selection_of(Which::Main), ChatSelection::None);
    }

    /// Task 3.2: a reset (a replay) and a new log drop the selection.
    #[test]
    fn a_reset_and_a_new_log_drop_the_selection() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hello there"))]);
        select(&mut zone, Which::Main, (1, 0), 0, 5);
        zone.replay(&[ready(), added(1, user("hello there"))]);
        assert_eq!(*zone.model.selection_of(Which::Main), ChatSelection::None, "a replay");
        select(&mut zone, Which::Main, (1, 0), 0, 5);
        let session = Session::new();
        zone.model.list.new_log(&quiet(&session));
        assert_eq!(*zone.model.selection_of(Which::Main), ChatSelection::None, "a new log");
    }

    /// Task 3.2: showing a subagent drops the main conversation's
    /// selection; one made in the subagent's goes when main shows again,
    /// and showing the subagent again starts with none.
    #[test]
    fn a_switch_to_a_subagent_and_back_drops_the_selection() {
        use crate::agent::model::Shown;
        use crate::agent::transcript::{Child, ChildState, Event, ThreadId};
        let child = Child {
            thread: ThreadId(3),
            parent: None,
            name: "Explore".into(),
            task: String::new(),
            call: None,
            state: ChildState::Running,
        };
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go there")), Event::Child { child }]);
        select(&mut zone, Which::Main, (1, 0), 0, 2);
        let explore = Shown::Child(ThreadId(3));
        zone.model.show(explore);
        assert_eq!(*zone.model.selection_of(Which::Main), ChatSelection::None, "left main");
        let fold = |zone: &mut Zone| {
            let (thread, changes) = zone.shared.take_thread_changes().expect("the watched copy changed");
            let (_, transcript) = zone.shared.thread().expect("watched");
            let copy = zone.model.copy_thread_changes(thread, transcript, changes).expect("shown");
            zone.model.absorb_thread(copy);
            zone.model.draw_subagent(Due::All);
        };
        zone.shared.watch_page(ThreadId(3), &[added(1, agent("child says")).to_value()]).unwrap();
        fold(&mut zone);
        select(&mut zone, Which::Subagent, (1, 0), 0, 5);
        assert_eq!(zone.model.selection_text(Which::Subagent).as_deref(), Some("child"));
        assert_eq!(zone.model.selection_text(Which::Main), None, "each list its own");
        zone.model.show(Shown::Main);
        assert_eq!(*zone.model.selection_of(Which::Subagent), ChatSelection::None);
        zone.model.show(explore);
        zone.shared.watch_page(ThreadId(3), &[added(1, agent("child says")).to_value()]).unwrap();
        fold(&mut zone);
        assert_eq!(*zone.model.selection_of(Which::Subagent), ChatSelection::None, "shown again");
    }

    #[test]
    fn a_reset_marks_the_whole_list_undrawn() {
        let mut list = list_of(vec![(1, user("one")), (2, agent("two"))]);
        let session = Session::new();
        let context = quiet(&session);
        list.draw(Due::All, &context);
        assert_eq!(list.blocks.len(), 2);
        list.absorb(
            &Changes { reset: true, ..Changes::default() },
            vec![(EntryId(1), Copied::New(user("one"))), (EntryId(2), Copied::New(agent("two")))],
        );
        assert!(list.undrawn.whole(), "every block is drawn again");
        let splices = list.draw(Due::All, &context);
        assert_eq!(splices.first(), Some(&Splice { range: 0..2, count: 2 }), "as one splice of the whole list");
    }
}
