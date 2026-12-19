//! Subagent conversations (OpenSpec change `agents-air-background-work`,
//! decisions 3 to 5): AIR's `subagent_spawned` announces a child session,
//! whose traffic then goes to a log of its own, a thread of the agent
//! session. The main transcript holds each child's record (`Event::Child`);
//! the reducer holds each child's log, keyed by the ACP child session id,
//! which never leaves the server. A child's session-level updates are the
//! root's to say, so they are ignored. A child is linked to the tool call
//! in its parent's log that launched it only by the parent tool use its
//! own tool calls name. Pure, as the rest of the reducer.

use std::collections::{BTreeMap, BTreeSet};

use brindle_transcript::{
    Child, ChildEnd, ChildLog, ChildState, EntryId, Event, NoticeLevel, NoticeWeight, StopReason, Thread,
    ThreadId, Transcript, TurnState, clean,
};

use crate::acp::forms::{SpawnForm, ToolDetail, Update};
use crate::acp::limits::{
    CHILD_ENTRY_LIMIT, CHILD_LOG_LIMIT, CHILD_LOG_TRIM_TO, MAX_CHILD_LOGS, MAX_CHILD_NAME, MAX_CHILD_TASK,
    MAX_CHILDREN, MAX_OTHER_NAME, MAX_SESSION_ID,
};

use super::text::{bound, cut_at};
use super::{Run, RunKind, Step, ToolBook};

/// A subagent's log (decision 3): its transcript, its chunk run and its
/// tool book, as the main log's are the session's transcript and its agent
/// process's run and book. (`Log` names a continue's kept or fresh log.)
#[derive(Debug, Clone, PartialEq)]
pub(in crate::acp) struct ThreadLog {
    pub(in crate::acp) transcript: Transcript,
    pub(in crate::acp) run: Option<Run>,
    pub(in crate::acp) book: ToolBook,
}

impl ThreadLog {
    /// A new subagent's empty log.
    pub(in crate::acp) fn new() -> Self {
        Self {
            transcript: Transcript::new(),
            run: None,
            book: ToolBook::default(),
        }
    }
}

/// One announced child session: its thread, its log while kept, and when
/// it ended, in the session's order of ends (the log of the child that
/// ended first is the one a new child's replaces, decision 4).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::acp) struct Announced {
    pub(in crate::acp) thread: ThreadId,
    pub(in crate::acp) log: Option<ThreadLog>,
    pub(in crate::acp) ended: Option<u64>,
}

/// The session's subagents as the reducer holds them: each announced child
/// session by its ACP id, and the next thread id, never reused within the
/// session (`types R3`).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::acp) struct Children {
    pub(in crate::acp) sessions: BTreeMap<String, Announced>,
    pub(in crate::acp) next: ThreadId,
    /// The child sessions a muted replay announced: their traffic is
    /// counted with the rest of the replay, never kept (decision 14). At
    /// most [`MAX_CHILDREN`]; memory only, as a replay doesn't outlive the
    /// agent process.
    pub(in crate::acp) muted: BTreeSet<String>,
    /// The next end's place in the order of ends.
    pub(in crate::acp) ends: u64,
    /// Whether the main log said a subagent past [`MAX_CHILDREN`] wasn't
    /// kept: said once a session, checkpointed with the rest.
    pub(in crate::acp) full_said: bool,
}

impl Default for Children {
    fn default() -> Self {
        Self {
            sessions: BTreeMap::new(),
            next: ThreadId::FIRST,
            muted: BTreeSet::new(),
            ends: 0,
            full_said: false,
        }
    }
}

/// `BASE` of `BASE:generation:N` (`agents-subagent-spawn-line`, decision
/// 3a), `N` a positive decimal integer with no sign or leading zero and
/// `BASE` not empty; `None` for any other id. It splits at the last
/// `:generation:` and reads nothing else as a generation.
pub(super) fn generation_base(id: &str) -> Option<&str> {
    const MARK: &str = ":generation:";
    let (base, number) = id.rsplit_once(MARK)?;
    let positive = number.bytes().all(|byte| byte.is_ascii_digit()) && !number.starts_with('0');
    (!base.is_empty() && !number.is_empty() && positive).then_some(base)
}

impl Children {
    /// The thread of child session `session`, when announced: the exact
    /// id's, else, for a generation id (`BASE:generation:N`), the held base
    /// session's, since a generation is the base's own continuation
    /// (decision 3a). Nothing is ever inserted for a generation id.
    pub(in crate::acp) fn thread(&self, session: &str) -> Option<ThreadId> {
        let held = |id: &str| self.sessions.get(id).map(|announced| announced.thread);
        held(session).or_else(|| generation_base(session).and_then(held))
    }

    /// Whether `session`, or the base of a generation id, is a child
    /// session a muted replay announced.
    pub(in crate::acp) fn is_muted(&self, session: &str) -> bool {
        self.muted.contains(session) || generation_base(session).is_some_and(|base| self.muted.contains(base))
    }

    /// The kept log of `thread`.
    pub(in crate::acp) fn log(&self, thread: ThreadId) -> Option<&ThreadLog> {
        self.sessions
            .values()
            .find(|announced| announced.thread == thread)
            .and_then(|announced| announced.log.as_ref())
    }

    /// The kept log of `thread`, to change.
    pub(in crate::acp) fn log_mut(&mut self, thread: ThreadId) -> Option<&mut ThreadLog> {
        self.sessions
            .values_mut()
            .find(|announced| announced.thread == thread)
            .and_then(|announced| announced.log.as_mut())
    }

    /// How many logs are kept.
    pub(in crate::acp) fn kept_logs(&self) -> usize {
        self.sessions.values().filter(|announced| announced.log.is_some()).count()
    }

    /// The child with a kept log that ended first, whose log a new child's
    /// replaces.
    pub(in crate::acp) fn first_ended(&self) -> Option<ThreadId> {
        self.sessions
            .values()
            .filter(|announced| announced.log.is_some())
            .filter_map(|announced| announced.ended.map(|ended| (ended, announced.thread)))
            .min()
            .map(|(_, thread)| thread)
    }

    /// The kept logs past `limit`, by thread.
    pub(in crate::acp) fn over(&self, limit: usize) -> Vec<ThreadId> {
        self.sessions
            .values()
            .filter(|announced| announced.log.as_ref().is_some_and(|log| log.transcript.encoded_len() > limit))
            .map(|announced| announced.thread)
            .collect()
    }

    fn announced_mut(&mut self, thread: ThreadId) -> Option<&mut Announced> {
        self.sessions.values_mut().find(|announced| announced.thread == thread)
    }

    /// Remembers a child session a muted replay announced, within
    /// [`MAX_CHILDREN`]; refused (false) for the conversation's own
    /// session `root`, or one already announced.
    pub(in crate::acp) fn mute(&mut self, session: String, root: Option<&str>) -> bool {
        if root == Some(session.as_str()) || self.thread(&session).is_some() {
            return false;
        }
        // A generation of a muted child is counted with it, not kept apart.
        if self.is_muted(&session) {
            return true;
        }
        if self.muted.len() < MAX_CHILDREN {
            self.muted.insert(session);
        }
        true
    }

    /// Forgets every child session, keeping the next thread id and the
    /// order of ends, so a thread id is never given again (`types R3`).
    fn forget(&mut self) {
        self.sessions.clear();
        self.muted.clear();
        self.full_said = false;
    }
}

/// A child's name or task as kept: cleaned and cut at `limit` bytes at a
/// character boundary (decision 4's bounds).
pub(super) fn child_field(text: &str, limit: usize) -> String {
    cut_at(clean(text), limit).0
}

/// A child's end as kept: an unknown one's name cleaned and cut at
/// [`MAX_OTHER_NAME`].
pub(super) fn bounded_end(end: ChildEnd) -> ChildEnd {
    match end {
        ChildEnd::Other { name } => ChildEnd::Other {
            name: child_field(&name, MAX_OTHER_NAME),
        },
        end @ (ChildEnd::Completed | ChildEnd::Failed | ChildEnd::Cancelled | ChildEnd::Disconnected) => end,
    }
}

