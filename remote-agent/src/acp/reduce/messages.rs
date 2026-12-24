//! Whom a call of the agent's sent a message (OpenSpec change
//! `agents-messaged-line-from-call`). Claude reports its SendMessage tool as
//! a call like any, whose input names the subagent; the call is given the
//! subagent as a hint ([`ToolHint::Message`]), which the client draws as its
//! Messaged line. Only structured fields say it: the tool's name, and the
//! recipient, the subagent's first name or its session id, as the input
//! says which. Where none or several held subagents answer to it, the call
//! names none.
//!
//! Claude may then resume the subagent, or not: it queues a message to one
//! that works, and a load replays no resume. So the calls wait here for
//! their resumes, whose message is shown already and which then add no entry
//! of their own (decision 3).
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::{BTreeMap, VecDeque};

use brindle_transcript::{AgentTurn, Child, Entry, EntryId, Event, Thread, ThreadId, ToolHint, ToolStatus, Transcript};

use crate::acp::forms::{MessageForm, Recipient, Said, ToolDetail};
use crate::acp::limits::{MAX_CHILD_TASK, MAX_MESSAGE_CALLS};

use super::children::{Children, child_field};
use super::{Step, running};

/// A SendMessage call, in whichever log it is, and what its input said,
/// which comes after the call does: the recipient, the subagent it named
/// then, and the message, as a subagent's task is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MessageCall {
    log: Thread,
    call: EntryId,
    /// None before the input, and for a call read back from a log, which
    /// says only whom that was.
    asked: Option<Recipient>,
    to: Option<ThreadId>,
    text: Option<String>,
}

/// The calls whose input or resume may still come, oldest first, at most
/// [`MAX_MESSAGE_CALLS`]. Memory only: what a call named is in its entry,
/// and a core restart reads the calls still at work back from the logs
/// ([`MessageCalls::read`]). Always equal, as `DiffMemo` is, so a restored
/// session equals the live one it came from.
#[derive(Debug, Clone, Default)]
pub(in crate::acp) struct MessageCalls(VecDeque<MessageCall>);

impl PartialEq for MessageCalls {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl MessageCalls {
    /// The calls in the logs restored that named a subagent and are still at
    /// work, in a turn that is: their resume may still come. A completed
    /// one's may have come already, which no log says, so it waits for none.
    pub(in crate::acp) fn read(main: &Transcript, children: &Children) -> Self {
        let mut calls = Self::default();
        calls.read_log(Thread::Main, main);
        for announced in children.sessions.values() {
            calls.read_log(Thread::Child(announced.thread), &announced.log.transcript);
        }
        calls
    }

    fn read_log(&mut self, log: Thread, transcript: &Transcript) {
        if !running(transcript.turn()) && transcript.agent_turn() == AgentTurn::Idle {
            return;
        }
        let mut open: BTreeMap<&str, MessageCall> = BTreeMap::new();
        for (id, entry) in transcript.entries() {
            if let Entry::Tool { call, hint, status, .. } = entry {
                open.remove(call.as_str());
                if let Some(ToolHint::Message { thread, text }) = hint
                    && unfinished(*status)
                {
                    let held = MessageCall { log, call: id, asked: None, to: Some(*thread), text: Some(text.clone()) };
                    open.insert(call, held);
                }
            } else if let Some(call) = refused_call(entry) {
                open.remove(call);
            }
        }
        let mut open: Vec<MessageCall> = open.into_values().collect();
        open.sort_by_key(|held| held.call);
        for held in open {
            self.hold(held);
        }
    }

    fn hold(&mut self, held: MessageCall) {
        if self.0.len() >= MAX_MESSAGE_CALLS {
            self.0.pop_front();
        }
        self.0.push_back(held);
    }

    /// A SendMessage call opened as entry `call` of `log`.
    pub(super) fn opened(&mut self, log: Thread, call: EntryId) {
        self.hold(MessageCall { log, call, asked: None, to: None, text: None });
    }

    /// The call sent nothing: it failed, or was refused.
    pub(super) fn unsent(&mut self, log: Thread, call: EntryId) {
        self.0.retain(|held| (held.log, held.call) != (log, call));
    }

