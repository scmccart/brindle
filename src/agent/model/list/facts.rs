//! What the zone knows of its entries beyond each one (OpenSpec change
//! `agents-absorb-cost`, decision 7): kept as copies are applied rather
//! than read again from every entry on every change, and the rows a change
//! can move.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use gpui::SharedString;

use crate::agent::tool;
use crate::agent::transcript::{Entry, EntryId};

use super::blocks::buttons;
use crate::agent::model::pictures::shots;

/// A pending permission request: its buttons' option ids, in the order
/// they are drawn (reject kinds first), and the tool entry it shows (the
/// newest held with the call it names, before it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::agent::model) struct Pending {
    pub buttons: Vec<SharedString>,
    pub tool: Option<EntryId>,
}

/// The facts the rows, the focus stops and the notifications read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::agent::model) struct Facts {
    /// The latest user message held: a tool call after it can be running.
    pub last_user: Option<EntryId>,
    /// The newest tool entry held for each call id.
    pub newest_tool: HashMap<String, EntryId>,
    /// The pending permission requests, in id order.
    pub pending: BTreeMap<EntryId, Pending>,
    /// Tool entries whose status is pending or in progress: the rows a
    /// turn's or a user message's change can move.
    pub unfinished: BTreeSet<EntryId>,
    /// Each answered permission request and the held tool entry its call
    /// names, before it (OpenSpec change `agents-ui-reference-gaps`,
    /// decision 2): the call's line carries the answer, the request draws
    /// nothing.
    pub answered: BTreeMap<EntryId, EntryId>,
    /// The failure entries held (OpenSpec change `agents-air-extensions`,
    /// decision 7): the alerts whose actions a turn, the agent or a newer
    /// failure can change.
    pub failures: BTreeSet<EntryId>,
    /// The waiting questions, in id order, each with the held tool entry
    /// its call names, before it (OpenSpec change `agents-form-elicitation`,
    /// decision 9): the card stands in for that call, whose line isn't
    /// drawn while the question waits.
    pub questions: BTreeMap<EntryId, Option<EntryId>>,
    /// The sends that hold pictures, and how many each (OpenSpec change
    /// `agents-sent-files`, decision 7): what the image view moves through.
    pub pictures: Pictures,
    /// The subagent start entries and message entries held (OpenSpec change
    /// `agents-subagent-spawn-line`, decision 4): the lines a subagent's
    /// record can move, so a change of the record checks these and not the
    /// whole log.
    pub lines: BTreeSet<EntryId>,
    /// Each message entry's call entry, and the message entry that names
    /// it (decision 6a): a row drawn as its Messaged line. A call is named
    /// by one entry at most.
    pub messaged: BTreeMap<EntryId, EntryId>,
}

/// The sends with pictures, in id order. A conversation may have any number,
/// and the view's place among them is asked while it streams, so what changed
/// is told without counting them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::agent::model) struct Pictures {
    by_entry: BTreeMap<EntryId, usize>,
    all: usize,
}

impl Pictures {
    fn set(&mut self, id: EntryId, count: usize) {
        self.all += count;
        self.all -= match count {
            0 => self.by_entry.remove(&id),
            _ => self.by_entry.insert(id, count),
        }
        .unwrap_or_default();
    }

    /// How many there are, and how many are before entry `id`'s.
    pub fn place(&self, id: EntryId) -> (usize, usize) {
        (self.all, self.by_entry.range(..id).map(|(_, count)| count).sum())
    }

    /// The nearest entry before `id` that has one.
    pub fn before(&self, id: EntryId) -> Option<EntryId> {
        self.by_entry.range(..id).next_back().map(|(id, _)| *id)
    }

    /// The nearest entry after `id` that has one.
    pub fn after(&self, id: EntryId) -> Option<EntryId> {
        self.by_entry.range(id..).map(|(id, _)| *id).find(|own| *own > id)
    }

    /// The newest entry that has one.
    pub fn newest(&self) -> Option<EntryId> {
        self.by_entry.keys().next_back().copied()
    }

