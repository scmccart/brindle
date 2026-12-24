//! Session cursors as points on user entries (OpenSpec change
//! `agents-air-session-management`, design decision 3). The agent names
//! its message entities by `messageId`, and announces cursors anchored
//! beside them; Brindle keeps a cursor only when it sits right before a
//! user message, as that entry's [`Point`].
//!
//! - **The anchors.** [`Anchors::messages`] maps each `messageId` a chunk
//!   carried to the first entry its run went to; another id is another
//!   run, and so another entry (`agents-messaged-line-from-call`). A tool
//!   call's and a compaction's ids are in the log itself (the entry's
//!   `call` and `compaction`), so they aren't kept twice.
//! - **Placement** ([`place`]) is tried once, on a cursor's first update:
//!   `before` a held user message is that message; `after` a held entity
//!   is the first turn's prompt after it, provided no identified entry
//!   lies between (a notice, a chunk without an id, or a message given to
//!   the running turn doesn't count).
//!   Anything else is ignored, and not kept for later.
//! - **The cursors.** [`Anchors::cursors`] maps each placed cursor to its
//!   entry, so a later update changes its point's uses and keeps its
//!   place. A newer cursor on an entry with a point replaces it.
//! - **Bounds.** Each map holds at most one entry per log entry plus
//!   [`SPARE_ANCHORS`]; past it a new id isn't kept. Both are trimmed with
//!   the log, cut with a rewind and emptied by a clear.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`), as the rest of the
//! reducer.

use std::collections::{BTreeMap, BTreeSet};

use brindle_transcript::{Entry, EntryId, Event, Point, PointUse, Transcript};

use crate::acp::forms::{Anchor, AnchorKind, Cursor, CursorUses, Patch, Position};
use crate::acp::limits::{ANCHOR_OVERHEAD, ANCHORS_LIMIT};

use super::{MessageMark, RunKind, Step, compaction};

/// How many ids each map may hold beyond one per log entry
/// (`agents-air-session-management`, decision 13).
pub const SPARE_ANCHORS: usize = 64;

/// The log's entries by the agent's ids for them, and the placed cursors
/// by theirs. Checkpointed with the session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Anchors {
    /// The entry each `messageId` a chunk carried went to.
    pub messages: BTreeMap<String, EntryId>,
    /// The user entry each placed cursor is the point of, or was.
    pub cursors: BTreeMap<String, EntryId>,
}

impl Anchors {
    /// Forgets the ids of entries `through` and earlier, as the log's
    /// trim drops them.
    pub fn forget_through(&mut self, through: EntryId) {
        self.messages.retain(|_, entry| *entry > through);
        self.cursors.retain(|_, entry| *entry > through);
    }

    /// Keeps the message ids within [`bound`] for `log` once a trim left it
    /// fewer entries, several ids naming one entry: those of the earliest
    /// entries go, so a cursor after one is ignored. The cursors name an
    /// entry each, so they always fit.
    pub fn fit(&mut self, log: &Transcript) {
        let over = self.messages.len().saturating_sub(bound(log));
        if over == 0 {
            return;
        }
        let mut ids: Vec<(EntryId, String)> = self.messages.iter().map(|(id, entry)| (*entry, id.clone())).collect();
        ids.sort_unstable();
        for (_, id) in ids.into_iter().take(over) {
            self.messages.remove(&id);
        }
    }

    /// Forgets the ids of entries `from` and later, as a rewind cuts them:
    /// the next entry takes `from`'s id, so none of them may name it.
    pub fn forget_from(&mut self, from: EntryId) {
        self.messages.retain(|_, entry| *entry < from);
        self.cursors.retain(|_, entry| *entry < from);
    }

    /// Forgets everything, as a clear starts a new conversation.
    pub fn clear(&mut self) {
        self.messages.clear();
        self.cursors.clear();
    }
}

/// The most ids a map may hold for `log`: one per entry the log has given
/// an id since its first kept one, plus [`SPARE_ANCHORS`].
pub fn bound(log: &Transcript) -> usize {
    let next = log.next_id();
    let first = log.entries().next().map_or(next, |(id, _)| id);
    usize::try_from(next.0.saturating_sub(first.0))
        .unwrap_or(usize::MAX)
        .saturating_add(SPARE_ANCHORS)
}

