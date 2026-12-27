//! The rewind (OpenSpec change `agents-air-session-management`, design
//! decision 4): `AGENT_REWIND` names a user entry whose point allows
//! rewind, and `_session/rewind` goes out with its cursor while the agent
//! is idle. Prompts sent meanwhile wait in the slot. The agent's answer
//! cuts the log from that entry on (`Rewound`) with a notice, or refuses
//! in words; either way the waiting prompt goes out after it.
//!
//! The rewind out is the awaited [`Purpose::Rewind`], not a field beside
//! the phase: the phase stays `Ready`, and the checkpoint keeps the
//! purpose without its client request, so a late answer after a core
//! restart still cuts.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`), as the rest of the
//! reducer.

use brindle_remote_protocol::RequestId;
use brindle_transcript::{Entry, EntryId, Event, NoticeLevel, NoticeWeight, Slot, clean};

use crate::acp::air::{RewindAnswer, RewindRefusal, rewind_answer};
use crate::acp::envelope::RpcError;
use crate::acp::forms::Failure;

use super::failures::error_words;
use super::lifecycle::Phase;
use super::login::{AfterLogin, Login};
use super::{Answer, Managed, Moment, Refused, Settled, Step};

/// The notice after the cut.
pub const REWOUND: &str = "Rewound the conversation. Files the removed turns changed weren't changed back.";

/// The notice when a rewind's answer was lost while the terminal server
/// restarted: Brindle can't tell whether the agent rewound.
pub const REWIND_LOST: &str =
    "the rewind's answer was lost while the terminal server restarted; the agent may have rewound the conversation";

/// The notice when a rewind's answer arrived and couldn't be read
/// (OpenSpec change `agents-bounds-no-silent-loss`, decision 3): Brindle
/// can't tell whether the agent rewound.
pub const REWIND_UNREAD: &str = "the rewind's answer couldn't be read (over the 8 MiB limit, or not a JSON-RPC answer); the agent may have rewound the conversation";

/// A refusal's words (decision 4's table).
pub fn refusal_words(refusal: &RewindRefusal) -> String {
    match refusal {
        RewindRefusal::Busy => "the agent is busy; try again once it's idle".to_owned(),
        RewindRefusal::BackgroundWork => "background work is running, and rewinding would stop it".to_owned(),
        RewindRefusal::BeforeCompaction => "this message is before the conversation was compacted".to_owned(),
        RewindRefusal::ProviderRefused => "the agent refused to rewind; the conversation is as it was".to_owned(),
        RewindRefusal::PersistFailed => "the agent couldn't save the rewind; the conversation is as it was".to_owned(),
        RewindRefusal::Other { reason } => format!("the agent didn't rewind: {}", clean(reason)),
    }
}

