//! Which of the agent's calls sent a message to a subagent (OpenSpec change
//! `agents-subagent-spawn-line`, decision 6a). Claude reports its SendMessage
//! tool as a call like any, then resumes the subagent, and names neither to
//! the other. A resume is matched to its call by what the two hold exactly:
//! the tool's name, the subagent's first name, and the message's text. Order
//! is used only between calls that say the same.
//!
//! Only the main conversation's calls count, and only those of the turn
//! under way. Where it can't be told which call sent a resume, none is
//! named, and the client shows both.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::VecDeque;

use brindle_transcript::{EntryId, ToolStatus};

use crate::acp::forms::{MessageForm, Said};
use crate::acp::limits::{MAX_CHILD_NAME, MAX_CHILD_TASK, MAX_MESSAGE_CALLS};

use super::Step;
use super::children::child_field;

/// One call of the turn that may have sent a message, and what its input
/// says, which comes after the call does; the texts as a subagent's are
/// kept.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MessageCall {
    call: EntryId,
    said: Said<MessageForm>,
}

/// The turn's calls that no resume has taken, oldest first, at most
/// [`MAX_MESSAGE_CALLS`]. Memory only: after a core restart a resume names
/// no call. Always equal, as `DiffMemo` is, so a restored session equals
/// the live one it came from.
#[derive(Debug, Clone, Default)]
pub(in crate::acp) struct MessageCalls(VecDeque<MessageCall>);

impl PartialEq for MessageCalls {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl MessageCalls {
    fn opened(&mut self, call: EntryId) {
        if self.0.len() >= MAX_MESSAGE_CALLS {
            self.0.pop_front();
        }
        self.0.push_back(MessageCall { call, said: Said::Nothing });
    }

    fn said(&mut self, call: EntryId, said: Said<MessageForm>) {
        if let Some(held) = self.0.iter_mut().find(|held| held.call == call) {
            held.said = said;
        }
    }

    fn remove(&mut self, call: EntryId) {
        self.0.retain(|held| held.call != call);
    }

    /// The entries through `through` left the log.
    pub(super) fn forget_through(&mut self, through: EntryId) {
        self.0.retain(|held| held.call > through);
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// [`message_call`], the call taken. When none could be named for want
    /// of an input, the calls without one go, and the call that would have
    /// been named: a later resume can't take what may have sent this one.
    fn take(&mut self, name: &str, task: &str, holders: usize) -> Option<EntryId> {
        let named = message_call(self, name, task, holders);
        let gone = match named {
            Some(call) => Some(call),
            None if self.awaits_input() => sender(self, name, task),
            None => return None,
        };
        self.0.retain(|held| held.said != Said::Nothing && Some(held.call) != gone);
        named
    }

    fn awaits_input(&self) -> bool {
        self.0.iter().any(|held| held.said == Said::Nothing)
    }
}

/// The oldest of `calls` whose input names `name` with the text `task`.
fn sender(calls: &MessageCalls, name: &str, task: &str) -> Option<EntryId> {
    let sent = |held: &&MessageCall| matches!(&held.said, Said::Is(form) if form.to == name && form.text == task);
    calls.0.iter().find(sent).map(|held| held.call)
}

/// The call of `calls` that sent a resume of the subagent named `name` with
/// the task `task`, both as kept: the oldest whose input names it with that
/// text. None for a resume with no task, while a call still lacks its input
/// (it may be the one), or unless exactly one held subagent (`holders`) has
/// the name.
fn message_call(calls: &MessageCalls, name: &str, task: &str, holders: usize) -> Option<EntryId> {
    if task.is_empty() || holders != 1 || calls.awaits_input() {
        return None;
    }
    sender(calls, name, task)
}

impl Step<'_> {
    /// What a message about the main conversation's call `call` says of a
    /// message it sends: one that opens a SendMessage call holds it, an
    /// input is kept, and a call that failed sent nothing.
    pub(super) fn message_said(
        &mut self,
        call: EntryId,
        opens: bool,
        status: Option<ToolStatus>,
        said: Said<MessageForm>,
    ) {
        let calls = &mut self.s.children.messages;
        if status == Some(ToolStatus::Failed) {
            return calls.remove(call);
        }
        if opens {
            calls.opened(call);
        }
        match said {
            Said::Nothing => {}
            Said::Unreadable => calls.said(call, Said::Unreadable),
            Said::Is(form) => calls.said(
                call,
                Said::Is(MessageForm {
                    to: child_field(&form.to, MAX_CHILD_NAME),
                    text: child_field(&form.text, MAX_CHILD_TASK),
                }),
            ),
        }
    }

