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
    Child, ChildEnd, ChildState, Entry, EntryId, Event, NoticeLevel, NoticeWeight, PermissionOutcome, StopReason,
    Thread, ThreadId, Transcript, TurnState, clean, kept_item,
};

use crate::acp::forms::{SpawnForm, ToolDetail, Update};
use crate::acp::limits::{
    CHILD_ENTRY_LIMIT, CHILD_LOG_LIMIT, CHILD_LOG_TRIM_TO, MAX_CHILD_NAME, MAX_CHILD_TASK, MAX_CHILDREN,
    MAX_FULL_LOGS, MAX_OTHER_NAME, MAX_SESSION_ID, SHORT_ENTRY_LIMIT, SHORT_LOG_LIMIT, SHORT_LOG_TRIM_TO,
};

use super::messages::MessageCalls;
use super::text::{bound, cut_at};
use super::{Moment, Run, RunKind, Step, ToolBook};

/// How much of a subagent's log is kept (OpenSpec change
/// `agents-breadcrumb-menus`, decision 5): at most [`MAX_FULL_LOGS`] are
/// full, and every other keeps its end. A short log never grows full
/// again, since what it lost can't come back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::acp) enum LogSize {
    Full,
    Short,
}

impl LogSize {
    /// What the log measures at most after a step.
    pub(in crate::acp) fn limit(self) -> usize {
        match self {
            Self::Full => CHILD_LOG_LIMIT,
            Self::Short => SHORT_LOG_LIMIT,
        }
    }

    /// What its trim leaves it at, and its newest entry is cut to.
    pub(in crate::acp) fn trim_to(self) -> usize {
        match self {
            Self::Full => CHILD_LOG_TRIM_TO,
            Self::Short => SHORT_LOG_TRIM_TO,
        }
    }

    /// The most text one of its entries holds.
    pub(in crate::acp) fn entry_limit(self) -> usize {
        match self {
            Self::Full => CHILD_ENTRY_LIMIT,
            Self::Short => SHORT_ENTRY_LIMIT,
        }
    }
}

/// A subagent's log (decision 3): its size, its transcript, its chunk run
/// and its tool book, as the main log's are the session's transcript and
/// its agent process's run and book. (`Log` names a continue's kept or
/// fresh log.)
#[derive(Debug, Clone, PartialEq)]
pub(in crate::acp) struct ThreadLog {
    pub(in crate::acp) size: LogSize,
    pub(in crate::acp) transcript: Transcript,
    pub(in crate::acp) run: Option<Run>,
    pub(in crate::acp) book: ToolBook,
}

impl ThreadLog {
    /// A new subagent's empty log.
    pub(in crate::acp) fn new(size: LogSize) -> Self {
        Self {
            size,
            transcript: Transcript::new(),
            run: None,
            book: ToolBook::default(),
        }
    }
}

/// One subagent: its thread, its log, and when it ended, in the session's
/// order of ends (the full log of the child that ended first is the one
/// made short for a new child's, `agents-breadcrumb-menus` decision 5).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::acp) struct Announced {
    pub(in crate::acp) thread: ThreadId,
    pub(in crate::acp) log: ThreadLog,
    pub(in crate::acp) ended: Option<u64>,
}

/// The session's subagents as the reducer holds them: each announced child
/// session by its ACP id, those a rewind or another conversation left
/// behind, and the next thread id, never reused within the session (`types
/// R3`).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::acp) struct Children {
    pub(in crate::acp) sessions: BTreeMap<String, Announced>,
    /// The subagents whose child sessions were forgotten while the main
    /// log kept their records (`agents-breadcrumb-menus`, decision 5): the
    /// agent's ids name none of them, and their logs stay to be read. They
    /// count within [`MAX_CHILDREN`] with [`Self::sessions`].
    pub(in crate::acp) past: Vec<Announced>,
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
    /// The calls that sent, or may send, a subagent a message, until its
    /// resume takes its own (`agents-messaged-line-from-call`, decision 2);
    /// memory only.
    pub(in crate::acp) messages: MessageCalls,
}

