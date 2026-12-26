//! The subagents' permission requests that wait on a person, told to the
//! main conversation (OpenSpec change `agents-breadcrumb-menus`, decision
//! 4): a client watches one subagent at a time, or none, so without this
//! nobody would know that another one asks.
//!
//! They are derived, never kept: a request waits when `Rpc` awaits its
//! answer, and its entry and its tool call are in the subagent's log. A
//! step compares the requests waiting before it with those waiting at its
//! end, so whatever settles one (an answer, a stop, the agent's
//! withdrawal, a trim, the subagent's end, a rewind, a clear, the agent's
//! exit) needs no word of its own here, and a restored session gives the
//! same ones. The events go to the client beside the log's
//! ([`Output::asks`](super::Output::asks)); the session's own transcript,
//! and so a checkpoint, never holds them. Pure, as the rest of the reducer.

use brindle_transcript::{Ask, Entry, EntryId, Event, ThreadId, Transcript};

use crate::acp::limits::ASKED_CALL;
use crate::acp::rpc::Rpc;

use super::{AgentSession, Step};

/// A waiting request's place: its subagent and its entry in that log.
pub(super) type Place = (ThreadId, EntryId);

/// The places of the requests waiting in subagents' logs, oldest first.
pub(super) fn waiting(rpc: &Rpc) -> Vec<Place> {
    rpc.children_waiting().iter().map(|held| (held.thread, held.entry)).collect()
}

/// The tool call the request `entry` of `log` asks about: the newest tool
/// entry before it with the call it names, as a page reaches back to
/// (`Transcript::page`).
fn call_of(log: &Transcript, entry: EntryId) -> Option<(EntryId, &Entry)> {
    let Entry::Permission { call: Some(call), .. } = log.entry(entry)? else {
        return None;
    };
    log.entries()
        .rev()
        .skip_while(|(id, _)| *id >= entry)
        .find(|(_, held)| matches!(held, Entry::Tool { call: own, .. } if own == call))
}

/// The request at `place` in `log` as the main conversation is told of it,
/// its call cut to [`ASKED_CALL`] so the event is within `MAX_EVENT`;
/// `None` when `log` holds no unanswered request there.
fn asked(log: &Transcript, place: Place) -> Option<Event> {
    let (thread, entry) = place;
    let ask = Ask {
        thread,
        entry,
        request: log.entry(entry)?.clone(),
        call: call_of(log, entry).map(|(_, call)| call.cut_to(ASKED_CALL)),
    };
    ask.is_pending().then(|| Event::Asked(Box::new(ask)))
}

impl AgentSession {
    /// The subagents' requests waiting now, oldest first: what a replay
    /// ends with.
    pub fn asks(&self) -> Vec<Event> {
        waiting(&self.rpc).into_iter().filter_map(|place| self.asked(place)).collect()
    }

    fn asked(&self, place: Place) -> Option<Event> {
        asked(&self.children.log(place.0)?.transcript, place)
    }
}

