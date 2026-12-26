//! The fork (OpenSpec change `agents-air-session-management`, design
//! decision 5): `AGENT_FORK` names a user entry whose point allows fork, or
//! none for the whole conversation, and `session/fork` goes out with its
//! cursor or without one. The agent's answer names the new conversation,
//! which this agent then closes (when it offers `close`), and the client
//! is answered with its id and directory. The source is untouched: no
//! event, no phase change. Not checkpointed: a fork out at a core restart
//! is answered to no request, and its conversation is under the agent's
//! list.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`), as the rest of the
//! reducer.

use brindle_remote_protocol::RequestId;
use brindle_transcript::{Entry, EntryId};

use crate::acp::limits::MAX_SESSION_ID;

use super::failures::error_words;
use super::{Answer, Managed, Moment, Refused, Settled, Step};

/// The words of a fork's, an archive's or a rename's answer Brindle can't
/// read.
pub const UNREAD_ANSWER: &str = "the agent's answer couldn't be read";

impl Step<'_> {
    /// `AGENT_FORK` `req` before user entry `entry`, or whole with none:
    /// refused, saying why and sending nothing, unless the agent is ready,
    /// the conversation forks, no turn runs, nothing else is under way,
    /// and the entry's point allows it.
    pub(super) fn fork(&mut self, req: RequestId, entry: Option<EntryId>) -> Result<(), Refused> {
        let session = self.readiness()?;
        if !self.s.forks {
            return Err(Refused::ForkNotOffered);
        }
        if self.occupied() {
            return Err(Refused::StopTurnFirst);
        }
        if self.manage_busy() {
            return Err(Refused::ManageBusy);
        }
        if self.changing_remote() {
            return Err(Refused::RemoteChanging);
        }
        let cursor = match entry {
            None => None,
            Some(entry) => match self.s.transcript.entry(entry).and_then(Entry::point) {
                Some(point) if point.uses.forks() => Some(point.cursor.clone()),
                Some(_) | None => return Err(Refused::NoForkPoint { entry }),
            },
        };
        let cwd = self.conversation_cwd();
        let line = self.s.rpc.fork(req, &session, &cwd, cursor.as_deref());
        self.out.stdin.extend(line);
        // The fork itself isn't kept, but the id it took is: a restored
        // session never sends another request under it.
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// The directory the conversation works in: its own, else the
    /// session's.
    fn conversation_cwd(&self) -> String {
        self.s
            .transcript
            .conversation()
            .map_or_else(|| self.s.cwd.clone(), |conversation| conversation.cwd.clone())
    }

    /// The agent's answer to the fork for `req`: with a usable id, the new
    /// conversation is closed on this agent and the client gets it; an
    /// error or an answer Brindle can't read is refused in words.
    pub(super) fn forked(&mut self, req: RequestId, result: Answer<'_>) {
        let result = match result {
            Answer::Result(value) => match self.s.rpc.dialect().fork_result(&value) {
                Ok(id) if usable_id(&id) => {
                    // This agent stops holding it: the fork's own zone
                    // continues it in an agent of its own.
                    if self.s.closes {
                        let line = self.s.rpc.close_session(&id);
                        self.out.stdin.extend(line);
                    }
                    Ok(Settled::Forked {
                        id,
                        cwd: self.conversation_cwd(),
                    })
                }
                Ok(_) | Err(_) => Err(UNREAD_ANSWER.to_owned()),
            },
            Answer::Error(error) => Err(error_words(error)),
            Answer::Unread(unread) => Err(format!("the agent's answer to the fork {}", unread.cause())),
        };
        self.out.managed.push(Managed { req, result });
    }
}