/// What the two maps hold together, as [`ANCHORS_LIMIT`] counts it: each
/// id's bytes plus [`ANCHOR_OVERHEAD`].
pub fn weight(anchors: &Anchors) -> usize {
    anchors
        .messages
        .keys()
        .chain(anchors.cursors.keys())
        .map(|id| id.len() + ANCHOR_OVERHEAD)
        .sum()
}

/// Whether id `id` may join a map of `held` ids: within the map's bound
/// for `log` and, with the other map, within [`ANCHORS_LIMIT`].
fn room(id: &str, held: usize, log: &Transcript, anchors: &Anchors) -> bool {
    held < bound(log) && weight(anchors) + id.len() + ANCHOR_OVERHEAD <= ANCHORS_LIMIT
}

/// The entry an anchor's entity is, when the log holds it: a message's by
/// the map, a tool call's and a compaction's by the log's own ids.
fn resolve(anchor: &Anchor, log: &Transcript, anchors: &Anchors) -> Option<EntryId> {
    match anchor.kind {
        AnchorKind::UserMessage | AnchorKind::AgentMessage | AnchorKind::AgentThought | AnchorKind::SessionMessage => {
            anchors.messages.get(&anchor.id).copied().filter(|id| log.entry(*id).is_some())
        }
        AnchorKind::ToolCall => log.entries().rev().find_map(|(id, entry)| match entry {
            Entry::Tool { call, .. } if *call == anchor.id => Some(id),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }),
        AnchorKind::Compaction => compaction::find(log, &anchor.id),
    }
}

/// Whether entry `id` is one the agent named: a message entry the map
/// holds, a tool call or a compaction.
fn identified(id: EntryId, entry: &Entry, messages: &BTreeSet<EntryId>) -> bool {
    match entry {
        Entry::Tool { .. } | Entry::Compaction { .. } => true,
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. } => messages.contains(&id),
    }
}

/// The user entry a cursor anchored at `anchor` sits right before, if
/// Brindle can prove one (decision 3): `before` a held user message, or
/// `after` a held entity with a turn's prompt following and no identified
/// entry between. The agents announce cursors at their turns' bounds, so
/// one passes over a message given to a running turn, which begins none
/// (`agents-prompt-ghost-text-send-now`, decision 9). `None` for anything
/// else, which is ignored.
pub fn place(anchor: &Anchor, log: &Transcript, anchors: &Anchors) -> Option<EntryId> {
    let at = resolve(anchor, log, anchors)?;
    match anchor.position {
        Position::Before => match log.entry(at)? {
            Entry::User { .. } => Some(at),
            Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        },
        Position::After => {
            let messages: BTreeSet<EntryId> = anchors.messages.values().copied().collect();
            for (id, entry) in log.entries_from(at).skip(1) {
                if entry.began_turn() {
                    return Some(id);
                }
                if identified(id, entry, &messages) {
                    return None;
                }
            }
            None
        }
    }
}

/// The point a cursor's uses make on its entry; `None` when they allow
/// nothing.
fn point(cursor: &str, uses: CursorUses) -> Option<Point> {
    PointUse::of(uses.fork, uses.rewind).map(|uses| Point {
        cursor: cursor.to_owned(),
        uses,
    })
}