    /// Another value once a picture came or went, at either end or in a send
    /// that was still being looked at.
    pub fn mark(&self) -> (usize, Option<EntryId>, Option<EntryId>) {
        (self.all, self.by_entry.keys().next().copied(), self.newest())
    }
}

impl Facts {
    /// The facts of `entries`, in id order, read whole: on a reset or a
    /// prepended page, and what the tests compare the kept facts with.
    pub fn read<'a>(entries: impl IntoIterator<Item = &'a (EntryId, Entry)>) -> Self {
        let mut facts = Self::default();
        for (id, entry) in entries {
            facts.added(*id, entry);
        }
        facts
    }

    /// Entry `id`, newer than every held one, was added.
    pub fn added(&mut self, id: EntryId, entry: &Entry) {
        match entry {
            Entry::User { .. } => self.last_user = Some(id),
            Entry::Tool { call, .. } => {
                self.newest_tool.insert(call.clone(), id);
            }
            Entry::Permission { call, outcome: None, options, .. } => {
                let tool = call.as_ref().and_then(|call| self.newest_tool.get(call)).copied();
                self.pending.insert(id, Pending { buttons: buttons(options).into_iter().map(|b| b.id).collect(), tool });
            }
            Entry::Permission { call, outcome: Some(_), .. } => {
                if let Some(tool) = call.as_ref().and_then(|call| self.newest_tool.get(call)).copied() {
                    self.answered.insert(id, tool);
                }
            }
            Entry::Failure(_) => {
                self.failures.insert(id);
            }
            Entry::Question { outcome: None, .. } => self.added_question(id, entry),
            Entry::Sent { files, .. } => self.pictures.set(id, shots(files).count()),
            Entry::Subagent { .. } => {
                self.lines.insert(id);
            }
            Entry::SubagentMessage { call, .. } => {
                self.lines.insert(id);
                if let Some(call) = call {
                    self.messaged.insert(*call, id);
                }
            }
            Entry::Question { outcome: Some(_), .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Notice { .. }
            | Entry::Compaction { .. } => {}
        }
        self.status(id, entry);
    }

    /// Held entry `id` was replaced by `entry`: its call and kind stay, its
    /// status or outcome may not.
    pub fn replaced(&mut self, id: EntryId, entry: &Entry) {
        match entry {
            Entry::Permission { outcome: None, options, .. } => {
                let buttons: Vec<SharedString> = buttons(options).into_iter().map(|b| b.id).collect();
                match self.pending.get_mut(&id) {
                    Some(pending) => pending.buttons = buttons,
                    // An answer taken back never happens; read as new.
                    None => {
                        self.added_pending(id, entry);
                    }
                }
            }
            Entry::Permission { outcome: Some(_), .. } => {
                if let Some(tool) = self.pending.remove(&id).and_then(|pending| pending.tool) {
                    self.answered.insert(id, tool);
                }
            }
            // An outcome drops the question: its call's line shows again.
            Entry::Question { outcome: Some(_), .. } => {
                self.questions.remove(&id);
            }
            Entry::Question { outcome: None, .. } => {
                if !self.questions.contains_key(&id) {
                    self.added_question(id, entry);
                }
            }
            // Its files were looked at.
            Entry::Sent { files, .. } => self.pictures.set(id, shots(files).count()),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_)
            | Entry::Subagent { .. }
            | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => {}
        }
        self.status(id, entry);
    }

    /// Waiting question `id` and the newest tool entry before it with the
    /// call it names.
    fn added_question(&mut self, id: EntryId, entry: &Entry) {
        let Entry::Question { call, .. } = entry else { return };
        let tool = call.as_ref().and_then(|call| self.newest_tool.get(call)).copied().filter(|tool| *tool < id);
        self.questions.insert(id, tool);
    }

    fn added_pending(&mut self, id: EntryId, entry: &Entry) {
        let Entry::Permission { call, options, .. } = entry else { return };
        // The newest tool before it: one after it can't be shown.
        let tool = call.as_ref().and_then(|call| self.newest_tool.get(call)).copied().filter(|tool| *tool < id);
        self.pending.insert(id, Pending { buttons: buttons(options).into_iter().map(|b| b.id).collect(), tool });
    }

    fn status(&mut self, id: EntryId, entry: &Entry) {
        match entry {
            Entry::Tool { status, .. } if tool::unfinished(*status) => {
                self.unfinished.insert(id);
            }
            Entry::Tool { .. }
            | Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. } | Entry::Relayed { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => {
                self.unfinished.remove(&id);
            }
        }
    }

    /// The entries through `through` were trimmed: the rows whose shown
    /// tool or permission went with them.
    pub fn trimmed(&mut self, through: EntryId) -> BTreeSet<EntryId> {
        let mut moved = BTreeSet::new();
        if self.last_user.is_some_and(|user| user <= through) {
            self.last_user = None;
        }
        self.newest_tool.retain(|_, id| *id > through);
        self.unfinished.retain(|id| *id > through);
        self.failures.retain(|id| *id > through);
        while let Some(first) = self.pictures.mark().1.filter(|first| *first <= through) {
            self.pictures.set(first, 0);
        }
        self.lines.retain(|id| *id > through);
        // A message whose call went draws itself at its own place now.
        self.messaged.retain(|call, message| {
            let kept = *call > through;
            if !kept && *message > through {
                moved.insert(*message);
            }
            kept && *message > through
        });
        let gone: Vec<EntryId> = self.pending.range(..=through).map(|(id, _)| *id).collect();
        for id in gone {
            if let Some(tool) = self.pending.remove(&id).and_then(|pending| pending.tool) {
                moved.insert(tool);
            }
        }
        for (id, pending) in &mut self.pending {
            if pending.tool.is_some_and(|tool| tool <= through) {
                pending.tool = None;
                moved.insert(*id);
            }
        }
        // A waiting question that went, or whose call went: the other
        // draws again.
        let gone: Vec<EntryId> = self.questions.range(..=through).map(|(id, _)| *id).collect();
        for id in gone {
            if let Some(tool) = self.questions.remove(&id).flatten() {
                moved.insert(tool);
            }
        }
        for (id, tool) in &mut self.questions {
            if tool.is_some_and(|tool| tool <= through) {
                *tool = None;
                moved.insert(*id);
            }
        }
        // An answer whose request or call went: the other draws again.
        self.answered.retain(|permission, tool| {
            let kept = *permission > through && *tool > through;
            if !kept {
                moved.insert(*permission);
                moved.insert(*tool);
            }
            kept
        });
        moved
    }

    /// The newest answered permission request that names tool entry `id`.
    pub fn answer_of(&self, id: EntryId) -> Option<EntryId> {
        self.answered.iter().rev().find(|(_, tool)| **tool == id).map(|(permission, _)| *permission)
    }

    /// The newest waiting question that stands in for tool entry `id`.
    pub fn question_for(&self, id: EntryId) -> Option<EntryId> {
        self.questions.iter().rev().find(|(_, tool)| **tool == Some(id)).map(|(question, _)| *question)
    }

    /// How many asks wait on the person: pending permissions and waiting
    /// questions.
    pub fn asks(&self) -> usize {
        self.pending.len() + self.questions.len()
    }

    /// Whether a pending permission shows tool entry `id`.
    pub fn shown_by_permission(&self, id: EntryId) -> bool {
        self.pending.values().any(|pending| pending.tool == Some(id))
    }

    /// The pending permissions that show tool entry `id`, in id order:
    /// several can name one call.
    pub fn showing(&self, id: EntryId) -> Vec<EntryId> {
        self.pending.iter().filter(|(_, pending)| pending.tool == Some(id)).map(|(permission, _)| *permission).collect()
    }
}

/// The rows a draw checks (decision 7): every one, or those a change can
/// have moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::agent::model) enum Rows {
    All,
    Only(BTreeSet<EntryId>),
}

impl Default for Rows {
    fn default() -> Self {
        Self::Only(BTreeSet::new())
    }
}

impl Rows {
    pub fn add(&mut self, id: EntryId) {
        match self {
            Self::All => {}
            Self::Only(ids) => {
                ids.insert(id);
            }
        }
    }

    pub fn extend(&mut self, ids: impl IntoIterator<Item = EntryId>) {
        for id in ids {
            self.add(id);
        }
    }
}