/// Whether a conversation id the agent gave can be kept whole: non-empty,
/// within [`MAX_SESSION_ID`], with no control character.
fn usable_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_SESSION_ID && !id.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    #[test]
    fn a_fork_at_a_point_sends_its_cursor_closes_the_new_session_and_answers_with_it() {
        let mut agent = Agent::managing();
        let before = agent.entries();
        let two = agent.user_entry("two");
        let out = agent.cmd(Command::Fork { req: 3, entry: Some(two) });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest), "its id counted");
        let fork = agent.last("session/fork").clone();
        assert_eq!(fork["params"], json!({"sessionId": "s1", "cwd": "/home/u/src", "mcpServers": [], "cursorId": "c2"}));
        let out = agent.feed(&result(fork["id"].as_u64().unwrap(), json!({"sessionId": "f1"})));
        assert_eq!(
            out.managed,
            [Managed { req: 3, result: Ok(Settled::Forked { id: "f1".into(), cwd: "/home/u/src".into() }) }]
        );
        assert_eq!(agent.last("session/close")["params"], json!({"sessionId": "f1"}));
        assert!(out.events.is_empty(), "the source is untouched");
        assert_eq!(agent.entries(), before);
        assert!(matches!(agent.s.phase(), Phase::Ready { session } if session == "s1"));
    }

    #[test]
    fn a_whole_fork_names_no_cursor() {
        let mut agent = Agent::managing();
        assert_eq!(agent.cmd(Command::Fork { req: 3, entry: None }).reply, Some(Ok(())));
        assert_eq!(agent.last("session/fork")["params"], json!({"sessionId": "s1", "cwd": "/home/u/src", "mcpServers": []}));
    }

    #[test]
    fn a_fork_is_refused_unless_the_agent_forks_idle_at_a_point() {
        let mut agent = Agent::managing();
        let one = agent.user_entry("one");
        assert_eq!(agent.cmd(Command::Fork { req: 1, entry: Some(one) }).reply, Some(Err(Refused::NoForkPoint { entry: one })));
        agent.turn("three");
        assert_eq!(agent.cmd(Command::Fork { req: 2, entry: None }).reply, Some(Err(Refused::StopTurnFirst)));
        let mut agent = Agent::managing();
        assert_eq!(agent.cmd(Command::Fork { req: 3, entry: None }).reply, Some(Ok(())));
        assert_eq!(agent.cmd(Command::Fork { req: 4, entry: None }).reply, Some(Err(Refused::ManageBusy)));
        let mut plain = Agent::ready();
        assert_eq!(plain.cmd(Command::Fork { req: 5, entry: None }).reply, Some(Err(Refused::ForkNotOffered)));
        let mut starting = Agent::new();
        assert_eq!(starting.cmd(Command::Fork { req: 6, entry: None }).reply, Some(Err(Refused::NotReady)));
    }

    #[test]
    fn an_error_or_an_unusable_answer_refuses_the_fork_and_closes_nothing() {
        let long = "x".repeat(MAX_SESSION_ID + 1);
        type Answer<'a> = &'a dyn Fn(u64) -> String;
        let answers: [(&str, Answer, &str); 4] = [
            ("an error", &|id| error(id, -32603, "Internal error"), "Internal error"),
            ("no id", &|id| result(id, json!({})), UNREAD_ANSWER),
            ("an empty id", &|id| result(id, json!({"sessionId": ""})), UNREAD_ANSWER),
            ("a long id", &|id| result(id, json!({"sessionId": long})), UNREAD_ANSWER),
        ];
        for (what, answer, said) in answers {
            let mut agent = Agent::managing();
            agent.cmd(Command::Fork { req: 3, entry: None });
            let id = agent.last("session/fork")["id"].as_u64().unwrap();
            let out = agent.feed(&answer(id));
            assert_eq!(out.managed, [Managed { req: 3, result: Err(said.to_owned()) }], "{what}");
            assert!(!agent.sent_methods().contains(&"session/close"), "{what}");
        }
    }

    /// `agents-bounds-no-silent-loss` task 2.1: never the agent's refusal.
    #[test]
    fn an_answer_too_long_or_unreadable_refuses_the_fork_saying_so() {
        let mut agent = Agent::managing();
        agent.small_lines();
        agent.cmd(Command::Fork { req: 3, entry: None });
        let id = agent.last("session/fork")["id"].as_u64().unwrap();
        let out = agent.feed(&long_answer(id));
        let said = format!("the agent's answer to the fork {}", long_cause(id));
        assert_eq!(out.managed, [Managed { req: 3, result: Err(said) }]);
        agent.cmd(Command::Fork { req: 4, entry: None });
        let id = agent.last("session/fork")["id"].as_u64().unwrap();
        let out = agent.feed(&bad_answer(id));
        let said = "the agent's answer to the fork isn't one Brindle can read".to_owned();
        assert_eq!(out.managed, [Managed { req: 4, result: Err(said) }]);
        assert!(!agent.sent_methods().contains(&"session/close"));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    /// `agents-bounds-no-silent-loss` task 2.1: a close's answer changes
    /// nothing, however it came.
    #[test]
    fn a_close_answer_too_long_or_unreadable_changes_nothing() {
        for answer in [long_answer, bad_answer] {
            let mut agent = Agent::managing();
            agent.cmd(Command::Fork { req: 3, entry: None });
            let id = agent.last("session/fork")["id"].as_u64().unwrap();
            agent.feed(&result(id, json!({"sessionId": "f1"})));
            let close = agent.last("session/close")["id"].as_u64().unwrap();
            agent.small_lines();
            let out = agent.feed(&answer(close));
            assert!(out.events.is_empty() && out.managed.is_empty() && out.stdin.is_empty());
            assert!(agent.s.rpc().outgoing().is_empty(), "the close is settled");
            assert!(agent.s.process.bad.is_none());
        }
    }

    #[test]
    fn a_fork_out_when_the_agent_ends_is_answered_with_why() {
        let mut agent = Agent::managing();
        agent.cmd(Command::Fork { req: 3, entry: None });
        let out = agent.exit();
        assert_eq!(out.managed.iter().map(|m| m.req).collect::<Vec<_>>(), [3]);
        assert!(out.managed[0].result.is_err());
    }

    #[test]
    fn the_conversation_says_whether_it_forks() {
        let agent = Agent::managing();
        assert!(agent.s.transcript().conversation().is_some_and(|c| c.fork));
        let agent = Agent::ready();
        assert!(agent.s.transcript().conversation().is_some_and(|c| !c.fork));
    }
}