    /// `log`'s entries through `through` left it.
    pub(super) fn forget_through(&mut self, log: Thread, through: EntryId) {
        self.0.retain(|held| held.log != log || held.call > through);
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// What a call's input says, `now` being the subagent its recipient
    /// names at this moment: decided once a recipient is first named, so a
    /// namesake that comes later changes nothing, and again only when
    /// another is. The hint the call gets, when it names one.
    fn said(&mut self, log: Thread, call: EntryId, form: MessageForm, now: Option<ThreadId>) -> Option<ToolHint> {
        let held = self.0.iter_mut().find(|held| (held.log, held.call) == (log, call))?;
        let decided = match &held.asked {
            Some(asked) => *asked == form.to,
            None => held.to.is_some(),
        };
        if !decided {
            held.to = now;
        }
        held.asked = Some(form.to);
        held.text = Some(form.text.clone());
        held.to.map(|thread| ToolHint::Message { thread, text: form.text })
    }

    /// Whether a call sent subagent `thread` the message `text` that now
    /// resumes it: the oldest such call, which waits no longer.
    pub(super) fn take(&mut self, thread: ThreadId, text: &str) -> bool {
        let sent = |held: &MessageCall| held.to == Some(thread) && held.text.as_deref() == Some(text);
        match self.0.iter().position(sent) {
            Some(at) => self.0.remove(at).is_some(),
            None => false,
        }
    }
}

/// The one held subagent `to` names: by its first name, over every record,
/// those a rewind left behind included, or by the child session it was
/// announced under. None for no such one, or for several of the name.
fn recipient(records: &[Child], children: &Children, to: &Recipient) -> Option<ThreadId> {
    match to {
        Recipient::Name(name) => {
            let mut named = records.iter().filter(|child| child.name == *name).map(|child| child.thread);
            named.next().filter(|_| named.next().is_none())
        }
        Recipient::Session(id) => children.sessions.get(id).map(|announced| announced.thread),
    }
}

fn unfinished(status: ToolStatus) -> bool {
    match status {
        ToolStatus::Pending | ToolStatus::InProgress => true,
        ToolStatus::Completed | ToolStatus::Failed => false,
    }
}

/// The call that permission request `entry` was refused for, or cancelled.
fn refused_call(entry: &Entry) -> Option<&str> {
    let Entry::Permission { call: Some(call), options, outcome: Some(outcome), .. } = entry else { return None };
    outcome.refused(options).then_some(call)
}

impl Step<'_> {
    /// Forgets the calls that `event`, just applied to `thread`'s log, says
    /// sent nothing (decision 3): the one whose request was refused or
    /// cancelled, and, once the turn is over, those it left unfinished.
    pub(super) fn messages_unsent(&mut self, thread: Thread, event: &Event) {
        if self.s.children.messages.0.is_empty() {
            return;
        }
        if let Event::Answered { id, .. } = event {
            let refused = self.entry_in(thread, *id).and_then(refused_call).and_then(|call| self.tool(thread, call));
            if let Some(call) = refused {
                self.s.children.messages.unsent(thread, call);
            }
            return;
        }
        let over = matches!(event, Event::Turn { state } if !running(state))
            || matches!(event, Event::AgentTurn { state: AgentTurn::Idle });
        if !over {
            return;
        }
        let mut calls = std::mem::take(&mut self.s.children.messages);
        calls.0.retain(|held| {
            let left = |entry: &Entry| matches!(entry, Entry::Tool { status, .. } if unfinished(*status));
            held.log != thread || !self.entry_in(thread, held.call).is_some_and(left)
        });
        self.s.children.messages = calls;
    }

