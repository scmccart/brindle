//! The clear (OpenSpec change `agents-clear-rename`, design decision 3): a
//! new ACP session on the running agent, the old conversation's option
//! values carried into it, the log cut at `session/new`'s answer, and the
//! old session closed when the agent offers `close`. An agent that refuses
//! a second session is started again for the new conversation
//! (`lifecycle.rs`, `not_created`); a failed restart leaves the log uncut.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_transcript::{AgentState, AgentTurn, Conversation, EntryId, Event, NoticeLevel, NoticeWeight, Slot};

use crate::acp::forms::Offered;

use super::lifecycle::{Applied, Greeting, Phase, Start};
use super::login::AfterLogin;
use super::options::Compare;
use super::restore::KeptValue;
use super::{Moment, Refused, Step};

/// A clear under way: the ACP session of the conversation cleared, the
/// values carried into the new one, and how the new one is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clearing {
    pub old: String,
    /// The old conversation's option values as last in effect.
    pub values: Vec<KeptValue>,
    pub via: Via,
    /// The notice that the agent was started again for the new
    /// conversation, shown again after the cut so the new log says why its
    /// process is new.
    pub notice: Option<String>,
}

/// Where a clear's `session/new` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// The running agent, beside the old session, which is closed after
    /// the cut when the agent offers `close`.
    Session,
    /// The agent started again after it refused a second session: the old
    /// session ended with its process, so none is closed.
    Restart,
}

/// Whether a clear is under way in `phase`: from `AGENT_CLEAR`'s
/// `session/new` (or the restart it fell back to) until the new
/// conversation's values are set.
pub(super) fn clearing(phase: &Phase) -> bool {
    match phase {
        Phase::Spawning { start } | Phase::Restarting { start, .. } => {
            clears(start)
        }
        Phase::Creating { clearing, .. } => clearing.is_some(),
        Phase::Applying { applied, .. } => match applied {
            Applied::Clearing { .. } => true,
            Applied::Starting | Applied::Restoring => false,
        },
        Phase::LoginRequired(login) | Phase::LoggingIn { login, .. } => match &login.then {
            AfterLogin::Start(start) => clears(start),
            AfterLogin::Ready { .. } => false,
        },
        Phase::Resuming { .. }
        | Phase::Loading { .. }
        | Phase::Ready { .. }
        | Phase::Choosing { .. }
        | Phase::Refused
        | Phase::Broken
        | Phase::Exited
        | Phase::Lost => false,
    }
}

impl super::AgentSession {
    /// Whether the agent is hung up after a start for a clear failed: its
    /// exit then leaves the conversation it was to clear to be continued,
    /// as an agent's own exit does, not ended as a hang-up's.
    pub fn failed_clear(&self) -> bool {
        matches!(self.phase, Phase::Refused) && !matches!(self.transcript.agent(), AgentState::Failed { .. })
    }
}

fn clears(start: &Start) -> bool {
    match start {
        Start::Clear(_) => true,
        Start::New | Start::Continue { .. } | Start::Choose => false,
    }
}

/// The info notice when the agent refused a second session and is started
/// again for the clear.
pub(super) fn restarted_notice(name: &str, why: &str) -> String {
    format!("{name} couldn't start a second conversation ({why}), so Brindle restarted it")
}

/// The error notice when an agent started again for a clear failed: the
/// log keeps the conversation, which can be continued.
pub(super) fn not_cleared_notice(why: &str) -> String {
    format!("{why}; the conversation wasn't cleared, and can be continued")
}

/// The warning notice when a clear's `session/new` answer was lost while
/// the terminal server restarted: the agent goes on in the old session.
pub(super) const CLEAR_LOST: &str =
    "the clear didn't finish: its answer was lost while the terminal server restarted, so the conversation goes on";

/// The warning notice when a clear waiting for its turn's end is dropped
/// because the agent needs a login.
pub(super) const CLEAR_DROPPED: &str = "the clear didn't happen: the agent needs a login";

