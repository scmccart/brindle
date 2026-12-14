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
    Child, ChildEnd, ChildLog, ChildState, Event, NoticeLevel, NoticeWeight, StopReason, Thread, ThreadId,
    Transcript, TurnState, clean,
};

use crate::acp::forms::{SpawnForm, ToolDetail, Update};
use crate::acp::limits::{
    CHILD_ENTRY_LIMIT, MAX_CHILD_NAME, MAX_CHILD_TASK, MAX_CHILDREN, MAX_OTHER_NAME, MAX_SESSION_ID,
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

/// One announced child session: its thread, and its log while kept.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::acp) struct Announced {
    pub(in crate::acp) thread: ThreadId,
    pub(in crate::acp) log: Option<ThreadLog>,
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
}

impl Default for Children {
    fn default() -> Self {
        Self {
            sessions: BTreeMap::new(),
            next: ThreadId::FIRST,
            muted: BTreeSet::new(),
        }
    }
}

impl Children {
    /// The thread of child session `session`, when announced.
    pub(in crate::acp) fn thread(&self, session: &str) -> Option<ThreadId> {
        self.sessions.get(session).map(|announced| announced.thread)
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

    /// Remembers a child session a muted replay announced, within
    /// [`MAX_CHILDREN`].
    pub(in crate::acp) fn mute(&mut self, session: String) {
        if self.muted.len() < MAX_CHILDREN {
            self.muted.insert(session);
        }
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
    /// resumed generation) takes the name and task again and runs again.
    pub(super) fn subagent_spawned(&mut self, from: Thread, form: SpawnForm) {
        if !usable_session(&form.child) {
            return;
        }
        let name = child_field(&form.name, MAX_CHILD_NAME);
        let task = child_field(&form.task, MAX_CHILD_TASK);
        if let Some(thread) = self.child_of(&form.child) {
            let Some(held) = self.s.transcript.child(thread) else {
                return;
            };
            let child = Child {
                name,
                task,
                state: ChildState::Running,
                ..held.clone()
            };
            self.set_child(child);
            self.child_turn(thread, TurnState::Working);
            return;
        }
        if self.s.children.sessions.len() >= MAX_CHILDREN {
            return;
        }
        let thread = self.s.children.next;
        self.s.children.next = thread.next();
        self.s.children.sessions.insert(
            form.child,
            Announced {
                thread,
                log: Some(ThreadLog::new()),
            },
        );
        self.set_child(Child {
            thread,
            parent: from.child(),
            name,
            task,
            call: None,
            state: ChildState::Running,
            log: ChildLog::Kept,
        });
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
        self.child_turn(thread, turn);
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
            // A subagent's own plans and tasks are kept from tasks 3.3
            // and 3.4 (decisions 3 and 7).
            Update::Plan(_) | Update::TaskSpawned(_) | Update::TaskProgress(_) | Update::TaskState { .. } => {}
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

    use super::super::harness::*;
    use super::super::*;
    use super::*;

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
    fn a_spawn_again_runs_the_child_again_with_its_new_name() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", spawned("c1", "Explore", None)));
        agent.feed(&on("s1", state("c1", "completed")));
        agent.feed(&on("s1", spawned("c1", "Explore again", None)));
        let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
        assert_eq!((child.name.as_str(), &child.state), ("Explore again", &ChildState::Running));
        assert_eq!(*child_log(&agent, 1).turn(), TurnState::Working);
        assert_eq!(agent.s.transcript.children().len(), 1, "the same thread");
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
}