    /// The call that sent a resume of the subagent named `name` with the
    /// task `task`, taken from the turn's.
    pub(super) fn take_message(&mut self, name: &str, task: &str) -> Option<EntryId> {
        let holders = self.s.transcript.children().iter().filter(|child| child.name == name).count();
        self.s.children.messages.take(name, task, holders)
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{Entry, ThreadId};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    fn is(to: &str, text: &str) -> Said<MessageForm> {
        Said::Is(MessageForm { to: to.into(), text: text.into() })
    }

    fn calls(held: &[(u64, Said<MessageForm>)]) -> MessageCalls {
        MessageCalls(held.iter().map(|(call, said)| MessageCall { call: EntryId(*call), said: said.clone() }).collect())
    }

    /// Over the capture's names: the recipient is the subagent's first
    /// name, never the one its resume gives itself.
    #[test]
    fn a_resume_is_its_calls_by_the_first_name_and_the_text() {
        let held = calls(&[(5, is("lister", "Count them"))]);
        assert_eq!(message_call(&held, "lister", "Count them", 1), Some(EntryId(5)));
        assert_eq!(message_call(&held, "List files in directory", "Count them", 1), None);
        assert_eq!(message_call(&held, "lister", "Count them.", 1), None);
        assert_eq!(message_call(&held, "lister", "Count them", 2), None, "a shared name");
        assert_eq!(message_call(&held, "lister", "Count them", 0), None);
        assert_eq!(message_call(&calls(&[(5, is("lister", ""))]), "lister", "", 1), None, "no task");
        assert_eq!(message_call(&calls(&[]), "lister", "Count them", 1), None);
    }

    /// Two texts pair with their own calls in either order, two alike first
    /// in, first out; an input that doesn't read holds nothing up.
    #[test]
    fn each_resume_takes_its_own_call_and_alike_ones_in_order() {
        let mut held = calls(&[(5, is("a", "Count")), (6, Said::Unreadable), (7, is("a", "Sort")), (8, is("a", "Count"))]);
        assert_eq!(held.take("a", "Sort", 1), Some(EntryId(7)));
        assert_eq!(held.take("a", "Count", 1), Some(EntryId(5)));
        assert_eq!(held.take("a", "Count", 1), Some(EntryId(8)));
        assert_eq!(held.take("a", "Count", 1), None);
        assert_eq!(held.0.len(), 1, "the one that doesn't read stays, naming nothing");
    }

    /// While a call lacks its input none is named, and neither it nor the
    /// call that would have been is named later.
    #[test]
    fn a_call_without_its_input_names_none_and_is_never_named_later() {
        let mut held = calls(&[(5, is("a", "Count")), (6, Said::Nothing), (7, is("a", "Count")), (8, is("b", "Sort"))]);
        assert_eq!(held.take("a", "Count", 1), None);
        assert_eq!(held.0.iter().map(|held| held.call.0).collect::<Vec<_>>(), [7, 8]);
        held.said(EntryId(6), is("a", "Late"));
        assert_eq!(held.take("a", "Late", 1), None);
        // A resume that no call sent changes nothing else.
        assert_eq!(held.take("a", "Other", 1), None);
        assert_eq!(held.0.len(), 2);
    }

    #[test]
    fn the_calls_held_are_bounded_oldest_out_first_and_go_with_the_log() {
        let mut held = MessageCalls::default();
        for call in 1..=MAX_MESSAGE_CALLS as u64 + 2 {
            held.opened(EntryId(call));
        }
        assert_eq!((held.0.len(), held.0[0].call), (MAX_MESSAGE_CALLS, EntryId(3)));
        held.forget_through(EntryId(10));
        assert_eq!(held.0[0].call, EntryId(11));
        held.remove(EntryId(11));
        assert_eq!(held.0[0].call, EntryId(12));
        held.clear();
        assert!(held.0.is_empty());
    }

    // --- the reducer --------------------------------------------------------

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
    fn sends_on(session: &str, call: &str) -> String {
        on(session, json!({"sessionUpdate": "tool_call", "toolCallId": call, "name": "SendMessage", "status": "pending",
            "title": "SendMessage", "kind": "other", "content": [], "_meta": {"claudeCode": {"toolName": "SendMessage"}}}))
    }

    fn sends(call: &str) -> String {
        sends_on("s1", call)
    }

    /// Its input, as Claude sends it after.
    fn input(call: &str, to: &str, message: &str) -> String {
        on("s1", json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "rawInput": {"to": to,
            "message": message, "summary": "s", "type": "message", "recipient": to, "recipient_kind": "name", "content": "…"}}))
    }