    /// Gives entry `entry` of `thread`'s log the subagent it messaged as
    /// its hint, once `detail` brings its input. Nothing the agent says a
    /// call is takes the place of that.
    pub(super) fn message_hint(&mut self, thread: Thread, entry: EntryId, detail: &mut ToolDetail) {
        let sent = match std::mem::take(&mut detail.message) {
            Said::Is(MessageForm { to, text }) => {
                let now = recipient(self.s.transcript.children(), &self.s.children, &to);
                let form = MessageForm { to, text: child_field(&text, MAX_CHILD_TASK) };
                self.s.children.messages.said(thread, entry, form, now)
            }
            Said::Nothing | Said::Unreadable => None,
        };
        let named = matches!(self.entry_in(thread, entry), Some(Entry::Tool { hint: Some(ToolHint::Message { .. }), .. }));
        if sent.is_some() || named {
            detail.hint = sent;
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    const MAIN: Thread = Thread::Main;

    fn form(name: &str, text: &str) -> MessageForm {
        MessageForm { to: Recipient::Name(name.into()), text: text.into() }
    }

    fn hint(thread: u32, text: &str) -> ToolHint {
        ToolHint::Message { thread: ThreadId(thread), text: text.into() }
    }

    /// The recipient is decided when it is first named, and again only when
    /// another is; the text is the latest input's.
    #[test]
    fn a_recipient_is_decided_once_and_the_text_follows_the_input() {
        let mut calls = MessageCalls::default();
        calls.opened(MAIN, EntryId(5));
        let one = Some(ThreadId(1));
        assert_eq!(calls.said(MAIN, EntryId(5), form("lister", "Co"), one), Some(hint(1, "Co")));
        assert_eq!(calls.said(MAIN, EntryId(5), form("lister", "Count"), None), Some(hint(1, "Count")), "a namesake since");
        assert_eq!(calls.said(MAIN, EntryId(5), form("sorter", "Count"), Some(ThreadId(2))), Some(hint(2, "Count")));
        // None then stays none, whoever takes the name later.
        calls.opened(MAIN, EntryId(6));
        assert_eq!(calls.said(MAIN, EntryId(6), form("lister", "Go"), None), None);
        assert_eq!(calls.said(MAIN, EntryId(6), form("lister", "Go"), one), None);
        // A call that isn't held: another tool's, or another log's entry 5.
        assert_eq!(calls.said(MAIN, EntryId(7), form("lister", "Go"), one), None);
        assert_eq!(calls.said(Thread::Child(ThreadId(1)), EntryId(5), form("lister", "Go"), one), None);
    }

    /// A resume takes the oldest call to its subagent with its text, once.
    #[test]
    fn each_resume_takes_one_call_of_its_own_text() {
        let mut calls = MessageCalls::default();
        for (call, name, text) in [(5, "a", "Count"), (6, "a", "Sort"), (7, "a", "Count"), (8, "b", "Count")] {
            calls.opened(MAIN, EntryId(call));
            calls.said(MAIN, EntryId(call), form(name, text), Some(ThreadId(if name == "a" { 1 } else { 2 })));
        }
        calls.opened(MAIN, EntryId(9));
        let left = |calls: &MessageCalls| calls.0.iter().map(|held| held.call.0).collect::<Vec<_>>();
        assert!(calls.take(ThreadId(1), "Count"));
        assert_eq!(left(&calls), [6, 7, 8, 9]);
        assert!(!calls.take(ThreadId(1), "Other") && !calls.take(ThreadId(3), "Count"));
        assert!(calls.take(ThreadId(1), "Count") && !calls.take(ThreadId(1), "Count"));
        assert_eq!(left(&calls), [6, 8, 9]);
        calls.unsent(MAIN, EntryId(6));
        assert!(!calls.take(ThreadId(1), "Sort"));
    }

    #[test]
    fn the_calls_held_are_bounded_oldest_out_first_and_go_with_their_log() {
        let mut calls = MessageCalls::default();
        let child = Thread::Child(ThreadId(1));
        for call in 1..=MAX_MESSAGE_CALLS as u64 + 2 {
            calls.opened(if call % 2 == 0 { child } else { MAIN }, EntryId(call));
        }
        assert_eq!((calls.0.len(), calls.0[0].call), (MAX_MESSAGE_CALLS, EntryId(3)));
        calls.forget_through(MAIN, EntryId(5));
        assert_eq!(calls.0.iter().take(3).map(|held| held.call.0).collect::<Vec<_>>(), [4, 6, 7]);
        calls.clear();
        assert!(calls.0.is_empty());
    }

    // --- the reducer, from the traces of 2026-12-24 -------------------------

    fn on(session: &str, update: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})
            .to_string()
    }

