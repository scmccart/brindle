//! What Brindle tells an agent beside the agent's own instructions (OpenSpec
//! change `agents-brindle-instructions`): the text, which starts carry it,
//! and what happens when an agent refuses a start that does.
//!
//! - **Only an agent that offers to take it gets it**, by its `initialize`
//!   answer, never by its name.
//! - **A refused start is sent once more without it.** Why an agent refused
//!   can't be told from its error, so any error but a login's demand or a
//!   usage limit counts, unless the agent had begun to replay the
//!   conversation. The second answer stands.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_transcript::{Entry, NoticeLevel, NoticeWeight};

use crate::acp::envelope::RpcError;
use crate::acp::forms::Failure;

use super::failures::error_words;
use super::lifecycle::{Greeting, Phase, REPLAY_SHOWN, Replay, Start};
use super::{AgentSession, Step};

/// The notice when a conversation opened only without the text: what is
/// known, since the text may not be why.
pub const LEFT_OUT: &str = "the agent refused to start with Brindle's instructions, so it was started without them";

/// Whether the session's starts carry Brindle's text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Instructions {
    /// The agent doesn't offer to take it.
    #[default]
    NotTaken,
    /// Each start carries it.
    Carried,
    /// The agent refused the last start with it, which went out once more
    /// without. The next start carries it again.
    LeftOut,
}

impl Instructions {
    /// For an agent whose `initialize` answer offers to take text, or not.
    pub(super) fn offered(offered: bool) -> Self {
        if offered { Self::Carried } else { Self::NotTaken }
    }

    /// For a start that isn't a refused one's second try.
    pub(super) fn afresh(self) -> Self {
        match self {
            Self::NotTaken => Self::NotTaken,
            Self::Carried | Self::LeftOut => Self::Carried,
        }
    }
}

/// The text a start carries, or none: the one place it is made. The tool it
/// names is Antigravity's, whose way of taking text is the only one offered.
pub(super) fn compose(instructions: Instructions) -> Option<&'static str> {
    match instructions {
        Instructions::Carried => Some(
            "You are running in Brindle, a GUI client.\n\
             - Track multi-step work with your plan tool (`update_steps`). Keep it current.",
        ),
        Instructions::NotTaken | Instructions::LeftOut => None,
    }
}

/// The log's words, after "its agent", for a start that carries `text`.
pub(super) fn given_line(text: &str) -> String {
    format!("is given Brindle's instructions: {text:?}")
}

/// The same for the agent's refusal of one.
fn refused_line(error: &RpcError) -> String {
    format!("refused to start with Brindle's instructions: {:?}", error_words(error))
}

impl AgentSession {
    /// Whether a start that carries the text is out, so its answer may send
    /// it again without.
    pub(super) fn instructions_out(&self) -> bool {
        let out = matches!(self.phase, Phase::Creating { .. } | Phase::Resuming { .. } | Phase::Loading { .. });
        out && self.instructions == Instructions::Carried
    }
}