impl Step<'_> {
    /// `AGENT_CLEAR`: with the agent ready, a new conversation is opened
    /// at once; during a turn the turn is cancelled as `AGENT_CANCEL` does,
    /// and the clear waits for the prompt's answer. Refused while a clear
    /// is under way, as a prompt is while the agent isn't ready, and while
    /// the agent hasn't answered about a message given to its turn, since
    /// the answer is the old conversation's (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`, decision 4). A message the turn
    /// is already being stopped for goes to the new conversation.
    pub(super) fn clear(&mut self) -> Result<(), Refused> {
        if self.s.pending_clear || clearing(&self.s.phase) {
            return Err(Refused::ClearBusy);
        }
        let session = match self.readiness() {
            Ok(session) => session,
            Err(Refused::NotReady) => return Err(Refused::ClearNotReady),
            Err(why) => return Err(why),
        };
        if self.s.rpc.steering() {
            return Err(Refused::WithTheAgent);
        }
        // Its answer is the old conversation's too (`agents-remote-control`,
        // decision 4).
        if self.changing_remote() {
            return Err(Refused::RemoteChanging);
        }
        // The agent's own turn has no answer to wait for: it is stopped,
        // and the new conversation opened at once
        // (`agents-form-elicitation`, decision 14).
        if self.running() || self.s.transcript.agent_turn() == AgentTurn::Running {
            self.cancel();
        }
        self.requeue_stopping();
        if self.running() {
            self.s.pending_clear = true;
            return Ok(());
        }
        self.begin_clear(session);
        Ok(())
    }

    /// The clear of the conversation in ACP session `old` starts: its
    /// `session/new`, carrying the values last in effect.
    ///
    /// The old conversation's Remote Control ends with it, and is forgotten
    /// here: the new one's may be reported before `session/new` is answered
    /// (`agents-remote-control`, decision 3).
    pub(super) fn begin_clear(&mut self, old: String) {
        self.forget_remote();
        let greeting = self.greeting_now();
        let clearing = Clearing {
            old,
            values: self.s.kept.clone(),
            via: Via::Session,
            notice: None,
        };
        self.start(Start::Clear(clearing), greeting);
    }

    /// The clear waiting for its turn's end goes on, once the turn has
    /// ended with the agent ready.
    pub(super) fn clear_after_turn(&mut self) {
        if !self.s.pending_clear || self.running() {
            return;
        }
        self.s.pending_clear = false;
        if let Phase::Ready { session } = &self.s.phase {
            let session = session.clone();
            self.begin_clear(session);
        }
    }

    /// The clear's `session/new` answered with ACP session `session`: the
    /// cut (every entry so far, and what was the old conversation's), the
    /// new untitled conversation, a prompt sent meanwhile kept, the
    /// options it offered, then the values carried in a restore's order.
    pub(super) fn cleared_into(
        &mut self,
        session: String,
        greeting: Greeting,
        offered: Offered,
        clearing: Clearing,
    ) {
        self.s.tools.opened();
        let cwd = self
            .s
            .transcript
            .conversation()
            .map_or_else(|| self.s.cwd.clone(), |conversation| conversation.cwd.clone());
        let waiting = self.unsent();
        let next = self.s.transcript.next_id();
        if next > EntryId::FIRST {
            let through = EntryId(next.0 - 1);
            // One that outlived its turn, or came while the new
            // conversation opened.
            self.cancel_from(EntryId::FIRST);
            let remote = self.s.transcript.remote_control().cloned();
            self.emit(Event::Cleared { through, listed: self.s.lists });
            // Only the new conversation's can have been reported since the
            // clear began.
            if remote.is_some() {
                self.emit(Event::RemoteControl { state: remote });
            }
            self.s.process.book.forget_through(through);
        }
        // `Cleared` ended the agent's own turn; an empty log has none.
        self.end_agent_turn();
        self.s.anchors.clear();
        // The old conversation's subagents: the clear took their records,
        // and their logs and ids go (`agents-air-background-work`).
        self.forget_children();
        self.forget_heard_calls();
        // The clear took the goal, so the next snapshot is applied whatever
        // its time (decision 12).
        self.s.goal_updated = None;
        // And the tasks, so their order of ends names none of them.
        self.s.task_ends.clear();
        if let Some(notice) = clearing.notice {
            self.notice(NoticeLevel::Info, NoticeWeight::Normal, notice);
        }
        self.say_instructions_left_out();
        self.s.process.run = None;
        self.s.dismissed.clear();
        if let Some((text, attachments)) = waiting {
            self.emit(Event::Queue {
                slot: Slot::Waiting { text, attachments },
            });
        }
        self.mark(Moment::QueueChanged);
        self.emit(Event::Conversation {
            conversation: Conversation {
                id: session.clone(),
                cwd,
                continuation: greeting.continuation,
                title: None,
                usage: None,
                retitle: greeting.retitle,
                fork: self.s.forks,
                // The account's quota stays (`agents-quota-status`).
                details: Box::new(brindle_transcript::SessionDetails {
                    quota: self.opening_quota(),
                    ..brindle_transcript::SessionDetails::default()
                }),
            },
        });
        self.offer_options(offered, Compare::None);
        self.s.starting.clear();
        self.s.restoring = clearing.values;
        let close = match clearing.via {
            Via::Session if self.s.closes => Some(clearing.old),
            Via::Session | Via::Restart => None,
        };
        self.apply_values(session, greeting, Applied::Clearing { close });
    }

    /// Every carried value is set or said: the old session is closed when
    /// there is one to close (its answer changes nothing), then the agent
    /// is ready as after a restore.
    pub(super) fn carried(&mut self, session: String, greeting: Greeting, close: Option<String>) {
        if let Some(old) = close {
            let line = self.s.rpc.close_session(&old);
            self.out.stdin.extend(line);
        }
        self.restored(session, greeting);
    }
}

