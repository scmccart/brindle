//! The conversation list's halves of an absorb and the draw that follows
//! (OpenSpec change `agents-absorb-cost`, decisions 2–6): the entries'
//! copies taken under `AgentShared`'s lock, sized by the zone's own copy;
//! applying them with the lock released, marking but rendering nothing;
//! and [`ChatList::draw`], which renders each marked entry once and
//! splices the list, at the end of the update.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use brindle_ui::{Inline, RichBlock};

use crate::agent::markdown;
use crate::agent::shared::{Changes, Dirty};
use crate::agent::asked::{self, Says};
use crate::agent::tool::{self, DetailPart};
use crate::agent::transcript::{Entry, EntryId, Exit, ToolItem, Transcript};

use super::blocks::{Block, BlockBody, ShownPart, Splice, render_entry, tail_splice};
use super::facts::{Facts, Rows};
use super::{ChatList, Context};

/// One changed entry's copy (decision 2): exactly one of these.
#[derive(Debug, Clone, PartialEq)]
pub enum Copied {
    /// An entry the zone doesn't hold: added, on a fetched page, or any
    /// entry on a reset.
    New(Entry),
    /// A message's text from `from_byte` on, the zone's text being that
    /// long.
    Tail { from_byte: usize, text: String },
    /// Output item `item`'s new bytes and how its command ended (decision
    /// 6).
    Output { item: usize, text: String, exit: Option<Exit> },
    /// A tool call's items from `from` on, and how many its bound left out
    /// (the fold raises `more` with the items it drops).
    Items { from: usize, items: Vec<ToolItem>, more: u32 },
    /// Anything else: the entry again.
    Whole(Entry),
}

/// How a drawn entry changed since it was drawn (decision 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::agent::model) enum Mark {
    /// Held, with no blocks yet (added or prepended).
    New,
    /// Drawn, and its text, output or items grew since: the frame gate
    /// may leave it for the next draw.
    Grown,
    /// Drawn, and replaced or otherwise changed: drawn with the next draw.
    Changed,
}

impl Mark {
    fn and(self, later: Self) -> Self {
        match (self, later) {
            (Self::New, _) | (_, Self::New) => Self::New,
            (Self::Changed, _) | (_, Self::Changed) => Self::Changed,
            (Self::Grown, Self::Grown) => Self::Grown,
        }
    }
}

/// Which marks a draw takes (decision 5): every one, or all but the
/// grown ones (the frame gate's draw within a frame of the last).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    All,
    Settled,
}

/// An entry whose only change since it was drawn is output appended to
/// one item: its drawn blocks show that item with a dropped-start mark
/// before its lines when `had_omitted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GrownOutput {
    item: usize,
    had_omitted: bool,
}

/// What the zone hasn't drawn yet (`absorb` marks, `draw` clears).
#[derive(Debug, Clone, Default)]
pub(super) struct Undrawn {
    /// A reset: every block is drawn again, as one splice of the whole
    /// list.
    all: bool,
    entries: BTreeMap<EntryId, Mark>,
    /// Tool text items whose source changed: rendered by the draw.
    texts: BTreeSet<(EntryId, usize)>,
    /// Entries whose only change is one output's delta (decision 6).
    outputs: BTreeMap<EntryId, GrownOutput>,
    /// The rows the draw checks (decision 7).
    rows: Rows,
    /// Every thought's openness is checked, not only the auto-open ones.
    thoughts: bool,
}

impl Undrawn {
    pub(in crate::agent::model) fn mark(&mut self, id: EntryId, mark: Mark) {
        let mark = self.entries.get(&id).map_or(mark, |held| held.and(mark));
        self.entries.insert(id, mark);
    }

    /// A reset marked every block to be drawn again.
    #[cfg(test)]
    pub(in crate::agent::model) fn whole(&self) -> bool {
        self.all
    }