impl Step<'_> {
    /// Whether the start the agent refused with `error` goes out again
    /// without the text: it carried it, the text may be why, and the agent
    /// replayed nothing, which a second load would show twice.
    pub(super) fn may_leave_instructions_out(&self, error: &RpcError) -> bool {
        let may_be_why = match self.s.rpc.dialect().failure(error) {
            Failure::InvalidParams | Failure::Other => true,
            Failure::AuthRequired | Failure::QuotaExceeded { .. } | Failure::VersionRefused { .. } => false,
        };
        may_be_why && self.s.instructions_out() && !self.replayed()
    }

    /// Whether the load that is out has replayed anything.
    fn replayed(&self) -> bool {
        match &self.s.phase {
            Phase::Loading { replay: Replay::Muted { updates }, .. } => *updates > 0,
            // Its own entries follow its notice; a choice refused before it
            // may have left some.
            Phase::Loading { replay: Replay::Shown, .. } => {
                let newest = self.s.transcript.entries().rev().map(|(_, entry)| entry);
                newest
                    .take_while(|entry| !matches!(entry, Entry::Notice { text, .. } if text == REPLAY_SHOWN))
                    .any(|entry| !matches!(entry, Entry::Notice { .. }))
            }
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => false,
        }
    }

    /// Sends the `start` refused with `error` once more, without the text.
    pub(super) fn start_without_instructions(&mut self, start: Start, greeting: Greeting, error: &RpcError) {
        self.s.instructions = Instructions::LeftOut;
        self.send_start(start, greeting);
        self.out.instructions = Some(refused_line(error));
    }

    /// The conversation is open: says so when that took leaving the text
    /// out.
    pub(super) fn say_instructions_left_out(&mut self) {
        match self.s.instructions {
            Instructions::LeftOut => self.notice(NoticeLevel::Info, NoticeWeight::Detail, LEFT_OUT.to_owned()),
            Instructions::NotTaken | Instructions::Carried => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{AgentState, Continuation};

    use super::super::harness::*;
    use super::super::lifecycle::REPLAY_SHOWN;
    use super::super::*;
    use super::*;

    const TEXT: &str = "You are running in Brindle, a GUI client.\n\
        - Track multi-step work with your plan tool (`update_steps`). Keep it current.";

    /// `capabilities` with Antigravity's offer to take text.
    fn taking(mut capabilities: Value) -> Value {
        capabilities["_meta"] = json!({"antigravity": {"systemPrompt": {"append": true}}});
        capabilities
    }

    fn started(mut agent: Agent, capabilities: Value) -> Agent {
        agent.spawned();
        agent.feed(&initialized(1, capabilities));
        agent
    }

    fn continuing(capabilities: Value) -> Agent {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::ResumeAndLoad), "0.3.0".into(), PathStyle::Posix);
        started(agent, capabilities)
    }

    fn id_of(agent: &Agent, method: &str) -> u64 {
        agent.last(method)["id"].as_u64().expect("an id")
    }

    fn refuse(agent: &mut Agent, method: &str) -> Output {
        let id = id_of(agent, method);
        agent.feed(&error(id, -32602, "unknown _meta"))
    }

    /// Whether each request of `method` carried the text, in order.
    fn carried(agent: &Agent, method: &str) -> Vec<bool> {
        let sent = agent.sent.iter().filter(|line| line["method"] == method);
        sent.map(|line| match line["params"].get("_meta") {
            Some(meta) => {
                assert_eq!(*meta, json!({"antigravity": {"systemPrompt": {"append": TEXT}}}));
                true
            }
            None => false,
        })
        .collect()
    }

    const GIVEN: &str = "is given Brindle's instructions: \"You are running in Brindle, a GUI client.\\n\
        - Track multi-step work with your plan tool (`update_steps`). Keep it current.\"";
    const REFUSED: &str = "refused to start with Brindle's instructions: \"unknown _meta\"";

    fn left_out(agent: &Agent) -> usize {
        agent.notices().iter().filter(|text| *text == LEFT_OUT).count()
    }

    #[test]
    fn a_new_conversation_carries_the_text_for_an_agent_that_takes_it() {
        let mut agent = Agent::new();
        agent.spawned();
        let out = agent.feed(&initialized(1, taking(both())));
        assert_eq!(carried(&agent, "session/new"), [true]);
        assert_eq!(out.instructions.as_deref(), Some(GIVEN));
        let out = agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(out.instructions, None);
        assert_eq!(agent.notices(), Vec::<String>::new());
    }

    /// By the offer alone: Antigravity's name gets nothing without it.
    #[test]
    fn an_agent_that_doesnt_offer_to_take_it_gets_nothing() {
        for name in ["fake", CLAUDE, "Antigravity ACP Server"] {
            let mut agent = Agent::new();
            agent.spawned();
            let out = agent.feed(&initialized_as(name, 1, both()));
            assert_eq!((carried(&agent, "session/new"), out.instructions), (vec![false], None), "{name}");
            // Nor is its refusal answered by another try.
            refuse(&mut agent, "session/new");
            assert_eq!(agent.sent_methods(), ["initialize", "session/new"], "{name}");
            assert!(matches!(agent.agent_state(), AgentState::Failed { .. }));
        }
    }

    #[test]
    fn the_text_goes_beside_the_rest_of_the_meta() {
        let mut agent = Agent::new();
        agent.s.suggestions = Suggestions::Off;
        let agent = started(agent, taking(both()));
        assert_eq!(
            agent.last("session/new")["params"]["_meta"],
            json!({"claudeCode": {"options": {"promptSuggestions": false}},
                   "antigravity": {"systemPrompt": {"append": TEXT}}})
        );
    }

    #[test]
    fn a_load_a_resume_and_a_clear_carry_it_and_a_fork_doesnt() {
        let mut fresh = Agent::new();
        fresh.s = AgentSession::continuing(conversation_s1(Continuation::ResumeAndLoad), "0.3.0".into(), PathStyle::Posix);
        fresh.spawned();
        let out = fresh.feed(&initialized(1, taking(both())));
        assert_eq!((carried(&fresh, "session/load"), out.instructions.as_deref()), (vec![true], Some(GIVEN)));

        let mut agent = started(Agent::new(), taking(json!({"loadSession": true,
            "sessionCapabilities": {"resume": {}, "fork": {}}})));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent.cmd(Command::Fork { req: 3, entry: None });
        assert_eq!(carried(&agent, "session/fork"), [false], "its own zone loads it, with the text");
        let out = agent.cmd(Command::Clear);
        assert_eq!((carried(&agent, "session/new"), out.instructions.as_deref()), (vec![true, true], Some(GIVEN)));
        let id = id_of(&agent, "session/new");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        agent.exit();
        let greeting = agent.restart();
        let out = agent.feed(&initialized(greeting, taking(both())));
        assert_eq!((carried(&agent, "session/resume"), out.instructions.as_deref()), (vec![true], Some(GIVEN)));

        // Another version of the agent, which no longer offers to take it.
        agent.exit();
        let greeting = agent.restart();
        let out = agent.feed(&initialized(greeting, both()));
        assert_eq!((carried(&agent, "session/resume"), out.instructions), (vec![true, false], None));
    }

    /// A usage limit says why itself, and asking again would meet it again.
    #[test]
    fn a_start_refused_at_a_usage_limit_isnt_tried_again() {
        let mut agent = started(Agent::new(), taking(both()));
        agent.feed(&error(2, -32003, "you've hit your limit"));
        assert_eq!(carried(&agent, "session/new"), [true]);
        assert!(matches!(agent.agent_state(), AgentState::Failed { .. }));
    }

    #[test]
    fn a_refused_new_conversation_opens_without_it_and_says_so() {
        let mut agent = started(Agent::new(), taking(both()));
        let out = refuse(&mut agent, "session/new");
        assert_eq!((out.instructions.as_deref(), out.checkpoint), (Some(REFUSED), Some(Moment::BeforeRequest)));
        assert_eq!(carried(&agent, "session/new"), [true, false]);
        assert!(matches!(agent.agent_state(), AgentState::Starting { .. }));
        let id = id_of(&agent, "session/new");
        agent.feed(&result(id, json!({"sessionId": "s1"})));
        assert!(matches!(agent.agent_state(), AgentState::Ready { .. }));
        assert_eq!(agent.notices(), [LEFT_OUT]);
        let hidden = |entry: &Entry| matches!(entry, Entry::Notice { weight: NoticeWeight::Detail, .. });
        assert!(agent.entries().iter().all(hidden));
    }

    /// One more try, whatever the start, and the second refusal's words.
    #[test]
    fn a_start_refused_twice_fails_as_before() {
        let new = || started(Agent::new(), taking(both()));
        let load = || continuing(taking(both()));
        let resume = || continuing(taking(resume_only()));
        let starts: [(&str, &dyn Fn() -> Agent); 3] = [("session/new", &new), ("session/load", &load), ("session/resume", &resume)];
        for (method, start) in starts {
            let mut agent = start();
            refuse(&mut agent, method);
            let id = id_of(&agent, method);
            agent.feed(&error(id, -32603, "the disk is full"));
            assert_eq!(carried(&agent, method), [true, false], "{method}");
            let AgentState::Failed { message } = agent.agent_state() else {
                panic!("{method}: {:?}", agent.agent_state());
            };
            assert!(message.contains("the disk is full"), "{message}");
            assert_eq!(left_out(&agent), 0, "the text wasn't why");
        }
    }

    /// A refused load is asked for again only while nothing was replayed,
    /// and its notice stands once.
    #[test]
    fn a_refused_load_is_tried_again_unless_it_had_begun() {
        let mut agent = continuing(taking(both()));
        refuse(&mut agent, "session/load");
        assert_eq!(carried(&agent, "session/load"), [true, false]);
        agent.feed(&said("Hello."));
        let id = id_of(&agent, "session/load");
        agent.feed(&result(id, json!({})));
        assert_eq!(agent.notices(), [REPLAY_SHOWN, LEFT_OUT]);

        let mut agent = continuing(taking(both()));
        agent.feed(&said("Hello."));
        refuse(&mut agent, "session/load");
        assert_eq!(carried(&agent, "session/load"), [true]);
        assert!(matches!(agent.agent_state(), AgentState::Failed { .. }));

        // The same for a replay the log already holds.
        for begun in [false, true] {
            let mut agent = started(Agent::new(), taking(load_only()));
            agent.feed(&result(2, json!({"sessionId": "s1"})));
            agent.exit();
            let greeting = agent.restart();
            agent.feed(&initialized(greeting, taking(load_only())));
            if begun {
                agent.feed(&said("Hello."));
            }
            refuse(&mut agent, "session/load");
            assert_eq!(carried(&agent, "session/load").len(), if begun { 1 } else { 2 });
        }
    }

    /// The next start of the same process carries it again: the refusal may
    /// have been of something else, or of a load alone.
    #[test]
    fn a_later_start_carries_it_again() {
        let mut agent = started(Agent::new(), taking(both()));
        refuse(&mut agent, "session/new");
        let id = id_of(&agent, "session/new");
        agent.feed(&result(id, json!({"sessionId": "s1"})));
        agent.cmd(Command::Clear);
        assert_eq!(carried(&agent, "session/new"), [true, false, true]);
        // Refused too, the clear goes on without it, on the same agent.
        refuse(&mut agent, "session/new");
        let id = id_of(&agent, "session/new");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        assert_eq!(carried(&agent, "session/new"), [true, false, true, false]);
        assert_eq!(agent.notices(), [LEFT_OUT], "the new conversation's own");
        assert_eq!(agent.sent_methods().iter().filter(|method| **method == "initialize").count(), 1);
    }

    /// A login's demand is no refusal of the text: the start after it
    /// carries it.
    #[test]
    fn a_login_demand_keeps_the_text() {
        let mut agent = started(Agent::new(), taking(both()));
        agent.feed(&error(2, AUTH_REQUIRED, "log in"));
        assert_eq!(agent.sent_methods(), ["initialize", "session/new"]);
        agent.step(Input::Authenticated);
        assert_eq!(carried(&agent, "session/new"), [true, true]);
    }

    /// The second try comes before the one in a process of its own
    /// (`agents-shared-process`, decision 10).
    #[test]
    fn a_shared_process_is_left_only_after_the_second_refusal() {
        let new = started(Agent::new(), taking(both()));
        for (mut agent, method) in [(new, "session/new"), (continuing(taking(both())), "session/load")] {
            agent.s.others = true;
            assert_eq!(refuse(&mut agent, method).release, None, "{method}");
            assert_eq!(refuse(&mut agent, method).release, Some(Release::Restart(Restart::Alone)), "{method}");
            assert_eq!(carried(&agent, method), [true, false]);
        }
    }

    /// What a choice refused half-way left in the log is no replay of the
    /// next one.
    #[test]
    fn a_choice_after_a_half_replayed_one_is_tried_again() {
        let mut agent = Agent::choosing_offering(taking(json!({"loadSession": true, "sessionCapabilities": {"list": {}}})));
        agent.choose(Some("c1"));
        let hello = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Hello."}});
        agent.feed(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "c1", "update": hello}}).to_string());
        refuse(&mut agent, "session/load");
        assert_eq!(carried(&agent, "session/load"), [true], "it had begun");
        agent.choose(Some("c2"));
        refuse(&mut agent, "session/load");
        assert_eq!(carried(&agent, "session/load"), [true, true, false]);
    }

    /// `process R2`: a new core knows whether the start that is out carried
    /// the text, so it tries again once, and no more.
    #[test]
    fn a_new_core_goes_on_from_either_try() {
        let mut agent = started(Agent::new(), taking(both()));
        agent.s = agent.round_trip();
        refuse(&mut agent, "session/new");
        assert_eq!(carried(&agent, "session/new"), [true, false]);
        agent.s = agent.round_trip();
        refuse(&mut agent, "session/new");
        assert_eq!(carried(&agent, "session/new"), [true, false]);
        assert!(matches!(agent.agent_state(), AgentState::Failed { .. }));
    }
}