/// Decision 11's reducer list (tasks 2.2 to 2.5).
#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::OptionValue;
    use brindle_remote_protocol::serde_json::{self, Value, json};
    use brindle_transcript::{AgentState, Continuation, Entry, HoldReason, StartStage, TurnState};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    /// v1's modes in `mode` (Default, Plan) and a model select at `model`
    /// (Opus, Sonnet).
    fn answer(session: &str, mode: &str, model: &str) -> Value {
        json!({"sessionId": session,
            "modes": {"currentModeId": mode, "availableModes": [
                {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]},
            "configOptions": [{"id": "model", "name": "Model", "category": "model", "type": "select",
                "currentValue": model,
                "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]}]})
    }

    fn in_session(session: &str, update: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})
            .to_string()
    }

    /// Ready in `s1` offering `capabilities`, in Plan with Sonnet (moved
    /// there by the agent), one turn done ("first" → "Done.").
    fn talked(capabilities: Value) -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&initialized(1, capabilities));
        agent.feed(&result(2, answer("s1", "default", "opus")));
        agent.feed(&update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})));
        agent.feed(&update(json!({"sessionUpdate": "config_option_update", "configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "sonnet",
             "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]}]})));
        let id = agent.turn("first");
        agent.feed(&said("Done."));
        agent.end(id, "end_turn");
        agent
    }

    fn closing() -> Value {
        json!({"loadSession": true, "sessionCapabilities": {"resume": {}, "close": {}}})
    }

    fn id_of(agent: &Agent, method: &str) -> u64 {
        agent.last(method)["id"].as_u64().expect("an id")
    }

    fn sets_since(agent: &Agent, n: usize) -> Vec<(String, Value)> {
        agent
            .sent_since(n)
            .iter()
            .filter_map(|line| match line["method"].as_str()? {
                "session/set_config_option" => Some((
                    line["params"]["configId"].as_str()?.to_owned(),
                    line["params"]["value"].clone(),
                )),
                "session/set_mode" => Some(("mode".to_owned(), line["params"]["modeId"].clone())),
                _ => None,
            })
            .collect()
    }

    /// Answers every set out in turn as the agent took it.
    fn answer_sets(agent: &mut Agent, from: usize) {
        let mut at = from;
        while matches!(agent.s.phase(), Phase::Applying { .. }) {
            let line = agent
                .sent_since(at)
                .iter()
                .find(|line| matches!(line["method"].as_str(), Some("session/set_mode" | "session/set_config_option")))
                .cloned()
                .expect("a set out");
            let id = line["id"].as_u64().expect("an id");
            let answered = match line["method"].as_str() {
                Some("session/set_config_option") => {
                    let model = line["params"]["value"].as_str().expect("a value");
                    answer("", "plan", model)["configOptions"].clone()
                }
                _ => Value::Null,
            };
            at = agent.sent.len();
            match answered {
                Value::Null => agent.feed(&result(id, json!({}))),
                options => agent.feed(&result(id, json!({"configOptions": options}))),
            };
        }
    }

    fn sent_count(agent: &Agent, method: &str) -> usize {
        agent.sent_methods().iter().filter(|sent| **sent == method).count()
    }

    fn conversation_id(agent: &Agent) -> Option<&str> {
        agent.s.transcript.conversation().map(|conversation| conversation.id.as_str())
    }

    #[test]
    fn an_idle_clear_opens_a_new_conversation_carries_the_values_and_closes_the_old_one() {
        let mut agent = talked(closing());
        assert!(agent.s.closes);
        let sent = agent.sent.len();
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        let new = agent.last("session/new");
        assert_eq!(new["params"]["cwd"], json!("/home/u/src"));
        assert_eq!(new["params"]["mcpServers"], json!([]));
        assert_eq!(*agent.agent_state(), AgentState::starting_in(StartStage::Opening));
        assert!(matches!(agent.s.phase(), Phase::Creating { clearing: Some(Clearing { via: Via::Session, .. }), .. }));
        // Nothing is cut before the answer, and a prompt meanwhile waits.
        let kept = agent.s.transcript.next_id();
        assert!(agent.entries().iter().any(|entry| matches!(entry, Entry::User { .. })));
        assert_eq!(agent.prompt("next").reply, Some(Ok(())));
        assert_eq!(*agent.slot(), waiting("next"));
        // A second clear is refused.
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Err(Refused::ClearBusy)));

        let events = agent.events.len();
        agent.feed(&result(id_of(&agent, "session/new"), answer("s2", "default", "opus")));
        assert_eq!(
            shape(&agent.events[events..events + 3]),
            ["cleared", "queue waiting", "conversation"],
            "the cut first, the waiting prompt kept, then the new conversation"
        );
        assert_eq!(agent.s.transcript.cleared_through(), Some(EntryId(kept.0 - 1)));
        assert_eq!(conversation_id(&agent), Some("s2"));
        let conversation = agent.s.transcript.conversation().expect("a conversation");
        assert_eq!((conversation.title.as_deref(), conversation.usage), (None, None));
        // The values carried: the model first, then the mode; none said.
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("sonnet"))]);
        assert!(matches!(agent.s.phase(), Phase::Applying { applied: Applied::Clearing { close: Some(_) }, .. }));
        answer_sets(&mut agent, sent);
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("sonnet")), ("mode".to_owned(), json!("plan"))]);
        assert_eq!(agent.notices(), Vec::<String>::new(), "a carried value set is no news");
        // The old session is closed, then the waiting prompt goes out in
        // the new one.
        let methods = agent.sent_methods();
        let tail = &methods[methods.len() - 2..];
        assert_eq!(tail, ["session/close", "session/prompt"]);
        assert_eq!(agent.last("session/close")["params"], json!({"sessionId": "s1"}));
        assert_eq!(agent.last("session/prompt")["params"]["sessionId"], json!("s2"));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s2".into() });
        assert!(matches!(agent.agent_state(), AgentState::Ready { .. }));
        // Only the new conversation's entries are left.
        assert!(matches!(agent.entries().as_slice(), [Entry::User { .. }]));
        // The close's answer, even an error, changes nothing.
        let before = agent.s.transcript.clone();
        agent.feed(&error(id_of(&agent, "session/close"), -32603, "gone"));
        assert_eq!(agent.s.transcript, before);
        // The old session's late updates are ignored.
        agent.feed(&in_session("s1", json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "late"}})));
        assert_eq!(agent.s.transcript, before);
    }

    #[test]
    fn an_agent_that_offers_no_close_keeps_its_old_session() {
        let mut agent = talked(both());
        assert!(!agent.s.closes);
        agent.cmd(Command::Clear);
        let sent = agent.sent.len();
        agent.feed(&result(id_of(&agent, "session/new"), answer("s2", "plan", "sonnet")));
        // Nothing to set: straight to ready, no close.
        assert_eq!(sets_since(&agent, sent), []);
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s2".into() });
        assert!(!agent.sent_methods().contains(&"session/close"));
        assert_eq!(agent.entries(), []);
        assert_eq!(*agent.turn_state(), TurnState::Idle);
    }

    #[test]
    fn a_value_no_longer_offered_is_said() {
        let mut agent = talked(both());
        agent.cmd(Command::Clear);
        let mut answered = answer("s2", "default", "opus");
        answered["configOptions"] = json!([]);
        agent.feed(&result(id_of(&agent, "session/new"), answered));
        let sent = agent.sent.len();
        answer_sets(&mut agent, sent - 1);
        assert_eq!(
            agent.notices(),
            ["the conversation's Model was Sonnet, but the agent no longer offers that option"]
        );
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s2".into() });
    }

    #[test]
    fn a_clear_during_a_turn_cancels_it_and_opens_the_new_conversation_at_its_end() {
        let mut agent = talked(closing());
        let id = agent.turn("second");
        agent.feed(&said("Working"));
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        assert_eq!(agent.last("session/cancel")["params"]["sessionId"], json!("s1"));
        assert_eq!(*agent.turn_state(), TurnState::Cancelling);
        assert!(agent.s.pending_clear);
        assert_eq!(sent_count(&agent, "session/new"), 1, "only the start's");
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Err(Refused::ClearBusy)));
        // A prompt sent meanwhile waits for the new conversation.
        agent.prompt("after");
        agent.end(id, "cancelled");
        assert!(!agent.s.pending_clear);
        assert_eq!(*agent.slot(), waiting("after"));
        assert!(matches!(agent.s.phase(), Phase::Creating { clearing: Some(_), .. }));
        agent.feed(&result(id_of(&agent, "session/new"), answer("s2", "plan", "sonnet")));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s2".into() });
        assert_eq!(agent.last("session/prompt")["params"]["sessionId"], json!("s2"));
        assert!(matches!(agent.entries().as_slice(), [Entry::User { .. }]));
    }

    /// `agents-form-elicitation` decision 14: the agent's own turn has no
    /// answer to wait for, so a clear stops it and opens the new
    /// conversation at once; the cut ends it.
    #[test]
    fn a_clear_during_the_agents_own_turn_cancels_it_then_opens_the_new_conversation() {
        let mut agent = talked(closing());
        agent.feed(&update(
            json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"threadStatus": {"type": "active"}}}}),
        ));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Running);
        let sent = agent.sent.len();
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        let methods: Vec<&str> = agent.sent_since(sent).iter().filter_map(|line| line["method"].as_str()).collect();
        assert_eq!(methods, ["session/cancel", "session/new"]);
        assert!(!agent.s.pending_clear);
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
        agent.feed(&result(id_of(&agent, "session/new"), answer("s2", "plan", "sonnet")));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s2".into() });
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
    }

    #[test]
    fn a_clear_with_a_pending_permission_answers_it_cancelled() {
        let mut agent = talked(both());
        agent.turn("edit");
        agent.ask(json!(7), &[("allow", "allow_once")]);
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        let answer = agent.sent.iter().rfind(|line| line["id"] == json!(7)).expect("answered");
        assert_eq!(answer["result"]["outcome"]["outcome"], json!("cancelled"));
        assert!(agent.s.pending_clear);
    }

    #[test]
    fn a_held_prompt_goes_with_the_conversation() {
        let mut agent = talked(both());
        let id = agent.turn("second");
        agent.prompt("queued");
        agent.cmd(Command::Clear);
        // The cancel held the waiting prompt; the cut drops it.
        assert_eq!(*agent.slot(), held("queued", HoldReason::Cancelled));
        agent.end(id, "cancelled");
        agent.feed(&result(id_of(&agent, "session/new"), answer("s2", "plan", "sonnet")));
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    #[test]
    fn a_clear_is_refused_by_name_where_the_agent_cant_take_one() {
        let mut starting = Agent::new();
        assert_eq!(starting.cmd(Command::Clear).reply, Some(Err(Refused::ClearNotReady)));
        starting.spawned();
        assert_eq!(starting.cmd(Command::Clear).reply, Some(Err(Refused::ClearNotReady)));
        let mut ended = Agent::ended();
        assert_eq!(ended.cmd(Command::Clear).reply, Some(Err(Refused::Exited)));
        let mut login = Agent::needing_login();
        assert_eq!(login.cmd(Command::Clear).reply, Some(Err(Refused::LoginRequired)));
        let mut lost = Agent::ready();
        lost.step(Input::Lost { message: "gone" });
        assert_eq!(lost.cmd(Command::Clear).reply, Some(Err(Refused::Lost)));
        let mut refused = Agent::new();
        refused.spawned();
        refused.feed(&error(1, -32603, "no"));
        assert!(matches!(refused.cmd(Command::Clear).reply, Some(Err(Refused::Failed { .. }))));
        assert_eq!(Refused::ClearBusy.to_string(), "a clear is under way");
    }

    /// The agent refuses a second session: a notice, the agent hung up and
    /// started again, its `session/new`, the values carried, the cut, and
    /// no close (the old session ended with its process).
    #[test]
    fn a_refused_second_session_restarts_the_agent_for_the_clear() {
        let mut agent = talked(closing());
        agent.cmd(Command::Clear);
        let out = agent.feed(&error(id_of(&agent, "session/new"), -32603, "one session per process"));
        // To start again in a new process (`agents-shared-process`,
        // decision 5).
        assert_eq!(out.release, Some(Release::Restart(Restart::Clear)));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("fake couldn't start a second conversation (one session per process), so Brindle restarted it")
        );
        assert!(matches!(
            agent.s.phase(),
            Phase::Restarting { start: Start::Clear(Clearing { via: Via::Restart, .. }), restart: Restart::Clear }
        ));
        assert_eq!(agent.s.restarting(), Some(Restart::Clear));
        assert_eq!(*agent.agent_state(), AgentState::starting());
        // Nothing is cut yet.
        assert_eq!(conversation_id(&agent), Some("s1"));
        assert!(agent.entries().len() > 2);
        // The holder's exit starts it again (`Input::Restart`).
        let id = agent.restart();
        agent.feed(&initialized(id, closing()));
        let new = id_of(&agent, "session/new");
        let sent = agent.sent.len();
        agent.feed(&result(new, answer("s9", "default", "opus")));
        answer_sets(&mut agent, sent);
        assert_eq!(conversation_id(&agent), Some("s9"));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s9".into() });
        assert!(!agent.sent_methods().contains(&"session/close"));
        // The new log says why its agent is a new process.
        assert_eq!(
            agent.notices(),
            ["fake couldn't start a second conversation (one session per process), so Brindle restarted it"]
        );
        assert_eq!(agent.entries().len(), 1);
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("sonnet")), ("mode".to_owned(), json!("plan"))]);
    }

    /// The restart for a clear fails: the log keeps the old conversation,
    /// the agent ends exited (not failed), and its conversation can be
    /// continued.
    #[test]
    fn a_failed_restart_for_a_clear_leaves_the_conversation_to_continue() {
        let mut agent = talked(both());
        agent.cmd(Command::Clear);
        agent.feed(&error(id_of(&agent, "session/new"), -32603, "no"));
        let id = agent.restart();
        assert!(!agent.s.failed_clear());
        let out = agent.feed(&error(id, -32603, "broken install"));
        assert_eq!(out.release, Some(Release::End), "a refused start");
        assert!(agent.s.failed_clear(), "the hang-up keeps the conversation");
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent couldn't start: broken install; the conversation wasn't cleared, and can be continued")
        );
        assert!(!matches!(agent.agent_state(), AgentState::Failed { .. }));
        agent.step(Input::Exited { code: Some(1), stderr: b"oops" });
        assert!(matches!(agent.agent_state(), AgentState::Exited { .. }));
        assert_eq!(conversation_id(&agent), Some("s1"));
        assert!(agent.s.continuable());
        assert!(agent.entries().iter().any(|entry| matches!(entry, Entry::User { .. })));
        // Continue takes the old conversation up again.
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        assert_eq!(agent.last("session/resume")["params"]["sessionId"], json!("s1"));
    }

    /// An agent started again for a clear that exits before it is ready
    /// ends exited, the conversation continuable.
    #[test]
    fn a_restart_for_a_clear_that_exits_early_can_be_continued() {
        let mut agent = talked(both());
        agent.cmd(Command::Clear);
        agent.feed(&error(id_of(&agent, "session/new"), -32603, "no"));
        agent.restart();
        agent.exit();
        assert!(matches!(agent.agent_state(), AgentState::Exited { .. }));
        assert!(agent.s.continuable());
        assert_eq!(conversation_id(&agent), Some("s1"));
    }

    /// `-32000` to the clear's `session/new`: a login, then the clear goes
    /// on in the same process.
    #[test]
    fn a_login_demand_carries_the_clear_on_after_the_login() {
        let mut agent = Agent::ready_with_methods();
        agent.cmd(Command::Clear);
        agent.feed(&error(id_of(&agent, "session/new"), AUTH_REQUIRED, "expired"));
        assert!(matches!(
            agent.s.phase(),
            Phase::LoginRequired(Login { then: AfterLogin::Start(Start::Clear(_)), .. })
        ));
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Err(Refused::ClearBusy)));
        agent.login("api-key");
        agent.feed(&result(agent.authenticate_id(), json!({})));
        assert!(matches!(agent.s.phase(), Phase::Creating { clearing: Some(_), .. }));
        agent.feed(&result(id_of(&agent, "session/new"), json!({"sessionId": "s2"})));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s2".into() });
        assert_eq!(conversation_id(&agent), Some("s2"));
    }

    /// A restart after a login demand opens the new conversation on the new
    /// process, with nothing to close.
    #[test]
    fn a_restart_after_a_clears_login_demand_closes_nothing() {
        let mut agent = Agent::ready_with_methods();
        agent.cmd(Command::Clear);
        agent.feed(&error(id_of(&agent, "session/new"), AUTH_REQUIRED, "expired"));
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        assert!(matches!(
            agent.s.phase(),
            Phase::Restarting { start: Start::Clear(Clearing { via: Via::Restart, .. }), restart: Restart::Clear }
        ));
    }

    /// The answer to a clear's `session/new` lost while the server
    /// restarted: the agent goes on in the old conversation, uncut.
    #[test]
    fn a_clear_whose_answer_was_lost_goes_on_in_the_old_conversation() {
        let mut agent = talked(both());
        agent.cmd(Command::Clear);
        let entries = agent.entries().len();
        agent.step(Input::OutputLost);
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s1".into() });
        assert!(matches!(agent.agent_state(), AgentState::Ready { .. }));
        assert_eq!(agent.notices().last().map(String::as_str), Some(CLEAR_LOST));
        assert_eq!(agent.entries().len(), entries + 2, "the lost-output notice and the clear's");
        assert_eq!(agent.s.transcript.cleared_through(), None);
        // It can be sent again.
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
    }

    /// A clear waiting for a turn whose prompt then needs a login is
    /// dropped, with a notice.
    #[test]
    fn a_waiting_clear_is_dropped_when_the_prompt_needs_a_login() {
        let mut agent = Agent::ready_with_methods();
        let id = agent.turn("one");
        agent.cmd(Command::Clear);
        assert!(agent.s.pending_clear);
        agent.feed(&error(id, AUTH_REQUIRED, "expired"));
        assert!(!agent.s.pending_clear);
        assert!(agent.notices().contains(&CLEAR_DROPPED.to_owned()));
        assert_eq!(sent_count(&agent, "session/new"), 1, "only the start's");
    }

    #[test]
    fn a_waiting_clear_is_forgotten_when_the_agent_exits() {
        let mut agent = talked(both());
        agent.turn("two");
        agent.cmd(Command::Clear);
        agent.exit();
        assert!(!agent.s.pending_clear);
        assert_eq!(agent.s.transcript.cleared_through(), None);
    }

    #[test]
    fn a_clear_of_a_log_with_nothing_in_it_cuts_nothing() {
        let mut agent = Agent::ready();
        agent.cmd(Command::Clear);
        let events = agent.events.len();
        agent.feed(&result(id_of(&agent, "session/new"), json!({"sessionId": "s2"})));
        assert!(!shape(&agent.events[events..]).contains(&"cleared".to_owned()));
        assert_eq!(conversation_id(&agent), Some("s2"));
    }

    /// Task 1.3's captures (design.md, capture request 1): a turn, a second
    /// `session/new` on the same connection, a turn in it, `session/close`
    /// of the first, then `session/list`.
    const CAPTURES: [(&str, &[u8]); 4] = [
        ("claude", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.0-two-sessions.log")),
        ("codex", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-two-sessions.log")),
        ("copilot", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.123-two-sessions.log")),
        ("antigravity", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-two-sessions.log")),
    ];

    /// Plays `log`: the client's prompts, sets and the second
    /// `session/new` (a clear) sent as commands, the core's own requests
    /// matched by method (the latest of that method the core sent: the
    /// captures close the first session after the second's turn, the core
    /// at the cut), a client's `session/list` and its answer left out, and
    /// the agent's answers renumbered to the core's ids.
    fn play(agent: &mut Agent, log: &[u8]) {
        let mut ids: Vec<(Value, u64)> = Vec::new();
        let mut skipped: Vec<Value> = Vec::new();
        let mut opened = 0;
        for line in log.split(|b| *b == b'\n') {
            let (ours, json) = match (line.strip_prefix(b"c>a\t"), line.strip_prefix(b"a>c\t")) {
                (Some(json), _) => (true, json),
                (None, Some(json)) => (false, json),
                (None, None) => continue,
            };
            let mut message: Value = serde_json::from_slice(json).expect("a JSON line");
            if ours && message["method"] == "session/list" {
                skipped.push(message["id"].clone());
                continue;
            }
            if !ours && message.get("method").is_none() && skipped.contains(&message["id"]) {
                continue;
            }
            if ours {
                let method = message["method"].as_str().expect("a request");
                let ready = matches!(agent.s.phase(), Phase::Ready { .. });
                let own = match method {
                    "session/prompt" => {
                        let text = message["params"]["prompt"][0]["text"].as_str().expect("text");
                        assert_eq!(agent.prompt(text).reply, Some(Ok(())));
                        agent.prompt_id()
                    }
                    "session/set_config_option" if ready => {
                        let set = Command::SetOption {
                            option: message["params"]["configId"].as_str().expect("an id").into(),
                            value: OptionValue::Choice {
                                value: message["params"]["value"].as_str().expect("a value").into(),
                            },
                        };
                        assert_eq!(agent.cmd(set).reply, Some(Ok(())));
                        id_of(agent, method)
                    }
                    "session/new" if opened > 0 => {
                        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
                        id_of(agent, method)
                    }
                    _ => {
                        let sent = agent
                            .sent
                            .iter()
                            .rev()
                            .find(|sent| sent["method"].as_str() == Some(method))
                            .unwrap_or_else(|| panic!("the core sent no {method}"));
                        sent["id"].as_u64().expect("an id")
                    }
                };
                if method == "session/new" {
                    opened += 1;
                }
                ids.push((message["id"].clone(), own));
            } else {
                if message.get("method").is_none()
                    && let Some(id) = message.get("id").cloned()
                {
                    let (_, own) = ids.iter().find(|(captured, _)| *captured == id).expect("a request answered");
                    message["id"] = Value::from(*own);
                }
                agent.feed(&message.to_string());
            }
        }
    }

    /// The ids of the conversations `log` opened, in order.
    fn opened(log: &[u8]) -> Vec<String> {
        let mut news = Vec::new();
        let mut opened = Vec::new();
        for line in log.split(|b| *b == b'\n') {
            if let Some(json) = line.strip_prefix(b"c>a\t") {
                let message: Value = serde_json::from_slice(json).expect("a JSON line");
                if message["method"] == "session/new" {
                    news.push(message["id"].clone());
                }
            } else if let Some(json) = line.strip_prefix(b"a>c\t") {
                let message: Value = serde_json::from_slice(json).expect("a JSON line");
                if message.get("method").is_none() && news.contains(&message["id"]) {
                    opened.push(message["result"]["sessionId"].as_str().expect("a session id").to_owned());
                }
            }
        }
        opened
    }

    /// Each captured agent's second conversation, played as a clear, cuts
    /// the first: the core closes it, the zone is ready in the second, and
    /// only the second's turn is left.
    #[test]
    fn the_captured_second_conversations_replay_as_a_clear() {
        for (name, log) in CAPTURES {
            let [first, second] = <[String; 2]>::try_from(opened(log)).expect("two conversations");
            let mut agent = Agent::in_dir("/home/user/scratch");
            agent.spawned();
            play(&mut agent, log);
            assert_eq!(*agent.s.phase(), Phase::Ready { session: second.clone() }, "{name}");
            assert!(agent.s.transcript.cleared_through().is_some(), "{name}");
            let close = agent.last("session/close");
            assert_eq!(close["params"], json!({"sessionId": first}), "{name}: the first closed");
            let users: Vec<String> = agent
                .entries()
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::User { text, .. } => Some(text),
                    Entry::Agent { .. }
                    | Entry::Thought { .. }
                    | Entry::Relayed { .. }
                    | Entry::Tool { .. }
                    | Entry::Permission { .. }
                    | Entry::Question { .. }
                    | Entry::Notice { .. }
                    | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                    | Entry::Compaction { .. } => None,
                })
                .collect();
            assert_eq!(users.len(), 1, "{name}: only the second conversation's prompt: {users:?}");
            assert!(
                agent.entries().iter().any(|entry| matches!(entry, Entry::Agent { .. })),
                "{name}: the second conversation's answer"
            );
            // Claude offers more commands than are kept, and says so for
            // each list; nothing else is noticed.
            let notices = agent.notices();
            assert!(notices.iter().all(|notice| notice.contains(" commands; ")), "{name}: {notices:?}");
        }
    }

    /// Task 1.3's capture request 2: Copilot's own `/rename Build`, sent as
    /// a prompt (`/rename` by `RenameRoute::AgentCommand`), is a command,
    /// not a turn: it titles the conversation and says so, and its turn
    /// ends with no usage.
    #[test]
    fn copilots_rename_command_titles_the_conversation() {
        let log = include_bytes!("../../../tests/fixtures/acp/copilot-1.0.124-rename-command.log");
        let mut agent = Agent::in_dir("/home/user/scratch");
        agent.spawned();
        play(&mut agent, log);
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
        let title = agent.s.transcript.conversation().and_then(|conversation| conversation.title.clone());
        assert_eq!(title.as_deref(), Some("Build"));
        let texts: Vec<String> = agent
            .entries()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::User { text, .. } | Entry::Agent { text, .. } => Some(text),
                Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. } => None,
            })
            .collect();
        assert_eq!(texts, ["/rename Build", "Session renamed to: Build"]);
        assert!(matches!(agent.s.transcript.turn(), brindle_transcript::TurnState::Ended { .. }), "{:?}", agent.s.transcript.turn());
    }

    /// A hand-written log of a clear whose model was set before it, in the
    /// captures' format (none of task 1.3's captures sets an option).
    const SCRIPTED: &[u8] = include_bytes!("../../../tests/fixtures/acp/handwritten-clear.log");

    #[test]
    fn the_scripted_clear_replays_into_a_new_conversation_with_its_model() {
        let mut agent = Agent::in_dir("/home/user/scratch");
        agent.spawned();
        play(&mut agent, SCRIPTED);
        assert_eq!(
            *agent.s.phase(),
            Phase::Ready {
                session: "00000000-0000-4000-8000-000000000005".into()
            }
        );
        assert!(agent.s.transcript.cleared_through().is_some());
        // Only the new conversation's exchange is left, in Haiku.
        let texts: Vec<String> = agent
            .entries()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::User { text, .. } | Entry::Agent { text, .. } => Some(text),
                Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. } => None,
            })
            .collect();
        assert_eq!(texts, ["Say hi again.", "Hello again."]);
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
        let model = agent.s.transcript.options().iter().find(|option| option.id == "model").expect("a model");
        assert!(matches!(&model.kind, brindle_transcript::OptionControl::Select { current, .. } if current == "haiku"));
    }

    /// A form of one boolean, asked as request `id`.
    fn question(id: &str) -> String {
        json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create",
            "params": {"sessionId": "s1", "mode": "form", "message": "Go on?",
                "requestedSchema": {"type": "object", "properties": {"go": {"type": "boolean"}}}}})
        .to_string()
    }

    /// The agent's permission request and form, both open.
    fn ask_both(agent: &mut Agent) {
        agent.ask(json!("p1"), &ALLOW_REJECT);
        agent.feed(&question("q1"));
        assert_eq!(agent.s.rpc.waiting().len(), 2);
    }

    /// The new conversation opened with both requests answered cancelled,
    /// before the old session's close, and neither shown any more.
    fn assert_asks_cut(agent: &Agent, sent: usize) {
        let answers: Vec<&Value> = agent.sent_since(sent).iter().filter(|line| line.get("result").is_some()).collect();
        assert_eq!(
            answers,
            [
                &json!({"jsonrpc": "2.0", "id": "p1", "result": {"outcome": {"outcome": "cancelled"}}}),
                &json!({"jsonrpc": "2.0", "id": "q1", "result": {"action": "cancel"}}),
            ]
        );
        let at = |found: &dyn Fn(&Value) -> bool| agent.sent.iter().position(found).expect("sent");
        assert!(at(&|line| line["id"] == "q1") < at(&|line| line["method"] == "session/close"));
        assert!(agent.s.rpc.waiting().is_empty());
        assert_eq!(agent.entries(), []);
        assert_eq!(*agent.turn_state(), TurnState::Idle);
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s2".into() });
    }

    /// A turn that ended leaves its requests open, since the agent may
    /// still take their answers: the cut settles them with the log.
    #[test]
    fn a_clear_answers_the_requests_that_outlived_their_turn_cancelled() {
        let mut agent = talked(closing());
        let id = agent.turn("second");
        ask_both(&mut agent);
        agent.end(id, "end_turn");
        assert_eq!(agent.s.rpc.waiting().len(), 2, "still open after the turn");
        let sent = agent.sent.len();
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        let out = agent.feed(&result(id_of(&agent, "session/new"), answer("s2", "plan", "sonnet")));
        assert_eq!(shape(&out.events)[..3], ["answered", "replied", "cleared"]);
        assert_asks_cut(&agent, sent);
    }

    /// The same cut after the login a clear's `session/new` demanded. A
    /// request that comes once the clear is under way never gets here: its
    /// process's connection answers it (`Connection::unowned_answer`).
    #[test]
    fn a_clear_that_needed_a_login_answers_the_open_requests_cancelled() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&initialized_with_methods(1, closing()));
        agent.feed(&result(2, answer("s1", "plan", "sonnet")));
        let id = agent.turn("first");
        ask_both(&mut agent);
        agent.end(id, "end_turn");
        let sent = agent.sent.len();
        agent.cmd(Command::Clear);
        agent.feed(&error(id_of(&agent, "session/new"), AUTH_REQUIRED, "sign in"));
        assert_eq!(agent.s.rpc.waiting().len(), 2, "the old conversation's, still uncut");
        agent.login("oauth-personal");
        agent.feed(&result(agent.authenticate_id(), json!({})));
        agent.feed(&result(id_of(&agent, "session/new"), answer("s2", "plan", "sonnet")));
        assert_asks_cut(&agent, sent);
    }

    #[test]
    fn clearing_names_every_phase_a_clear_is_under_way_in() {
        let clearing = || Clearing {
            old: "s1".into(),
            values: Vec::new(),
            via: Via::Session,
            notice: None,
        };
        let greeting = Greeting {
            name: None,
            version: None,
            continuation: Continuation::Neither,
            retitle: false,
            steering: false,
        };
        assert!(super::clearing(&Phase::Spawning { start: Start::Clear(clearing()) }));
        assert!(!super::clearing(&Phase::Spawning { start: Start::New }));
        assert!(super::clearing(&Phase::Creating { greeting: greeting.clone(), clearing: Some(clearing()) }));
        assert!(!super::clearing(&Phase::Creating { greeting, clearing: None }));
        assert!(!super::clearing(&Phase::Ready { session: "s1".into() }));
        assert_eq!(
            restarted_notice("Claude", "busy"),
            "Claude couldn't start a second conversation (busy), so Brindle restarted it"
        );
    }
}