    fn trim(&mut self, through: EntryId) {
        self.entries.retain(|id, _| *id > through);
        self.texts.retain(|(id, _)| *id > through);
        self.outputs.retain(|id, _| *id > through);
        if let Rows::Only(ids) = &mut self.rows {
            ids.retain(|id| *id > through);
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Run before each render (OpenSpec change `agents-absorb-cost`, task
    /// 6.1): the entity's test checks that `AgentShared`'s lock is free
    /// while the zone renders.
    pub(crate) static RENDER_PROBE: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

/// The render seam's probe, in tests.
fn probe() {
    #[cfg(test)]
    RENDER_PROBE.with(|probe| {
        if let Some(probe) = &*probe.borrow() {
            probe();
        }
    });
}

/// The text items of a tool entry's content, by index.
fn text_indices(content: &[ToolItem]) -> impl Iterator<Item = usize> + '_ {
    content.iter().enumerate().filter_map(|(item, content)| match content {
        ToolItem::Text { .. } => Some(item),
        ToolItem::Diff(_) | ToolItem::Output(_) => None,
    })
}

fn text_of(item: &ToolItem) -> Option<&str> {
    match item {
        ToolItem::Text { text, .. } => Some(text),
        ToolItem::Diff(_) | ToolItem::Output(_) => None,
    }
}

/// Tool entry `id`'s items from `from` on going from `old` to `new` (both
/// counted from `from`): the text items whose source differs, or that have
/// no render, are due to be rendered (decision 8: the old item is in hand
/// here, so no source is kept beside a render), and the renders of items
/// that are no longer text are forgotten.
fn texts_due(
    texts: &mut BTreeMap<(EntryId, usize), super::blocks::Rich>,
    id: EntryId,
    old: &[ToolItem],
    new: &[ToolItem],
    from: usize,
) -> Vec<(EntryId, usize)> {
    let held: Vec<usize> = texts.range((id, from)..=(id, usize::MAX)).map(|((_, item), _)| *item).collect();
    for item in held {
        if new.get(item - from).and_then(text_of).is_none() {
            texts.remove(&(id, item));
        }
    }
    (0..new.len())
        .filter(|at| {
            let now = new.get(*at).and_then(text_of);
            now.is_some() && (now != old.get(*at).and_then(text_of) || !texts.contains_key(&(id, from + at)))
        })
        .map(|at| (id, from + at))
        .collect()
}

/// The new bytes of output item `item` (decision 6): with the zone's copy
/// at `(omitted₀, len₀)` and the transcript's at `(omitted₁, len₁)`, the
/// last `d = (omitted₁ + len₁) − (omitted₀ + len₀)` bytes of the
/// transcript's text, when none of them was dropped; else `None`.
pub(super) fn output_delta(own: &crate::agent::transcript::Output, now: &crate::agent::transcript::Output) -> Option<String> {
    let (text, own_text) = (now.text.as_str(), own.text.as_str());
    let total = now.omitted.checked_add(text.len() as u64)?;
    let held = own.omitted.checked_add(own_text.len() as u64)?;
    let delta = usize::try_from(total.checked_sub(held)?).ok()?;
    let at = text.len().checked_sub(delta)?;
    text.get(at..).map(str::to_string)
}

/// What the list's half of an absorb did: the trim's splice, and whether
/// the latest user message moved.
#[derive(Debug, Default)]
pub(in crate::agent::model) struct Absorbing {
    pub splices: Vec<Splice>,
    pub last_user_moved: bool,
}

impl ChatList {
    /// The entries' half of the first half (decision 2), run under
    /// `AgentShared`'s lock: copies of the entries that changed, sized by
    /// the zone's own copy, in id order.
    pub(in crate::agent::model) fn copy_entries(&self, transcript: &Transcript, changes: &Changes) -> Vec<(EntryId, Copied)> {
        let mut entries = Vec::new();
        if changes.reset {
            entries.extend(transcript.entries().map(|(id, entry)| (id, Copied::New(entry.clone()))));
        } else {
            if changes.prepended.is_some_and(|added| added > 0) {
                let held = self.entries.first().map(|(id, _)| *id).or(changes.added_from);
                entries.extend(
                    transcript
                        .entries()
                        .take_while(|(id, _)| held.is_none_or(|held| *id < held))
                        .map(|(id, entry)| (id, Copied::New(entry.clone()))),
                );
            }
            for (id, dirty) in &changes.changed {
                if let Some(copied) = self.copy_entry(transcript, *id, *dirty) {
                    entries.push((*id, copied));
                }
            }
            if let Some(from) = changes.added_from {
                let last = self.entries.last().map(|(id, _)| *id);
                entries.extend(
                    transcript
                        .entries_from(from)
                        .filter(|(id, _)| last.is_none_or(|last| *id > last))
                        .map(|(id, entry)| (id, Copied::New(entry.clone()))),
                );
            }
        }
        entries
    }

    /// Held entry `id`'s copy after `dirty`: the least the zone needs, or
    /// the entry whole when a part can't be taken.
    fn copy_entry(&self, transcript: &Transcript, id: EntryId, dirty: Dirty) -> Option<Copied> {
        let source = transcript.entry(id)?;
        let own = self.held(id)?;
        let whole = || Copied::Whole(source.clone());
        Some(match (dirty, own, source) {
            (
                Dirty::Appended { from_byte },
                Entry::User { text: own, .. } | Entry::Agent { text: own, .. } | Entry::Thought { text: own },
                Entry::User { text, .. } | Entry::Agent { text, .. } | Entry::Thought { text },
            ) if own.len() == from_byte && text.is_char_boundary(from_byte) => {
                Copied::Tail { from_byte, text: text[from_byte..].to_string() }
            }
            (
                Dirty::Output { item },
                Entry::Tool { content: own, .. },
                Entry::Tool { content, more, .. },
            ) => match (own.get(item), content.get(item)) {
                (Some(ToolItem::Output(own)), Some(ToolItem::Output(now))) => match output_delta(own, now) {
                    Some(text) => Copied::Output { item, text, exit: now.exit.clone() },
                    // The new bytes pushed some of themselves out: the item
                    // again, with the ones after it.
                    None => Copied::Items { from: item, items: content[item..].to_vec(), more: *more },
                },
                (Some(_), Some(_)) if own.len() == content.len() => {
                    Copied::Items { from: item, items: content[item..].to_vec(), more: *more }
                }
                (Some(_) | None, Some(_) | None) => whole(),
            },
            (Dirty::ToolItems { from }, Entry::Tool { content: own, .. }, Entry::Tool { content, more, .. })
                if from <= own.len() && from <= content.len() =>
            {
                Copied::Items { from, items: content[from..].to_vec(), more: *more }
            }
            (Dirty::Appended { .. } | Dirty::ToolItems { .. } | Dirty::Output { .. } | Dirty::Replaced, _, _) => whole(),
        })
    }

    /// The entries' half of the second half (decision 3): a reset takes the
    /// copies as the whole list; otherwise a trim drops what it cut and
    /// each copy is applied, marking it and the rows it can move. Renders
    /// nothing; a trim's splice comes back at once.
    pub(in crate::agent::model) fn absorb(&mut self, changes: &Changes, entries: Vec<(EntryId, Copied)>) -> Absorbing {
        let last_user = self.facts.last_user;
        let splices = self.take_entries(changes, entries);
        Absorbing { splices, last_user_moved: self.facts.last_user != last_user }
    }

    fn take_entries(&mut self, changes: &Changes, entries: Vec<(EntryId, Copied)>) -> Vec<Splice> {
        let mut splices = Vec::new();
        // The message a sheet shows whole is held as one shared string, so
        // it is taken again when its entry changes, a reset replaces all
        // entries or a trim may have dropped it.
        let whole = self.whole.as_ref().map(|(held, _)| *held);
        let whole_moved = whole.is_some_and(|held| changes.reset || changes.trimmed_through.is_some() || entries.iter().any(|(id, _)| *id == held));
        if changes.reset {
            if std::mem::take(&mut self.log.due) {
                self.log.logs += 1;
            }
            self.entries.clear();
            for (id, copied) in entries {
                match copied {
                    Copied::New(entry) => self.entries.push((id, entry)),
                    // Never built for a reset.
                    Copied::Tail { .. } | Copied::Output { .. } | Copied::Items { .. } | Copied::Whole(_) => {}
                }
            }
            self.auto_open = None;
            self.selection.clear();
            self.rendered.clear();
            self.texts.clear();
            self.facts = Facts::read(&self.entries);
            let texts = self
                .entries
                .iter()
                .flat_map(|(id, entry)| match entry {
                    Entry::Tool { content, .. } => text_indices(content).map(|item| (*id, item)).collect(),
                    Entry::User { .. }
                    | Entry::Agent { .. }
                    | Entry::Thought { .. } | Entry::Relayed { .. }
                    | Entry::Permission { .. }
                    | Entry::Question { .. }
                    | Entry::Notice { .. }
                    | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                    | Entry::Compaction { .. } => Vec::new(),
                })
                .collect();
            self.undrawn = Undrawn { all: true, texts, rows: Rows::All, thoughts: true, ..Undrawn::default() };
        } else {
            if let Some(through) = changes.trimmed_through {
                splices.extend(self.trim(through));
            }
            for (id, copied) in entries {
                if changes.trimmed_through.is_some_and(|through| id <= through) {
                    continue;
                }
                self.apply_copy(id, copied);
            }
            if changes.prepended.is_some_and(|added| added > 0) {
                self.facts = Facts::read(&self.entries);
                self.undrawn.rows = Rows::All;
            }
        }
        if whole_moved {
            self.hold_whole(whole);
        }
        splices
    }

    /// The turn or the latest user message moved: the rows of the calls
    /// still running are checked at the next draw.
    pub(in crate::agent::model) fn turn_moved(&mut self) {
        self.undrawn.rows.extend(self.facts.unfinished.iter().copied());
    }

    /// The background moved (a subagent's record changed): the turn's rows
    /// are checked at the next draw, and so is each subagent line the list
    /// holds, which a record's arrival, link, state or task can change
    /// (OpenSpec change `agents-subagent-spawn-line`, decision 4).
    pub(in crate::agent::model) fn background_moved(&mut self) {
        self.turn_moved();
        self.undrawn.rows.extend(self.facts.lines.iter().copied());
    }

    /// Drops the entries through `through` and everything kept for them;
    /// gives the blocks' splice.
    fn trim(&mut self, through: EntryId) -> Option<Splice> {
        self.entries.retain(|(id, _)| *id > through);
        self.rendered.retain(|id, _| *id > through);
        self.texts.retain(|(id, _), _| *id > through);
        self.toggled.retain(|id, _| *id > through);
        self.steps_toggled.retain(|id, _| *id > through);
        self.steps.retain(|id, _| *id > through);
        self.messaged_drawn.retain(|id| *id > through);
        self.rows.retain(|(id, _), _| *id > through);
        self.fetched.retain(|(id, _), _| *id > through);
        self.undrawn.trim(through);
        let moved = self.facts.trimmed(through);
        self.undrawn.rows.extend(moved);
        let gone = self.blocks.partition_point(|block| block.entry <= through);
        self.blocks.drain(..gone);
        self.follow_selection();
        (gone > 0).then_some(Splice { range: 0..gone, count: 0 })
    }

    /// Applies one entry's copy, marking it and the rows it can move.
    fn apply_copy(&mut self, id: EntryId, copied: Copied) {
        let at = self.entries.binary_search_by_key(&id, |(own, _)| *own);
        let index = match (copied, at) {
            (Copied::New(entry), Err(at)) => {
                if let Entry::Tool { content, .. } = &entry {
                    self.undrawn.texts.extend(text_indices(content).map(|item| (id, item)));
                }
                if at == self.entries.len() {
                    // Newer than every held entry; a prepended page's facts
                    // are read again whole.
                    self.facts.added(id, &entry);
                }
                if let Some(tool) = self.facts.pending.get(&id).and_then(|pending| pending.tool) {
                    self.undrawn.rows.add(tool);
                }
                if let Some(tool) = self.facts.answered.get(&id) {
                    self.undrawn.rows.add(*tool);
                }
                // A waiting question hides the call it stands in for.
                if let Some(tool) = self.facts.questions.get(&id).copied().flatten() {
                    self.undrawn.rows.add(tool);
                }
                // A message names its call: that row becomes its line.
                if let Entry::SubagentMessage { call: Some(call), .. } = &entry {
                    self.undrawn.rows.add(*call);
                }
                self.entries.insert(at, (id, entry));
                self.undrawn.outputs.remove(&id);
                self.undrawn.mark(id, Mark::New);
                self.undrawn.rows.add(id);
                return;
            }
            // Already held: a page and a live add can overlap.
            (Copied::New(_), Ok(_)) => return,
            (copied, Ok(index)) => (copied, index),
            (Copied::Tail { .. } | Copied::Output { .. } | Copied::Items { .. } | Copied::Whole(_), Err(_)) => return,
        };
        let (copied, index) = index;
        let own = &mut self.entries[index].1;
        let mark = match (copied, own) {
            (
                Copied::Tail { from_byte, text },
                Entry::User { text: own, .. }
                | Entry::Agent { text: own, .. }
                | Entry::Thought { text: own }
                | Entry::Relayed { text: own },
            ) if own.len() == from_byte => {
                own.push_str(&text);
                self.undrawn.outputs.remove(&id);
                Mark::Grown
            }
            (Copied::Output { item, text, exit }, Entry::Tool { content, .. }) => {
                let Some(ToolItem::Output(output)) = content.get_mut(item) else { return };
                let grown = GrownOutput { item, had_omitted: output.omitted > 0 };
                output.append(&text);
                let ended = output.exit != exit;
                output.exit = exit;
                let undrawn = self.undrawn.entries.get(&id).copied();
                let alone = match undrawn {
                    None => true,
                    Some(Mark::Grown) => self.undrawn.outputs.get(&id).is_some_and(|held| held.item == item),
                    Some(Mark::New | Mark::Changed) => false,
                };
                match (alone && !ended, undrawn) {
                    (true, None) => {
                        self.undrawn.outputs.insert(id, grown);
                    }
                    (true, Some(_)) => {}
                    (false, _) => {
                        self.undrawn.outputs.remove(&id);
                    }
                }
                Mark::Grown
            }
            (Copied::Items { from, items, more }, Entry::Tool { content, more: own_more, .. }) if from <= content.len() => {
                let due = texts_due(&mut self.texts, id, &content[from..], &items, from);
                self.undrawn.texts.extend(due);
                content.truncate(from);
                content.extend(items);
                *own_more = more;
                self.undrawn.outputs.remove(&id);
                Mark::Grown
            }
            (Copied::Whole(entry), own) => {
                let old_tool = self.facts.pending.get(&id).and_then(|pending| pending.tool);
                let old_question_tool = self.facts.questions.get(&id).copied().flatten();
                if let (Entry::Tool { content: old, .. }, Entry::Tool { content: new, .. }) = (&*own, &entry) {
                    let due = texts_due(&mut self.texts, id, old, new, 0);
                    self.undrawn.texts.extend(due);
                } else if let Entry::Tool { content, .. } = &entry {
                    self.undrawn.texts.extend(text_indices(content).map(|item| (id, item)));
                }
                self.facts.replaced(id, &entry);
                *own = entry;
                let new_tool = self.facts.pending.get(&id).and_then(|pending| pending.tool);
                // An answered question's call shows its line again.
                let new_question_tool = self.facts.questions.get(&id).copied().flatten();
                self.undrawn.rows.extend(old_tool.into_iter().chain(new_tool).chain(old_question_tool).chain(new_question_tool));
                self.undrawn.outputs.remove(&id);
                Mark::Changed
            }
            // A part that doesn't fit the zone's entry: the first half
            // never builds one, since it sized it by this copy.
            (Copied::Tail { .. } | Copied::Output { .. } | Copied::Items { .. } | Copied::New(_), _) => return,
        };
        self.undrawn.mark(id, mark);
        self.undrawn.rows.add(id);
        // A call's change (its failing) moves the line its message draws.
        if let Some(message) = self.facts.messaged.get(&id) {
            self.undrawn.rows.add(*message);
        }
    }

    /// Draws what the update marked (decision 4): each marked message or
    /// thought rendered once and each changed tool text item, spliced in
    /// id order, then the thoughts' openness, the rows a change can have
    /// moved, and last the working row's splice. `Due::Settled` leaves the
    /// grown entries for the next draw (the frame gate, decision 5).
    pub(in crate::agent::model) fn draw(&mut self, due: Due, context: &Context) -> Vec<Splice> {
        let mut undrawn = std::mem::take(&mut self.undrawn);
        if due == Due::Settled && !undrawn.all {
            // A grown tool call a pending permission shows isn't left: the
            // permission's detail follows it.
            let (grown, rest): (BTreeMap<EntryId, Mark>, BTreeMap<EntryId, Mark>) = undrawn
                .entries
                .into_iter()
                .partition(|(id, mark)| *mark == Mark::Grown && !self.facts.shown_by_permission(*id));
            undrawn.entries = rest;
            let (texts, now): (BTreeSet<_>, BTreeSet<_>) =
                undrawn.texts.into_iter().partition(|(id, _)| grown.contains_key(id));
            undrawn.texts = now;
            // A left entry's row waits with it: redrawn whole now, its
            // output's delta would be drawn over parts it no longer has.
            let rows: BTreeSet<EntryId> = match std::mem::take(&mut undrawn.rows) {
                Rows::All => self.entries.iter().map(|(id, _)| *id).collect(),
                Rows::Only(ids) => ids,
            };
            let (later, now): (BTreeSet<_>, BTreeSet<_>) = rows.into_iter().partition(|id| grown.contains_key(id));
            undrawn.rows = Rows::Only(now);
            self.undrawn.rows = Rows::Only(later);
            self.undrawn.outputs = undrawn.outputs.iter().filter(|(id, _)| grown.contains_key(id)).map(|(k, v)| (*k, *v)).collect();
            self.undrawn.texts = texts;
            self.undrawn.entries = grown;
        }
        let mut splices = Vec::new();
        for (id, item) in std::mem::take(&mut undrawn.texts) {
            self.render_text(id, item);
        }
        if undrawn.all {
            probe();
            for index in 0..self.entries.len() {
                let id = self.entries[index].0;
                self.stats.rendered_entry(&self.entries[index].1);
                let render = render_entry(&self.entries[index].1);
                self.keep_render(id, render);
            }
            let old = self.blocks.len();
            // Every entry is drawn again, so the groups as they are now.
            self.take_steps(context);
            self.messaged_drawn = self
                .facts
                .messaged
                .keys()
                .copied()
                .filter(|call| self.call_message(*call, context.thread, context.children).is_some())
                .collect();
            self.blocks = self.entries.iter().flat_map(|(id, entry)| self.draw_entry(*id, entry, false, context)).collect();
            splices.push(Splice { range: 0..old, count: self.blocks.len() });
        } else {
            // The step groups as they are now, so a new entry is drawn in
            // its group and the drawn ones it moves are redrawn first
            // (OpenSpec change `agents-tool-steps`).
            let new: BTreeSet<EntryId> =
                undrawn.entries.iter().filter(|(_, mark)| **mark == Mark::New).map(|(id, _)| *id).collect();
            splices.extend(self.refresh_steps_but(&new, context));
            let mut run: Option<(usize, Vec<Block>)> = None;
            for (id, mark) in std::mem::take(&mut undrawn.entries) {
                let Ok(index) = self.entries.binary_search_by_key(&id, |(own, _)| *own) else { continue };
                self.render_marked(id, index, mark);
                match mark {
                    Mark::New => {
                        let entry = &self.entries[index].1;
                        let fresh = self.draw_entry(id, entry, self.thought_open(id), context);
                        let at = self.blocks.partition_point(|block| block.entry < id);
                        if let Some((start, blocks)) = &mut run
                            && *start == at
                        {
                            blocks.extend(fresh);
                            continue;
                        }
                        splices.extend(self.flush(run.take()));
                        let at = self.blocks.partition_point(|block| block.entry < id);
                        run = Some((at, fresh));
                    }
                    Mark::Grown | Mark::Changed => {
                        splices.extend(self.flush(run.take()));
                        let output = undrawn.outputs.get(&id).copied();
                        splices.extend(self.redraw_changed(id, index, output, context));
                    }
                }
            }
            splices.extend(self.flush(run));
        }
        splices.extend(self.update_thoughts(undrawn.thoughts, context));
        splices.extend(self.after_life_event(undrawn.rows, context));
        splices
    }

    /// The selection follows the blocks as they are now (OpenSpec change
    /// `agents-chat-selection`, decision 8).
    pub(in crate::agent::model) fn follow_selection(&mut self) {
        self.selection.follow(&self.blocks);
    }

    /// What a change from outside the transcript can move, after its
    /// draw: the tool rows (`rows`), the failure alerts' actions, the
    /// newest step group and, last, the working row's splice.
    pub(in crate::agent::model) fn after_life_event(&mut self, rows: Rows, context: &Context) -> Vec<Splice> {
        // A tool row's state can follow the phase and the session's life.
        let mut splices = self.refresh_rows(rows, context);
        // So can a failure alert's actions (`agents-air-extensions`).
        splices.extend(self.refresh_failures(context));
        // The newest step group follows the turn (`agents-tool-steps`).
        splices.extend(self.refresh_steps(context));
        splices.extend(self.working(context));
        self.follow_selection();
        splices
    }

    /// A new conversation in the zone (a respawn): its entries reuse the
    /// old one's ids (`agents-client-state-fixes`, decision 9), so the
    /// toggles and the attachment rows go; then the rows the idle turn
    /// finishes, the thoughts as the turn now says, the step groups and,
    /// last, the working row's splice.
    pub(in crate::agent::model) fn new_log(&mut self, context: &Context) -> Vec<Splice> {
        self.selection.clear();
        self.toggled.clear();
        self.steps_toggled.clear();
        self.rows.clear();
        self.fetched.clear();
        self.auto_open = None;
        self.log.due = true;
        let mut splices = self.refresh_rows(Rows::All, context);
        splices.extend(self.update_thoughts(true, context));
        splices.extend(self.refresh_steps(context));
        splices.extend(self.working(context));
        splices
    }

    /// Which log the entries are of: it moves when another session's entries
    /// replace them.
    pub(in crate::agent::model) fn log(&self) -> u64 {
        self.log.logs
    }

    /// The entries a settled draw left for the next whole one.
    pub(super) fn left_undrawn(&self) -> Vec<EntryId> {
        self.undrawn.entries.keys().copied().collect()
    }

    /// Whether a settled draw left entries for the next whole one.
    pub(in crate::agent::model) fn draw_left(&self) -> bool {
        !self.undrawn.entries.is_empty()
    }

    /// The working row's insert or removal, after the blocks' splices, at
    /// the count they left (OpenSpec change `agents-zone-focus-and-scroll`,
    /// decision 5): what changed since the list last had it.
    pub(in crate::agent::model) fn working(&mut self, context: &Context) -> Option<Splice> {
        let now = self.tail_now(context);
        let splice = tail_splice(&self.drawn_tail, &now, self.blocks.len());
        self.drawn_tail = now;
        splice
    }

    /// Inserts a run of new entries' blocks.
    fn flush(&mut self, run: Option<(usize, Vec<Block>)>) -> Option<Splice> {
        let (at, blocks) = run?;
        let count = blocks.len();
        self.blocks.splice(at..at, blocks);
        (count > 0).then_some(Splice { range: at..at, count })
    }

    /// Renders marked entry `id`'s Markdown, keeping the parts that didn't
    /// change of one drawn before.
    fn render_marked(&mut self, id: EntryId, index: usize, mark: Mark) {
        probe();
        self.stats.rendered_entry(&self.entries[index].1);
        let render = render_entry(&self.entries[index].1);
        let render = match mark {
            Mark::New => render,
            Mark::Grown | Mark::Changed => render.map(|(fresh, panicked)| {
                let old = self.rendered.get(&id).map_or(&[][..], Vec::as_slice);
                let same = old.iter().zip(&fresh).take_while(|(old, fresh)| old == fresh).count();
                let mut parts = old[..same].to_vec();
                parts.extend(fresh.into_iter().skip(same));
                (parts, panicked)
            }),
        };
        self.keep_render(id, render);
    }

    /// Renders tool entry `id`'s text item `item`, or forgets its render
    /// when it is no longer text. The renderer runs under `catch_unwind` as
    /// for messages: a panic shows the source plain.
    fn render_text(&mut self, id: EntryId, item: usize) {
        let source = match self.held(id) {
            Some(Entry::Tool { content, .. }) => content.get(item).and_then(text_of).map(str::to_string),
            Some(
                Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. },
            )
            | None => None,
        };
        let Some(source) = source else {
            self.texts.remove(&(id, item));
            return;
        };
        probe();
        self.stats.rendered(&source);
        let blocks: Arc<[Arc<RichBlock>]> = match std::panic::catch_unwind(|| markdown::render_whole(&source)) {
            Ok(parts) => parts.into_iter().map(|part| part.block).collect(),
            Err(_) => {
                if !self.render_failed {
                    self.render_failed = true;
                    log::warn!("the Markdown renderer panicked on agent entry {id}; showing its text plain");
                }
                Arc::from([Arc::new(RichBlock::Paragraph(Inline::plain(source)))])
            }
        };
        self.texts.insert((id, item), blocks);
    }

    /// Redraws drawn entry `id` after a change, from the first block that
    /// differs.
    fn redraw_changed(
        &mut self,
        id: EntryId,
        index: usize,
        output: Option<GrownOutput>,
        context: &Context,
    ) -> Vec<Splice> {
        let range = self.entry_blocks(id);
        let open = self.thought_open(id);
        let entry = &self.entries[index].1;
        let (range, fresh) = match entry {
            // An agent message's items from the first that differs: a
            // changed part, or the end of its bubble moving.
            Entry::Agent { .. } => {
                let fresh = self.draw_entry(id, entry, open, context);
                let same = self.blocks[range.clone()].iter().zip(&fresh).take_while(|(old, new)| old == new).count();
                if same == range.len() && same == fresh.len() {
                    return Vec::new();
                }
                (range.start + same..range.end, fresh[same..].to_vec())
            }
            // A tool call's line, and the pending permission showing its
            // detail, one output's parts of it redrawn when only that
            // output grew; a permission's row.
            Entry::Tool { .. } | Entry::Permission { .. } => {
                let mut splices: Vec<Splice> = self.redraw(id, context).into_iter().collect();
                // A permission with no blocks yet is new in this draw: its
                // own insert draws it, with the call as it is now.
                for permission in self.facts.showing(id) {
                    if self.entry_blocks(permission).is_empty() {
                        continue;
                    }
                    splices.extend(match output {
                        Some(grown) => self.redraw_permission_output(permission, id, grown, context),
                        None => self.redraw(permission, context),
                    });
                }
                return splices;
            }
            // A revised failure and a changed compaction are drawn whole
            // again, as a notice is: one block each (`agents-air-extensions`).
            Entry::User { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => {
                // A step group's summary before it is kept when unchanged
                // (`agents-tool-steps`).
                let fresh = self.draw_entry(id, entry, open, context);
                return self.splice_entry(range, fresh).into_iter().collect();
            }
        };
        let count = fresh.len();
        self.blocks.splice(range.clone(), fresh);
        vec![Splice { range, count }]
    }

    /// Output item `grown.item` of tool entry `id`'s parts as they are now,
    /// as drawn detail.
    fn output_shown(&self, id: EntryId, item: usize) -> Option<Vec<ShownPart>> {
        let Some(Entry::Tool { content, .. }) = self.held(id) else { return None };
        let Some(ToolItem::Output(output)) = content.get(item) else { return None };
        Some(
            tool::output_parts(item, output, Some(tool::DETAIL_LINES))
                .into_iter()
                // As the whole request draws them (`asked::request`).
                .map(asked::spelled)
                .map(|part| ShownPart { entry: id, part, text: Arc::from([]) })
                .collect(),
        )
    }

    /// Where output `grown.item`'s parts are among `parts`: from its
    /// dropped-start mark, when it was drawn with one, through its last
    /// line.
    fn output_span(parts: &[&ShownPart], grown: GrownOutput) -> Option<std::ops::Range<usize>> {
        let is_item = |part: &&ShownPart| matches!(&part.part, DetailPart::Output { item, .. } if *item == grown.item);
        let first = parts.iter().position(is_item)?;
        let last = parts.iter().rposition(is_item)? + 1;
        let start = if grown.had_omitted {
            let mark = first.checked_sub(1)?;
            match &parts[mark].part {
                DetailPart::Mark { .. } => mark,
                DetailPart::Title { .. }
                | DetailPart::Report { .. }
                | DetailPart::Text { .. }
                | DetailPart::Diff { .. }
                | DetailPart::Output { .. }
                | DetailPart::Locations { .. }
                | DetailPart::Raw { .. }
                | DetailPart::Input { .. }
                | DetailPart::InputLength { .. }
                | DetailPart::FromRequest { .. } => return None,
            }
        } else {
            first
        };
        Some(start..last)
    }

    /// Redraws the detail permission `permission` shows of tool entry
    /// `tool` with one output's parts again.
    fn redraw_permission_output(
        &mut self,
        permission: EntryId,
        tool: EntryId,
        grown: GrownOutput,
        context: &Context,
    ) -> Option<Splice> {
        // Its own block, past a step group's summary (`agents-tool-steps`).
        let Some((at, BlockBody::Permission { detail, says, shows: Some(shows), outcome: None, .. })) = self.own_block(permission)
        else {
            return self.redraw(permission, context);
        };
        // A first output may be what a request with no details lacked.
        if *shows != tool || matches!(says, Says::NoDetails | Says::Incomplete) {
            return self.redraw(permission, context);
        }
        let Some(parts) = self.output_shown(tool, grown.item) else { return self.redraw(permission, context) };
        let shown: Vec<&ShownPart> = detail.iter().collect();
        let Some(span) = Self::output_span(&shown, grown) else { return self.redraw(permission, context) };
        let mut fresh: Vec<ShownPart> = detail[..span.start].to_vec();
        fresh.extend(parts);
        fresh.extend(detail[span.end..].iter().cloned());
        if fresh[..] == detail[..] {
            return None;
        }
        let block = &mut self.blocks[at];
        // Its `spoken` says nothing of an output (`asked::request`).
        if let BlockBody::Permission { detail, .. } = &mut block.body {
            *detail = fresh.into();
        }
        Some(Splice { range: at..at + 1, count: 1 })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::harness::*;
    use super::super::super::*;
    use super::*;
    use crate::agent::shared::Changes;
    use crate::agent::tool::RowState;
    use crate::agent::transcript::{Child, ChildEnd, ChildState, Event, ITEM_LIMIT, Output, PermissionOutcome, StopReason, ThreadId, ToolStatus};

    fn appended(id: u64, text: &str) -> Event {
        Event::Appended { id: EntryId(id), text: text.into() }
    }

    fn out(id: u64, item: u32, text: &str) -> Event {
        Event::ToolOutput { id: EntryId(id), item, text: text.into(), exit: None }
    }

    fn items(id: u64, from: u32, items: Vec<ToolItem>) -> Event {
        Event::ToolItems { id: EntryId(id), from, items }
    }

    fn text_item(text: &str) -> ToolItem {
        ToolItem::Text { text: text.into(), cut: false }
    }

    fn output_item(text: &str) -> ToolItem {
        ToolItem::Output(Output { command: Some("seq".into()), text: text.into(), ..Output::default() })
    }

    fn lines(from: usize, count: usize) -> String {
        (from..from + count).map(|n| format!("line {n}\n")).collect()
    }

    /// Folds `events` into the zone's shared transcript, with no absorb.
    fn fold(zone: &mut Zone, events: &[Event]) {
        let values: Vec<_> = events.iter().map(Event::to_value).collect();
        zone.shared.apply(&values).unwrap();
    }

    /// What a zone that took the whole transcript at once draws: the
    /// blocks the incremental absorbs must have reached.
    fn drawn_whole(zone: &Zone) -> Vec<Block> {
        let mut fresh = ChatModel::new("Fake", None);
        fresh.session_running();
        let reset = Changes { reset: true, ..Changes::default() };
        let taken = fresh.copy_changes(zone.shared.transcript(), reset);
        fresh.absorb(taken);
        fresh.draw(Due::All);
        fresh.blocks().to_vec()
    }

    /// The zone's copy of the entries is the transcript's, its blocks are
    /// what a whole draw gives, and its facts what reading them gives.
    fn in_step_whole(zone: &Zone) {
        let held: Vec<(EntryId, Entry)> = zone.shared.transcript().entries().map(|(id, e)| (id, e.clone())).collect();
        assert_eq!(zone.model.list.entries, held, "the zone's copy");
        assert_eq!(zone.model.list.blocks(), drawn_whole(zone).as_slice(), "the blocks");
        assert_eq!(zone.model.list.facts, Facts::read(&zone.model.list.entries), "the facts");
        assert_drawn_afresh(&zone.model);
    }

    /// A running tool call, one line, with a text item, an output and a
    /// diff.
    fn running_tool(zone: &mut Zone, output: &str) {
        zone.feed(&[
            added(1, user("go")),
            turn(TurnState::Working),
            added(2, in_progress("c1", vec![text_item("**t**"), output_item(output), diff_item("/p/main.rs")])),
        ]);
        assert_eq!(row(&zone.model, 2), (RowState::Closed, 1));
    }

    /// [`running_tool`], then a pending permission naming it, which shows
    /// its detail (entry 3).
    fn asked_tool(zone: &mut Zone, output: &str) {
        running_tool(zone, output);
        let Entry::Permission { title, options, outcome, .. } = permission("Run it") else { unreachable!() };
        zone.feed(&[added(3, Entry::Permission { call: Some("c1".into()), title, description: None, asks: None, options, outcome })]);
        assert!(hidden(&zone.model, 2), "the request stands in its place");
    }

    #[test]
    fn the_copy_taken_under_the_lock_holds_only_what_changed() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("hi")),
            turn(TurnState::Working),
            added(2, agent("Hel")),
            added(3, in_progress("c1", vec![text_item("a"), text_item("b"), output_item("1\n")])),
        ]);
        fold(&mut zone, &[appended(2, "lo")]);
        let copy = zone.copy();
        assert_eq!(copy.copied(), [(EntryId(2), Copied::Tail { from_byte: 3, text: "lo".into() })]);
        zone.model.absorb(copy);

        fold(&mut zone, &[out(3, 2, "2\n")]);
        let copy = zone.copy();
        assert_eq!(copy.copied(), [(EntryId(3), Copied::Output { item: 2, text: "2\n".into(), exit: None })]);
        zone.model.absorb(copy);

        fold(&mut zone, &[items(3, 2, vec![output_item("x\n")])]);
        let copy = zone.copy();
        assert_eq!(copy.copied(), [(EntryId(3), Copied::Items { from: 2, items: vec![output_item("x\n")], more: 0 })]);
        zone.model.absorb(copy);

        // A tail the zone's text doesn't end where: the entry whole.
        if let Entry::Agent { text, .. } = &mut zone.model.list.entries[1].1 {
            text.push('!');
        }
        fold(&mut zone, &[appended(2, " you")]);
        let copy = zone.copy();
        assert_eq!(copy.copied(), [(EntryId(2), Copied::Whole(agent("Hello you")))]);
        zone.model.absorb(copy);

        // A reset copies each held entry as new; an added one is new too.
        let log = zone.shared.transcript().replay();
        zone.shared.replay_start();
        fold(&mut zone, &log);
        zone.shared.replay_end();
        let copy = zone.copy();
        let ids: Vec<(EntryId, bool)> =
            copy.copied().iter().map(|(id, copied)| (*id, matches!(copied, Copied::New(_)))).collect();
        assert_eq!(ids, [(EntryId(1), true), (EntryId(2), true), (EntryId(3), true)]);
        zone.model.absorb(copy);
        fold(&mut zone, &[added(4, agent("more"))]);
        assert_eq!(zone.copy().copied(), [(EntryId(4), Copied::New(agent("more")))]);
    }