impl Step<'_> {
    /// A chunk's `messageId` names the run's entry, if the chunk left one
    /// of `kind` and of that message open; an id already held keeps its
    /// entry.
    pub(super) fn identify(&mut self, kind: RunKind, message: Option<String>) {
        let Some(message) = message else {
            return;
        };
        let mark = Some(MessageMark::of(&message));
        let Some(run) = self.s.process.run.filter(|run| run.kind == kind && run.message == mark) else {
            return;
        };
        let anchors = &self.s.anchors;
        if anchors.messages.contains_key(&message)
            || !room(&message, anchors.messages.len(), &self.s.transcript, anchors)
        {
            return;
        }
        self.s.anchors.messages.insert(message, run.entry);
    }

    /// A `cursor_update`: its first update places it, or it is ignored;
    /// a later one of a placed cursor changes its point's uses.
    pub(super) fn cursor(&mut self, cursor: Cursor) {
        let Cursor { id, anchor, uses } = cursor;
        if let Some(entry) = self.s.anchors.cursors.get(&id).copied() {
            return self.repoint(&id, entry, uses);
        }
        let Some(anchor) = anchor else {
            return;
        };
        let Some(entry) = place(&anchor, &self.s.transcript, &self.s.anchors) else {
            return;
        };
        if !room(&id, self.s.anchors.cursors.len(), &self.s.transcript, &self.s.anchors) {
            return;
        }
        // A newer cursor on the entry replaces the older (codex-acp: "the
        // client uses the latest"): the older one's updates no longer
        // reach it.
        self.s.anchors.cursors.retain(|_, placed| *placed != entry);
        self.s.anchors.cursors.insert(id.clone(), entry);
        let uses = match uses {
            Patch::Set(uses) => uses,
            // No earlier capabilities to keep: a first update without
            // them allows nothing.
            Patch::Keep | Patch::Clear => CursorUses::default(),
        };
        self.set_point(entry, point(&id, uses));
    }

    /// A later update of cursor `id`, placed on `entry`: capabilities left
    /// out keep the point, `null` removes it, and an object replaces its
    /// uses.
    fn repoint(&mut self, id: &str, entry: EntryId, uses: Patch<CursorUses>) {
        let point = match uses {
            Patch::Keep => return,
            Patch::Clear => None,
            Patch::Set(uses) => point(id, uses),
        };
        self.set_point(entry, point);
    }

    /// Entry `entry`'s point becomes `point`, when it is a user entry the
    /// log holds and the point differs.
    fn set_point(&mut self, entry: EntryId, point: Option<Point>) {
        let held = match self.s.transcript.entry(entry) {
            Some(Entry::User { point, .. }) => point.as_ref(),
            Some(_) | None => return,
        };
        if held == point.as_ref() {
            return;
        }
        self.emit(Event::Pointed { id: entry, point });
    }

    /// The log is cut from `from` on: the agent's ids for the cut entries
    /// go, with their tool calls and the chunk run.
    pub(super) fn forget_from(&mut self, from: EntryId) {
        self.s.anchors.forget_from(from);
        self.s.process.book.forget_from(from);
        if self.s.process.run.is_some_and(|run| run.entry >= from) {
            self.s.process.run = None;
        }
    }

    /// Removes the point of cursor `cursor` from `entry`, which the agent
    /// no longer holds.
    pub(super) fn drop_point(&mut self, entry: EntryId, cursor: &str) {
        self.s.anchors.cursors.remove(cursor);
        let held = self.s.transcript.entry(entry).and_then(Entry::point).map(|point| point.cursor.as_str());
        if held == Some(cursor) {
            self.set_point(entry, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::Slot;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    fn anchor(kind: AnchorKind, id: &str, position: Position) -> Anchor {
        Anchor {
            kind,
            id: id.into(),
            position,
        }
    }

    fn cursor_line(id: &str, uses: Value, anchor: Value) -> String {
        update(json!({"sessionUpdate": "cursor_update", "cursorId": id, "capabilities": uses, "anchor": anchor}))
    }

    fn after_message(message: &str) -> Value {
        json!({"type": "agent_message", "messageId": message, "position": "after"})
    }

    fn fork_rewind() -> Value {
        json!({"fork": {}, "rewind": {}})
    }

    fn said_as(text: &str, message: &str) -> String {
        update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}, "messageId": message}))
    }

    fn user_as(text: &str, message: &str) -> String {
        update(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": text}, "messageId": message}))
    }

    /// The user entries' texts with their points' cursors and uses.
    fn points(agent: &Agent) -> Vec<(String, Option<(String, PointUse)>)> {
        agent
            .s
            .transcript()
            .entries()
            .filter_map(|(_, entry)| match entry {
                Entry::User { text, point, .. } => {
                    Some((text.clone(), point.as_ref().map(|point| (point.cursor.clone(), point.uses))))
                }
                _ => None,
            })
            .collect()
    }

    fn pointed(text: &str, cursor: &str, uses: PointUse) -> (String, Option<(String, PointUse)>) {
        (text.into(), Some((cursor.into(), uses)))
    }

    fn bare(text: &str) -> (String, Option<(String, PointUse)>) {
        (text.into(), None)
    }

    /// A ready agent whose first turn ("one") ended with message `m1`, and
    /// whose end cursor `e1` was announced after it.
    fn after_one() -> Agent {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.feed(&said_as("One", "m1"));
        agent.feed(&cursor_line("e1", json!({"fork": {}}), after_message("m1")));
        agent.end(id, "end_turn");
        agent
    }

    #[test]
    fn a_live_prompts_cursor_after_the_last_message_lands_on_the_prompt() {
        let mut agent = after_one();
        // The end cursor found no user entry after `m1`, and isn't kept.
        assert_eq!(points(&agent), [bare("one")]);
        assert!(agent.s.anchors.cursors.is_empty());
        agent.turn("two");
        let out = agent.feed(&cursor_line("c2", fork_rewind(), after_message("m1")));
        assert_eq!(shape(&out.events), ["pointed"]);
        assert_eq!(points(&agent), [bare("one"), pointed("two", "c2", PointUse::ForkAndRewind)]);
    }

    #[test]
    fn a_cursor_is_placed_on_an_update_with_its_anchor_or_never() {
        let mut agent = after_one();
        agent.turn("two");
        // A first update without an anchor is ignored, and its later
        // updates find nothing to change.
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c9", "capabilities": fork_rewind()})));
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c9", "capabilities": {"fork": {}}})));
        assert_eq!(points(&agent), [bare("one"), bare("two")]);
        assert!(!agent.s.anchors.cursors.contains_key("c9"));
        // An anchor naming nothing held is ignored too.
        agent.feed(&cursor_line("c10", fork_rewind(), after_message("nope")));
        assert_eq!(points(&agent), [bare("one"), bare("two")]);
        assert!(agent.s.anchors.cursors.is_empty());
    }

    #[test]
    fn unidentified_entries_dont_count_as_between_but_identified_ones_do() {
        let mut agent = after_one();
        // A notice (a line that isn't ACP's, said when the next comes) and
        // a chunk without an id (Claude's "Remote Control connected")
        // between `m1` and the prompt.
        agent.feed("not json");
        agent.feed(&said("Remote Control connected"));
        assert_eq!(agent.notices().len(), 1);
        agent.turn("two");
        agent.feed(&cursor_line("c2", fork_rewind(), after_message("m1")));
        assert_eq!(points(&agent).last(), Some(&pointed("two", "c2", PointUse::ForkAndRewind)));
        // A thought with an id between is identified: a cursor after `m1`
        // can't be placed past it.
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.feed(&said_as("One", "m1"));
        agent.feed(&update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "hm"}, "messageId": "t1"})));
        agent.end(id, "end_turn");
        agent.turn("two");
        agent.feed(&cursor_line("c2", fork_rewind(), after_message("m1")));
        assert_eq!(points(&agent), [bare("one"), bare("two")]);
        // So is a tool call, and a cursor after it lands.
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.feed(&said_as("One", "m1"));
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "k1", "title": "ls"})));
        agent.end(id, "end_turn");
        agent.turn("two");
        agent.feed(&cursor_line("c2", fork_rewind(), after_message("m1")));
        assert_eq!(points(&agent), [bare("one"), bare("two")]);
        agent.feed(&cursor_line(
            "c3",
            fork_rewind(),
            json!({"type": "tool_call", "toolCallId": "k1", "position": "after"}),
        ));
        assert_eq!(points(&agent), [bare("one"), pointed("two", "c3", PointUse::ForkAndRewind)]);
    }

    #[test]
    fn a_cursor_after_a_compaction_lands_on_the_next_prompt() {
        let mut agent = after_one();
        let id = agent.turn("/compact");
        agent.feed(&update(json!({"sessionUpdate": "compaction_update", "compactionId": "k1", "status": "completed"})));
        agent.end(id, "end_turn");
        agent.turn("three");
        agent.feed(&cursor_line(
            "c3",
            fork_rewind(),
            json!({"type": "compaction", "compactionId": "k1", "position": "after"}),
        ));
        assert_eq!(points(&agent).last(), Some(&pointed("three", "c3", PointUse::ForkAndRewind)));
    }

    #[test]
    fn a_replayed_cursor_before_its_user_message_lands_on_it() {
        let mut agent = Agent::ready();
        agent.feed(&user_as("one", "u1"));
        agent.feed(&said_as("One", "m1"));
        agent.feed(&user_as("two", "u2"));
        agent.feed(&cursor_line(
            "before:u2",
            json!({"fork": {}}),
            json!({"type": "user_message", "messageId": "u2", "position": "before"}),
        ));
        // Before an agent message is no point.
        agent.feed(&cursor_line(
            "c9",
            fork_rewind(),
            json!({"type": "agent_message", "messageId": "m1", "position": "before"}),
        ));
        // An unknown id neither.
        agent.feed(&cursor_line(
            "c10",
            fork_rewind(),
            json!({"type": "user_message", "messageId": "nope", "position": "before"}),
        ));
        assert_eq!(points(&agent), [bare("one"), pointed("two", "before:u2", PointUse::Fork)]);
    }

    #[test]
    fn a_later_update_changes_the_uses_and_a_newer_cursor_replaces_the_point() {
        let mut agent = after_one();
        agent.turn("two");
        agent.feed(&cursor_line("c2", fork_rewind(), after_message("m1")));
        // Left out keeps it.
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c2"})));
        assert_eq!(points(&agent)[1], pointed("two", "c2", PointUse::ForkAndRewind));
        // An object replaces the uses.
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c2", "capabilities": {"fork": {}}})));
        assert_eq!(points(&agent)[1], pointed("two", "c2", PointUse::Fork));
        // `null` clears it, and one allowing nothing too.
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c2", "capabilities": null})));
        assert_eq!(points(&agent)[1], bare("two"));
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c2", "capabilities": {"rewind": {}}})));
        assert_eq!(points(&agent)[1], pointed("two", "c2", PointUse::Rewind));
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c2", "capabilities": {}})));
        assert_eq!(points(&agent)[1], bare("two"));
        // A newer cursor placed on the same entry replaces it, and the
        // older one's updates no longer reach it.
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c2", "capabilities": fork_rewind()})));
        agent.feed(&cursor_line("c3", json!({"fork": {}}), after_message("m1")));
        assert_eq!(points(&agent)[1], pointed("two", "c3", PointUse::Fork));
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c2", "capabilities": null})));
        assert_eq!(points(&agent)[1], pointed("two", "c3", PointUse::Fork));
    }

    #[test]
    fn each_message_id_maps_to_its_own_entry_and_an_id_keeps_its_first() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.feed(&said_as("O", "m1"));
        agent.feed(&said_as("ne", "m1"));
        // Another id is another message (`agents-messaged-line-from-call`,
        // decision 5), also with nothing between them.
        agent.feed(&said_as("Two", "m2"));
        agent.feed(&tool_call("t1", "Read", "completed"));
        agent.feed(&said_as(" and on", "m2"));
        // One that says nothing names no entry, least of all another's.
        agent.feed(&said_as("", "m3"));
        agent.end(id, "end_turn");
        let entry = |id: &str| agent.entries()[agent.s.anchors.messages[id].0 as usize - 1].clone();
        assert_eq!((entry("m1"), entry("m2")), (Entry::agent("One"), Entry::agent("Two")));
        assert!(!agent.s.anchors.messages.contains_key("m3"));
        agent.turn("two");
        agent.feed(&cursor_line("c2", fork_rewind(), after_message("m2")));
        assert_eq!(points(&agent)[1], bare("two"), "a tool call and more text follow it");
    }

    #[test]
    fn the_maps_hold_one_id_per_entry() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        for n in 0..(SPARE_ANCHORS * 2) {
            agent.feed(&said_as("x", &format!("m{n}")));
            agent.feed(&said_as("", &format!("empty{n}")));
        }
        agent.end(id, "end_turn");
        assert_eq!(agent.s.anchors.messages.len(), SPARE_ANCHORS * 2);
        assert!(agent.s.anchors.messages.len() < super::bound(agent.s.transcript()));
    }

    #[test]
    fn the_maps_hold_at_most_their_byte_limit_together() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        let long = |n: usize| format!("{n}{}", "m".repeat(crate::acp::limits::MAX_CURSOR_ID - 8));
        // Runs of their own (a thought between each), so each id names
        // another entry and only the byte limit stops them.
        let mut n = 0;
        while weight(&agent.s.anchors) + long(n).len() + ANCHOR_OVERHEAD <= ANCHORS_LIMIT {
            agent.feed(&said_as("x", &long(n)));
            agent.feed(&update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "t"}})));
            n += 1;
        }
        assert_eq!(agent.s.anchors.messages.len(), n);
        agent.feed(&said_as("x", &long(n)));
        assert_eq!(agent.s.anchors.messages.len(), n, "past the limit, not kept");
        assert!(weight(&agent.s.anchors) <= ANCHORS_LIMIT);
        agent.end(id, "end_turn");
    }

    #[test]
    fn trimming_rewinding_and_clearing_forget_the_ids() {
        let mut anchors = Anchors::default();
        for n in 1..=4 {
            anchors.messages.insert(format!("m{n}"), EntryId(n));
            anchors.cursors.insert(format!("c{n}"), EntryId(n));
        }
        let mut trimmed = anchors.clone();
        trimmed.forget_through(EntryId(2));
        assert_eq!(trimmed.messages.keys().collect::<Vec<_>>(), ["m3", "m4"]);
        assert_eq!(trimmed.cursors.keys().collect::<Vec<_>>(), ["c3", "c4"]);
        let mut cut = anchors.clone();
        cut.forget_from(EntryId(3));
        assert_eq!(cut.messages.keys().collect::<Vec<_>>(), ["m1", "m2"]);
        assert_eq!(cut.cursors.keys().collect::<Vec<_>>(), ["c1", "c2"]);
        anchors.clear();
        assert_eq!(anchors, Anchors::default());
    }

    #[test]
    fn place_reads_each_anchor_form() {
        let mut log = Transcript::new();
        let entries = [
            Entry::agent("m"),
            Entry::user("u"),
            Entry::Thought { text: "t".into() },
            Entry::user("v"),
        ];
        for (n, entry) in entries.into_iter().enumerate() {
            log.apply(&Event::Added { id: EntryId(n as u64 + 1), entry }).unwrap();
        }
        let mut anchors = Anchors::default();
        anchors.messages.insert("m".into(), EntryId(1));
        anchors.messages.insert("u".into(), EntryId(2));
        anchors.messages.insert("t".into(), EntryId(3));
        let place_at = |kind, id, position| place(&anchor(kind, id, position), &log, &anchors);
        assert_eq!(place_at(AnchorKind::AgentMessage, "m", Position::After), Some(EntryId(2)));
        assert_eq!(place_at(AnchorKind::UserMessage, "u", Position::Before), Some(EntryId(2)));
        // The kind named doesn't decide; the entry does.
        assert_eq!(place_at(AnchorKind::SessionMessage, "u", Position::Before), Some(EntryId(2)));
        assert_eq!(place_at(AnchorKind::AgentThought, "t", Position::After), Some(EntryId(4)));
        assert_eq!(place_at(AnchorKind::AgentThought, "t", Position::Before), None);
        // After the user message `u`, the identified thought lies between.
        assert_eq!(place_at(AnchorKind::UserMessage, "u", Position::After), None);
        assert_eq!(place_at(AnchorKind::ToolCall, "m", Position::After), None);
        assert_eq!(place_at(AnchorKind::Compaction, "m", Position::After), None);
        assert_eq!(place_at(AnchorKind::AgentMessage, "x", Position::After), None);
    }

    /// A muted replay's cursors are counted and not applied: the kept
    /// log's points stay as its live cursors made them.
    #[test]
    fn a_muted_replay_leaves_the_kept_points() {
        let mut agent = Agent::ready_offering(load_only());
        let id = agent.turn("one");
        agent.feed(&said_as("One", "m1"));
        agent.end(id, "end_turn");
        let id = agent.turn("two");
        agent.feed(&cursor_line("c2", fork_rewind(), after_message("m1")));
        agent.end(id, "end_turn");
        let before = points(&agent);
        assert_eq!(before[1], pointed("two", "c2", PointUse::ForkAndRewind));
        let kept = agent.s.anchors.clone();
        // The agent ends, and a restart loads the conversation into the
        // kept log, muted.
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        agent.feed(&user_as("one", "u1"));
        agent.feed(&said_as("One", "m1"));
        agent.feed(&user_as("two", "u2"));
        agent.feed(&cursor_line(
            "c2",
            fork_rewind(),
            json!({"type": "user_message", "messageId": "u2", "position": "before"}),
        ));
        assert_eq!(points(&agent), before);
        assert_eq!(agent.s.anchors, kept);
        assert!(matches!(agent.s.phase(), Phase::Loading { replay: Replay::Muted { updates: 4 }, .. }));
        assert_eq!(*agent.slot(), Slot::Empty);
    }
}