impl Default for Children {
    fn default() -> Self {
        Self {
            sessions: BTreeMap::new(),
            past: Vec::new(),
            next: ThreadId::FIRST,
            muted: BTreeSet::new(),
            ends: 0,
            full_said: false,
            messages: MessageCalls::default(),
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

    /// Every held subagent, each with its log.
    pub(in crate::acp) fn all(&self) -> impl Iterator<Item = &Announced> {
        self.sessions.values().chain(&self.past)
    }

    /// How many subagents are held, at most [`MAX_CHILDREN`].
    pub(in crate::acp) fn held(&self) -> usize {
        self.sessions.len() + self.past.len()
    }

    /// The log of `thread`, when it is held.
    pub(in crate::acp) fn log(&self, thread: ThreadId) -> Option<&ThreadLog> {
        self.all().find(|announced| announced.thread == thread).map(|announced| &announced.log)
    }

    /// The log of `thread`, to change.
    pub(in crate::acp) fn log_mut(&mut self, thread: ThreadId) -> Option<&mut ThreadLog> {
        self.announced_mut(thread).map(|announced| &mut announced.log)
    }

    /// How many logs are full.
    pub(in crate::acp) fn full_logs(&self) -> usize {
        self.all().filter(|announced| announced.log.size == LogSize::Full).count()
    }

    /// The child with a full log that ended first, whose log is made short
    /// for a new child's.
    fn first_ended(&self) -> Option<ThreadId> {
        self.all()
            .filter(|announced| announced.log.size == LogSize::Full)
            .filter_map(|announced| announced.ended.map(|ended| (ended, announced.thread)))
            .min()
            .map(|(_, thread)| thread)
    }

    /// The logs past their size's limit, by thread.
    pub(in crate::acp) fn over(&self) -> Vec<ThreadId> {
        self.all()
            .filter(|announced| announced.log.transcript.encoded_len() > announced.log.size.limit())
            .map(|announced| announced.thread)
            .collect()
    }

    fn announced_mut(&mut self, thread: ThreadId) -> Option<&mut Announced> {
        self.sessions.values_mut().chain(&mut self.past).find(|announced| announced.thread == thread)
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
    /// order of ends, so a thread id is never given again (`types R3`). The
    /// logs of those whose records the main log keeps (`recorded`) stay as
    /// [`Self::past`], with no run, call or output the agent could still
    /// name; the others go with their records.
    fn forget(&mut self, recorded: impl Fn(ThreadId) -> bool) {
        self.past.extend(std::mem::take(&mut self.sessions).into_values());
        self.past.retain(|announced| recorded(announced.thread));
        for Announced { log, .. } in &mut self.past {
            log.run = None;
            log.book = ToolBook::starting_at(log.transcript.next_id());
        }
        self.replay_over();
        self.full_said = false;
    }

    /// A load's replay is over: the sessions a muted one announced name
    /// nothing any more, and a shown one's calls sent nothing live.
    pub(super) fn replay_over(&mut self) {
        self.muted.clear();
        self.messages.clear();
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
pub(in crate::acp) fn ended_turn(end: &ChildEnd) -> TurnState {
    match end {
        ChildEnd::Completed => TurnState::Ended {
            stop: StopReason::EndTurn,
        },
        ChildEnd::Cancelled => TurnState::Ended {
            stop: StopReason::Cancelled,
        },
        ChildEnd::Failed => TurnState::failed("the subagent failed"),
        ChildEnd::Disconnected => TurnState::failed("the agent stopped reporting this subagent"),
        ChildEnd::Other { name } => TurnState::failed(format!("the subagent ended: {name}")),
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
    /// log's first, relayed entry when sent, and its start is marked in
    /// `from`'s log (`agents-subagent-spawn-line`, decision 3); one already
    /// announced (a repeat, or a resumed generation `BASE:generation:N` of a
    /// held base, its decision 3a) keeps its first name and task and runs
    /// again (decision 3b), or stays blocked while a request of its own
    /// waits, and its parent's log marks the message with the task it
    /// sent, unless a call did; a generation of a base that isn't held keeps
    /// nothing.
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
            // One with a request still waiting on a person stays blocked: the
            // record, the log's turn, and the requests held say one thing.
            let (state, turn) = match self.s.rpc.child_waiting(thread).next() {
                Some(_) => (ChildState::Blocked, TurnState::Blocked),
                None => (ChildState::Running, TurnState::Working),
            };
            // Its line goes in its parent's log, whichever session resumed
            // it (`agents-subagent-spawn-line`, decision 3), unless a call
            // sent it, which is its line already
            // (`agents-messaged-line-from-call`, decision 3).
            let parent = Thread::of(held.parent);
            // The record keeps what it was started with, name and task
            // (`agents-start-line-first-task`): this one is its message's.
            let child = Child { state, ..held.clone() };
            self.set_child(child);
            if !self.s.children.messages.take(thread, &task) {
                let task = (!task.is_empty()).then_some(task);
                self.add_in(parent, Entry::SubagentMessage { thread, task });
            }
            if let Some(announced) = self.s.children.announced_mut(thread) {
                announced.ended = None;
                // What it says from here on answers this message: it is no
                // part of what it said before.
                announced.log.run = None;
            }
            self.child_turn(thread, turn);
            return;
        }
        // A generation is its base's continuation: with no base held it is
        // an unannounced session, never a child of its own.
        if generation_base(&form.child).is_some() {
            return;
        }
        if self.s.children.held() >= MAX_CHILDREN {
            if !self.s.children.full_said {
                self.s.children.full_said = true;
                self.notice(
                    NoticeLevel::Warning, NoticeWeight::Normal,
                    format!("the agent started more than {MAX_CHILDREN} subagents; the later ones aren't kept"),
                );
            }
            return;
        }
        let size = self.size_for_a_new_log();
        let thread = self.s.children.next;
        self.s.children.next = thread.next();
        self.s.children.sessions.insert(
            form.child,
            Announced {
                thread,
                log: ThreadLog::new(size),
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
        });
        // Where it started, in the conversation that announced it
        // (`agents-subagent-spawn-line`, decision 3).
        self.add_in(from, Entry::Subagent { thread });
        let child = Thread::Child(thread);
        if let Some(prompt) = form.prompt {
            let (prompt, _) = cut_at(clean(&prompt), size.entry_limit());
            if !prompt.is_empty() {
                self.new_text_entry_with(child, RunKind::Relayed, None, &prompt, super::UserParts::default());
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

    /// Ends child `thread` with `end`: its record, and its log's turn. A
    /// request still waiting in its log is answered cancelled first: an
    /// ended subagent asks for nothing (`agents-breadcrumb-menus`, decision
    /// 4).
    pub(super) fn end_child(&mut self, thread: ThreadId, end: ChildEnd) {
        let waiting: Vec<EntryId> = self.s.rpc.child_waiting(thread).collect();
        for entry in waiting {
            self.cancel_child(thread, entry);
            self.emit_in(
                Thread::Child(thread),
                Event::Answered {
                    id: entry,
                    outcome: PermissionOutcome::Cancelled,
                },
            );
        }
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
        self.s.children.messages.clear();
        self.lose_tasks();
    }

    /// The conversation changed (a clear, a new or other session, a
    /// rewind): its subagents are done with. A running one ends
    /// `Disconnected`, a request waiting in one's log answered cancelled,
    /// and the child sessions are forgotten, so the agent's ids name
    /// nothing any more; the thread ids go on. A subagent the main log
    /// still has a record of keeps its log to be read
    /// (`agents-breadcrumb-menus`, decision 5), and a clear, which took the
    /// records, takes the logs.
    pub(super) fn forget_children(&mut self) {
        self.cancel_children_waiting(true);
        let threads: Vec<ThreadId> = self.s.children.sessions.values().map(|announced| announced.thread).collect();
        for thread in threads {
            let running = self
                .s
                .transcript
                .child(thread)
                .is_some_and(|child| !matches!(child.state, ChildState::Ended { .. }));
            if running {
                self.end_child(thread, ChildEnd::Disconnected);
            }
        }
        let transcript = &self.s.transcript;
        self.s.children.forget(|thread| transcript.child(thread).is_some());
    }

    /// Answers the request `entry` of child `thread`'s log cancelled, the
    /// answer sent after a checkpoint that no longer holds the request, so
    /// a core that restarts between the two can't answer it again.
    fn cancel_child(&mut self, thread: ThreadId, entry: EntryId) {
        if let Some(answer) = self.s.rpc.answer_child_permission(thread, entry, None) {
            self.out.stdin.extend(answer);
            self.mark(Moment::Permission);
        }
    }

    /// The size of a new child's log (`agents-breadcrumb-menus`, decision
    /// 5): full while there is room under [`MAX_FULL_LOGS`], or once the
    /// full log of the child that ended first is made short for it, which
    /// the step's end trims; short when every full log's child still runs.
    fn size_for_a_new_log(&mut self) -> LogSize {
        if self.s.children.full_logs() < MAX_FULL_LOGS {
            return LogSize::Full;
        }
        let first = self.s.children.first_ended();
        match first.and_then(|first| self.s.children.log_mut(first)) {
            Some(log) => {
                log.size = LogSize::Short;
                LogSize::Full
            }
            None => LogSize::Short,
        }
    }

    /// Keeps every subagent's log within its size's limit
    /// (`agents-breadcrumb-menus`, decision 5), after each step as the main
    /// log's trim: one past it drops its oldest entries down to its trim
    /// mark, and what pointed at them (its tool ids, its chunk run, and a
    /// request still waiting, answered cancelled); a newest entry that
    /// alone passes the mark is cut to it.
    pub(super) fn trim_children(&mut self) {
        for thread in self.s.children.over() {
            self.trim_child(thread);
        }
    }

    fn trim_child(&mut self, thread: ThreadId) {
        let Some(log) = self.s.children.log_mut(thread) else {
            return;
        };
        let mark = log.size.trim_to();
        let mut dropped: Vec<EntryId> = Vec::new();
        if let Some(event) = log.transcript.trim_to(mark) {
            if let Event::Trimmed { through, .. } = &event {
                let through = *through;
                log.book.forget_through(through);
                if log.run.is_some_and(|run| run.entry <= through) {
                    log.run = None;
                }
                dropped = self.s.rpc.child_waiting(thread).filter(|entry| *entry <= through).collect();
                self.s.children.messages.forget_through(Thread::Child(thread), through);
            }
            self.out.threads.push((thread, event));
        }
        // Before a notice makes another entry the newest.
        self.cut_newest(thread, mark);
        if dropped.is_empty() {
            return;
        }
        for entry in &dropped {
            self.cancel_child(thread, *entry);
        }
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

    /// Cuts child `thread`'s newest entry to `mark` when the log still
    /// passes it, with what pointed into the entry: an output still
    /// appended to follows its item, or closes with it, and the calls by
    /// the agent's ids are read again from the log, as a restart reads
    /// them. A request waiting there waits on.
    fn cut_newest(&mut self, thread: ThreadId, mark: usize) {
        let Some(log) = self.s.children.log_mut(thread) else {
            return;
        };
        if log.transcript.encoded_len() <= mark {
            return;
        }
        let Some((id, entry)) = log.transcript.entries().next_back() else {
            return;
        };
        let item = match entry {
            Entry::Tool { content, .. } => kept_item(content),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        };
        let event = Event::Cut { id, entry: entry.cut_to(mark) };
        if log.transcript.apply(&event).is_ok() {
            log.book.cut(id, item, &log.transcript);
            self.out.threads.push((thread, event));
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
        if self.steps_update(child, &update) {
            return;
        }
        match update {
            // The person never writes to a subagent: its user-side text is
            // what its parent sent it, live or replayed (B7).
            Update::UserChunk { content, message } => self.chunk(child, RunKind::Relayed, None, message.as_deref(), content),
            Update::AgentChunk { content, phase, message } => {
                self.chunk(child, RunKind::Agent, phase, message.as_deref(), content);
            }
            Update::ThoughtChunk { content, message } => {
                self.chunk(child, RunKind::Thought, None, message.as_deref(), content);
            }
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
            Update::Notice(notice) => self.agent_notice(child, notice),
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

    /// Whether child `thread` has ended, so it asks for nothing.
    pub(super) fn child_ended(&self, thread: ThreadId) -> bool {
        self.s.transcript.child(thread).is_some_and(|child| match child.state {
            ChildState::Ended { .. } => true,
            ChildState::Running | ChildState::Blocked => false,
        })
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

    use brindle_transcript::{PlanBody, ToolItem, ToolStatus};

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
        assert_eq!(ended_turn(&ChildEnd::Failed), TurnState::failed("the subagent failed"));
        assert_eq!(
            ended_turn(&ChildEnd::Disconnected),
            TurnState::failed("the agent stopped reporting this subagent")
        );
        assert_eq!(
            ended_turn(&ChildEnd::Other { name: "paused".into() }),
            TurnState::failed("the subagent ended: paused")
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

    /// Subagent `thread` as just announced, its log empty.
    fn announced(thread: u32) -> Announced {
        Announced {
            thread: ThreadId(thread),
            log: ThreadLog::new(LogSize::Full),
            ended: None,
        }
    }

    fn size(agent: &Agent, thread: u32) -> LogSize {
        agent.s.children.log(ThreadId(thread)).expect("a log").size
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
    fn a_spawn_again_runs_the_child_again_with_its_first_name_and_task() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Explore", None)));
        agent.feed(&on("s1", state("c1", "completed")));
        agent.feed(&on("s1", spawned("c1", "Explore again", None)));
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(
            (child.name.as_str(), child.task.as_str(), &child.state),
            ("Explore", "Explore's task", &ChildState::Running)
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
            (child.name.as_str(), child.task.as_str(), &child.state),
            ("lister", "lister's task", &ChildState::Running)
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
        agent.s.children.sessions.insert("c1".into(), announced(1));
        agent.feed(&on("s1", spawned("c1:generation:2", "Again", None)));
        assert!(agent.s.children.muted.is_empty(), "{:?}", agent.s.children.muted);
        assert_eq!(agent.notices().last().map(String::as_str), Some(UNREAD_SPAWN));
        // The same through the set itself.
        let mut children = Children::default();
        children.sessions.insert("c1".into(), announced(1));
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

    /// `agents-start-line-first-task`: the record keeps the name and the
    /// task it was started with, whichever of the two has none, under the
    /// held id or a generation of it; the resume's own is its message's.
    #[test]
    fn a_resume_keeps_the_records_first_name_and_task() {
        let sent = |id: &str, name: &str, task: &str| {
            on("s1", json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": id, "name": name, "task": task,
                "capabilities": {}}))
        };
        for (first, next) in [("List them", "Count them"), ("List them", ""), ("", "Count them"), ("", "")] {
            for id in ["c1:generation:2", "c1"] {
                let mut agent = Agent::ready();
                agent.turn("go");
                agent.feed(&sent("c1", "lister", first));
                agent.feed(&on("s1", state("c1", "completed")));
                agent.feed(&sent(id, "Again", next));
                let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
                assert_eq!(
                    (child.name.as_str(), child.task.as_str(), &child.state),
                    ("lister", first, &ChildState::Running),
                    "{next:?} on {id}"
                );
                assert_eq!(agent.s.transcript.children().len(), 1);
                let task = (!next.is_empty()).then(|| next.to_owned());
                assert_eq!(marks(&agent.s.transcript)[1], Entry::SubagentMessage { thread: ThreadId(1), task });
                assert_eq!(agent.round_trip(), agent.s);
            }
        }
    }

    /// The same, for a record an earlier build saved with a later task: it
    /// reads as it is and keeps that one.
    #[test]
    fn a_saved_records_later_task_is_kept_as_it_is() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        let held = agent.s.transcript.child(ThreadId(1)).expect("a record").clone();
        let later = Child { task: "Count them".into(), ..held };
        agent.s.transcript.apply(&Event::Child { child: later.clone() }).expect("a record");
        agent.s = agent.round_trip();
        assert_eq!(agent.s.transcript.child(ThreadId(1)), Some(&later));
        // What a client reads of it when it attaches.
        agent.client = agent.s.transcript.clone();
        agent.feed(&on("s1", spawned("c1:generation:2", "Again", None)));
        assert_eq!(agent.s.transcript.child(ThreadId(1)), Some(&later));
    }

    // --- the entries of the parent's log (agents-subagent-spawn-line) ------

    fn started(thread: u32) -> Entry {
        Entry::Subagent { thread: ThreadId(thread) }
    }

    /// A message to `thread` as [`spawned`] resumes it under `name`.
    fn messaged(thread: u32, name: &str) -> Entry {
        Entry::SubagentMessage {
            thread: ThreadId(thread),
            task: Some(format!("{name}'s task")),
        }
    }

    /// What the main log says of subagents.
    fn marks(log: &Transcript) -> Vec<Entry> {
        log.entries()
            .map(|(_, entry)| entry.clone())
            .filter(|entry| matches!(entry, Entry::Subagent { .. } | Entry::SubagentMessage { .. }))
            .collect()
    }

    /// Decision 3: a new subagent's start is one entry after what its
    /// parent's log held; the record goes before it.
    #[test]
    fn a_new_subagents_start_is_marked_after_what_the_log_held() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", text("I'll look.")));
        let out = agent.feed(&on("s1", spawned("c1", "Explore", Some("List the files."))));
        assert!(matches!(out.events.as_slice(), [Event::Child { .. }, Event::Added { entry: Entry::Subagent { .. }, .. }]), "{out:?}");
        agent.feed(&tool_call("t1", "echo done", "completed"));
        agent.feed(&on("s1", spawned("c2", "Plan", None)));
        agent.feed(&on("s1", spawned("c3", "Review", None)));
        let entries = agent.entries();
        let [.., said, first, Entry::Tool { .. }, second, third] = entries.as_slice() else {
            panic!("{entries:?}")
        };
        assert_eq!((said, first), (&Entry::agent("I'll look.".to_owned()), &started(1)));
        assert_eq!((second, third), (&started(2), &started(3)));
        // Its end adds nothing.
        agent.feed(&on("s1", state("c1", "completed")));
        assert_eq!(marks(&agent.s.transcript).len(), 3);
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// The spec's "Resumed twice": each resume, under the held id or a
    /// generation of it, is a message with the task it sent, where it
    /// happened, and never a second start.
    #[test]
    fn each_resume_is_a_message_with_its_own_task_where_it_happened() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        agent.feed(&on("s1", state("c1", "completed")));
        let out = agent.feed(&on("s1", spawned("c1:generation:2", "List files in directory", Some("How many?"))));
        assert!(matches!(out.events.as_slice(), [Event::Child { .. }, Event::Added { entry: Entry::SubagentMessage { .. }, .. }]), "{out:?}");
        agent.feed(&on("s1", text("again")));
        agent.feed(&on("s1", spawned("c1:generation:3", "Count", None)));
        // One still running, by its own id.
        agent.feed(&on("s1", spawned("c1", "Once more", None)));
        let entries = agent.entries();
        let [.., start, first, said, second, third] = entries.as_slice() else {
            panic!("{entries:?}")
        };
        assert_eq!((start, first), (&started(1), &messaged(1, "List files in directory")));
        assert_eq!(*said, Entry::agent("again".to_owned()));
        assert_eq!((second, third), (&messaged(1, "Count"), &messaged(1, "Once more")));
        assert_eq!(agent.s.transcript.child(ThreadId(1)).map(|child| child.name.as_str()), Some("lister"));
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// Its task is cleaned and cut as a record's is, and an empty one is
    /// none.
    #[test]
    fn a_messages_task_is_bounded_and_an_empty_one_is_none() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        let resume = |name: &str, task: &str| on("s1", json!({"sessionUpdate": "subagent_spawned",
            "subagentSessionId": "c1:generation:2", "name": name, "task": task, "capabilities": {}}));
        agent.feed(&resume("again", ""));
        let long = format!("\u{7}{}", "é".repeat(MAX_CHILD_TASK));
        agent.feed(&resume(&long, &long));
        let marks = marks(&agent.s.transcript);
        assert_eq!(marks[1], Entry::SubagentMessage { thread: ThreadId(1), task: None });
        let Entry::SubagentMessage { task: Some(task), .. } = &marks[2] else { panic!("{marks:?}") };
        assert_eq!(*task, child_field(&long, MAX_CHILD_TASK));
        assert!(task.starts_with("\u{fffd}é") && task.len() <= MAX_CHILD_TASK);
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// Nothing the server doesn't keep is marked: a generation of no held
    /// base, the conversation's own session, a muted replay's subagent or
    /// its generation, and a subagent past the bound.
    #[test]
    fn an_announcement_that_isnt_kept_marks_nothing() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("zz:generation:2", "Orphan", None)));
        agent.feed(&on("s1", spawned("s1", "Impostor", None)));
        agent.s.children.muted.insert("old".into());
        agent.feed(&on("s1", spawned("old", "Again", None)));
        assert!(marks(&agent.s.transcript).is_empty(), "{:?}", agent.entries());
        for n in 0..=MAX_CHILDREN {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        assert_eq!(marks(&agent.s.transcript).len(), MAX_CHILDREN);
        let mut muted = Agent::muted_load();
        muted.feed(&on("s1", spawned("old", "Explore", None)));
        muted.feed(&on("s1", spawned("old:generation:2", "Again", None)));
        assert!(marks(&muted.s.transcript).is_empty(), "{:?}", muted.entries());
    }

    /// A nested subagent's start and messages are its parent's, in the
    /// parent's log, whichever session resumes it.
    #[test]
    fn a_nested_subagents_entries_are_in_its_parents_log() {
        let mut agent = Agent::ready();
        agent.turn("nest");
        agent.feed(&on("s1", spawned("c1", "Outer", None)));
        let out = agent.feed(&on("c1", spawned("c2", "Inner", None)));
        assert!(out.threads.iter().any(|(thread, event)| *thread == ThreadId(1)
            && matches!(event, Event::Added { entry: Entry::Subagent { thread: ThreadId(2) }, .. })), "{out:?}");
        agent.feed(&on("c1", spawned("c2:generation:2", "Again", None)));
        agent.feed(&on("s1", spawned("c2:generation:3", "From main", None)));
        assert_eq!(marks(&agent.s.transcript), [started(1)]);
        assert_eq!(marks(child_log(&agent, 1)), [started(2), messaged(2, "Again"), messaged(2, "From main")]);
        assert!(marks(child_log(&agent, 2)).is_empty());
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// A message streamed across a spawn or a resume goes on in a new entry
    /// after it, as across a tool call. So does the subagent's own across
    /// its resume: what it says next answers the new message.
    #[test]
    fn a_message_streamed_across_a_spawn_or_a_resume_continues_after_it() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", text("one")));
        agent.feed(&on("s1", spawned("c1", "lister", None)));
        agent.feed(&on("s1", text("two")));
        agent.feed(&on("c1", text("Three")));
        agent.feed(&on("s1", text(" more")));
        agent.feed(&on("c1", text(" files.")));
        agent.feed(&on("s1", spawned("c1:generation:2", "Again", None)));
        agent.feed(&on("c1", text("One folder.")));
        agent.feed(&on("s1", text("three")));
        let entries = agent.entries();
        let said = |text: &str| Entry::agent(text.to_owned());
        assert_eq!(
            entries[entries.len() - 5..],
            [said("one"), started(1), said("two more"), messaged(1, "Again"), said("three")]
        );
        let own: Vec<Entry> = child_log(&agent, 1).entries().map(|(_, entry)| entry.clone()).collect();
        assert_eq!(own, [said("Three files."), said("One folder.")]);
    }

    /// A rewind cuts the entries from its point on and keeps the earlier
    /// ones, the record and log of each subagent staying either way.
    #[test]
    fn a_rewind_keeps_the_entries_before_its_point_with_their_logs() {
        let mut agent = Agent::managing();
        agent.feed(&on("s1", spawned("c1", "Before", None)));
        let id = agent.turn("three");
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c3",
            "capabilities": {"fork": {}, "rewind": {}},
            "anchor": {"type": "agent_message", "messageId": "m2", "position": "after"}})));
        agent.feed(&on("s1", spawned("c1:generation:2", "Again", None)));
        agent.feed(&on("s1", spawned("c2", "After", None)));
        agent.end(id, "end_turn");
        assert_eq!(marks(&agent.s.transcript), [started(1), messaged(1, "Again"), started(2)]);
        let entry = agent.user_entry("three");
        assert_eq!(agent.cmd(Command::Rewind { req: 7, entry }).reply, Some(Ok(())));
        let id = agent.last("_session/rewind")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"rewound": true})));
        assert_eq!(marks(&agent.s.transcript), [started(1)]);
        for thread in [1, 2] {
            assert!(agent.s.thread_log(ThreadId(thread)).is_some(), "{thread}: its conversation still opens");
        }
        assert_eq!(agent.round_trip(), agent.s);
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
        children.sessions.insert("c1".into(), announced(1));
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
        agent.feed(&on("c1", text("Found three.")));
        agent.feed(&child_permission("c1", 31));
        rewind(&mut agent);
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!(child.state, ChildState::Ended { end: ChildEnd::Disconnected });
        assert!(agent.s.children.sessions.is_empty());
        // Its log stays to be read (`agents-breadcrumb-menus`, decision 5),
        // its request answered cancelled.
        let log = agent.s.thread_log(ThreadId(1)).expect("its log");
        assert!(log.entries().any(|(_, entry)| *entry == Entry::agent("Found three.".to_owned())));
        assert!(log.entries().any(|(_, entry)| matches!(
            entry,
            Entry::Permission { outcome: Some(PermissionOutcome::Cancelled), .. }
        )));
        assert!(agent.s.asks().is_empty());
        assert_eq!(agent.round_trip(), agent.s);
        // The agent's id names it no more, for its text or a new subagent.
        let before = log.clone();
        let out = agent.feed(&on("c1", text("late")));
        assert!(out.events.is_empty() && out.threads.is_empty());
        agent.feed(&on("s1", spawned("c1", "Again", None)));
        assert!(agent.s.transcript.child(ThreadId(2)).is_some(), "thread ids go on");
        agent.feed(&on("c1", text("new")));
        assert_eq!(agent.s.thread_log(ThreadId(1)), Some(&before));
    }

    /// Rewinds the managing agent's conversation to its second prompt.
    fn rewind(agent: &mut Agent) {
        let entry = agent.user_entry("two");
        assert_eq!(agent.cmd(Command::Rewind { req: 7, entry }).reply, Some(Ok(())));
        let id = agent.last("_session/rewind")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"rewound": true})));
    }

    /// Subagents a rewind left behind count among the 64, and their full
    /// logs are the first made short.
    #[test]
    fn the_subagents_a_rewind_leaves_behind_count_and_give_up_their_full_logs() {
        let mut agent = Agent::managing();
        for n in 1..=4 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        rewind(&mut agent);
        assert_eq!((agent.s.children.held(), agent.s.children.full_logs()), (4, 4));
        agent.feed(&on("s1", spawned("d1", "New", None)));
        assert_eq!((size(&agent, 1), size(&agent, 5)), (LogSize::Short, LogSize::Full));
        for n in 2..=MAX_CHILDREN {
            agent.feed(&on("s1", spawned(&format!("d{n}"), "New", None)));
        }
        assert_eq!(agent.s.children.held(), MAX_CHILDREN);
        assert_eq!(agent.s.transcript.children().len(), MAX_CHILDREN);
        assert!(agent.notices().iter().any(|notice| notice.contains("more than 64 subagents")));
        assert_eq!(agent.round_trip(), agent.s);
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
            TurnState::failed("the agent stopped reporting this subagent")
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

    /// `agents-breadcrumb-menus` task 2.3: a fifth subagent takes a full
    /// log, the one that ended first keeping the end of its own.
    #[test]
    fn a_fifth_log_makes_the_log_of_the_child_that_ended_first_short() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 1..=4 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        // c2's log: five messages of 100 KiB, the last the end of the scenario
        // "Made short".
        for n in 0..5 {
            agent.feed(&on("c2", json!({"sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "x"}})));
            agent.feed(&on("c2", text(&format!("{n}{}the end", "y".repeat(100 * 1024)))));
        }
        agent.feed(&on("s1", state("c2", "completed")));
        agent.feed(&on("s1", state("c1", "completed")));
        assert!(child_log(&agent, 2).encoded_len() > 500 * 1024);
        let out = agent.feed(&on("s1", spawned("c5", "Fifth", None)));
        assert_eq!((size(&agent, 5), size(&agent, 1)), (LogSize::Full, LogSize::Full));
        assert_eq!(size(&agent, 2), LogSize::Short, "c2 ended first");
        let entries: Vec<Entry> = child_log(&agent, 2).entries().map(|(_, entry)| entry.clone()).collect();
        assert!(matches!(entries.as_slice(), [Entry::Agent { text, .. }]
            if text.ends_with("the end") && text.len() > 47 * 1024), "{} entries", entries.len());
        assert!(child_log(&agent, 2).encoded_len() <= SHORT_LOG_TRIM_TO);
        // A client watching it is told: the older entries go, then the cut.
        let told: Vec<&str> = out.threads.iter().filter(|(of, _)| *of == ThreadId(2)).map(|(_, e)| e.kind()).collect();
        assert_eq!(told, ["trimmed", "cut"]);
        // How many went is the first held entry's number less one.
        let first = child_log(&agent, 2).entries().next().map(|(id, _)| id.0 - 1);
        assert_eq!(first, Some(child_log(&agent, 2).dropped()));
        agent.feed(&on("s1", spawned("c6", "Sixth", None)));
        assert_eq!((size(&agent, 1), size(&agent, 6)), (LogSize::Short, LogSize::Full));
        assert_eq!(agent.s.children.full_logs(), MAX_FULL_LOGS);
    }

    /// With four full logs' subagents all running, a fifth has a short log:
    /// its text and its requests are kept as any other's.
    #[test]
    fn a_fifth_while_four_run_starts_with_a_short_log_and_stays_so() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 1..=4 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", Some("hello"))));
        }
        agent.feed(&on("s1", spawned("c5", "Fifth", Some(&"p".repeat(20 * 1024)))));
        assert_eq!(size(&agent, 5), LogSize::Short);
        let relayed = |agent: &Agent| match child_log(agent, 5).entries().next() {
            Some((_, Entry::Relayed { text })) => text.len(),
            other => panic!("{other:?}"),
        };
        assert_eq!(relayed(&agent), SHORT_ENTRY_LIMIT);
        agent.feed(&on("c5", text("kept")));
        assert!(child_log(&agent, 5).entries().any(|(_, entry)| *entry == Entry::agent("kept".to_owned())));
        // Streamed text past its entries' bound goes on in new ones.
        agent.feed(&on("c5", text(&"z".repeat(20 * 1024))));
        let said = child_log(&agent, 5).entries().filter(|(_, entry)| matches!(entry, Entry::Agent { .. })).count();
        assert_eq!(said, 2);
        agent.feed(&child_permission("c5", 9));
        assert_eq!(agent.s.asks().len(), 1, "its request waits on the person");
        assert_eq!(*agent.turn_state(), TurnState::Working);
        for n in 1..=4 {
            assert_eq!(size(&agent, n), LogSize::Full, "the four keep theirs");
            assert_eq!(child_log(&agent, n).entries().count(), 1);
        }
        // Resumed, with room for a full log, it keeps the short one.
        agent.feed(&on("s1", state("c1", "completed")));
        agent.feed(&on("s1", state("c5", "completed")));
        agent.feed(&on("s1", spawned("c5:generation:2", "Fifth", None)));
        assert_eq!(size(&agent, 5), LogSize::Short);
        agent.feed(&on("c5:generation:2", text(&"w".repeat(100 * 1024))));
        assert!(child_log(&agent, 5).encoded_len() <= SHORT_LOG_LIMIT);
        assert!(matches!(child_log(&agent, 5).entries().last(), Some((_, Entry::Agent { text, .. })) if text.ends_with('w')));
    }

    #[test]
    fn a_threads_log_is_given_while_its_record_is_held() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        for n in 1..=5 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", Some("hello"))));
        }
        let entries = |log: &Transcript| log.entries().map(|(_, entry)| entry.clone()).collect::<Vec<_>>();
        for n in 1..=5 {
            let kept = agent.s.thread_log(ThreadId(n)).expect("a log");
            assert_eq!(entries(kept), [Entry::Relayed { text: "hello".into() }]);
        }
        assert_eq!(agent.s.thread_log(ThreadId(6)), None);
        // A new conversation takes the records, so no thread is known.
        agent.end(id, "end_turn");
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        let id = agent.last("session/new")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        assert_eq!(agent.s.thread_log(ThreadId(1)), None);
        assert_eq!(agent.s.children.held(), 0, "the clear took the logs with the records");
    }

    /// A request in entries a trim takes is answered cancelled, settled for
    /// the main conversation, and checkpointed before the answer is sent;
    /// the log says so, and the subagent runs again.
    #[test]
    fn a_request_trimmed_away_is_answered_cancelled_and_settled() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 1..=5 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        agent.feed(&child_permission("c5", 4));
        let mut settled = None;
        for _ in 0..8 {
            let out = agent.feed(&on("c5", text(&"y".repeat(15 * 1024))));
            if !out.asks.is_empty() {
                assert_eq!(out.checkpoint, Some(Moment::Permission));
                assert!(settled.replace(out.asks).is_none(), "settled once");
            }
        }
        assert!(matches!(settled.as_deref(), Some([Event::AskSettled { thread: ThreadId(5), .. }])));
        assert!(agent.s.rpc.child_waiting(ThreadId(5)).next().is_none());
        let answers: Vec<&Value> = agent.sent.iter().filter(|line| line["id"] == json!(4)).collect();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0]["result"]["outcome"]["outcome"], "cancelled");
        assert!(child_log(&agent, 5).entries().any(|(_, entry)| matches!(entry, Entry::Notice { text, .. }
            if text.contains("left the log and were answered cancelled"))));
        assert_eq!(agent.s.transcript.child(ThreadId(5)).map(|c| c.state.clone()), Some(ChildState::Running));
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// A request larger than its log's mark is cut, stays pending with
    /// every option, and is answered by the person as any other.
    #[test]
    fn a_request_cut_to_its_logs_mark_still_waits_and_takes_its_answer() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 1..=5 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        let options: Vec<Value> = (0..16)
            .map(|n| json!({"optionId": format!("{n:02}{}", "\"".repeat(1000)), "name": "n".repeat(4000), "kind": "allow_once"}))
            .collect();
        let request = json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission",
            "params": {"sessionId": "c5", "toolCall": {"toolCallId": "t1", "title": format!("rm {}", "\"".repeat(60_000))},
            "options": options}});
        let out = agent.feed(&request.to_string());
        assert!(out.stdin.is_empty(), "nothing is answered by a cut");
        assert!(out.threads.iter().any(|(_, event)| matches!(event, Event::Cut { .. })));
        let [Event::Asked(ask)] = out.asks.as_slice() else {
            panic!("{} asks", out.asks.len())
        };
        assert_eq!(agent.round_trip(), agent.s);
        assert_eq!(agent.s.asks().len(), 1);
        let option = format!("03{}", "\"".repeat(1000));
        let out = agent.cmd(Command::AnswerSubagent { thread: ThreadId(5), entry: ask.entry, option: Some(option.clone()) });
        assert_eq!(out.reply, Some(Ok(())));
        let answer: Value = serde_json::from_slice(&out.stdin).expect("an answer");
        assert_eq!(answer["result"]["outcome"]["optionId"], json!(option));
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
        assert_eq!(size(&agent, 1), LogSize::Full);
    }

    /// The bound over a session of many children: after every step every
    /// one has a log within its size's limit, at most four of them full,
    /// which the harness checks too.
    #[test]
    fn many_busy_subagents_keep_every_log_within_its_bound() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 0..10 {
            let child = format!("c{n}");
            agent.feed(&on("s1", spawned(&child, "Worker", Some(&"p".repeat(200 * 1024)))));
            for _ in 0..8 {
                agent.feed(&on(&child, text(&"w".repeat(100 * 1024))));
                assert!(agent.s.children.full_logs() <= MAX_FULL_LOGS);
                assert!(agent.s.children.over().is_empty());
            }
            if n % 2 == 0 {
                agent.feed(&on("s1", state(&child, "completed")));
            }
        }
        assert_eq!(agent.s.transcript.children().len(), 10);
        for n in 1..=10 {
            assert!(matches!(child_log(&agent, n).entries().last(), Some((_, Entry::Agent { .. }))), "{n} kept its end");
        }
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

    /// `agents-breadcrumb-menus` decision 5: a call too large for its log's
    /// mark is cut to the end of its output, and what pointed into it goes
    /// on: the output still open takes the command's later text, in its new
    /// place, and an unchanged diff sent again isn't taken for one held.
    #[test]
    fn a_cut_call_keeps_its_open_output_and_takes_its_later_updates() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 1..=5 {
            agent.feed(&on("s1", spawned(&format!("c{n}"), "Worker", None)));
        }
        let old: String = (0..400).map(|n| format!("{n}{}\n", "o".repeat(150))).collect();
        let diff = json!({"type": "diff", "path": "/w/a.rs", "oldText": old, "newText": old.replace('o', "n")});
        let content = json!([diff, {"type": "terminal", "terminalId": "term"}]);
        agent.feed(&on("c5", json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Run",
            "kind": "execute", "status": "in_progress", "content": content})));
        let write = |data: String| on("c5", json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1",
            "_meta": {"terminal_output_delta": {"terminal_id": "term", "data": data}}}));
        let call = |agent: &Agent| match child_log(agent, 5).entries().last() {
            Some((_, Entry::Tool { content, more, title, status, .. })) => {
                (content.clone(), *more, title.clone(), *status)
            }
            other => panic!("{other:?}"),
        };
        let out = agent.feed(&write("first\n".into()));
        let cut = out.threads.iter().any(|(_, event)| matches!(event, Event::Cut { .. }))
            || !matches!(call(&agent).0.first(), Some(ToolItem::Diff(_)));
        assert!(cut, "the diff alone passes the mark");
        for n in 0..40 {
            agent.feed(&write(format!("{n} {}\n", "x".repeat(2000))));
        }
        let (content, more, title, status) = call(&agent);
        assert!(matches!(content.as_slice(), [ToolItem::Output(output)] if output.text.contains("39 xxx")), "{more}");
        assert!(more >= 1, "it says the diff was left out");
        assert_eq!((title.as_str(), status), ("Run", ToolStatus::InProgress));
        assert_eq!(agent.round_trip(), agent.s);
        // The same diff again is a diff again, not an item long gone.
        agent.feed(&on("c5", json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1",
            "content": [{"type": "diff", "path": "/w/a.rs", "oldText": "a\n", "newText": "b\n"}]})));
        assert!(matches!(call(&agent).0.as_slice(), [ToolItem::Diff(_)]));
    }

    #[test]
    fn a_full_logs_newest_entry_past_its_mark_is_cut_and_not_dropped() {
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
        let log = child_log(&agent, 1);
        assert!(log.encoded_len() <= CHILD_LOG_TRIM_TO, "{}", log.encoded_len());
        let entries: Vec<&Entry> = log.entries().map(|(_, entry)| entry).collect();
        assert!(matches!(entries.as_slice(), [Entry::Tool { title, status: ToolStatus::Completed, more, .. }]
            if title == "Read" && *more >= 1), "{} entries", entries.len());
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

    /// `agents-antigravity-steps`: a subagent's `update_steps` is a plan
    /// of its log, where its ACP plan would be, and has no row.
    #[test]
    fn a_subagents_update_steps_is_a_plan_of_its_log_and_has_no_row() {
        let mut agent = Agent::antigravity();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Planner", None)));
        let call = |id: &str, list: Value| {
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "name": "update_steps", "status": "in_progress",
                "kind": "other", "title": "Run update_steps", "rawInput": {"steps": list}})
        };
        let two = json!([{"title": "Read it", "status": "in_progress"}, {"title": "Fix it", "status": "pending"}]);
        agent.feed(&on("c1", call("t1", two)));
        let log = child_log(&agent, 1);
        assert_eq!(log.plans().len(), 1);
        assert_eq!(log.plans()[0].id, super::super::plans::STEPS_PLAN);
        assert!(log.entries().all(|(_, entry)| !matches!(entry, Entry::Tool { .. })));
        assert!(agent.s.transcript.plans().is_empty(), "not the main log's");
        agent.feed(&on("c1", call("t2", json!([]))));
        assert!(child_log(&agent, 1).plans().is_empty());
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