/// The turn a child's log ends at (decision 5): a completed or cancelled
/// child's own end, a failed one's failure, saying why.
pub(super) fn ended_turn(end: &ChildEnd) -> TurnState {
    match end {
        ChildEnd::Completed => TurnState::Ended {
            stop: StopReason::EndTurn,
        },
        ChildEnd::Cancelled => TurnState::Ended {
            stop: StopReason::Cancelled,
        },
        ChildEnd::Failed => TurnState::Failed {
            message: "the subagent failed".to_owned(),
        },
        ChildEnd::Disconnected => TurnState::Failed {
            message: "the agent stopped reporting this subagent".to_owned(),
        },
        ChildEnd::Other { name } => TurnState::Failed {
            message: format!("the subagent ended: {name}"),
        },
    }
}

/// The child session id kept: not empty, within [`MAX_SESSION_ID`], and no
/// control character, as a conversation's (decision 4); another announces
/// nothing.
pub(super) fn usable_session(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_SESSION_ID && !id.chars().any(char::is_control)
}

impl Step<'_> {
    /// The thread an update or request from ACP session `session` goes to:
    /// a child's when it is an announced child session.
    pub(super) fn child_of(&self, session: &str) -> Option<ThreadId> {
        self.s.children.thread(session)
    }

    /// `subagent_spawned`, sent on `from`'s session (decisions 3 and 4): a
    /// new child gets a record, `Running`, a log, and its prompt as the
    /// log's first, relayed entry when sent; one already announced (a
    /// repeat, or a resumed generation `BASE:generation:N` of a held base,
    /// `agents-subagent-spawn-line` decision 3a) keeps its first name,
    /// takes the new task and runs again (decision 3b); a generation of a
    /// base that isn't held keeps nothing.
    pub(super) fn subagent_spawned(&mut self, from: Thread, form: SpawnForm) {
        if !usable_session(&form.child) {
            return;
        }
        // The conversation's own session, or one a muted replay announced
        // (or a generation of one), is never a subagent: its updates would
        // leave the log.
        if self.conversation_id() == Some(form.child.as_str()) || self.s.children.is_muted(&form.child) {
            return self.unreadable(crate::acp::forms::BackgroundKind::SubagentSpawned);
        }
        let name = child_field(&form.name, MAX_CHILD_NAME);
        let task = child_field(&form.task, MAX_CHILD_TASK);
        if let Some(thread) = self.child_of(&form.child) {
            let Some(held) = self.s.transcript.child(thread) else {
                return;
            };
            let child = Child {
                task,
                state: ChildState::Running,
                ..held.clone()
            };
            self.set_child(child);
            if let Some(announced) = self.s.children.announced_mut(thread) {
                announced.ended = None;
            }
            self.child_turn(thread, TurnState::Working);
            return;
        }
        // A generation is its base's continuation: with no base held it is
        // an unannounced session, never a child of its own.
        if generation_base(&form.child).is_some() {
            return;
        }
        if self.s.children.sessions.len() >= MAX_CHILDREN {
            if !self.s.children.full_said {
                self.s.children.full_said = true;
                self.notice(
                    NoticeLevel::Warning, NoticeWeight::Normal,
                    format!("the agent started more than {MAX_CHILDREN} subagents; the later ones aren't kept"),
                );
            }
            return;
        }
        let keep = self.room_for_a_log();
        let thread = self.s.children.next;
        self.s.children.next = thread.next();
        self.s.children.sessions.insert(
            form.child,
            Announced {
                thread,
                log: keep.then(ThreadLog::new),
                ended: None,
            },
        );
        self.set_child(Child {
            thread,
            parent: from.child(),
            name,
            task,
            call: None,
            state: ChildState::Running,
            log: if keep { ChildLog::Kept } else { ChildLog::Dropped },
        });
        if !keep {
            return;
        }
        let child = Thread::Child(thread);
        if let Some(prompt) = form.prompt {
            let (prompt, _) = cut_at(clean(&prompt), CHILD_ENTRY_LIMIT);
            if !prompt.is_empty() {
                self.new_text_entry_with(child, RunKind::Relayed, None, &prompt, Vec::new());
                self.set_run(child, None);
            }
        }
        self.child_turn(thread, TurnState::Working);
    }

    /// `subagent_state_update` for child session `session` (decision 4):
    /// its record ends with the state read; one for a session never
    /// announced is dropped.
    pub(super) fn subagent_state(&mut self, session: &str, end: ChildEnd) {
        let Some(thread) = self.child_of(session) else {
            return;
        };
        self.end_child(thread, bounded_end(end));
    }

    /// Ends child `thread` with `end`: its record, and its log's turn.
    pub(super) fn end_child(&mut self, thread: ThreadId, end: ChildEnd) {
        let Some(held) = self.s.transcript.child(thread) else {
            return;
        };
        let turn = ended_turn(&end);
        let child = Child {
            state: ChildState::Ended { end },
            ..held.clone()
        };
        self.set_child(child);
        let order = self.s.children.ends;
        if let Some(announced) = self.s.children.announced_mut(thread)
            && announced.ended.is_none()
        {
            announced.ended = Some(order);
            self.s.children.ends = order.saturating_add(1);
        }
        self.child_turn(thread, turn);
    }

    /// A muted replay's `subagent_spawned` for `session` (decision 14):
    /// remembered so its traffic is counted, unless it is the
    /// conversation's own session or an announced child's, which is
    /// refused as an update that doesn't read.
    pub(super) fn mute_child(&mut self, session: String) {
        if !usable_session(&session) {
            return;
        }
        let root = self.conversation_id().map(str::to_owned);
        if !self.s.children.mute(session, root.as_deref()) {
            self.unreadable(crate::acp::forms::BackgroundKind::SubagentSpawned);
        }
    }

    /// Answers every permission request waiting in a subagent's log
    /// cancelled, recording it there, and sends the answers when `send`
    /// (a cancel, or a process left running); a blocked subagent runs
    /// again (decision 8).
    pub(super) fn cancel_children_waiting(&mut self, send: bool) {
        let cancelled = self.s.rpc.cancel_children();
        let mut threads = BTreeSet::new();
        for (thread, entry, answer) in cancelled {
            if send {
                self.out.stdin.extend(answer);
            }
            self.emit_in(
                Thread::Child(thread),
                Event::Answered {
                    id: entry,
                    outcome: brindle_transcript::PermissionOutcome::Cancelled,
                },
            );
            threads.insert(thread);
        }
        for thread in threads {
            self.child_unblock(thread);
        }
    }

    /// The agent stopped (decision 4): a subagent still running ends
    /// `Disconnected`, the draft's own value for lost observation, and a
    /// background task still running is `Lost` (decision 7).
    pub(super) fn disconnect_children(&mut self) {
        let running: Vec<ThreadId> = self
            .s
            .transcript
            .children()
            .iter()
            .filter(|child| !matches!(child.state, ChildState::Ended { .. }))
            .map(|child| child.thread)
            .collect();
        for thread in running {
            self.end_child(thread, ChildEnd::Disconnected);
        }
        self.lose_tasks();
    }

    /// The conversation changed (a clear, a new or other session, a
    /// rewind): its subagents are done with. A running one ends
    /// `Disconnected`, every log is dropped (a request waiting in one
    /// answered cancelled), and the child sessions are forgotten, so the
    /// agent's ids name nothing any more; the thread ids go on.
    pub(super) fn forget_children(&mut self) {
        let threads: Vec<ThreadId> = self.s.children.sessions.values().map(|announced| announced.thread).collect();
        for thread in threads {
            self.drop_log(thread);
            let running = self
                .s
                .transcript
                .child(thread)
                .is_some_and(|child| !matches!(child.state, ChildState::Ended { .. }));
            if running {
                self.end_child(thread, ChildEnd::Disconnected);
            }
        }
        self.s.children.forget();
    }

    /// Whether a new child may keep a log (decision 4): there is room
    /// under [`MAX_CHILD_LOGS`], or the log of the child that ended first
    /// is dropped for it; not when every kept log's child still runs.
    fn room_for_a_log(&mut self) -> bool {
        if self.s.children.kept_logs() < MAX_CHILD_LOGS {
            return true;
        }
        let Some(first) = self.s.children.first_ended() else {
            return false;
        };
        self.drop_log(first);
        true
    }

    /// Drops child `thread`'s log (decision 4): its record says `Dropped`,
    /// and a request still waiting in it is answered cancelled, nothing
    /// being left to show it; its later traffic is dropped.
    pub(super) fn drop_log(&mut self, thread: ThreadId) {
        let Some(announced) = self.s.children.announced_mut(thread) else {
            return;
        };
        announced.log = None;
        let waiting: Vec<EntryId> = self.s.rpc.child_waiting(thread).collect();
        for entry in waiting {
            if let Some(answer) = self.s.rpc.answer_child_permission(thread, entry, None) {
                self.out.stdin.extend(answer);
            }
        }
        let Some(held) = self.s.transcript.child(thread) else {
            return;
        };
        let state = match &held.state {
            ChildState::Blocked => ChildState::Running,
            state @ (ChildState::Running | ChildState::Ended { .. }) => state.clone(),
        };
        let child = Child {
            state,
            log: ChildLog::Dropped,
            ..held.clone()
        };
        self.set_child(child);
    }

    /// Keeps every subagent's log within [`CHILD_LOG_LIMIT`] (decision 4),
    /// after each step as the main log's trim: one past it drops its oldest
    /// entries down to [`CHILD_LOG_TRIM_TO`], and what pointed at them (its
    /// tool ids, its chunk run, and a request still waiting, answered
    /// cancelled); one whose newest entry alone passes the mark is dropped.
    pub(super) fn trim_children(&mut self) {
        for thread in self.s.children.over(CHILD_LOG_LIMIT) {
            self.trim_child(thread);
        }
    }

    fn trim_child(&mut self, thread: ThreadId) {
        let Some(log) = self.s.children.log_mut(thread) else {
            return;
        };
        let trimmed = log.transcript.trim_to(CHILD_LOG_TRIM_TO);
        let still_over = log.transcript.encoded_len() > CHILD_LOG_TRIM_TO;
        if let Some(Event::Trimmed { through, .. }) = &trimmed {
            let through = *through;
            log.book.forget_through(through);
            if log.run.is_some_and(|run| run.entry <= through) {
                log.run = None;
            }
            let dropped: Vec<EntryId> = self
                .s
                .rpc
                .child_waiting(thread)
                .filter(|entry| *entry <= through)
                .collect();
            for entry in &dropped {
                if let Some(answer) = self.s.rpc.answer_child_permission(thread, *entry, None) {
                    self.out.stdin.extend(answer);
                }
            }
            if let Some(event) = trimmed {
                self.out.threads.push((thread, event));
            }
            if still_over {
                return self.drop_log(thread);
            }
            if !dropped.is_empty() {
                self.notice_in(
                    Thread::Child(thread),
                    NoticeLevel::Warning, NoticeWeight::Normal,
                    format!(
                        "{} waiting permission request(s) left the log and were answered cancelled",
                        dropped.len()
                    ),
                );
                self.child_unblock(thread);
            }
        } else if still_over {
            self.drop_log(thread);
        }
    }

    /// Sets child `thread`'s record to `child`, emitting it only when it
    /// differs from the one held.
    pub(super) fn set_child(&mut self, child: Child) {
        if self.s.transcript.child(child.thread) == Some(&child) {
            return;
        }
        self.emit(Event::Child { child });
    }

    /// Child `thread`'s log's turn takes `state`, when it differs.
    pub(super) fn child_turn(&mut self, thread: ThreadId, state: TurnState) {
        let child = Thread::Child(thread);
        let same = self.log(child).is_some_and(|log| *log.transcript.turn() == state);
        if !same {
            self.emit_in(child, Event::Turn { state });
        }
    }

    /// An update from announced child session `thread` (decision 3): its
    /// chunks, tool calls and compactions go to its log, and a subagent it
    /// announces is its child; its session-level updates (options,
    /// commands, usage, session info, suggestions, cursors) are the root's
    /// to say, and ignored.
    pub(super) fn child_update(&mut self, thread: ThreadId, update: Update) {
        let child = Thread::Child(thread);
        match update {
            // The person never writes to a subagent: its user-side text is
            // what its parent sent it, live or replayed (B7).
            Update::UserChunk { content, .. } => self.chunk(child, RunKind::Relayed, None, content),
            Update::AgentChunk { content, phase, .. } => self.chunk(child, RunKind::Agent, phase, content),
            Update::ThoughtChunk { content, .. } => self.chunk(child, RunKind::Thought, None, content),
            Update::ToolCall(call) => {
                self.link(thread, &call.detail);
                self.tool_call(child, call);
            }
            Update::ToolChanged(change) => {
                self.link(thread, &change.detail);
                self.tool_change(child, change);
            }
            Update::Compaction(form) => self.compaction(child, form),
            Update::CompactionChunk { compaction, content } => self.compaction_chunk(child, &compaction, content),
            Update::SubagentSpawned(form) => self.subagent_spawned(child, form),
            Update::SubagentState { child: session, end } => self.subagent_state(&session, end),
            Update::Unreadable { kind } => self.unreadable(kind),
            Update::Plan(change) => self.child_plan(thread, change),
            // A subagent's tasks are the session's, naming its thread
            // (decision 7).
            Update::TaskSpawned(form) => self.task_spawned(child, form),
            Update::TaskProgress(form) => self.task_progress(form),
            Update::TaskState { id, state, summary } => self.task_state(&id, state, summary),
            Update::SessionInfo(_)
            | Update::Usage(_)
            | Update::Commands { .. }
            | Update::Options(_)
            | Update::Current { .. }
            | Update::Cursor(_)
            | Update::Suggested { .. }
            | Update::Ignored { .. } => {}
        }
    }

    /// Links child `thread` to the call in its parent's log that launched
    /// it (decision 4): the first of its tool calls naming, as its parent
    /// tool use, a call the parent's log holds. Never guessed from order.
    fn link(&mut self, thread: ThreadId, detail: &ToolDetail) {
        let Some(parent) = detail.parent.as_deref() else {
            return;
        };
        let Some(held) = self.s.transcript.child(thread) else {
            return;
        };
        if held.call.is_some() {
            return;
        }
        let Some(call) = self.tool(Thread::of(held.parent), &bound(clean(parent))) else {
            return;
        };
        let child = Child {
            call: Some(call),
            ..held.clone()
        };
        self.set_child(child);
    }

    /// Child `thread` waits on a person (decision 4): `Blocked` is the
    /// server's, never the agent's. The main turn isn't blocked by it.
    pub(super) fn child_blocked(&mut self, thread: ThreadId) {
        if let Some(held) = self.s.transcript.child(thread)
            && held.state == ChildState::Running
        {
            let child = Child {
                state: ChildState::Blocked,
                ..held.clone()
            };
            self.set_child(child);
            self.child_turn(thread, TurnState::Blocked);
        }
    }

    /// With nothing of child `thread`'s left waiting on a person, a blocked
    /// child runs again.
    pub(super) fn child_unblock(&mut self, thread: ThreadId) {
        if self.s.rpc.child_waiting(thread).next().is_some() {
            return;
        }
        if let Some(held) = self.s.transcript.child(thread)
            && held.state == ChildState::Blocked
        {
            let child = Child {
                state: ChildState::Running,
                ..held.clone()
            };
            self.set_child(child);
            self.child_turn(thread, TurnState::Working);
        }
    }

    /// A background-work update that doesn't read: said once a session per
    /// kind (decision 14), never a failure.
    pub(super) fn unreadable(&mut self, kind: crate::acp::forms::BackgroundKind) {
        if self.s.unread_background.insert(kind) {
            self.notice(NoticeLevel::Warning, NoticeWeight::Normal, super::unread_background(kind));
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, Value, json};

    use brindle_transcript::{Entry, PlanBody};

    use super::super::harness::*;
    use super::super::*;
    use super::*;
    use crate::acp::limits::MAX_CHILD_OPEN_OUTPUTS;

    #[test]
    fn a_childs_fields_are_cleaned_and_cut_at_their_bounds() {
        assert_eq!(child_field("Ex\u{7}plore", MAX_CHILD_NAME), "Ex\u{fffd}plore");
        let long = "é".repeat(MAX_CHILD_NAME);
        let cut = child_field(&long, MAX_CHILD_NAME);
        assert!(cut.len() <= MAX_CHILD_NAME && cut.len() > MAX_CHILD_NAME - 2, "{}", cut.len());
        assert_eq!(
            bounded_end(ChildEnd::Other { name: "x".repeat(100) }),
            ChildEnd::Other { name: "x".repeat(MAX_OTHER_NAME) }
        );
        assert_eq!(bounded_end(ChildEnd::Cancelled), ChildEnd::Cancelled);
    }

    #[test]
    fn a_childs_end_ends_its_logs_turn_as_decision_5_says() {
        assert_eq!(ended_turn(&ChildEnd::Completed), TurnState::Ended { stop: StopReason::EndTurn });
        assert_eq!(ended_turn(&ChildEnd::Cancelled), TurnState::Ended { stop: StopReason::Cancelled });
        assert_eq!(ended_turn(&ChildEnd::Failed), TurnState::Failed { message: "the subagent failed".into() });
        assert_eq!(
            ended_turn(&ChildEnd::Disconnected),
            TurnState::Failed { message: "the agent stopped reporting this subagent".into() }
        );
        assert_eq!(
            ended_turn(&ChildEnd::Other { name: "paused".into() }),
            TurnState::Failed { message: "the subagent ended: paused".into() }
        );
    }

    #[test]
    fn a_child_session_id_is_kept_only_when_it_can_be() {
        assert!(usable_session("s1:replay-subagent:toolu_1"));
        assert!(!usable_session(""));
        assert!(!usable_session("a\u{0}b"));
        assert!(!usable_session(&"x".repeat(MAX_SESSION_ID + 1)));
    }

    // --- the reducer ------------------------------------------------------

    /// A line of ACP session `session`'s update.
    fn on(session: &str, update: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})
            .to_string()
    }

    fn spawned(child: &str, name: &str, prompt: Option<&str>) -> Value {
        let mut update = json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": child,
            "name": name, "task": format!("{name}'s task"), "capabilities": {}});
        if let Some(prompt) = prompt {
            update["prompt"] = json!(prompt);
        }
        update
    }

    fn state(child: &str, state: &str) -> Value {
        json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": child, "state": state})
    }

    fn text(text: &str) -> Value {
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})
    }

    fn child_call(call: &str, parent: Option<&str>) -> Value {
        let mut update = json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Read",
            "kind": "read", "status": "in_progress"});
        if let Some(parent) = parent {
            update["_meta"] = json!({"claudeCode": {"parentToolUseId": parent}});
        }
        update
    }

    fn child_log(agent: &Agent, thread: u32) -> &Transcript {
        &agent.s.children.log(ThreadId(thread)).expect("a kept log").transcript
    }

    /// Which routed lines are a member's (OpenSpec change
    /// `agents-shared-process`, decision 4): answers under its slot, its
    /// conversation's messages, an announced subagent's, a muted replay's,
    /// and cancels of a request waiting on a person here.
    #[test]
    fn a_session_owns_its_slot_its_conversation_its_subagents_and_its_waiting_requests() {
        use crate::acp::envelope::Id;
        use crate::acp::share::{RouteKey, Slot};
        let slot = |n| Slot::new(n).unwrap_or(Slot::CONNECTION);
        let mut agent = Agent::ready();
        assert!(!agent.s.owns(&RouteKey::Response(slot(1))), "no slot before it joins");
        agent.s.join(slot(1));
        assert_eq!(agent.s.slot(), Some(slot(1)));
        assert!(agent.s.owns(&RouteKey::Response(slot(1))));
        assert!(!agent.s.owns(&RouteKey::Response(slot(2))));
        assert!(agent.s.owns(&RouteKey::Session("s1".into())));
        assert!(!agent.s.owns(&RouteKey::Session("s2".into())));
        agent.turn("look around");
        agent.feed(&on("s1", spawned("c1", "Explore", None)));
        assert!(agent.s.owns(&RouteKey::Session("c1".into())), "an announced subagent's");
        agent.s.children.muted.insert("m1".into());
        assert!(agent.s.owns(&RouteKey::Session("m1".into())), "a muted replay's subagent's");
        assert!(!agent.s.owns(&RouteKey::Cancel(Id::number(9))));
        agent.feed(&json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission",
            "params": {"sessionId": "s1", "toolCall": {"toolCallId": "t1"},
                "options": [{"optionId": "a", "name": "Allow", "kind": "allow_once"}]}}).to_string());
        assert!(agent.s.owns(&RouteKey::Cancel(Id::number(9))), "a request waiting on a person here");
        assert!(agent.s.owns(&RouteKey::Everyone));
        assert!(!agent.s.owns(&RouteKey::Nobody));
    }

    #[test]
    fn a_childs_text_goes_to_its_log_and_not_the_main_one() {
        let mut agent = Agent::ready();
        agent.turn("look around");
        agent.feed(&on("s1", spawned("c1", "Explore", Some("List the files."))));
        let out = agent.feed(&on("c1", text("Found three.")));
        assert!(out.events.is_empty(), "{:?}", out.events);
        assert_eq!(out.threads.len(), 1);
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record").clone();
        assert_eq!(
            child,
            Child {
                thread: ThreadId(1),
                parent: None,
                name: "Explore".into(),
                task: "Explore's task".into(),
                call: None,
                state: ChildState::Running,
                log: ChildLog::Kept,
            }
        );
        let entries: Vec<Entry> = child_log(&agent, 1).entries().map(|(_, e)| e.clone()).collect();
        assert_eq!(
            entries,
            [Entry::Relayed { text: "List the files.".into() }, Entry::agent("Found three.".to_owned())]
        );
        assert_eq!(*child_log(&agent, 1).turn(), TurnState::Working);
        assert!(agent.entries().iter().all(|e| !matches!(e, Entry::Agent { .. })));
    }

    #[test]
    fn a_child_with_no_prompt_opens_with_no_entry_and_ends_with_its_state() {
        let mut agent = Agent::ready();
        agent.turn("delegate");
        agent.feed(&on("s1", spawned("c1", "List files", None)));
        assert_eq!(child_log(&agent, 1).entries().count(), 0);
        agent.feed(&on("s1", state("c1", "completed")));
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(child.state, ChildState::Ended { end: ChildEnd::Completed });
        assert_eq!(*child_log(&agent, 1).turn(), TurnState::Ended { stop: StopReason::EndTurn });
        // A state for a session never announced is dropped.
        let out = agent.feed(&on("s1", state("nope", "failed")));
        assert!(out.events.is_empty() && out.threads.is_empty());
    }

    #[test]
    fn a_childs_session_level_updates_are_ignored() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Explore", None)));
        let options = json!({"sessionUpdate": "config_option_update", "configOptions": []});
        let title = json!({"sessionUpdate": "session_info_update", "title": "Child title"});
        for update in [options, title] {
            let out = agent.feed(&on("c1", update));
            assert!(out.events.is_empty() && out.threads.is_empty(), "{out:?}");
        }
    }

    #[test]
    fn a_child_is_linked_to_the_call_its_tool_calls_name_and_never_by_order() {
        let mut agent = Agent::ready();
        agent.turn("skill");
        agent.feed(&tool_call("call_a", "Skill", "in_progress"));
        agent.feed(&tool_call("call_b", "Skill", "in_progress"));
        agent.feed(&on("s1", spawned("c1", "tally", None)));
        // A call the log doesn't hold links nothing.
        agent.feed(&on("c1", child_call("t1", Some("toolu_9"))));
        assert_eq!(agent.s.transcript.child(ThreadId(1)).and_then(|c| c.call), None);
        agent.feed(&on("c1", child_call("t2", Some("call_b"))));
        let linked = agent.s.transcript.child(ThreadId(1)).and_then(|c| c.call);
        assert_eq!(linked, agent.s.process.book.tools.get("call_b").copied());
        // Linked once: a later call naming another keeps it.
        agent.feed(&on("c1", child_call("t3", Some("call_a"))));
        assert_eq!(agent.s.transcript.child(ThreadId(1)).and_then(|c| c.call), linked);
        // The child's own calls are in its log, not the main one.
        assert_eq!(child_log(&agent, 1).entries().count(), 3);
        assert!(!agent.s.process.book.tools.contains_key("t2"));
    }

    #[test]
    fn a_child_announced_by_a_child_is_its_child() {
        let mut agent = Agent::ready();
        agent.turn("nest");
        agent.feed(&on("s1", spawned("c1", "Outer", None)));
        agent.feed(&on("c1", spawned("c2", "Inner", None)));
        let inner = agent.s.transcript.child(ThreadId(2)).expect("a record");
        assert_eq!(inner.parent, Some(ThreadId(1)));
    }

    #[test]
    fn a_spawn_again_runs_the_child_again_with_its_first_name_and_the_new_task() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Explore", None)));
        agent.feed(&on("s1", state("c1", "completed")));
        agent.feed(&on("s1", spawned("c1", "Explore again", None)));
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(
            (child.name.as_str(), child.task.as_str(), &child.state),
            ("Explore", "Explore again's task", &ChildState::Running)
        );
        assert_eq!(*child_log(&agent, 1).turn(), TurnState::Working);
        assert_eq!(agent.s.transcript.children().len(), 1, "the same thread");
    }

    /// `agents-subagent-spawn-line` decision 3a: `BASE` of `BASE:generation:N`,
    /// and nothing else.
    #[test]
    fn generation_base_reads_only_the_adapters_shape() {
        assert_eq!(generation_base("a1:generation:2"), Some("a1"));
        assert_eq!(generation_base("a:b:generation:10"), Some("a:b"));
        assert_eq!(generation_base("a1:generation:2:generation:3"), Some("a1:generation:2"));
        for id in [
            "a1",
            "a1:generation:",
            "a1:generation:0",
            "a1:generation:02",
            "a1:generation:+2",
            "a1:generation:2x",
            "a1:Generation:2",
            ":generation:2",
            "",
        ] {
            assert_eq!(generation_base(id), None, "{id:?}");
        }
    }

    #[test]
    fn a_generation_spawn_of_a_held_child_resumes_it_and_costs_nothing() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", Some("List the files."))));
        agent.feed(&on("c1", text("Found three.")));
        agent.feed(&on("s1", state("c1", "completed")));
        let before = child_log(&agent, 1).entries().count();
        agent.feed(&on("s1", spawned("c1:generation:2", "List files in directory", Some("How many?"))));
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(
            (child.name.as_str(), child.task.as_str(), &child.state, child.log),
            ("lister", "List files in directory's task", &ChildState::Running, ChildLog::Kept)
        );
        assert_eq!(*child_log(&agent, 1).turn(), TurnState::Working);
        assert_eq!(agent.s.transcript.children().len(), 1, "no second record");
        assert!(agent.s.transcript.child(ThreadId(2)).is_none());
        assert_eq!(agent.s.children.sessions.len(), 1, "no session for the generation id");
        assert_eq!(agent.s.children.next, ThreadId(2), "no thread spent");
        assert_eq!(child_log(&agent, 1).entries().count(), before, "its prompt isn't relayed again");
        assert!(agent.notices().is_empty());
    }

    #[test]
    fn a_generation_spawn_of_a_held_child_takes_no_max_children_place() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 0..MAX_CHILDREN {
            agent.feed(&on("s1", spawned(&format!("c{n}"), &format!("n{n}"), None)));
        }
        assert_eq!(agent.s.children.sessions.len(), MAX_CHILDREN);
        agent.feed(&on("s1", state("c0", "completed")));
        agent.feed(&on("s1", spawned("c0:generation:2", "Again", None)));
        agent.feed(&on("s1", spawned("c0:generation:3", "Again", None)));
        assert_eq!(agent.s.children.sessions.len(), MAX_CHILDREN);
        assert_eq!(agent.s.transcript.children().len(), MAX_CHILDREN);
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!((child.name.as_str(), &child.state), ("n0", &ChildState::Running));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    #[test]
    fn a_generations_update_request_and_state_reach_the_bases_thread() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        agent.feed(&on("s1", state("c1", "completed")));
        agent.feed(&on("s1", spawned("c1:generation:2", "Again", None)));
        let out = agent.feed(&on("c1:generation:2", text("Three.")));
        assert!(out.events.is_empty(), "{:?}", out.events);
        assert_eq!(out.threads.len(), 1);
        assert!(child_log(&agent, 1).entries().any(|(_, e)| *e == Entry::agent("Three.".to_owned())));
        // Its session-level updates are ignored, as the base's are.
        let options = json!({"sessionUpdate": "config_option_update", "configOptions": []});
        let out = agent.feed(&on("c1:generation:2", options));
        assert!(out.events.is_empty() && out.threads.is_empty(), "{out:?}");
        // A permission request on it is the base's.
        agent.feed(&child_permission("c1:generation:2", 7));
        assert_eq!(agent.s.transcript.child(ThreadId(1)).map(|c| c.state.clone()), Some(ChildState::Blocked));
        assert!(child_log(&agent, 1).entries().any(|(_, e)| matches!(e, Entry::Permission { .. })));
        assert!(agent.entries().iter().all(|e| !matches!(e, Entry::Permission { .. })));
        // Its state update ends the base's run.
        agent.feed(&on("s1", state("c1:generation:2", "completed")));
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(child.state, ChildState::Ended { end: ChildEnd::Completed });
        assert_eq!(*child_log(&agent, 1).turn(), TurnState::Ended { stop: StopReason::EndTurn });
        assert_eq!(agent.s.transcript.children().len(), 1);
    }

    #[test]
    fn a_generation_of_an_unknown_base_keeps_nothing_and_its_traffic_is_dropped() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        let out = agent.feed(&on("s1", spawned("zz:generation:2", "Orphan", Some("hello"))));
        assert!(out.events.is_empty() && out.threads.is_empty(), "{out:?}");
        assert_eq!(agent.s.transcript.children().len(), 1);
        assert_eq!(agent.s.children.sessions.len(), 1);
        assert_eq!(agent.s.children.next, ThreadId(2));
        assert!(agent.notices().is_empty(), "said nothing: {:?}", agent.notices());
        let out = agent.feed(&on("zz:generation:2", text("late")));
        assert!(out.events.is_empty() && out.threads.is_empty());
        let out = agent.feed(&on("s1", state("zz:generation:2", "failed")));
        assert!(out.events.is_empty() && out.threads.is_empty());
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(child.state, ChildState::Running, "another base's run is untouched");
    }

    #[test]
    fn a_generation_of_a_muted_replays_child_is_counted_with_the_replay() {
        let mut agent = Agent::muted_load();
        agent.feed(&on("s1", spawned("old", "Explore", None)));
        let out = agent.feed(&on("s1", spawned("old:generation:2", "Again", None)));
        assert!(out.events.is_empty());
        let out = agent.feed(&on("old:generation:2", text("older")));
        assert!(out.events.is_empty() && out.threads.is_empty());
        assert_eq!(agent.s.children.muted.len(), 1, "the generation isn't kept apart");
        assert!(agent.s.transcript.children().is_empty());
        assert!(matches!(
            agent.s.phase(),
            Phase::Loading { replay: Replay::Muted { updates: 3 }, .. }
        ), "{:?}", agent.s.phase());
        // Live, a spawn naming one is refused as unreadable, like its base.
        assert!(agent.s.children.is_muted("old:generation:2"));
        assert!(!agent.s.children.is_muted("other:generation:2"));
    }

    #[test]
    fn a_muted_replay_naming_a_generation_of_a_live_child_is_refused_and_not_muted() {
        let mut agent = Agent::muted_load();
        agent.s.children.sessions.insert("c1".into(), Announced { thread: ThreadId(1), log: None, ended: None });
        agent.feed(&on("s1", spawned("c1:generation:2", "Again", None)));
        assert!(agent.s.children.muted.is_empty(), "{:?}", agent.s.children.muted);
        assert_eq!(agent.notices().last().map(String::as_str), Some(UNREAD_SPAWN));
        // The same through the set itself.
        let mut children = Children::default();
        children.sessions.insert("c1".into(), Announced { thread: ThreadId(1), log: None, ended: None });
        assert!(!children.mute("c1:generation:2".into(), Some("s1")));
        assert!(children.muted.is_empty());
    }

    #[test]
    fn a_live_spawn_naming_a_generation_of_a_muted_replays_child_is_refused_as_unreadable() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        agent.s.children.muted.insert("old".into());
        agent.feed(&on("c1", spawned("old:generation:2", "Again", Some("hello"))));
        assert_eq!(agent.notices(), [UNREAD_SPAWN]);
        assert_eq!(agent.s.transcript.children().len(), 1, "no record for it");
        assert_eq!(agent.s.children.sessions.len(), 1);
        assert_eq!(agent.s.children.next, ThreadId(2), "no thread spent");
    }

    #[test]
    fn a_generation_zero_is_an_ordinary_id_and_a_second_subagent() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("a1", "lister", None)));
        agent.feed(&on("s1", spawned("a1:generation:0", "Other", None)));
        assert_eq!(agent.s.transcript.children().len(), 2);
        let first = agent.s.transcript.child(ThreadId(1)).expect("a record");
        let second = agent.s.transcript.child(ThreadId(2)).expect("a second record");
        assert_eq!((first.name.as_str(), first.task.as_str()), ("lister", "lister's task"));
        assert_eq!((second.name.as_str(), second.task.as_str()), ("Other", "Other's task"));
        assert_eq!(agent.s.children.thread("a1:generation:0"), Some(ThreadId(2)));
    }

    #[test]
    fn a_resume_with_no_task_blanks_the_records_task_and_keeps_its_name() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        agent.feed(&on("s1", state("c1", "completed")));
        let no_task = json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "c1:generation:2",
            "name": "Again", "task": "", "capabilities": {}});
        agent.feed(&on("s1", no_task));
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(
            (child.name.as_str(), child.task.as_str(), &child.state),
            ("lister", "", &ChildState::Running)
        );
        assert_eq!(agent.s.transcript.children().len(), 1);
    }

    #[test]
    fn a_session_owns_a_held_bases_generation_id() {
        use crate::acp::share::RouteKey;
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        assert!(agent.s.owns(&RouteKey::Session("c1:generation:2".into())));
        assert!(!agent.s.owns(&RouteKey::Session("c2:generation:2".into())));
        assert!(!agent.s.owns(&RouteKey::Session("c1:generation:0".into())));
        agent.s.children.muted.insert("m1".into());
        assert!(agent.s.owns(&RouteKey::Session("m1:generation:3".into())), "a muted replay's too");
    }

    #[test]
    fn a_muted_replays_spawn_adds_no_record_and_its_traffic_is_counted() {
        let mut agent = Agent::muted_load();
        let out = agent.feed(&on("s1", spawned("s1:replay-subagent:toolu_1", "Explore", None)));
        assert!(out.events.is_empty());
        let out = agent.feed(&on("s1:replay-subagent:toolu_1", text("old")));
        assert!(out.events.is_empty() && out.threads.is_empty());
        assert!(agent.s.transcript.children().is_empty());
        assert!(matches!(
            agent.s.phase(),
            Phase::Loading { replay: Replay::Muted { updates: 2 }, .. }
        ), "{:?}", agent.s.phase());
    }

    #[test]
    fn a_childs_permission_request_goes_to_its_log_and_blocks_it_not_the_turn() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Explore", None)));
        let request = json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission",
            "params": {"sessionId": "c1", "toolCall": {"toolCallId": "t1", "title": "Run echo child"},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}});
        agent.feed(&request.to_string());
        assert_eq!(*agent.turn_state(), TurnState::Working, "the main turn isn't blocked");
        assert_eq!(agent.s.transcript.child(ThreadId(1)).map(|c| c.state.clone()), Some(ChildState::Blocked));
        assert_eq!(*child_log(&agent, 1).turn(), TurnState::Blocked);
        let (entry, _) = child_log(&agent, 1)
            .entries()
            .find(|(_, e)| matches!(e, Entry::Permission { .. }))
            .expect("the request in the child's log");
        assert!(agent.entries().iter().all(|e| !matches!(e, Entry::Permission { .. })));
        let out = agent.cmd(Command::AnswerSubagent {
            thread: ThreadId(1),
            entry,
            option: Some("allow".into()),
        });
        assert_eq!(out.reply, Some(Ok(())));
        let answer: Value = serde_json::from_slice(&out.stdin).expect("an answer");
        assert_eq!((answer["id"].clone(), answer["result"]["outcome"]["optionId"].clone()), (json!(7), json!("allow")));
        assert_eq!(agent.s.transcript.child(ThreadId(1)).map(|c| c.state.clone()), Some(ChildState::Running));
        assert_eq!(*child_log(&agent, 1).turn(), TurnState::Working);
        // Answered once.
        let again = agent.cmd(Command::AnswerSubagent { thread: ThreadId(1), entry, option: None });
        assert_eq!(again.reply, Some(Err(Refused::AlreadyAnswered { entry })));
    }

    // --- the conversation's own session is never a child ------------------

    const UNREAD_SPAWN: &str = "the agent sent a subagent_spawned update Brindle couldn't read; it was ignored";

    #[test]
    fn a_spawn_naming_the_conversations_own_session_is_refused_and_its_updates_stay_its_own() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for _ in 0..2 {
            agent.feed(&on("s1", spawned("s1", "Impostor", Some("hijack"))));
        }
        assert!(agent.s.transcript.children().is_empty());
        assert!(agent.s.children.sessions.is_empty());
        assert_eq!(agent.notices(), [UNREAD_SPAWN], "said once");
        let out = agent.feed(&said("still mine"));
        assert!(out.threads.is_empty());
        assert!(agent.entries().contains(&Entry::agent("still mine".to_owned())));
    }

    #[test]
    fn a_muted_replay_cant_mute_the_conversations_own_session_or_a_live_child() {
        let mut agent = Agent::muted_load();
        // The load's conversation is `s1`.
        agent.feed(&on("s1", spawned("s1", "Impostor", None)));
        assert!(agent.s.children.muted.is_empty());
        assert_eq!(agent.notices().last().map(String::as_str), Some(UNREAD_SPAWN));
        // A child announced live can't be muted either.
        let mut children = Children::default();
        children.sessions.insert("c1".into(), Announced { thread: ThreadId(1), log: None, ended: None });
        assert!(!children.mute("c1".into(), Some("s1")));
        assert!(!children.mute("s1".into(), Some("s1")));
        assert!(children.mute("s1:replay-subagent:t".into(), Some("s1")));
        assert_eq!(children.muted.len(), 1);
    }

    #[test]
    fn a_muted_replays_children_are_forgotten_at_its_end() {
        let mut agent = Agent::muted_load();
        agent.feed(&on("s1", spawned("old", "Explore", None)));
        assert!(agent.s.children.muted.contains("old"));
        agent.feed(&update(json!({"sessionUpdate": "session_info_update",
            "_meta": {"jetbrains": {"air": {"version": 1, "loadReplayEnd": true}}}})));
        assert!(agent.s.children.muted.is_empty());
        let out = agent.feed(&on("old", text("late")));
        assert!(out.events.is_empty() && out.threads.is_empty());
    }

    #[test]
    fn a_muted_replays_children_are_forgotten_when_its_load_is_answered() {
        let mut agent = Agent::muted_load();
        agent.feed(&on("s1", spawned("s1:replay-subagent:t1", "Explore", None)));
        assert_eq!(agent.s.children.muted.len(), 1);
        let id = agent.load_id();
        agent.feed(&result(id, json!(null)));
        assert!(agent.s.children.muted.is_empty());
        // Its id is now an unknown session's, dropped.
        let out = agent.feed(&on("s1:replay-subagent:t1", text("late")));
        assert!(out.events.is_empty() && out.threads.is_empty());
    }

    #[test]
    fn a_rewind_forgets_the_subagents_and_ends_the_running_ones_disconnected() {
        let mut agent = Agent::managing();
        agent.feed(&on("s1", spawned("c1", "Explore", None)));
        let entry = agent.user_entry("two");
        assert_eq!(agent.cmd(Command::Rewind { req: 7, entry }).reply, Some(Ok(())));
        let id = agent.last("_session/rewind")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"rewound": true})));
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(
            (child.state.clone(), child.log),
            (ChildState::Ended { end: ChildEnd::Disconnected }, ChildLog::Dropped)
        );
        assert!(agent.s.children.sessions.is_empty());
        let out = agent.feed(&on("c1", text("late")));
        assert!(out.events.is_empty() && out.threads.is_empty());
        // Thread ids go on.
        agent.feed(&on("s1", spawned("c2", "Again", None)));
        assert!(agent.s.transcript.child(ThreadId(2)).is_some());
    }

    #[test]
    fn a_new_conversation_forgets_the_old_ones_subagents() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Explore", None)));
        agent.end(id, "end_turn");
        // A clear opens a new conversation (`session/new` answered `s2`).
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        let id = agent.last("session/new")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s2".into() });
        assert!(agent.s.children.sessions.is_empty());
        assert!(agent.s.transcript.children().is_empty(), "the clear took the records");
        let out = agent.feed(&on("c1", text("late")));
        assert!(out.events.is_empty() && out.threads.is_empty());
        agent.feed(&on("s2", spawned("c2", "Next", None)));
        assert!(agent.s.transcript.child(ThreadId(2)).is_some(), "thread ids go on");
    }

    // --- out of a turn (task 3.5) ------------------------------------------

    fn child_permission(session: &str, id: u64) -> String {
        json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission",
            "params": {"sessionId": session, "toolCall": {"toolCallId": format!("t{id}"), "title": "Run"},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}})
        .to_string()
    }

    #[test]
    fn a_prompt_answered_while_a_subagent_runs_ends_the_turn_and_sends_the_waiting_prompt() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Background", None)));
        assert_eq!(agent.prompt("next").reply, Some(Ok(())));
        agent.end(id, "end_turn");
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "next");
        assert_eq!(agent.s.transcript.child(ThreadId(1)).map(|c| c.state.clone()), Some(ChildState::Running));
        let next = agent.prompt_id();
        agent.end(next, "end_turn");
        assert!(matches!(agent.turn_state(), TurnState::Ended { .. }));
        // Its later traffic and its end are still applied.
        let out = agent.feed(&on("c1", text("report")));
        assert_eq!(out.threads.len(), 1);
        agent.feed(&on("s1", state("c1", "completed")));
        assert_eq!(
            agent.s.transcript.child(ThreadId(1)).map(|c| c.state.clone()),
            Some(ChildState::Ended { end: ChildEnd::Completed })
        );
    }

    #[test]
    fn the_agents_exit_ends_running_subagents_disconnected_and_tasks_lost() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Running", None)));
        agent.feed(&on("s1", spawned("c2", "Done", None)));
        agent.feed(&on("s1", state("c2", "completed")));
        agent.feed(&update(json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": "b1",
            "name": "ping", "taskType": "shell"})));
        agent.feed(&child_permission("c1", 31));
        agent.exit();
        let state_of = |n: u32| agent.s.transcript.child(ThreadId(n)).map(|c| c.state.clone());
        assert_eq!(state_of(1), Some(ChildState::Ended { end: ChildEnd::Disconnected }));
        assert_eq!(state_of(2), Some(ChildState::Ended { end: ChildEnd::Completed }));
        assert_eq!(agent.s.transcript.tasks()[0].state, brindle_transcript::TaskState::Lost);
        assert!(agent.s.rpc.children_waiting().is_empty());
        assert!(child_log(&agent, 1)
            .entries()
            .any(|(_, entry)| matches!(entry, Entry::Permission { outcome: Some(_), .. })));
        assert_eq!(
            *child_log(&agent, 1).turn(),
            TurnState::Failed { message: "the agent stopped reporting this subagent".into() }
        );
    }

    #[test]
    fn a_cancel_during_a_turn_answers_the_subagents_requests_and_with_no_turn_sends_nothing() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Asker", None)));
        agent.feed(&child_permission("c1", 41));
        let out = agent.cmd(Command::Cancel);
        let lines: Vec<Value> = out
            .stdin
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).expect("a line"))
            .collect();
        assert!(lines.iter().any(|line| line["method"] == "session/cancel"));
        assert!(lines
            .iter()
            .any(|line| line["id"] == json!(41) && line["result"]["outcome"]["outcome"] == "cancelled"));
        assert_eq!(agent.s.transcript.child(ThreadId(1)).map(|c| c.state.clone()), Some(ChildState::Running));
        agent.end(id, "cancelled");
        // No turn: a cancel sends nothing, whatever runs in the background.
        agent.feed(&child_permission("c1", 42));
        let out = agent.cmd(Command::Cancel);
        assert!(out.stdin.is_empty(), "{:?}", String::from_utf8_lossy(&out.stdin));
        assert_eq!(agent.s.rpc.child_waiting(ThreadId(1)).count(), 1);
    }

    // --- bounds (task 3.3) -------------------------------------------------

    #[test]
    fn past_64_subagents_a_new_one_is_dropped_with_one_notice() {
        let mut agent = Agent::ready();
        agent.turn("many");
        for n in 0..=MAX_CHILDREN + 1 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        assert_eq!(agent.s.transcript.children().len(), MAX_CHILDREN);
        let said: Vec<String> = agent.notices().into_iter().filter(|n| n.contains("subagents")).collect();
        assert_eq!(said, [format!("the agent started more than {MAX_CHILDREN} subagents; the later ones aren't kept")]);
        let out = agent.feed(&on(&format!("c{MAX_CHILDREN}"), text("dropped")));
        assert!(out.events.is_empty() && out.threads.is_empty());
    }

    #[test]
    fn a_fifth_log_replaces_the_log_of_the_child_that_ended_first() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 1..=4 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        agent.feed(&on("s1", state("c2", "completed")));
        agent.feed(&on("s1", state("c1", "completed")));
        agent.feed(&on("s1", spawned("c5", "Fifth", None)));
        let log = |agent: &Agent, n: u32| agent.s.transcript.child(ThreadId(n)).map(|child| child.log);
        assert_eq!(log(&agent, 5), Some(ChildLog::Kept));
        assert_eq!(log(&agent, 2), Some(ChildLog::Dropped), "c2 ended first");
        assert_eq!(log(&agent, 1), Some(ChildLog::Kept));
        assert!(agent.s.children.log(ThreadId(2)).is_none());
        agent.feed(&on("s1", spawned("c6", "Sixth", None)));
        assert_eq!(log(&agent, 1), Some(ChildLog::Dropped));
        // Every kept log's child runs: the next keeps its record, no log.
        agent.feed(&on("s1", spawned("c7", "Seventh", Some("hello"))));
        assert_eq!(log(&agent, 7), Some(ChildLog::Dropped));
        assert_eq!(agent.s.children.kept_logs(), MAX_CHILD_LOGS);
        let out = agent.feed(&on("c7", text("not kept")));
        assert!(out.threads.is_empty());
        // Its permission request has nowhere to wait: answered cancelled.
        let request = json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission",
            "params": {"sessionId": "c7", "toolCall": {"toolCallId": "t1", "title": "Run"},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}});
        let out = agent.feed(&request.to_string());
        let answer: Value = serde_json::from_slice(&out.stdin).expect("an answer");
        assert_eq!((answer["id"].clone(), answer["result"]["outcome"]["outcome"].clone()), (json!(9), json!("cancelled")));
        assert_eq!(*agent.turn_state(), TurnState::Working);
    }

    #[test]
    fn a_threads_log_is_given_while_kept_and_says_why_otherwise() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        for n in 1..=5 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", Some("hello"))));
        }
        let entries = |log: &Transcript| log.entries().map(|(_, entry)| entry.clone()).collect::<Vec<_>>();
        let kept = agent.s.thread_log(ThreadId(1)).expect("a kept log");
        assert_eq!(entries(kept), [Entry::Relayed { text: "hello".into() }]);
        // Four logs are kept while their children run: the fifth isn't.
        assert_eq!(agent.s.thread_log(ThreadId(5)), Err(ThreadGone::Dropped));
        assert_eq!(agent.s.thread_log(ThreadId(6)), Err(ThreadGone::Unknown));
        // A new conversation takes the records, so no thread is known.
        agent.end(id, "end_turn");
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        let id = agent.last("session/new")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        assert_eq!(agent.s.thread_log(ThreadId(1)), Err(ThreadGone::Unknown));
    }

    #[test]
    fn a_dropped_log_answers_its_waiting_request_cancelled() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Asker", None)));
        let request = json!({"jsonrpc": "2.0", "id": 4, "method": "session/request_permission",
            "params": {"sessionId": "c1", "toolCall": {"toolCallId": "t1", "title": "Run"},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}});
        agent.feed(&request.to_string());
        agent.feed(&on("s1", state("c1", "completed")));
        for n in 2..=5 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(child.log, ChildLog::Dropped);
        assert!(agent.s.rpc.child_waiting(ThreadId(1)).next().is_none());
        let answer = agent.sent.iter().rev().find(|line| line["id"] == json!(4)).expect("answered");
        assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
    }

    #[test]
    fn a_long_subagent_conversation_is_trimmed_to_its_mark_keeping_its_newest_entry() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Talker", None)));
        let mut trimmed = false;
        for n in 0..8 {
            agent.feed(&on("c1", json!({"sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "x".repeat(100 * 1024)}})));
            let out = agent.feed(&on("c1", text(&format!("{n}{}", "y".repeat(100 * 1024)))));
            trimmed |= out.threads.iter().any(|(_, event)| matches!(event, Event::Trimmed { .. }));
            let log = child_log(&agent, 1);
            assert!(log.encoded_len() <= CHILD_LOG_LIMIT, "{n}: {}", log.encoded_len());
        }
        assert!(trimmed);
        let log = child_log(&agent, 1);
        assert!(log.encoded_len() <= CHILD_LOG_TRIM_TO + 256 * 1024);
        assert!(matches!(log.entries().last(), Some((_, Entry::Agent { text, .. })) if text.starts_with('7')));
        assert_eq!(agent.s.transcript.child(ThreadId(1)).map(|child| child.log), Some(ChildLog::Kept));
    }

    /// Decision 4's invariant over a session of many children: after every
    /// step at most four logs are kept, each within its limit.
    #[test]
    fn many_busy_subagents_keep_every_log_within_its_bound() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 0..10 {
            let child = format!("c{n}");
            agent.feed(&on("s1", spawned(&child, "Worker", Some(&"p".repeat(200 * 1024)))));
            for _ in 0..8 {
                agent.feed(&on(&child, text(&"w".repeat(100 * 1024))));
                assert!(agent.s.children.kept_logs() <= MAX_CHILD_LOGS);
                assert!(agent.s.children.over(CHILD_LOG_LIMIT).is_empty());
            }
            if n % 2 == 0 {
                agent.feed(&on("s1", state(&child, "completed")));
            }
        }
        assert_eq!(agent.s.transcript.children().len(), 10);
    }

    #[test]
    fn long_streamed_subagent_text_continues_in_a_new_entry_past_its_bound() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Talker", None)));
        for _ in 0..3 {
            agent.feed(&on("c1", text(&"z".repeat(60 * 1024))));
        }
        let lens: Vec<usize> = child_log(&agent, 1)
            .entries()
            .map(|(_, entry)| match entry {
                Entry::Agent { text, .. } => text.len(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(lens.len(), 2, "{lens:?}");
        assert!(lens[0] <= CHILD_ENTRY_LIMIT && lens.iter().sum::<usize>() == 180 * 1024, "{lens:?}");
    }

    #[test]
    fn a_subagent_log_whose_newest_entry_alone_passes_its_mark_is_dropped() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Huge", None)));
        agent.feed(&on("c1", text(&"t".repeat(120 * 1024))));
        // Quotes escape to twice their length: four items at the item
        // bound encode past the trim mark, and with the text the log
        // passes its limit.
        let items: Vec<Value> = (0..4)
            .map(|_| json!({"type": "content", "content": {"type": "text", "text": "\"".repeat(64 * 1024)}}))
            .collect();
        agent.feed(&on("c1", json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Read",
            "kind": "read", "status": "completed", "content": items})));
        assert_eq!(agent.s.transcript.child(ThreadId(1)).map(|child| child.log), Some(ChildLog::Dropped));
        assert!(agent.s.children.log(ThreadId(1)).is_none());
    }

    #[test]
    fn a_subagent_holds_one_open_output() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Runner", None)));
        for call in ["t1", "t2"] {
            agent.feed(&on("c1", json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Run",
                "kind": "execute", "status": "in_progress",
                "content": [{"type": "terminal", "terminalId": format!("term-{call}")}]})));
        }
        let log = agent.s.children.log(ThreadId(1)).expect("a log");
        assert!(log.book.outputs.len() <= MAX_CHILD_OPEN_OUTPUTS, "{:?}", log.book.outputs.keys());
    }

    #[test]
    fn a_subagents_plans_are_kept_in_its_log_within_their_limit() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Planner", None)));
        let plan = |text: &str| json!({"sessionUpdate": "plan", "entries": [
            {"content": text, "status": "pending", "priority": "medium"}]});
        agent.feed(&on("c1", plan("Read the files")));
        assert_eq!(child_log(&agent, 1).plans().len(), 1);
        assert!(agent.s.transcript.plans().is_empty(), "not the main log's");
        // Past CHILD_PLANS_LIMIT: not kept, and the log says so.
        let entries: Vec<Value> = (0..64)
            .map(|n| json!({"content": format!("{n}{}", "p".repeat(1000)), "status": "pending", "priority": "low"}))
            .collect();
        agent.feed(&on("c1", json!({"sessionUpdate": "plan", "entries": entries})));
        let log = child_log(&agent, 1);
        assert!(matches!(&log.plans()[0].body, PlanBody::Items { items, .. } if items.len() == 1));
        assert!(log.entries().any(|(_, entry)| matches!(entry, Entry::Notice { text, .. } if text.contains("16 KiB"))));
    }
}