    /// A turn with subagent `a1`, `lister`, which has completed.
    fn listing() -> Agent {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&spawned("a1", "lister", "List the files"));
        agent.feed(&ended("a1"));
        agent
    }

    /// Per message entry of the main log, the agent's id of the call it
    /// names.
    fn named(agent: &Agent) -> Vec<Option<String>> {
        let call_of = |id: EntryId| match agent.s.transcript.entry(id) {
            Some(Entry::Tool { call, .. }) => call.clone(),
            other => panic!("{other:?}"),
        };
        agent
            .entries()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::SubagentMessage { call, .. } => Some(call.map(call_of)),
                _ => None,
            })
            .collect()
    }

    fn some(call: &str) -> Option<String> {
        Some(call.to_owned())
    }

    /// The spec's "Claude's SendMessage"; the call's own later updates don't
    /// bring it back for another resume.
    #[test]
    fn a_resume_names_the_call_that_sent_it_once() {
        let mut agent = listing();
        agent.feed(&sends("t1"));
        agent.feed(&input("t1", "lister", "Now count them"));
        agent.feed(&spawned("a1:generation:2", "List files in directory", "Now count them"));
        agent.feed(&input("t1", "lister", "Now count them"));
        agent.feed(&tool_update("t1", "completed"));
        agent.feed(&spawned("a1:generation:3", "Again", "Now count them"));
        assert_eq!(named(&agent), [some("t1"), None]);
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// The spec's "Two different messages" and "Two identical messages".
    #[test]
    fn several_messages_to_one_subagent_each_name_their_own_call() {
        let mut agent = listing();
        for (call, message) in [("t1", "Count them"), ("t2", "Sort them"), ("t3", "Again"), ("t4", "Again")] {
            agent.feed(&sends(call));
            agent.feed(&input(call, "lister", message));
        }
        for (n, message) in ["Sort them", "Count them", "Again", "Again"].into_iter().enumerate() {
            agent.feed(&spawned(&format!("a1:generation:{}", n + 2), "Again", message));
        }
        assert_eq!(named(&agent), [some("t2"), some("t1"), some("t3"), some("t4")]);
    }

    /// The spec's "A failed SendMessage": it sent nothing, and its retry
    /// with the same text did.
    #[test]
    fn a_failed_call_is_never_named_and_its_retry_is() {
        let mut agent = listing();
        agent.feed(&sends("t1"));
        agent.feed(&input("t1", "lister", "Again"));
        agent.feed(&tool_update("t1", "failed"));
        agent.feed(&sends("t2"));
        agent.feed(&input("t2", "lister", "Again"));
        agent.feed(&spawned("a1:generation:2", "Again", "Again"));
        assert_eq!(named(&agent), [some("t2")]);
    }

    /// The spec's "The input comes after the resume".
    #[test]
    fn a_resume_before_the_calls_input_names_none_and_no_later_one_names_it() {
        let mut agent = listing();
        agent.feed(&sends("t1"));
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        agent.feed(&input("t1", "lister", "Count them"));
        agent.feed(&spawned("a1:generation:3", "Again", "Count them"));
        assert_eq!(named(&agent), [None, None]);
        // An empty input is one still to come.
        agent.feed(&sends("t2"));
        agent.feed(&on("s1", json!({"sessionUpdate": "tool_call_update", "toolCallId": "t2", "rawInput": {}})));
        agent.feed(&input("t2", "lister", "Count them"));
        agent.feed(&spawned("a1:generation:4", "Again", "Count them"));
        assert_eq!(named(&agent)[2], some("t2"));
    }

    /// The spec's "A shared name" and "Another agent", and calls that are no
    /// SendMessage of the conversation's: another tool's, a subagent's own,
    /// and one to another subagent.
    #[test]
    fn a_resume_names_no_call_that_cant_be_told_to_have_sent_it() {
        let mut agent = listing();
        agent.feed(&spawned("a2", "lister", "List the folders"));
        agent.feed(&sends("t1"));
        agent.feed(&input("t1", "lister", "Count them"));
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        assert_eq!(named(&agent), [None], "two are named lister");

        let mut agent = listing();
        agent.feed(&spawned("a2", "sorter", "Sort"));
        agent.feed(&tool_call("t1", "SendMessage", "pending"));
        agent.feed(&input("t1", "lister", "Count them"));
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        agent.feed(&sends_on("a2", "t2"));
        agent.feed(&on("a2", json!({"sessionUpdate": "tool_call_update", "toolCallId": "t2",
            "rawInput": {"to": "lister", "message": "Count them"}})));
        agent.feed(&spawned("a1:generation:3", "Again", "Count them"));
        agent.feed(&sends("t3"));
        agent.feed(&input("t3", "sorter", "Count them"));
        agent.feed(&spawned("a1:generation:4", "Again", "Count them"));
        // Announced again under its own id: no capture has SendMessage do so.
        agent.feed(&sends("t4"));
        agent.feed(&input("t4", "lister", "Count them"));
        agent.feed(&spawned("a1", "Again", "Count them"));
        assert_eq!(named(&agent), [None, None, None, None]);
        // The call is still the next generation's.
        agent.feed(&spawned("a1:generation:5", "Again", "Count them"));
        assert_eq!(named(&agent)[4], some("t4"));
    }

    /// A nested subagent's messages are in its parent's log, which holds no
    /// call of the conversation's.
    #[test]
    fn a_nested_subagents_resume_names_no_call_of_the_main_log() {
        let mut agent = listing();
        agent.feed(&on("a1", json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "a2", "name": "inner",
            "task": "t", "capabilities": {}})));
        agent.feed(&sends("t1"));
        agent.feed(&input("t1", "inner", "Count them"));
        agent.feed(&spawned("a2:generation:2", "Again", "Count them"));
        assert!(named(&agent).is_empty());
        let log = agent.s.children.log(ThreadId(1)).expect("its log");
        assert!(log.transcript.entries().any(|(_, entry)| matches!(entry, Entry::SubagentMessage { call: None, .. })));
    }

    /// Only the turn under way counts: a call of the turn before, or from
    /// between two, sent no resume of this one. A permission in between is
    /// the same turn.
    #[test]
    fn a_call_is_named_only_in_its_own_turn() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        agent.feed(&spawned("a1", "lister", "List the files"));
        agent.feed(&sends("t1"));
        agent.feed(&input("t1", "lister", "Count them"));
        agent.end(id, "end_turn");
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        assert_eq!(named(&agent), [None], "the turn is over");
        agent.feed(&sends("t2"));
        agent.feed(&input("t2", "lister", "Count them"));
        agent.turn("next");
        agent.feed(&spawned("a1:generation:3", "Again", "Count them"));
        assert_eq!(named(&agent), [None, None], "another began");
        agent.feed(&sends("t3"));
        agent.feed(&input("t3", "lister", "Count them"));
        agent.feed(&permission(json!(9), "t3", &ALLOW_REJECT));
        let entry = agent.s.transcript.entries().last().expect("the request").0;
        assert_eq!(agent.cmd(Command::Answer { entry, option: Some("allow-once".into()) }).reply, Some(Ok(())));
        agent.feed(&spawned("a1:generation:4", "Again", "Count them"));
        assert_eq!(named(&agent)[2], some("t3"));
    }

    /// Decision 9: a shown replay matches as live, each replayed prompt a
    /// new turn; its calls are none of the live turn's.
    #[test]
    fn a_shown_replay_matches_its_own_calls_turn_by_turn() {
        let mut agent = Agent::shown_load();
        agent.feed(&chunk("user_message_chunk", "one"));
        agent.feed(&spawned("a1", "lister", "List the files"));
        agent.feed(&sends("t1"));
        agent.feed(&input("t1", "lister", "Count them"));
        agent.feed(&spawned("a1:generation:2", "Again", "Count them"));
        agent.feed(&sends("t2"));
        agent.feed(&input("t2", "lister", "Sort them"));
        agent.feed(&chunk("user_message_chunk", "two"));
        agent.feed(&spawned("a1:generation:3", "Again", "Sort them"));
        agent.feed(&sends("t3"));
        agent.feed(&input("t3", "lister", "Again"));
        let id = agent.load_id();
        agent.feed(&result(id, json!(null)));
        agent.feed(&spawned("a1:generation:4", "Again", "Again"));
        assert_eq!(named(&agent), [some("t1"), None, None]);
    }

    /// A message past what is kept is matched by what is kept of it, cut as
    /// the resume's task is.
    #[test]
    fn a_long_message_is_matched_as_it_is_kept() {
        let mut agent = listing();
        let long = format!("\u{7}\r\n{}", "é\u{1}".repeat(MAX_CHILD_TASK));
        agent.feed(&sends("t1"));
        agent.feed(&input("t1", "lister", &long));
        agent.feed(&spawned("a1:generation:2", "Again", &long));
        assert_eq!(named(&agent), [some("t1")]);
    }

    /// A core that restarts between the call and the resume names none.
    #[test]
    fn a_restart_between_them_loses_the_link_alone() {
        let mut agent = listing();
        agent.feed(&sends("t1"));
        agent.feed(&input("t1", "lister", "Count them"));
        let mut restored = Agent::ready();
        restored.s = agent.round_trip();
        assert_eq!(restored.s, agent.s);
        assert!(restored.s.children.messages.0.is_empty());
    }
}