    #[test]
    fn absorb_renders_nothing_and_draw_renders_each_marked_message_once() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), added(2, agent("a")), added(3, thought("t"))]);
        let before = zone.model.render_stats();
        for event in [appended(2, "b"), appended(3, "u"), appended(2, "c")] {
            fold(&mut zone, &[event]);
            zone.absorb_undrawn();
        }
        fold(&mut zone, &[added(4, agent("new"))]);
        zone.absorb_undrawn();
        assert_eq!(zone.model.render_stats(), before, "the absorbs rendered nothing");
        zone.model.draw(Due::All);
        assert_eq!(zone.model.render_stats().renders - before.renders, 3, "each marked message once");
        in_step(&zone.model);
        in_step_whole(&zone);
        assert_eq!(zone.model.draw(Due::All), [], "nothing left to draw");
    }

    /// A tool call's output and a new permission showing it in one update:
    /// the permission is drawn once, by its own insert, not also by the
    /// tool's redraw of the permissions showing it.
    #[test]
    fn a_tool_change_and_a_new_permission_showing_it_draw_the_permission_once() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, in_progress("call_2", vec![output_item("a\n")]))]);
        zone.feed_batch(&[&[out(2, 0, "b\n")], &[added(3, permission("May I?"))]]);
        let own: Vec<Block> =
            blocks_of_entry(zone.model.list.blocks(), 3).into_iter().filter(|b| !matches!(b.body, BlockBody::Steps { .. })).collect();
        assert_eq!(own.len(), 1, "after its step group's summary");
        in_step_whole(&zone);
    }

    /// The blocks of entry `id` among `blocks`.
    fn blocks_of_entry(blocks: &[Block], id: u64) -> Vec<Block> {
        blocks.iter().filter(|block| block.entry == EntryId(id)).cloned().collect()
    }

    /// Decision 5's frame gate: a draw within a frame of the last leaves
    /// the grown entries as they were drawn, except a tool call a pending
    /// permission shows (its block comes with its handles), and draws the
    /// new ones; the next whole draw catches up.
    #[test]
    fn a_settled_draw_leaves_growing_entries_and_draws_the_rest() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            turn(TurnState::Working),
            added(2, agent("a")),
            added(3, in_progress("call_2", vec![output_item("1\n")])),
            added(4, in_progress("c9", vec![output_item("1\n")])),
            added(5, permission("Run?")),
        ]);
        let drawn = zone.model.list.blocks().to_vec();
        fold(&mut zone, &[appended(2, " b"), out(3, 0, "2\n"), out(4, 0, "2\n"), added(6, agent("new"))]);
        zone.absorb_undrawn();
        let before = zone.model.render_stats();
        zone.model.draw(Due::Settled);
        assert_eq!(zone.model.render_stats().renders - before.renders, 1, "the new message alone");
        let whole = drawn_whole(&zone);
        let blocks = zone.model.list.blocks();
        assert_eq!(blocks_of_entry(blocks, 2), blocks_of_entry(&drawn, 2), "the growing message waits");
        assert_eq!(blocks_of_entry(blocks, 4), blocks_of_entry(&drawn, 4), "the growing output waits");
        for id in [3, 5, 6] {
            assert_eq!(blocks_of_entry(blocks, id), blocks_of_entry(&whole, id), "entry {id} is drawn");
        }
        zone.model.draw(Due::All);
        in_step_whole(&zone);
        assert_eq!(zone.model.draw(Due::All), [], "nothing left to draw");
    }

    #[test]
    fn a_reset_is_drawn_as_one_splice_of_the_whole_list() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), added(2, agent("one\n\ntwo"))]);
        let old = zone.model.list.blocks().len();
        let absorbed = zone.replay(&[ready(), added(1, user("hi")), added(2, agent("one")), added(3, agent("three"))]);
        assert_eq!(absorbed.splices, [Splice { range: 0..old, count: zone.model.list.blocks().len() }]);
        in_step_whole(&zone);
    }

    #[test]
    fn a_prepended_page_is_drawn_as_one_insert_at_the_start() {
        let server = long_log(40);
        let mut zone = paged(&server);
        let shown = zone.model.list.blocks().len();
        let fetch = zone.model.fetch_due(true, false).expect("a fetch while the row shows");
        zone.model.fetching(7);
        let before = zone.model.render_stats().renders;
        let absorbed = answer_fetch(&mut zone, &server, fetch, 7);
        let added = zone.model.list.blocks().len() - shown;
        assert_eq!(absorbed.splices, [Splice { range: 0..0, count: added }]);
        let first = zone.model.list.entries.first().map(|(id, _)| *id).unwrap();
        let fetched = zone.model.list.entries.iter().take_while(|(id, _)| *id < EntryId(first.0 + 100)).count();
        assert!(fetched > 0);
        let markdown = zone
            .model
            .list
            .entries
            .iter()
            .filter(|(id, entry)| {
                *id < zone.shared.transcript().entries().nth(fetched).map_or(EntryId(u64::MAX), |(id, _)| id)
                    && matches!(entry, Entry::Agent { .. } | Entry::Thought { .. })
            })
            .count() as u64;
        assert!(zone.model.render_stats().renders - before <= markdown, "each fetched message rendered once");
        in_step(&zone.model);
        assert_eq!(zone.model.list.facts, Facts::read(&zone.model.list.entries));
    }

    #[test]
    fn a_toggle_draws_marked_entries_first() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), added(2, thought("a"))]);
        let range = zone.model.list.entry_blocks(EntryId(2));
        fold(&mut zone, &[appended(2, "b")]);
        zone.absorb_undrawn();
        let splices = zone.model.toggle_thought(EntryId(2));
        assert_eq!(splices, [Splice { range: range.clone(), count: 1 }, Splice { range: range.clone(), count: 1 }]);
        let BlockBody::Thought { open, .. } = &zone.model.list.blocks()[range.start].body else { panic!() };
        assert!(*open);
        assert_eq!(texts(&zone.model)[1], "ab");
        assert_drawn_afresh(&zone.model);
    }

    #[test]
    fn the_working_rows_splice_is_the_last_splice_a_draw_returns() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi"))]);
        let absorbed = zone.feed(&[turn(TurnState::Working), added(2, agent("x")), added(3, agent("y"))]);
        let len = zone.model.list.blocks().len();
        assert_eq!(absorbed.splices.last(), Some(&Splice { range: len..len, count: 1 }));
        assert!(absorbed.splices[..absorbed.splices.len() - 1].iter().all(|splice| splice.range.end <= len));
        let absorbed = zone.feed(&[appended(3, "z"), turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        let len = zone.model.list.blocks().len();
        assert_eq!(absorbed.splices.last(), Some(&Splice { range: len..len + 1, count: 0 }));
        assert_eq!(zone.model.item_count(), len);
    }

    /// Decision 6: an output's deltas appended to the zone's copy give the
    /// transcript's item, over split points of a 100 KiB output in 1, 2 and
    /// 3 deltas (past `ITEM_LIMIT`), `omitted` and `partial` included.
    #[test]
    fn an_output_delta_appended_to_the_zones_copy_equals_the_transcripts() {
        let text: String = (0..12_000).map(|n| if n % 7 == 0 { format!("{}\n", "y".repeat(n % 300)) } else { format!("l{n}\n") }).collect();
        let text = &text[..text.floor_char_boundary(100 * 1024)];
        assert!(text.len() > ITEM_LIMIT);
        let folded = |pieces: &[&str]| -> Vec<Output> {
            let mut log = Transcript::new();
            log.apply(&added(1, in_progress("c1", vec![ToolItem::Output(Output::default())]))).unwrap();
            pieces
                .iter()
                .map(|piece| {
                    log.apply(&out(1, 0, piece)).unwrap();
                    let Some(Entry::Tool { content, .. }) = log.entry(EntryId(1)) else { panic!() };
                    let ToolItem::Output(output) = &content[0] else { panic!() };
                    output.clone()
                })
                .collect()
        };
        let check = |pieces: &[&str]| {
            let states = folded(pieces);
            let mut own = Output::default();
            for (piece, now) in pieces.iter().zip(&states) {
                match output_delta(&own, now) {
                    Some(delta) => {
                        own.append(&delta);
                        assert_eq!(&own, now, "after {} bytes", piece.len());
                    }
                    // The piece pushed some of itself out: the zone copies
                    // the item instead.
                    None => {
                        assert!(piece.len() > now.text.as_str().len());
                        own = now.clone();
                    }
                }
            }
        };
        let cuts: Vec<usize> = (0..text.len()).step_by(997).chain([1, ITEM_LIMIT - 1, ITEM_LIMIT, ITEM_LIMIT + 1]).filter(|at| text.is_char_boundary(*at)).collect();
        check(&[text]);
        for &at in &cuts {
            check(&[&text[..at], &text[at..]]);
            let second = (at + ITEM_LIMIT / 3).min(text.len());
            if text.is_char_boundary(second) {
                check(&[&text[..at], &text[at..second], &text[second..]]);
            }
        }
    }

    /// Decision 5 of `agents-ui-reference-gaps`: a call's detail is in its
    /// sheet, so an output delta leaves its one line as it was.
    #[test]
    fn an_output_delta_splices_nothing_on_a_tool_line() {
        let mut zone = Zone::ready();
        running_tool(&mut zone, &lines(0, 120));
        let before = zone.model.render_stats();
        let absorbed = zone.feed(&[out(2, 1, "more\n")]);
        assert_eq!(absorbed.splices, []);
        assert_eq!(zone.model.render_stats(), before, "the text item isn't rendered again");
        in_step_whole(&zone);
    }

    /// An output whose front was dropped redraws its parts in the pending
    /// permission showing its call, the other items' parts kept.
    #[test]
    fn an_output_whose_front_was_dropped_redraws_the_permission_alone() {
        let mut zone = Zone::ready();
        let line = format!("{}\n", "x".repeat(99));
        asked_tool(&mut zone, &line.repeat(ITEM_LIMIT / 100 - 5));
        let at = zone.model.permission_block(EntryId(3)).expect("pending");
        let permission = at..at + 1;
        let before = zone.model.render_stats();
        let absorbed = zone.feed(&[out(2, 1, &line.repeat(20))]);
        let Entry::Tool { content, .. } = zone.model.held(EntryId(2)).unwrap() else { panic!() };
        let ToolItem::Output(output) = &content[1] else { panic!() };
        assert!(output.omitted > 0, "the front was dropped");
        assert_eq!(absorbed.splices, [Splice { range: permission, count: 1 }]);
        assert_eq!(zone.model.render_stats(), before);
        in_step_whole(&zone);
    }

    /// The security review's 3: an output that grows while its call's
    /// request waits is spelled out as the whole row is.
    #[test]
    fn a_grown_output_in_a_request_is_spelled_out() {
        let mut zone = Zone::ready();
        asked_tool(&mut zone, "one\n");
        zone.feed(&[out(2, 1, "a\u{202e}b\n")]);
        in_step_whole(&zone);
        let Some((_, BlockBody::Permission { detail, .. })) = zone.model.list.own_block(EntryId(3)) else { panic!() };
        let shown = detail.iter().find_map(|shown| match &shown.part {
            DetailPart::Output { code, .. } => Some(code.shown().to_string()),
            _ => None,
        });
        assert_eq!(shown.as_deref(), Some("one\na⟨U+202E⟩b"));
    }

    #[test]
    fn the_detail_drawn_from_deltas_equals_the_detail_drawn_whole() {
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        for _ in 0..20 {
            let mut zone = Zone::ready();
            asked_tool(&mut zone, "");
            let mut line = 0;
            for _ in 0..30 {
                let count = next(80) as usize;
                let mut text = lines(line, count);
                line += count;
                if next(4) == 0 {
                    text.push_str(&"z".repeat(next(9000) as usize));
                }
                zone.feed(&[out(2, 1, &text)]);
                in_step_whole(&zone);
            }
        }
    }

    #[test]
    fn a_pending_permission_showing_the_tool_is_redrawn_the_same_way() {
        let mut zone = Zone::ready();
        asked_tool(&mut zone, &lines(0, 10));
        let at = zone.model.permission_block(EntryId(3)).expect("pending");
        let permission = at..at + 1;
        let absorbed = zone.feed(&[out(2, 1, "eleven\n")]);
        assert_eq!(absorbed.splices, [Splice { range: permission, count: 1 }]);
        in_step_whole(&zone);
    }

    /// Generated conversations (decision 7): users, tools across turns,
    /// permissions added and answered, outputs, trims and resets.
    fn generated(seed: u64, steps: usize, mut check: impl FnMut(&Zone)) {
        generated_drawn(seed, steps, false, &mut check);
    }

    /// [`generated`], each event its own update; with `settled`, a third
    /// of the events end with a `Due::Settled` draw (the frame gate's draw
    /// within a frame), a third with none (an update of several frames),
    /// and `check` runs only after a whole draw.
    fn generated_drawn(seed: u64, steps: usize, settled: bool, check: &mut impl FnMut(&Zone)) {
        let mut state = seed;
        let mut next = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut zone = Zone::ready();
        let mut id = 1;
        let mut tools: Vec<u64> = Vec::new();
        let mut pending: Vec<u64> = Vec::new();
        for _ in 0..steps {
            let first = zone.shared.transcript().entries().next().map_or(id, |(first, _)| first.0);
            let event = match next(16) {
                0 => Some(added(id, user("go"))),
                1 => Some(added(id, agent("ok"))),
                2 => {
                    let status = [ToolStatus::Pending, ToolStatus::InProgress, ToolStatus::Completed][next(3) as usize];
                    tools.push(id);
                    Some(added(id, tool_entry(&format!("c{}", next(3)), status, vec![output_item("a\n")])))
                }
                3 => tools.iter().filter(|tool| **tool >= first).nth(next(4) as usize).map(|tool| tool_completed(*tool)),
                4 => {
                    let Entry::Permission { title, options, outcome, .. } = permission("May I?") else { unreachable!() };
                    pending.push(id);
                    Some(added(id, Entry::Permission { call: Some(format!("c{}", next(3))), title, description: None, asks: None, options, outcome }))
                }
                5 => {
                    let held: Vec<u64> = pending.iter().copied().filter(|p| *p >= first).collect();
                    held.get(next(3) as usize).map(|p| {
                        pending.retain(|own| own != p);
                        Event::Answered { id: EntryId(*p), outcome: PermissionOutcome::Cancelled }
                    })
                }
                6 => Some(turn(match next(3) {
                    0 => TurnState::Working,
                    1 => TurnState::Idle,
                    _ => TurnState::Ended { stop: StopReason::EndTurn },
                })),
                7 => tools.iter().filter(|tool| **tool >= first).nth(next(3) as usize).map(|tool| out(*tool, 0, "b\n")),
                8 if id > first + 3 => {
                    let through = first + next(id - first - 1);
                    let dropped = through - first + 1;
                    Some(Event::Trimmed { through: EntryId(through), dropped })
                }
                9 => {
                    let log = zone.shared.transcript().replay();
                    zone.replay(&log);
                    check(&zone);
                    None
                }
                // A subagent's record, as its state and link move
                // (`agents-subagent-spawn-line`).
                10 => Some(Event::Child {
                    child: Child {
                        thread: ThreadId(1 + next(3) as u32),
                        parent: None,
                        name: "lister".into(),
                        task: ["", "List files", "Count them\nthen sort"][next(3) as usize].into(),
                        call: tools.iter().filter(|tool| **tool >= first).nth(next(5) as usize).map(|tool| EntryId(*tool)).filter(|_| next(2) == 0),
                        state: match next(4) {
                            0 => ChildState::Running,
                            1 => ChildState::Blocked,
                            2 => ChildState::Ended { end: ChildEnd::Completed },
                            _ => ChildState::Ended { end: ChildEnd::Failed },
                        },
                    },
                }),
                11 => Some(added(id, Entry::Subagent { thread: ThreadId(1 + next(3) as u32) })),
                12 => {
                    let call = tools.iter().filter(|tool| **tool >= first).nth(next(5) as usize).map(|tool| EntryId(*tool)).filter(|_| next(3) > 0);
                    Some(added(
                        id,
                        Entry::SubagentMessage {
                            thread: ThreadId(1 + next(3) as u32),
                            name: "helper".into(),
                            task: (next(2) == 0).then(|| "Again".to_string()),
                            call,
                        },
                    ))
                }
                13 => tools.iter().filter(|tool| **tool >= first).nth(next(4) as usize).map(|tool| Event::ToolChanged {
                    id: EntryId(*tool),
                    title: None,
                    kind: None,
                    status: Some(ToolStatus::Failed),
                    locations: None,
                    input: None,
                    result: None,
                    more: None,
                    hint: None,
                    backgrounded: false,
                }),
                _ => Some(added(id, thought("hmm"))),
            };
            let Some(event) = event else { continue };
            if matches!(event, Event::Added { .. }) {
                id += 1;
            }
            let draw = if settled { next(3) } else { 2 };
            if draw < 2 {
                fold(&mut zone, &[event]);
                zone.absorb_undrawn();
                if draw == 0 {
                    zone.model.draw(Due::Settled);
                }
                continue;
            }
            zone.feed(&[event]);
            check(&zone);
        }
    }

    #[test]
    fn settled_draws_between_whole_ones_reach_the_same_blocks() {
        for seed in 1..=60 {
            generated_drawn(seed * 0x2545_f491, 80, true, &mut |zone: &Zone| in_step_whole(zone));
        }
    }

    #[test]
    fn facts_kept_on_change_equal_facts_read_again() {
        for seed in 1..=60 {
            generated(seed * 0x9e37_79b9, 60, |zone| assert_eq!(zone.model.list.facts, Facts::read(&zone.model.list.entries)));
        }
    }

    #[test]
    fn rows_refreshed_by_cause_equal_rows_refreshed_whole() {
        for seed in 1..=60 {
            generated(seed * 0x51_7cc1, 60, in_step_whole);
        }
    }

    #[test]
    fn pending_permissions_come_from_the_set_in_id_order() {
        let mut zone = Zone::ready();
        let ids = |zone: &Zone| zone.model.pending_permissions().into_iter().map(|(id, _)| id.0).collect::<Vec<_>>();
        zone.feed(&[added(1, user("go")), added(2, permission("One")), added(3, permission("Two"))]);
        assert_eq!(ids(&zone), [2, 3]);
        assert_eq!(zone.model.pending_permissions()[0].1, ["reject-once", "allow-once"], "reject first");
        fold(&mut zone, &[Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Cancelled }, added(4, permission("Three"))]);
        zone.absorb_undrawn();
        assert_eq!(ids(&zone), [3, 4], "from the absorb, before the draw");
        assert!(zone.model.answer(EntryId(4), "allow-once") && !zone.model.answer(EntryId(2), "allow-once"));
        zone.model.draw(Due::All);
        assert_eq!(zone.model.permission_block(EntryId(4)), Some(zone.model.list.entry_blocks(EntryId(4)).start));
        assert_eq!(zone.model.permission_block(EntryId(2)), None);
    }

    #[test]
    fn a_tool_text_item_is_rendered_again_only_when_its_text_changed() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, in_progress("c1", vec![text_item("a"), text_item("b")]))]);
        let before = zone.model.render_stats().renders;
        zone.feed(&[items(2, 1, vec![text_item("b")])]);
        assert_eq!(zone.model.render_stats().renders, before, "item 1 unchanged");
        zone.feed(&[items(2, 1, vec![text_item("c")])]);
        assert_eq!(zone.model.render_stats().renders, before + 1, "item 1 changed, rendered once");
        assert_eq!(zone.model.list.texts.len(), 2);
        in_step_whole(&zone);
        zone.feed(&[items(2, 1, vec![output_item("x\n")])]);
        assert_eq!(zone.model.list.texts.keys().copied().collect::<Vec<_>>(), [(EntryId(2), 0)], "no longer text: forgotten");
    }
}