impl Step<'_> {
    /// The requests to tell of at the step's end, before its trims, so a
    /// client gets the whole call though the log may not keep it: those
    /// that came in this step, and those told before whose call this step
    /// changed. What a running command prints isn't what is asked, so its
    /// output alone tells nothing again.
    pub(super) fn new_asks(&self) -> Vec<(Place, Event)> {
        let changed = |place: Place| {
            let call = self.s.children.log(place.0).and_then(|log| call_of(&log.transcript, place.1)).map(|(id, _)| id);
            self.out.threads.iter().any(|(thread, event)| {
                *thread == place.0
                    && match event {
                        Event::ToolChanged { id, .. } | Event::ToolItems { id, .. } => Some(*id) == call,
                        Event::Added { .. }
                        | Event::Appended { .. }
                        | Event::Cited { .. }
                        | Event::ToolOutput { .. }
                        | Event::Answered { .. }
                        | Event::Replied { .. }
                        | Event::Queue { .. }
                        | Event::Turn { .. }
                        | Event::AgentTurn { .. }
                        | Event::Agent { .. }
                        | Event::Conversation { .. }
                        | Event::Trimmed { .. }
                        | Event::Cleared { .. }
                        | Event::Pointed { .. }
                        | Event::Rewound { .. }
                        | Event::Window { .. }
                        | Event::Commands { .. }
                        | Event::Options { .. }
                        | Event::Plan { .. }
                        | Event::PlanAppended { .. }
                        | Event::PlanRemoved { .. }
                        | Event::Revised { .. }
                        | Event::Compacted { .. }
                        | Event::Suggested { .. }
                        | Event::Child { .. }
                        | Event::Asked(_)
                        | Event::AskSettled { .. }
                        | Event::Cut { .. }
                        | Event::SentLooked { .. }
                        | Event::Task { .. }
                        | Event::TaskRemoved { .. }
                        | Event::Goal { .. }
                        | Event::RemoteControl { .. }
                        | Event::Rules { .. } => false,
                    }
            })
        };
        waiting(&self.s.rpc)
            .into_iter()
            .filter(|place| !self.asking.contains(place) || changed(*place))
            .filter_map(|place| Some((place, self.s.asked(place)?)))
            .collect()
    }

    /// The step's asks, after its trims: each request told of before that
    /// waits no more is settled, then `new` that still wait.
    pub(super) fn settle_asks(&mut self, new: Vec<(Place, Event)>) {
        let now = waiting(&self.s.rpc);
        let settled = self
            .asking
            .iter()
            .filter(|place| !now.contains(place))
            .map(|&(thread, entry)| Event::AskSettled { thread, entry });
        let told = new.into_iter().filter(|(place, _)| now.contains(place)).map(|(_, event)| event);
        self.out.asks = settled.chain(told).collect();
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{Activity, ChildEnd, ChildState, MAX_EVENT, PermissionOutcome, StopReason, ToolItem, TurnState};

    use super::super::harness::*;
    use super::super::*;

    /// A line of ACP session `session`'s update.
    fn on(session: &str, update: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})
            .to_string()
    }

    fn spawned(child: &str) -> String {
        on("s1", json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": child, "name": child,
            "task": "look", "capabilities": {}}))
    }

    fn ended(child: &str) -> String {
        on("s1", json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": child, "state": "completed"}))
    }

    /// Child `session`'s request `id` about call `t{id}`, titled `title`.
    fn permission(session: &str, id: u64, title: &str) -> String {
        json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission",
            "params": {"sessionId": session, "toolCall": {"toolCallId": format!("t{id}"), "title": title,
                "kind": "execute", "rawInput": {"command": title}},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}})
        .to_string()
    }

    /// The asks of `events`: `(asked, thread, title)`, a settled one with
    /// its entry in place of a title.
    fn told(events: &[Event]) -> Vec<(bool, u32, String)> {
        events
            .iter()
            .map(|event| match event {
                Event::Asked(ask) => {
                    let Entry::Permission { title, outcome: None, .. } = &ask.request else {
                        panic!("{ask:?}")
                    };
                    (true, ask.thread.0, title.clone())
                }
                Event::AskSettled { thread, entry } => (false, thread.0, entry.to_string()),
                other => panic!("not an ask: {other:?}"),
            })
            .collect()
    }

    fn call(event: &Event) -> Option<&Entry> {
        match event {
            Event::Asked(ask) => ask.call.as_ref(),
            other => panic!("not an ask: {other:?}"),
        }
    }

    fn entry(events: &[Event]) -> EntryId {
        match events {
            [Event::Asked(ask)] => ask.entry,
            other => panic!("{other:?}"),
        }
    }

    /// An agent mid-turn with subagents `c1` and `c2`.
    fn working() -> Agent {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&spawned("c1"));
        agent.feed(&spawned("c2"));
        agent
    }

    #[test]
    fn a_subagents_request_is_told_with_its_call_and_kept_out_of_the_main_log() {
        let mut agent = working();
        let out = agent.feed(&permission("c1", 7, "npm test"));
        assert_eq!(told(&out.asks), [(true, 1, "npm test".into())]);
        let Some(Entry::Tool { title, input: Some(input), .. }) = call(&out.asks[0]) else {
            panic!("{:?}", out.asks)
        };
        assert_eq!(title, "npm test");
        assert!(input.contains("npm test"));
        assert!(agent.s.transcript.asks().is_empty(), "the session's own log holds none");
        assert_eq!(agent.s.asks(), out.asks, "a replay tells the same");
        // The main conversation's own request isn't one.
        let out = agent.feed(&permission("s1", 8, "ls"));
        assert!(out.asks.is_empty());
        assert_eq!(agent.s.asks().len(), 1);
    }

    #[test]
    fn an_answer_settles_it_once_and_a_second_answer_is_refused() {
        let mut agent = working();
        let entry = entry(&agent.feed(&permission("c1", 7, "npm test")).asks);
        let answer = |option: &str| Command::AnswerSubagent { thread: ThreadId(1), entry, option: Some(option.into()) };
        let out = agent.cmd(answer("allow"));
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(told(&out.asks), [(false, 1, entry.to_string())]);
        assert!(agent.s.asks().is_empty());
        let again = agent.cmd(answer("reject"));
        assert_eq!(again.reply, Some(Err(Refused::AlreadyAnswered { entry })));
        assert!(again.asks.is_empty() && again.stdin.is_empty());
        let answers: Vec<&Value> = agent.sent.iter().filter(|line| line["id"] == json!(7)).collect();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0]["result"]["outcome"]["optionId"], "allow");
    }

    #[test]
    fn requests_are_told_oldest_first_whichever_subagent_asks() {
        let mut agent = working();
        agent.feed(&permission("c2", 7, "first"));
        agent.feed(&permission("c1", 8, "second"));
        agent.feed(&permission("c2", 9, "third"));
        let titles: Vec<String> = told(&agent.s.asks()).into_iter().map(|(_, _, title)| title).collect();
        assert_eq!(titles, ["first", "second", "third"]);
        assert_eq!(agent.round_trip().asks(), agent.s.asks(), "in the same order after a restart");
    }

    #[test]
    fn a_stop_the_agents_withdrawal_and_its_exit_settle_them() {
        let mut agent = working();
        agent.feed(&permission("c1", 7, "a"));
        agent.feed(&permission("c2", 8, "b"));
        let out = agent.feed(&json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": 7}}).to_string());
        assert_eq!(told(&out.asks).iter().map(|(asked, thread, _)| (*asked, *thread)).collect::<Vec<_>>(), [(false, 1)]);
        let out = agent.cmd(Command::Cancel);
        assert_eq!(told(&out.asks).iter().map(|(asked, thread, _)| (*asked, *thread)).collect::<Vec<_>>(), [(false, 2)]);

        let mut agent = working();
        agent.feed(&permission("c1", 7, "a"));
        let out = agent.exit();
        assert_eq!(out.asks.len(), 1);
        assert!(matches!(out.asks[0], Event::AskSettled { thread: ThreadId(1), .. }));
        assert!(agent.s.asks().is_empty() && agent.round_trip().asks().is_empty());
    }

    /// The design's "an ended subagent has none": its request is answered
    /// cancelled at its end, in its log and to the agent.
    #[test]
    fn a_subagents_end_answers_its_request_cancelled_and_settles_it() {
        let mut agent = working();
        let entry = entry(&agent.feed(&permission("c1", 7, "a")).asks);
        agent.feed(&permission("c2", 8, "b"));
        let out = agent.feed(&ended("c1"));
        assert_eq!(told(&out.asks), [(false, 1, entry.to_string())]);
        assert_eq!(out.checkpoint, Some(Moment::Permission), "stored before the answer is sent");
        assert_eq!(agent.sent.last().map(|line| (line["id"].clone(), line["result"]["outcome"]["outcome"].clone())),
            Some((json!(7), json!("cancelled"))));
        let log = &agent.s.children.log(ThreadId(1)).expect("a log").transcript;
        assert!(matches!(
            log.entry(entry),
            Some(Entry::Permission { outcome: Some(PermissionOutcome::Cancelled), .. })
        ));
        assert_eq!(*log.turn(), TurnState::Ended { stop: StopReason::EndTurn });
        let state = agent.s.transcript.child(ThreadId(1)).map(|child| child.state.clone());
        assert_eq!(state, Some(ChildState::Ended { end: ChildEnd::Completed }));
        assert_eq!(agent.s.asks().len(), 1, "the other still waits");
    }

    /// A subagent announced again, by its own id or as a resumed generation,
    /// while its request waits stays blocked, its log's turn too, so the
    /// session list goes on saying so; once answered it runs.
    #[test]
    fn a_subagent_announced_again_while_it_waits_stays_blocked() {
        for again in ["c1", "c1:generation:2"] {
            let mut agent = working();
            let entry = entry(&agent.feed(&permission("c1", 7, "npm test")).asks);
            let says = |agent: &Agent| {
                let child = agent.s.transcript.child(ThreadId(1)).expect("a record");
                let turn = agent.s.children.log(ThreadId(1)).expect("a log").transcript.turn().clone();
                (child.state.clone(), turn, agent.s.transcript.activity())
            };
            let blocked = (ChildState::Blocked, TurnState::Blocked, Activity::Blocked);
            assert_eq!(says(&agent), blocked);
            let out = agent.feed(&spawned(again));
            assert_eq!(says(&agent), blocked, "{again}");
            assert!(out.asks.is_empty(), "{again}: it waits as it did");
            agent.cmd(Command::AnswerSubagent { thread: ThreadId(1), entry, option: Some("allow".into()) });
            assert_eq!(says(&agent), (ChildState::Running, TurnState::Working, Activity::Working), "{again}");
        }
    }

    /// The design's "an ended subagent has none", for a request that comes
    /// after the end: answered cancelled at once, with a notice in the
    /// subagent's log, never told of, and the session isn't blocked.
    #[test]
    fn a_request_from_an_ended_subagent_is_answered_cancelled_at_once() {
        let mut agent = working();
        agent.feed(&ended("c1"));
        let out = agent.feed(&permission("c1", 7, "npm test"));
        assert!(out.asks.is_empty(), "{:?}", out.asks);
        assert_eq!(agent.sent.last().map(|line| (line["id"].clone(), line["result"]["outcome"]["outcome"].clone())),
            Some((json!(7), json!("cancelled"))));
        assert_eq!(out.checkpoint, Some(Moment::Permission));
        assert!(agent.s.rpc.children_waiting().is_empty() && agent.s.asks().is_empty());
        let log = &agent.s.children.log(ThreadId(1)).expect("a log").transcript;
        let last: Vec<&Entry> = log.entries().rev().take(2).map(|(_, entry)| entry).collect();
        assert!(
            matches!(last.as_slice(), [Entry::Notice { text, .. }, Entry::Permission { outcome: Some(PermissionOutcome::Cancelled), .. }]
                if text.contains("after the subagent ended")),
            "{last:?}"
        );
        let state = agent.s.transcript.child(ThreadId(1)).map(|child| child.state.clone());
        assert_eq!(state, Some(ChildState::Ended { end: ChildEnd::Completed }));
        assert_eq!(agent.s.transcript.activity(), Activity::Working);
    }

    #[test]
    fn a_call_that_changes_while_its_request_waits_is_told_again() {
        let mut agent = working();
        agent.feed(&permission("c1", 7, "edit"));
        let update = |call: &str, content: Value| on("c1", json!({"sessionUpdate": "tool_call_update",
            "toolCallId": call, "content": content}));
        let diff = json!([{"type": "diff", "path": "/w/a.rs", "oldText": "a\n", "newText": "b\n"}]);
        let out = agent.feed(&update("t7", diff.clone()));
        assert_eq!(told(&out.asks), [(true, 1, "edit".into())]);
        assert!(matches!(call(&out.asks[0]), Some(Entry::Tool { content, .. })
            if matches!(content.as_slice(), [ToolItem::Diff(_)])));
        // Another call's change, and the same content again, tell nothing.
        assert!(agent.feed(&update("t7", diff.clone())).asks.is_empty());
        assert!(agent.feed(&update("t9", diff)).asks.is_empty());
    }

    /// A request that comes and goes within one step is never told of.
    #[test]
    fn a_request_answered_in_the_step_it_came_in_is_not_told() {
        let mut agent = working();
        let none = json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission",
            "params": {"sessionId": "c1", "toolCall": {"toolCallId": "t1", "title": "Run"}, "options": []}});
        assert!(agent.feed(&none.to_string()).asks.is_empty());
    }

    /// The largest call and request make an event within `MAX_EVENT`, the
    /// call cut to its share.
    #[test]
    fn the_largest_ask_is_within_the_event_bound() {
        let mut agent = working();
        let quotes = |len: usize| "\"".repeat(len);
        let options: Vec<Value> = (0..16)
            .map(|n| json!({"optionId": format!("{n:02}{}", quotes(1000)), "name": quotes(8 * 1024), "kind": "allow_once"}))
            .collect();
        let content: Vec<Value> = (0..4)
            .map(|_| json!({"type": "content", "content": {"type": "text", "text": quotes(64 * 1024)}}))
            .collect();
        let request = json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission",
            "params": {"sessionId": "c1", "toolCall": {"toolCallId": "t1", "title": quotes(100 * 1024),
                "content": content, "rawInput": quotes(100 * 1024)}, "options": options}});
        let out = agent.feed(&request.to_string());
        let [event] = out.asks.as_slice() else {
            panic!("{} asks", out.asks.len())
        };
        assert!(event.encoded_len() <= MAX_EVENT, "{}", event.encoded_len());
        assert!(matches!(call(event), Some(Entry::Tool { more, .. }) if *more > 0), "it says content was left out");
    }
}