impl Step<'_> {
    /// `AGENT_REWIND` `req` to before user entry `entry`: refused, saying
    /// why and sending nothing, unless the agent is ready and declared
    /// rewind, nothing else is under way, no turn runs, the slot is empty
    /// and the entry's point allows it. Brindle never cancels a turn to
    /// rewind.
    pub(super) fn rewind(&mut self, req: RequestId, entry: EntryId) -> Result<(), Refused> {
        let session = self.readiness()?;
        if !self.s.air.rewind {
            return Err(Refused::RewindNotOffered);
        }
        if self.manage_busy() {
            return Err(Refused::ManageBusy);
        }
        if self.changing_remote() {
            return Err(Refused::RemoteChanging);
        }
        if self.occupied() {
            return Err(Refused::StopTurnFirst);
        }
        match self.s.transcript.slot() {
            Slot::Empty => {}
            Slot::Waiting { .. } => return Err(Refused::StopTurnFirst),
            Slot::Held { .. } | Slot::Sending { .. } => return Err(Refused::AlreadyQueued),
        }
        let cursor = match self.s.transcript.entry(entry).and_then(Entry::point) {
            Some(point) if point.uses.rewinds() => point.cursor.clone(),
            Some(_) | None => return Err(Refused::NoRewindPoint { entry }),
        };
        let line = self.s.rpc.rewind(req, entry, &session, &cursor);
        self.out.stdin.extend(line);
        // Checkpointed before it is written, so a core restart still cuts
        // on the agent's answer (decision 13).
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// Whether a rewind, clear or fork is under way: none of them is taken
    /// beside another.
    pub(super) fn manage_busy(&self) -> bool {
        self.s.rpc.rewinding().is_some()
            || self.s.rpc.forking()
            || self.s.pending_clear
            || super::clear::clearing(&self.s.phase)
    }

    /// The agent's answer to the rewind to before `entry`, for the
    /// client's request `req` when one waits: the cut and its notice, or a
    /// refusal in words; then a prompt that waited goes out.
    ///
    /// A rewind ends what held Remote Control (OpenSpec change
    /// `agents-remote-control`, decision 3), unless it was reported on again
    /// meanwhile (`connected`).
    pub(super) fn rewound(&mut self, req: Option<RequestId>, entry: EntryId, connected: bool, result: Answer<'_>) {
        let result = match result {
            // Its answer may have cut the agent's conversation: the log
            // stays and says so, as for one lost with the tail.
            Answer::Unread(_) => return self.rewind_unknown(req, connected, REWIND_UNREAD),
            Answer::Result(value) => match rewind_answer(&value) {
                RewindAnswer::Rewound => {
                    if !connected {
                        self.forget_remote();
                    }
                    self.cut(entry);
                    Ok(Settled::Done)
                }
                RewindAnswer::Refused(refusal) => {
                    let words = refusal_words(&refusal);
                    // With no client to tell (a rewind restored after a
                    // core restart), the log says it.
                    if req.is_none() {
                        self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words.clone());
                    }
                    Err(words)
                }
            },
            Answer::Error(error) => match self.s.rpc.dialect().failure(error) {
                Failure::AuthRequired => {
                    self.needs_login_here(error);
                    Err(Refused::LoginRequired.to_string())
                }
                failure @ (Failure::InvalidParams
                | Failure::VersionRefused { .. }
                | Failure::QuotaExceeded { .. }
                | Failure::Other) => {
                    let words = error_words(error);
                    self.notice(
                        NoticeLevel::Warning,
                        NoticeWeight::Normal,
                        format!("the agent didn't rewind: {words}"),
                    );
                    // The agent no longer holds the cursor: its point goes.
                    if failure == Failure::InvalidParams
                        && let Some(cursor) = self.s.transcript.entry(entry).and_then(Entry::point)
                    {
                        let cursor = cursor.cursor.clone();
                        self.drop_point(entry, &cursor);
                    }
                    Err(words)
                }
            },
        };
        if let Some(req) = req {
            self.out.managed.push(Managed { req, result });
        }
        self.mark(Moment::Rewound);
        self.send_waiting();
    }

    /// The agent rewound: `entry` and every later entry go, with the
    /// agent's ids for them, then the notice.
    fn cut(&mut self, entry: EntryId) {
        // A rewind restored over a log that no longer holds its entry
        // (trimmed meanwhile) cuts nothing it can't.
        if self.s.transcript.entry(entry).is_none() {
            return;
        }
        self.cancel_from(entry);
        self.emit(Event::Rewound { from: entry });
        self.forget_from(entry);
        self.forget_heard_calls();
        // All the subagents are forgotten, whatever the cut took of where
        // they started and were messaged: one that started before it may
        // have worked after it (`agents-air-background-work`).
        self.forget_children();
        self.notice(NoticeLevel::Info, NoticeWeight::Normal, REWOUND.to_owned());
        // A turn a cut request blocked waits on nothing now.
        self.unblock();
    }

    /// The agent needs a login to rewind (Claude's sign-in case), or to
    /// change Remote Control: the login flow, as for a prompt, back to ready
    /// in the same conversation.
    pub(super) fn needs_login_here(&mut self, error: &RpcError) {
        let Phase::Ready { session } = &self.s.phase else {
            return;
        };
        let login = Login {
            greeting: self.greeting_now(),
            message: super::text::bound(clean(&error.message)),
            then: AfterLogin::Ready {
                session: session.clone(),
            },
        };
        self.needs_login(login);
        self.mark(Moment::Login);
    }

    /// A rewind's answer lost with the holder's tail: Brindle can't tell
    /// whether the agent rewound, so the log stays and says so, and a
    /// prompt that waited goes out.
    pub(super) fn rewind_lost(&mut self) {
        let Some((req, connected)) = self.s.rpc.forget_rewind() else {
            return;
        };
        self.rewind_unknown(req, connected, REWIND_LOST);
    }

    /// A rewind whose outcome Brindle can't tell, for the client's request
    /// `req` when one waits: the log stays, `words` say why, the client
    /// gets them as its error, and a prompt that waited goes out.
    fn rewind_unknown(&mut self, req: Option<RequestId>, connected: bool, words: &str) {
        if !connected {
            self.forget_remote();
        }
        self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words.to_owned());
        if let Some(req) = req {
            self.out.managed.push(Managed {
                req,
                result: Err(words.to_owned()),
            });
        }
        self.mark(Moment::Rewound);
        self.send_waiting();
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::{AgentState, PointUse};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    /// A rewind to before "two" sent: its request's id.
    fn rewinding(agent: &mut Agent) -> u64 {
        let entry = agent.user_entry("two");
        let out = agent.cmd(Command::Rewind { req: 7, entry });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest), "kept before it goes");
        agent.last("_session/rewind")["id"].as_u64().expect("an id")
    }

    fn texts(agent: &Agent) -> Vec<String> {
        agent
            .entries()
            .into_iter()
            .map(|entry| match entry {
                Entry::User { text, .. } | Entry::Agent { text, .. } | Entry::Notice { text, .. } => text,
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_rewind_sends_the_points_cursor_and_its_answer_cuts_with_a_notice() {
        let mut agent = Agent::managing();
        let id = rewinding(&mut agent);
        assert_eq!(
            agent.last("_session/rewind")["params"],
            json!({"sessionId": "s1", "cursorId": "c2"})
        );
        let out = agent.feed(&result(id, json!({"rewound": true})));
        assert_eq!(shape(&out.events), ["rewound", "added notice"]);
        assert_eq!(texts(&agent), ["one", "One", REWOUND]);
        assert_eq!(out.managed, [Managed { req: 7, result: Ok(Settled::Done) }]);
        assert_eq!(out.checkpoint, Some(Moment::Rewound));
        // The cut's ids are forgotten: the notice took "two"'s id.
        assert!(agent.s.anchors.cursors.is_empty());
        assert_eq!(agent.s.anchors.messages.keys().collect::<Vec<_>>(), ["m1"]);
        assert_eq!(agent.s.rpc().rewinding(), None);
    }

    #[test]
    fn a_rewind_is_refused_unless_the_agent_is_idle_and_the_entry_allows_it() {
        let mut agent = Agent::managing();
        let one = agent.user_entry("one");
        assert_eq!(
            agent.cmd(Command::Rewind { req: 1, entry: one }).reply,
            Some(Err(Refused::NoRewindPoint { entry: one }))
        );
        let two = agent.user_entry("two");
        // A turn runs, and a prompt waits behind it.
        agent.turn("three");
        assert_eq!(agent.cmd(Command::Rewind { req: 2, entry: two }).reply, Some(Err(Refused::StopTurnFirst)));
        agent.prompt("four");
        assert_eq!(agent.cmd(Command::Rewind { req: 3, entry: two }).reply, Some(Err(Refused::StopTurnFirst)));
        // One rewind at a time.
        let mut agent = Agent::managing();
        rewinding(&mut agent);
        assert_eq!(agent.cmd(Command::Rewind { req: 4, entry: two }).reply, Some(Err(Refused::ManageBusy)));
        assert_eq!(agent.cmd(Command::Fork { req: 5, entry: None }).reply, Some(Err(Refused::ManageBusy)));
        assert_eq!(agent.cmd(Command::Resend).reply.map(|r| r.is_err()), Some(true));
        // An agent that didn't declare it, or isn't ready.
        let mut plain = Agent::ready();
        assert_eq!(plain.cmd(Command::Rewind { req: 6, entry: EntryId(1) }).reply, Some(Err(Refused::RewindNotOffered)));
        let mut starting = Agent::new();
        assert_eq!(starting.cmd(Command::Rewind { req: 7, entry: EntryId(1) }).reply, Some(Err(Refused::NotReady)));
        // Nothing was written for any of them.
        assert_eq!(agent.sent_methods().iter().filter(|m| **m == "_session/rewind").count(), 1);
    }

    #[test]
    fn a_prompt_during_a_rewind_waits_and_goes_after_the_answer() {
        let mut agent = Agent::managing();
        let id = rewinding(&mut agent);
        let prompts = agent.sent_methods().iter().filter(|m| **m == "session/prompt").count();
        assert_eq!(agent.prompt("again").reply, Some(Ok(())));
        assert_eq!(*agent.slot(), waiting("again"));
        assert_eq!(agent.sent_methods().iter().filter(|m| **m == "session/prompt").count(), prompts);
        agent.feed(&result(id, json!({"rewound": true})));
        assert_eq!(*agent.slot(), Slot::Empty);
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "again");
        assert_eq!(texts(&agent), ["one", "One", REWOUND, "again"]);
    }

    /// A request the agent made while its rewind was out goes with the cut
    /// entries: answered cancelled, and the turn it blocked is idle, so
    /// the prompt that waited goes out. One from before the cut stays.
    #[test]
    fn a_rewind_answers_the_requests_it_cuts_cancelled() {
        let mut agent = Agent::managing();
        let id = rewinding(&mut agent);
        agent.ask(json!("p1"), &ALLOW_REJECT);
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
        agent.prompt("again");
        let sent = agent.sent.len();
        let out = agent.feed(&result(id, json!({"rewound": true})));
        assert_eq!(shape(&out.events)[..3], ["answered", "rewound", "added notice"]);
        assert_eq!(
            agent.sent_since(sent)[0],
            json!({"jsonrpc": "2.0", "id": "p1", "result": {"outcome": {"outcome": "cancelled"}}})
        );
        assert!(agent.s.rpc().waiting().is_empty());
        assert_eq!(texts(&agent), ["one", "One", REWOUND, "again"]);
        assert_eq!(*agent.turn_state(), TurnState::Working);

        let mut agent = Agent::managing();
        let id = agent.turn("three");
        let kept = agent.ask(json!("p1"), &ALLOW_REJECT);
        agent.end(id, "end_turn");
        let id = agent.turn("four");
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c4",
            "capabilities": {"fork": {}, "rewind": {}},
            "anchor": {"type": "tool_call", "toolCallId": "call_1", "position": "after"}})));
        agent.end(id, "end_turn");
        let entry = agent.user_entry("four");
        assert_eq!(agent.cmd(Command::Rewind { req: 8, entry }).reply, Some(Ok(())));
        let id = agent.last("_session/rewind")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"rewound": true})));
        assert_eq!(agent.s.rpc().waiting().keys().collect::<Vec<_>>(), [&kept]);
    }

    #[test]
    fn a_refusal_cuts_nothing_and_answers_in_words() {
        let words = [
            ("busy", "the agent is busy; try again once it's idle"),
            ("backgroundWork", "background work is running, and rewinding would stop it"),
            ("beforeCompaction", "this message is before the conversation was compacted"),
            ("providerRefused", "the agent refused to rewind; the conversation is as it was"),
            ("persistFailed", "the agent couldn't save the rewind; the conversation is as it was"),
            // A control character is replaced, as `clean` does everywhere.
            ("other\u{7}Reason", "the agent didn't rewind: other\u{fffd}Reason"),
        ];
        for (reason, said) in words {
            let mut agent = Agent::managing();
            let before = agent.entries();
            let id = rewinding(&mut agent);
            let out = agent.feed(&result(id, json!({"rewound": false, "reason": reason})));
            assert!(out.events.is_empty(), "{reason}: the client is told, the log unchanged");
            assert_eq!(agent.entries(), before, "{reason}");
            assert_eq!(out.managed, [Managed { req: 7, result: Err(said.to_owned()) }], "{reason}");
            // The point still offers rewind.
            assert_eq!(agent.s.transcript().entry(agent.user_entry("two")).and_then(Entry::point).map(|p| p.uses), Some(PointUse::ForkAndRewind));
        }
    }

    #[test]
    fn a_cursor_the_agent_no_longer_holds_loses_its_point() {
        let mut agent = Agent::managing();
        let id = rewinding(&mut agent);
        let out = agent.feed(
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602,
                "message": "Invalid params: Cursor c2 is not in session s1", "data": {"cursorId": "c2"}}})
            .to_string(),
        );
        let said = "Invalid params: Cursor c2 is not in session s1".to_owned();
        assert_eq!(out.managed, [Managed { req: 7, result: Err(said.clone()) }]);
        assert_eq!(agent.notices(), [format!("the agent didn't rewind: {said}")]);
        assert_eq!(agent.s.transcript().entry(agent.user_entry("two")).and_then(Entry::point), None);
        assert!(agent.s.anchors.cursors.is_empty());
    }

    #[test]
    fn another_error_says_its_details_and_keeps_the_point() {
        let mut agent = Agent::managing();
        let id = rewinding(&mut agent);
        let out = agent.feed(
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603,
                "message": "Internal error", "data": {"details": "disk full"}}})
            .to_string(),
        );
        assert_eq!(out.managed, [Managed { req: 7, result: Err("Internal error: disk full".into()) }]);
        assert!(agent.s.transcript().entry(agent.user_entry("two")).and_then(Entry::point).is_some());
    }

    #[test]
    fn a_rewind_that_needs_a_login_goes_to_the_login() {
        let mut agent = Agent::managing();
        let id = rewinding(&mut agent);
        let out = agent.feed(&error(id, AUTH_REQUIRED, "sign in"));
        assert!(matches!(agent.agent_state(), AgentState::LoginRequired { .. }));
        assert_eq!(out.managed, [Managed { req: 7, result: Err(Refused::LoginRequired.to_string()) }]);
    }

    #[test]
    fn a_rewind_out_when_the_agent_ends_is_answered_with_why() {
        let mut agent = Agent::managing();
        rewinding(&mut agent);
        let out = agent.exit();
        assert_eq!(out.managed.len(), 1);
        assert_eq!(out.managed[0].req, 7);
        assert!(out.managed[0].result.is_err());
        assert_eq!(agent.s.rpc().rewinding(), None);
    }

    #[test]
    fn a_rewinds_answer_lost_with_the_tail_keeps_the_log_and_says_so() {
        let mut agent = Agent::managing();
        rewinding(&mut agent);
        agent.prompt("again");
        let before = agent.entries();
        let out = agent.step(Input::OutputLost);
        assert_eq!(out.managed, [Managed { req: 7, result: Err(REWIND_LOST.to_owned()) }]);
        assert!(agent.notices().iter().any(|notice| notice == REWIND_LOST));
        assert_eq!(agent.entries()[..before.len()], before[..]);
        // The prompt that waited went out.
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "again");
    }

    /// `agents-bounds-no-silent-loss` task 2.2 and the scenario "A rewind's
    /// answer too long".
    #[test]
    fn a_rewinds_answer_too_long_or_unreadable_keeps_the_log_and_says_so() {
        for answer in [long_answer, bad_answer] {
            let mut agent = Agent::managing();
            agent.small_lines();
            let id = rewinding(&mut agent);
            agent.prompt("again");
            let before = agent.entries();
            let out = agent.feed(&answer(id));
            assert_eq!(out.managed, [Managed { req: 7, result: Err(REWIND_UNREAD.to_owned()) }]);
            assert_eq!(agent.entries()[..before.len()], before[..], "the log keeps its entries");
            assert_eq!(agent.notices().last().map(String::as_str), Some(REWIND_UNREAD));
            assert_eq!(agent.notices().len(), 1, "no drop notice");
            assert_eq!(agent.s.rpc().rewinding(), None);
            assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "again");
        }
    }
}