    fn spawned(child: &str, name: &str, task: &str) -> String {
        on("s1", json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": child, "name": name, "task": task,
            "prompt": task, "capabilities": {}}))
    }

    fn ended(child: &str) -> String {
        on("s1", json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": child, "state": "completed"}))
    }

    /// A SendMessage call as Claude opens one, with no input yet.
    fn opens(session: &str, call: &str) -> String {
        on(session, json!({"_meta": {"claudeCode": {"toolName": "SendMessage"}}, "toolCallId": call,
            "sessionUpdate": "tool_call", "name": "SendMessage", "status": "pending", "title": "SendMessage",
            "kind": "other", "content": []}))
    }

    fn raw(kind: &str, to: &str, message: &str) -> Value {
        json!({"to": to, "message": message, "summary": "s", "type": "message", "recipient": to,
            "recipient_kind": kind, "content": "…"})
    }

    /// Its input, as Claude sends it after.
    fn input(session: &str, call: &str, raw: Value) -> String {
        on(session, json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "rawInput": raw}))
    }

    /// Its result, which is a text of JSON and is never read.
    fn answered(call: &str) -> String {
        on("s1", json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "completed", "content": [
            {"type": "content", "content": {"type": "text",
                "text": "{\"success\":true,\"message\":\"Message queued for delivery to lister at its next tool round\"}"}}]}))
    }

    /// The call `call` to `name` with `message`, opened and given its input.
    fn sends(agent: &mut Agent, call: &str, name: &str, message: &str) {
        agent.feed(&opens("s1", call));
        agent.feed(&input("s1", call, raw("name", name, message)));
    }

    /// A turn with subagent `a1`, `lister`, which has completed.
    fn listing() -> Agent {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&spawned("a1", "lister", "List the files"));
        agent.feed(&ended("a1"));
        agent
    }

    /// `log`'s calls and message entries, in order: a call's hint, when it
    /// has one, and an entry's subagent and task.
    fn lines(log: &Transcript) -> Vec<String> {
        log.entries()
            .filter_map(|(_, entry)| match entry {
                Entry::Tool { call, hint: Some(ToolHint::Message { thread, text }), .. } => {
                    Some(format!("{call} to {}: {text}", thread.0))
                }
                Entry::Tool { call, .. } => Some(call.clone()),
                Entry::SubagentMessage { thread, task } => {
                    Some(format!("message to {}: {}", thread.0, task.as_deref().unwrap_or("-")))
                }
                _ => None,
            })
            .collect()
    }

    fn main_lines(agent: &Agent) -> Vec<String> {
        lines(&agent.s.transcript)
    }

    /// Two messages in one turn: Claude resumes the subagent for the first
    /// and queues the second. Each call names it as soon as its input is
    /// read, and the resume adds nothing.
    #[test]
    fn two_messages_in_a_turn_with_one_resume_are_two_named_calls() {
        let mut agent = listing();
        agent.feed(&opens("s1", "t1"));
        assert_eq!(main_lines(&agent), ["t1"]);
        let out = agent.feed(&input("s1", "t1", raw("name", "lister", "Count them")));
        assert!(matches!(out.events.as_slice(), [Event::ToolChanged { hint: Some(ToolHint::Message { .. }), input: Some(_), .. }]), "{out:?}");
        agent.feed(&spawned("a1:generation:2", "List project folder files", "Count them"));
        agent.feed(&answered("t1"));
        sends(&mut agent, "t2", "lister", "Sort them");
        agent.feed(&answered("t2"));
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them", "t2 to 1: Sort them"]);
        assert_eq!(agent.round_trip(), agent.s);
        // Once more, by no call: its own entry.
        agent.feed(&spawned("a1:generation:3", "Again", "Count them"));
        assert_eq!(main_lines(&agent)[2..], ["message to 1: Count them"]);
        // The queued one's resume, after the turn, is that call's.
        let id = agent.prompt_id();
        agent.end(id, "end_turn");
        agent.feed(&spawned("a1:generation:4", "Again", "Sort them"));
        assert_eq!(main_lines(&agent).len(), 3);
    }

    /// By id beside two namesakes, whose name says neither.
    #[test]
    fn an_id_names_its_subagent_and_a_shared_name_names_none() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&spawned("a2", "twin", "One"));
        agent.feed(&spawned("a3", "twin", "Two"));
        agent.feed(&opens("s1", "t1"));
        agent.feed(&input("s1", "t1", raw("agent", "a3", "Count them")));
        agent.feed(&spawned("a3:generation:2", "Counter", "Count them"));
        assert_eq!(main_lines(&agent), ["t1 to 2: Count them"]);
        sends(&mut agent, "t2", "twin", "Sort them");
        agent.feed(&spawned("a2:generation:2", "Sorter", "Sort them"));
        assert_eq!(main_lines(&agent)[1..], ["t2", "message to 1: Sort them"], "both show: the safe side");
        // A name isn't looked up as an id, nor an id as a name, and an id
        // is the whole one it was announced under.
        for (n, raw) in [raw("name", "a3", "x"), raw("agent", "twin", "x"), raw("agent", "a3:generation:2", "x"), raw("agent", "a", "x")]
            .into_iter()
            .enumerate()
        {
            let call = format!("u{n}");
            agent.feed(&opens("s1", &call));
            agent.feed(&input("s1", &call, raw));
            assert_eq!(main_lines(&agent).last(), Some(&call));
        }
    }

    /// `session/load`: the subagent under a made-up id with its first name,
    /// each call with its input already in it, and no resume. By name it is
    /// told; by id it can't be.
    #[test]
    fn a_load_names_the_recipients_by_name_with_no_resume() {
        let mut agent = Agent::shown_load();
        let replayed = |call: &str, raw: Value| {
            on("s1", json!({"_meta": {"claudeCode": {"toolName": "SendMessage"}}, "toolCallId": call,
                "sessionUpdate": "tool_call", "name": "SendMessage", "status": "pending", "title": "SendMessage",
                "kind": "other", "content": [], "rawInput": raw}))
        };
        agent.feed(&chunk("user_message_chunk", "go"));
        agent.feed(&spawned("s1:replay-subagent:toolu_4", "lister", "List the files"));
        for (call, raw) in [("t1", raw("name", "lister", "Count them")), ("t2", raw("name", "lister", "Sort them")), ("t3", raw("agent", "a1", "Go"))] {
            agent.feed(&replayed(call, raw));
            agent.feed(&answered(call));
        }
        agent.feed(&chunk("user_message_chunk", "next"));
        agent.feed(&ended("s1:replay-subagent:toolu_4"));
        let id = agent.load_id();
        agent.feed(&result(id, json!(null)));
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them", "t2 to 1: Sort them", "t3"]);
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// A muted replay adds no call, and the kept log's keep what they
    /// named.
    #[test]
    fn a_muted_replay_changes_no_call() {
        let mut agent = Agent::muted_load();
        let before = agent.entries();
        agent.feed(&spawned("s1:replay-subagent:toolu_4", "lister", "List the files"));
        sends(&mut agent, "t1", "lister", "Count them");
        assert_eq!(agent.entries(), before);
    }

    /// An empty input, then one in parts, then a namesake: the call is the
    /// subagent's it first named, with the whole message.
    #[test]
    fn an_input_in_parts_and_a_later_namesake_keep_the_first_recipient() {
        let mut agent = listing();
        agent.feed(&opens("s1", "t1"));
        agent.feed(&input("s1", "t1", json!({})));
        agent.feed(&input("s1", "t1", json!({"to": "lister"})));
        assert_eq!(main_lines(&agent), ["t1"]);
        agent.feed(&input("s1", "t1", raw("name", "lister", "Count")));
        agent.feed(&spawned("a2", "lister", "Another"));
        agent.feed(&input("s1", "t1", raw("name", "lister", "Count them")));
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them"]);
        // One to a name nobody has yet stays unnamed when somebody takes it.
        sends(&mut agent, "t2", "sorter", "Go");
        agent.feed(&spawned("a3", "sorter", "Sort"));
        agent.feed(&input("s1", "t2", raw("name", "sorter", "Go")));
        assert_eq!(main_lines(&agent)[1..], ["t2"]);
    }

    /// The input may come with the request to allow the call.
    #[test]
    fn a_permission_requests_input_names_the_recipient() {
        let mut agent = listing();
        agent.feed(&opens("s1", "t1"));
        agent.feed(&json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission", "params": {"sessionId": "s1",
            "toolCall": {"toolCallId": "t1", "title": "SendMessage", "rawInput": raw("name", "lister", "Count them")},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}}).to_string());
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them"]);
    }

    /// A failed call sent nothing: a resume with its text is another's,
    /// whether or not it was named before it failed, and its entry keeps
    /// what it named for the client to weigh with its status.
    #[test]
    fn a_failed_call_stands_for_no_resume() {
        let mut agent = listing();
        sends(&mut agent, "t1", "lister", "Again");
        agent.feed(&tool_update("t1", "failed"));
        agent.feed(&spawned("a1:generation:2", "Again", "Again"));
        assert_eq!(main_lines(&agent), ["t1 to 1: Again", "message to 1: Again"]);
        // One that failed before its input names nothing.
        agent.feed(&opens("s1", "t2"));
        agent.feed(&tool_update("t2", "failed"));
        agent.feed(&input("s1", "t2", raw("name", "lister", "Again")));
        assert_eq!(main_lines(&agent)[2..], ["t2"]);
    }

    /// Another agent's call, another tool's, and one whose recipient is no
    /// subagent's name nor id name none.
    #[test]
    fn only_a_send_message_call_names_a_recipient() {
        let mut agent = listing();
        agent.feed(&tool_call("t1", "SendMessage", "pending"));
        agent.feed(&input("s1", "t1", raw("name", "lister", "Count them")));
        agent.feed(&opens("s1", "t2"));
        agent.feed(&input("s1", "t2", raw("session", "lister", "Count them")));
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        assert_eq!(main_lines(&agent), ["t1", "t2", "message to 1: Count them"]);
    }

    /// A subagent messages another: the line is in its own log, where the
    /// message was sent from, and the main log's isn't told again.
    #[test]
    fn a_subagents_own_call_names_its_recipient_in_its_log() {
        let mut agent = listing();
        agent.feed(&spawned("a2", "helper", "Help"));
        agent.feed(&opens("a2", "t1"));
        agent.feed(&input("a2", "t1", raw("name", "lister", "Count them")));
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        let log = &agent.s.children.log(ThreadId(2)).expect("its log").transcript;
        assert_eq!(lines(log), ["t1 to 1: Count them"]);
        assert!(main_lines(&agent).is_empty());
        // To the conversation it works for, which is no subagent.
        agent.feed(&opens("a2", "t2"));
        agent.feed(&input("a2", "t2", raw("name", "main", "Done")));
        assert_eq!(lines(&agent.s.children.log(ThreadId(2)).expect("its log").transcript)[1..], ["t2"]);
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// A nested subagent is messaged from the main conversation: the call
    /// says so there, and its parent's log is told only of a resume no call
    /// sent.
    #[test]
    fn a_nested_subagent_is_named_from_any_log() {
        let mut agent = listing();
        agent.feed(&on("a1", json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "a2", "name": "inner",
            "task": "t", "capabilities": {}})));
        sends(&mut agent, "t1", "inner", "Count them");
        agent.feed(&spawned("a2:generation:2", "Again", "Count them"));
        agent.feed(&spawned("a2:generation:3", "Again", "Count them"));
        assert_eq!(main_lines(&agent), ["t1 to 2: Count them"]);
        assert_eq!(lines(&agent.s.children.log(ThreadId(1)).expect("its log").transcript), ["message to 2: Count them"]);
    }

    /// The agent's own hint never takes the message's place, before or
    /// after it.
    #[test]
    fn a_message_outlasts_the_agents_own_hints() {
        let mut agent = listing();
        let titled = |call: &str| on("s1", json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
            "_meta": {"jetbrains": {"air": {"version": 1, "commandTitle": "Send it"}}}}));
        agent.feed(&opens("s1", "t1"));
        agent.feed(&titled("t1"));
        agent.feed(&input("s1", "t1", raw("name", "lister", "Count them")));
        agent.feed(&titled("t1"));
        agent.feed(&answered("t1"));
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them"]);
    }

    /// A message past what is kept is matched by what is kept of it, cut as
    /// the resume's task is.
    #[test]
    fn a_long_message_is_kept_as_a_task_is() {
        let mut agent = listing();
        let long = format!("\u{7}\r\n{}", "é\u{1}".repeat(MAX_CHILD_TASK));
        sends(&mut agent, "t1", "lister", &long);
        agent.feed(&spawned("a1:generation:2", "Again", &long));
        assert_eq!(main_lines(&agent), [format!("t1 to 1: {}", child_field(&long, MAX_CHILD_TASK))]);
    }

    /// A rewind that cuts the call takes its line, and one that keeps it
    /// keeps it; the subagents' ids name nothing after either.
    #[test]
    fn a_rewind_takes_a_calls_line_with_the_call() {
        let mut agent = Agent::managing();
        agent.feed(&spawned("a1", "lister", "List the files"));
        sends(&mut agent, "t1", "lister", "Count them");
        let id = agent.turn("three");
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c3",
            "capabilities": {"fork": {}, "rewind": {}},
            "anchor": {"type": "tool_call", "toolCallId": "t1", "position": "after"}})));
        sends(&mut agent, "t2", "lister", "Sort them");
        agent.end(id, "end_turn");
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them", "t2 to 1: Sort them"]);
        let entry = agent.user_entry("three");
        assert_eq!(agent.cmd(Command::Rewind { req: 7, entry }).reply, Some(Ok(())));
        let id = agent.last("_session/rewind")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"rewound": true})));
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them"]);
        assert!(agent.s.children.messages.0.is_empty());
        // The one left behind still has the name, as its record does.
        sends(&mut agent, "t3", "lister", "Again");
        agent.feed(&spawned("a4", "lister", "New"));
        sends(&mut agent, "t4", "lister", "Again");
        assert_eq!(main_lines(&agent)[1..], ["t3 to 1: Again", "t4"]);
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// A trim that takes the call takes it from those a resume is looked
    /// for among: the resume then adds its own entry.
    #[test]
    fn a_trimmed_call_stands_for_no_resume() {
        let mut agent = listing();
        sends(&mut agent, "t1", "lister", "Count them");
        while agent.s.transcript.entries().any(|(_, entry)| matches!(entry, Entry::Tool { .. })) {
            agent.feed(&said(&"y".repeat(1024 * 1024)));
        }
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        assert_eq!(main_lines(&agent), ["message to 1: Count them"]);
    }

    /// So does one that takes a subagent's own call, from its log.
    #[test]
    fn a_call_trimmed_from_a_subagents_log_stands_for_no_resume() {
        let mut agent = listing();
        agent.feed(&spawned("a2", "helper", "Help"));
        agent.feed(&opens("a2", "t1"));
        agent.feed(&input("a2", "t1", raw("name", "lister", "Count them")));
        let holds = |agent: &Agent| {
            let log = &agent.s.children.log(ThreadId(2)).expect("its log").transcript;
            log.entries().any(|(_, entry)| matches!(entry, Entry::Tool { .. }))
        };
        assert!(holds(&agent));
        while holds(&agent) {
            agent.feed(&on("a2", json!({"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "y".repeat(1024 * 1024)}})));
        }
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        assert_eq!(main_lines(&agent), ["message to 1: Count them"]);
    }

    /// A call that opens as failed sent nothing, its input already in it.
    #[test]
    fn a_call_that_opens_as_failed_stands_for_no_resume() {
        let mut agent = listing();
        agent.feed(&on("s1", json!({"_meta": {"claudeCode": {"toolName": "SendMessage"}}, "toolCallId": "t1",
            "sessionUpdate": "tool_call", "status": "failed", "title": "SendMessage", "kind": "other",
            "rawInput": raw("name", "lister", "Count them")})));
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        assert_eq!(main_lines(&agent), ["t1", "message to 1: Count them"]);
    }

    /// The request `id` to allow call `call`, its input in it.
    fn asks(session: &str, id: u64, call: &str, meta: Value) -> String {
        json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {"sessionId": session,
            "toolCall": {"_meta": meta, "toolCallId": call, "title": "SendMessage",
                "rawInput": raw("name", "lister", "Count them")},
            "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"}]}})
        .to_string()
    }

    /// Review S1: a call whose request was refused or cancelled sent
    /// nothing, so a resume with its text is another's; one that was
    /// allowed did.
    #[test]
    fn a_refused_call_stands_for_no_resume() {
        for (option, lines) in [
            (Some("yes"), &["t1 to 1: Count them"][..]),
            (Some("no"), &["t1 to 1: Count them", "message to 1: Count them"]),
            (None, &["t1 to 1: Count them", "message to 1: Count them"]),
        ] {
            let mut agent = listing();
            agent.feed(&opens("s1", "t1"));
            agent.feed(&asks("s1", 9, "t1", json!({})));
            let entry = agent.last_entry().0;
            assert_eq!(agent.cmd(Command::Answer { entry, option: option.map(Into::into) }).reply, Some(Ok(())));
            agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
            assert_eq!(main_lines(&agent), lines, "{option:?}");
        }
        // A subagent's own call, whose request its end cancels.
        let mut agent = listing();
        agent.feed(&spawned("a2", "helper", "Help"));
        agent.feed(&opens("a2", "t1"));
        agent.feed(&asks("a2", 9, "t1", json!({})));
        agent.feed(&ended("a2"));
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        assert_eq!(main_lines(&agent), ["message to 1: Count them"]);
    }

    /// Review S1: a call still unfinished when its turn ended was never
    /// known to be sent; one that completed was, and its resume may come
    /// after the turn.
    #[test]
    fn a_call_its_turn_left_unfinished_stands_for_no_resume() {
        let mut agent = listing();
        sends(&mut agent, "t1", "lister", "Count them");
        sends(&mut agent, "t2", "lister", "Sort them");
        agent.feed(&answered("t2"));
        let id = agent.prompt_id();
        agent.end(id, "cancelled");
        agent.feed(&spawned("a1:generation:2", "Again", "Sort them"));
        agent.feed(&spawned("a1:generation:3", "Again", "Count them"));
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them", "t2 to 1: Sort them", "message to 1: Count them"]);
    }

    /// Review N9: the request to allow a call may come before the call, and
    /// says its tool as the call does.
    #[test]
    fn a_call_its_request_opens_names_the_recipient() {
        let mut agent = listing();
        agent.feed(&asks("s1", 9, "t1", json!({"claudeCode": {"toolName": "SendMessage"}})));
        agent.feed(&opens("s1", "t1"));
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them"]);
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them"]);
    }

    /// A core restart keeps what a call named, and a call still at work
    /// waits for its resume as before (review N4), a subagent's too. One
    /// with no input yet stays a plain call, and a completed one's resume
    /// adds its entry, as nothing says whether it came already.
    #[test]
    fn a_core_restart_keeps_the_calls_still_at_work() {
        let mut agent = listing();
        agent.feed(&spawned("a2", "helper", "Help"));
        sends(&mut agent, "t1", "lister", "Count them");
        agent.feed(&opens("a2", "t1"));
        agent.feed(&input("a2", "t1", raw("name", "lister", "List them")));
        agent.feed(&opens("s1", "t2"));
        sends(&mut agent, "t3", "lister", "Sort them");
        agent.feed(&answered("t3"));
        agent.s = agent.round_trip();
        agent.feed(&input("s1", "t2", raw("name", "lister", "Go")));
        // Its input again, with a namesake there now, keeps the recipient.
        agent.feed(&spawned("a3", "lister", "Another"));
        agent.feed(&input("s1", "t1", raw("name", "lister", "Count them")));
        for (n, task) in ["Count them", "List them", "Sort them"].into_iter().enumerate() {
            agent.feed(&spawned(&format!("a1:generation:{}", n + 2), "Again", task));
        }
        assert_eq!(main_lines(&agent), ["t1 to 1: Count them", "t2", "t3 to 1: Sort them", "message to 1: Sort them"]);
    }

    /// Nothing waits after a restart in a conversation at rest, nor a call
    /// that was refused.
    #[test]
    fn a_core_restart_keeps_no_call_that_sent_nothing() {
        let mut agent = listing();
        agent.feed(&opens("s1", "t1"));
        agent.feed(&asks("s1", 9, "t1", json!({})));
        let entry = agent.last_entry().0;
        assert_eq!(agent.cmd(Command::Answer { entry, option: Some("no".into()) }).reply, Some(Ok(())));
        assert!(agent.round_trip().children.messages.0.is_empty());
        sends(&mut agent, "t2", "lister", "Sort them");
        assert_eq!(agent.round_trip().children.messages.0.len(), 1);
        let id = agent.prompt_id();
        agent.end(id, "cancelled");
        assert!(agent.round_trip().children.messages.0.is_empty());
    }
}
