//! Sending the waiting prompt before the running turn ends (OpenSpec change
//! `agents-prompt-ghost-text-send-now`, design decisions 3 to 6):
//! `AGENT_SEND_NOW` moves it to [`Slot::Sending`], by [`send_now`]'s table.
//! An agent that takes steering is given it for the turn it runs, and its
//! answer decides the slot; for any other the turn is stopped, and its end
//! sends it.
//!
//! **Never lost, never sent twice.** The message is in the slot, or in the
//! log as a user entry, or discarded by the person, at every checkpoint. It
//! goes to the agent a second time on its own only after the agent said it
//! doesn't have it. When the agent may have it (an answer that can't be
//! read, or one that will never come), it is held with a notice saying so
//! ([`MAY_HAVE_IT`]), and only the person sends it again.
//!
//! The steer out is the awaited `Purpose::Steer` ([`crate::acp::rpc`]): it
//! is awaited exactly while the slot says `Steering`, which the checkpoint
//! checks too, and it keeps whether the person stopped the agent
//! meanwhile, after which nothing starts a turn with the message.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`), as the rest of the
//! reducer.

use brindle_transcript::{AgentTurn, Attachment, Entry, Event, HoldReason, NoticeLevel, NoticeWeight, SendingHow, Slot, TurnState};

use crate::acp::forms::Steered;

use super::failures::error_words;
use super::lifecycle::Phase;
use super::{Answer, Moment, Refused, Step, attach};

/// What a notice says first of a message the agent may hold, before why, so
/// a narrow zone, which cuts a notice at its edge, still shows it.
const MAY_HAVE_IT: &str = "the agent may have received the queued message";

/// Why the agent's answer about the message given to its turn will never
/// come (decision 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unanswered {
    /// Its process is gone.
    Stopped,
    /// The terminal server no longer reads what it says.
    HandlingFailed,
    /// The answer may be in output a restart lost.
    OutputLost,
}

impl Unanswered {
    /// Why, as the notice says it after [`MAY_HAVE_IT`].
    fn words(self) -> &'static str {
        match self {
            Self::Stopped => "it stopped before saying whether it took it",
            Self::HandlingFailed => "the terminal server's ACP handling failed before it said whether it took it",
            Self::OutputLost => "its answer was lost while the terminal server restarted",
        }
    }
}

/// The notice when the agent had no turn to take the message into, while
/// Brindle sees one run (Codex compacting).
const AT_THE_TURNS_END: &str = "the agent couldn't take the queued message during this turn; it gets it when the turn ends";

/// The notice when the message doesn't fit what the agent's process can be
/// sent now (decision 5).
const NO_ROOM: &str = "the queued message is too large to give the agent during its turn; it gets it when the turn ends";

/// How a waiting prompt is sent now (decision 3's table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SendNow {
    /// Given to the running turn.
    Steer,
    /// The turn is stopped, and its end sends it. A turn already stopping
    /// isn't stopped again.
    StopThenSend,
    /// Nothing runs: as a prompt (one that waited for room).
    Prompt,
}

/// Decision 3's table: what `AGENT_SEND_NOW` does with `slot`, while
/// Brindle's turn is at `turn` and the agent's own at `agent_turn`. `ready`
/// is whether a prompt could go but for a running turn, and `steering`
/// whether the agent takes a message into one.
fn send_now(slot: &Slot, turn: &TurnState, agent_turn: AgentTurn, ready: bool, steering: bool) -> Result<SendNow, Refused> {
    match slot {
        Slot::Waiting { .. } => {}
        Slot::Empty | Slot::Held { .. } | Slot::Sending { .. } => return Err(Refused::NothingQueued),
    }
    if !ready {
        return Err(Refused::SentOnceReady);
    }
    let running = if steering { SendNow::Steer } else { SendNow::StopThenSend };
    Ok(match (turn, agent_turn) {
        (TurnState::Cancelling, _) | (_, AgentTurn::Stopping) => SendNow::StopThenSend,
        (TurnState::Working | TurnState::Blocked, AgentTurn::Idle | AgentTurn::Running)
        | (TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. }, AgentTurn::Running) => running,
        (TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. }, AgentTurn::Idle) => SendNow::Prompt,
    })
}

/// Where a message the agent said it doesn't have goes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NotTaken {
    /// The turn runs on: its end sends it.
    Waits,
    /// It is kept for the person, with why.
    Held(HoldReason),
    /// Nothing runs: it is sent as a prompt.
    Prompt,
}

impl Step<'_> {
    /// `AGENT_SEND_NOW`: the waiting prompt goes as [`send_now`] says.
    /// `Ok` once the slot has moved; what the agent makes of it comes as
    /// events. A clear or a rewind out counts as not ready: its answer
    /// sends the prompt, in the conversation it leads to. So does a change
    /// of Remote Control (`agents-remote-control`, decision 4).
    pub(super) fn send_now(&mut self) -> Result<(), Refused> {
        let ready = self.readiness().is_ok()
            && !self.s.pending_clear
            && self.s.rpc.rewinding().is_none()
            && !self.changing_remote();
        let transcript = &self.s.transcript;
        let steering = matches!(transcript.agent(), brindle_transcript::AgentState::Ready { steering: true, .. });
        let how = send_now(transcript.slot(), transcript.turn(), transcript.agent_turn(), ready, steering)?;
        let Some((text, attachments)) = self.unsent() else {
            return Err(Refused::NothingQueued);
        };
        match how {
            SendNow::Steer => self.steer(text, attachments),
            SendNow::StopThenSend => {
                self.slot_is(Slot::Sending { text, attachments, how: SendingHow::Stopping });
                self.cancel();
                // A turn with no prompt out ended with the cancel.
                self.send_waiting();
            }
            SendNow::Prompt => self.send_waiting(),
        }
        Ok(())
    }

    /// Whether the turn is being stopped for the slot's prompt.
    pub(super) fn stopping(&self) -> bool {
        matches!(self.s.transcript.slot(), Slot::Sending { how: SendingHow::Stopping, .. })
    }

    /// The slot takes `slot`, checkpointed.
    fn slot_is(&mut self, slot: Slot) {
        self.emit(Event::Queue { slot });
        self.mark(Moment::QueueChanged);
    }

    /// Gives `text` and `attachments` to the running turn: the slot says
    /// so, and the request goes once both are checkpointed (`process R2`),
    /// its parts as a prompt's. One that doesn't fit the process's room
    /// isn't written, and waits on, with a notice (decision 5).
    fn steer(&mut self, text: String, attachments: Vec<Attachment>) {
        let Phase::Ready { session } = &self.s.phase else {
            return;
        };
        let session = session.clone();
        let (parts, missing) = self.parts_now(&text, &attachments);
        let forms: Vec<_> = parts.iter().map(attach::Part::form).collect();
        let Some(line) = self.s.rpc.steer_within(&session, &forms, self.s.room) else {
            // Not again for each press while it is the last thing said.
            let last = self.s.transcript.entries().next_back();
            let said = matches!(last, Some((_, Entry::Notice { text, .. })) if text == NO_ROOM);
            if !said {
                self.notice(NoticeLevel::Info, NoticeWeight::Normal, NO_ROOM.to_owned());
            }
            return;
        };
        self.slot_is(Slot::Sending { text, attachments, how: SendingHow::Steering });
        self.went_without(missing);
        self.out.stdin.extend(line);
        self.mark(Moment::BeforeRequest);
    }

    /// The prompt given to the running turn, while the agent hasn't
    /// answered about it.
    fn steering(&self) -> Option<(String, Vec<Attachment>)> {
        match self.s.transcript.slot() {
            Slot::Sending { text, attachments, how: SendingHow::Steering } => Some((text.clone(), attachments.clone())),
            Slot::Empty
            | Slot::Waiting { .. }
            | Slot::Held { .. }
            | Slot::Sending { how: SendingHow::Stopping, .. } => None,
        }
    }

    /// The agent's answer about the message given to its turn (decision 4),
    /// whether or not that turn still runs: taken, it is a user entry at
    /// the log's end; not taken, it goes where [`Self::not_taken`] says;
    /// an answer Brindle can't read leaves it held, since the agent may
    /// have it. `stopped` is whether the person stopped the agent
    /// meanwhile.
    pub(super) fn steered(&mut self, result: Answer<'_>, stopped: bool) {
        // Awaited only while the slot says so.
        let Some((text, attachments)) = self.steering() else {
            return;
        };
        let read = match result {
            Answer::Result(value) => {
                self.s.rpc.dialect().steering_result(&value).map_err(|_| "isn't one Brindle can read".to_owned())
            }
            Answer::Unread(unread) => Err(unread.cause()),
            Answer::Error(error) => {
                let words = format!("the agent didn't take the queued message: {}", error_words(error));
                self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words);
                return match self.not_taken(stopped) {
                    NotTaken::Waits => self.slot_is(Slot::Waiting { text, attachments }),
                    NotTaken::Held(reason) => self.slot_is(Slot::Held { text, reason, attachments }),
                    // Refused with no turn running: the person decides.
                    NotTaken::Prompt => self.slot_is(Slot::Held { text, reason: HoldReason::Failed, attachments }),
                };
            }
        };
        match read {
            Ok(Steered::Injected) => {
                // A sent prompt makes the predicted one stale
                // (`agents-air-extensions`, decision 8).
                if self.s.transcript.suggestion().is_some() {
                    self.emit(Event::Suggested { text: None });
                }
                self.slot_is(Slot::Empty);
                self.add_prompt(&text, super::UserParts { attachments, steered: true });
                // It is no run the agent's chunks extend.
                self.s.process.run = None;
            }
            Ok(Steered::PromptRequired) => match self.not_taken(stopped) {
                NotTaken::Waits => {
                    self.notice(NoticeLevel::Info, NoticeWeight::Normal, AT_THE_TURNS_END.to_owned());
                    self.slot_is(Slot::Waiting { text, attachments });
                }
                NotTaken::Held(reason) => self.slot_is(Slot::Held { text, reason, attachments }),
                NotTaken::Prompt => {
                    self.slot_is(Slot::Empty);
                    self.send_prompt(text, attachments);
                }
            },
            Err(cause) => {
                let words = format!("{MAY_HAVE_IT}: its answer about it {cause}");
                self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words);
                self.slot_is(Slot::Held { text, reason: HoldReason::Unconfirmed, attachments });
            }
        }
    }

    /// Where a message the agent doesn't have goes: it waits while a turn
    /// runs on, and is held by the person's stop, whether or not the turn
    /// they stopped has ended (nothing starts a turn after it), or by a
    /// login the turn's end asked for meanwhile.
    fn not_taken(&self, stopped: bool) -> NotTaken {
        match self.readiness() {
            Err(Refused::LoginRequired | Refused::LoggingIn) => NotTaken::Held(HoldReason::LoginRequired),
            Err(_) => NotTaken::Held(HoldReason::AgentStopped),
            Ok(_) if stopped => NotTaken::Held(HoldReason::Cancelled),
            Ok(_) if self.holds_prompts() => NotTaken::Waits,
            Ok(_) => NotTaken::Prompt,
        }
    }

    /// The agent's answer about the message given to its turn will never
    /// come: its process is gone, its handling failed, or the answer may be
    /// in lost output (decision 6). The message is held as `Unconfirmed`,
    /// whatever the cause, and a notice says the agent may have it, and
    /// why. Nothing without one out.
    pub(super) fn steer_unanswered(&mut self, why: Unanswered) {
        self.s.rpc.forget_steer();
        let Some((text, attachments)) = self.steering() else {
            return;
        };
        self.notice(NoticeLevel::Warning, NoticeWeight::Normal, format!("{MAY_HAVE_IT}: {}", why.words()));
        self.slot_is(Slot::Held { text, reason: HoldReason::Unconfirmed, attachments });
    }

    /// `AGENT_UNQUEUE` of the message given to the running turn (decision
    /// 4): refused while a turn runs, since the agent may be taking it, and
    /// discarded once none does, so an agent that never answers can't keep
    /// the slot. The log says the agent may have it, and its late answer
    /// changes nothing.
    pub(super) fn discard_steered(&mut self) -> Result<(), Refused> {
        if self.occupied() {
            return Err(Refused::WithTheAgent);
        }
        self.s.rpc.forget_steer();
        let words = format!("{MAY_HAVE_IT}: it was discarded before the agent said whether it took it");
        self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words);
        self.slot_is(Slot::Empty);
        Ok(())
    }

    /// A clear takes the place of what the turn was being stopped for: the
    /// message waits, for the new conversation (decision 4).
    pub(super) fn requeue_stopping(&mut self) {
        if self.stopping()
            && let Some((text, attachments)) = self.unsent()
        {
            self.slot_is(Slot::Waiting { text, attachments });
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::{AttachmentId, ImageType, PermissionOutcome, StopReason};

    use crate::acp::rpc::Purpose;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    // --- the decision (decision 3's table, row by row) -------------------

    fn sending(text: &str, how: SendingHow) -> Slot {
        Slot::sending(text, how)
    }

    /// Every turn state Brindle's prompt can be in.
    fn turns() -> [TurnState; 6] {
        [
            TurnState::Idle,
            TurnState::Working,
            TurnState::Blocked,
            TurnState::Cancelling,
            ended(StopReason::EndTurn),
            TurnState::failed("no"),
        ]
    }

    #[test]
    fn a_slot_that_doesnt_wait_has_nothing_to_send_now() {
        for slot in [
            Slot::Empty,
            held("a", HoldReason::Cancelled),
            sending("a", SendingHow::Steering),
            sending("a", SendingHow::Stopping),
        ] {
            for turn in turns() {
                for (ready, steering) in [(true, true), (true, false), (false, true)] {
                    assert_eq!(
                        send_now(&slot, &turn, AgentTurn::Idle, ready, steering),
                        Err(Refused::NothingQueued),
                        "{slot:?} {turn:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn an_agent_that_isnt_ready_is_sent_it_once_it_is() {
        for turn in turns() {
            for steering in [true, false] {
                assert_eq!(
                    send_now(&waiting("a"), &turn, AgentTurn::Idle, false, steering),
                    Err(Refused::SentOnceReady)
                );
            }
        }
        assert_eq!(
            Refused::SentOnceReady.to_string(),
            "the agent isn't ready; the queued message is sent once it is"
        );
    }

    #[test]
    fn a_running_turn_is_steered_when_the_agent_takes_it_and_stopped_when_not() {
        let rows = [
            (TurnState::Working, AgentTurn::Idle),
            (TurnState::Blocked, AgentTurn::Idle),
            (TurnState::Blocked, AgentTurn::Running),
            (TurnState::Idle, AgentTurn::Running),
            (ended(StopReason::EndTurn), AgentTurn::Running),
            (TurnState::failed("no"), AgentTurn::Running),
        ];
        for (turn, agent_turn) in rows {
            let now = |steering| send_now(&waiting("a"), &turn, agent_turn, true, steering);
            assert_eq!(now(true), Ok(SendNow::Steer), "{turn:?} {agent_turn:?}");
            assert_eq!(now(false), Ok(SendNow::StopThenSend), "{turn:?} {agent_turn:?}");
        }
    }

    #[test]
    fn a_turn_already_stopping_is_waited_for_whatever_the_agent_takes() {
        for steering in [true, false] {
            for (turn, agent_turn) in [
                (TurnState::Cancelling, AgentTurn::Idle),
                (TurnState::Idle, AgentTurn::Stopping),
                (ended(StopReason::Cancelled), AgentTurn::Stopping),
            ] {
                assert_eq!(
                    send_now(&waiting("a"), &turn, agent_turn, true, steering),
                    Ok(SendNow::StopThenSend),
                    "{turn:?} {agent_turn:?}"
                );
            }
        }
    }

    #[test]
    fn with_nothing_running_it_is_a_prompt() {
        for turn in [TurnState::Idle, ended(StopReason::EndTurn), TurnState::failed("no")] {
            for steering in [true, false] {
                assert_eq!(send_now(&waiting("a"), &turn, AgentTurn::Idle, true, steering), Ok(SendNow::Prompt));
            }
        }
    }

    // --- the reducer ------------------------------------------------------

    /// Ready in `s1` with an agent that takes steering, images, and
    /// embedded text.
    fn steerable() -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"},
                "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}},
                    "promptCapabilities": {"image": true, "embeddedContext": true}},
                "_meta": {"steering": {"supported": true}}, "authMethods": auth_methods()}),
        ));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    /// A turn running with `next` given to it: the agent, its prompt's id
    /// and the steer's.
    fn steering() -> (Agent, u64, u64) {
        let mut agent = steerable();
        let prompt = agent.turn("one");
        agent.prompt("next");
        let out = agent.cmd(Command::SendNow);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["queue steering"]);
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest), "kept before it goes");
        assert_eq!(*agent.slot(), sending("next", SendingHow::Steering));
        let steer = steer_id(&agent);
        (agent, prompt, steer)
    }

    fn steer_id(agent: &Agent) -> u64 {
        agent.last("_session/steering")["id"].as_u64().expect("an id")
    }

    fn outcome(id: u64, outcome: &str) -> String {
        result(id, json!({"outcome": outcome}))
    }

    fn count(agent: &Agent, method: &str) -> usize {
        agent.sent_methods().iter().filter(|sent| **sent == method).count()
    }

    /// The user entries' texts.
    fn users(agent: &Agent) -> Vec<String> {
        agent
            .entries()
            .into_iter()
            .filter_map(|entry| if let Entry::User { text, .. } = entry { Some(text) } else { None })
            .collect()
    }

    /// How often `next` went to the agent, by either request.
    fn times_sent(agent: &Agent) -> usize {
        agent.sent.iter().filter(|line| line["params"]["prompt"][0]["text"] == "next").count()
    }

    const STOPPED: &str = "the agent may have received the queued message: it stopped before saying whether it took it";

    #[test]
    fn injected_makes_it_a_user_entry_of_the_running_turn() {
        let (mut agent, prompt, steer) = steering();
        assert_eq!(
            agent.last("_session/steering")["params"],
            json!({"sessionId": "s1", "prompt": [{"type": "text", "text": "next"}],
                "_meta": {"steering": {"idleBehavior": "promptRequired"}}})
        );
        agent.feed(&said("Wor"));
        let out = agent.feed(&outcome(steer, "injected"));
        assert_eq!(shape(&out.events), ["queue empty", "added user"]);
        assert_eq!(out.checkpoint, Some(Moment::QueueChanged));
        assert!(out.stdin.is_empty() && !out.turn_began && !out.turn_ended);
        assert_eq!(*agent.turn_state(), TurnState::Working);
        // The agent's reply goes on in an entry of its own.
        agent.feed(&said("king"));
        agent.end(prompt, "end_turn");
        assert_eq!(
            agent.entries(),
            [Entry::user("one"), Entry::agent("Wor"), Entry::steered("next"), Entry::agent("king")],
            "marked as no turn's prompt"
        );
        assert_eq!(times_sent(&agent), 1);
        assert_eq!(agent.turn("again"), steer + 1);
    }

    /// Decision 9: a message the turn took in the middle of `m1` is no
    /// turn's prompt, so a cursor after `m1` isn't its point: a rewind to
    /// it would cut more of the log than the agent forgets. The next prompt
    /// has the point.
    #[test]
    fn a_cursor_passes_over_a_message_given_to_the_turn() {
        let part = |text: &str| {
            update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}, "messageId": "m1"}))
        };
        let cursor = |id: &str| {
            update(json!({"sessionUpdate": "cursor_update", "cursorId": id, "capabilities": {"fork": {}, "rewind": {}},
                "anchor": {"type": "agent_message", "messageId": "m1", "position": "after"}}))
        };
        let points = |agent: &Agent| -> Vec<(String, Option<String>)> {
            let entries = agent.entries().into_iter();
            entries
                .filter_map(|entry| match entry {
                    Entry::User { text, point, .. } => Some((text, point.map(|point| point.cursor))),
                    _ => None,
                })
                .collect()
        };
        let (mut agent, prompt, steer) = steering();
        agent.feed(&part("Wor"));
        agent.feed(&outcome(steer, "injected"));
        agent.feed(&part("king"));
        // The turn's end cursor finds no prompt after `m1`.
        agent.feed(&cursor("e1"));
        agent.end(prompt, "end_turn");
        assert_eq!(points(&agent), [("one".into(), None), ("next".into(), None)]);
        agent.turn("two");
        agent.feed(&cursor("c2"));
        assert_eq!(points(&agent), [("one".into(), None), ("next".into(), None), ("two".into(), Some("c2".into()))]);
    }

    /// The turn's end first, then `injected`: the turn that is over took
    /// it, so it is a user entry and nothing is sent, and a prediction made
    /// between goes stale as before a sent prompt.
    #[test]
    fn injected_after_the_turns_end_adds_the_entry_and_sends_nothing() {
        let (mut agent, prompt, steer) = steering();
        agent.end(prompt, "end_turn");
        agent.feed(&update(json!({"sessionUpdate": "prompt_suggestions_update",
            "suggestions": [{"prompt": [{"type": "text", "text": "go on"}]}]})));
        let out = agent.feed(&outcome(steer, "injected"));
        assert_eq!(shape(&out.events), ["suggestion cleared", "queue empty", "added user"]);
        assert!(out.stdin.is_empty());
        assert_eq!(*agent.turn_state(), ended(StopReason::EndTurn));
        assert_eq!((times_sent(&agent), users(&agent)), (1, vec!["one".to_owned(), "next".to_owned()]));
    }

    /// Spec "Injected", with an image and a file attached: both go in the
    /// one steer, as a prompt's parts, and are the user entry's.
    #[test]
    fn a_steer_carries_the_attachments_and_the_entry_keeps_them() {
        let mut agent = steerable();
        *agent.s.store_mut() =
            Store { root: "/c".into(), name: "s".into(), next: 3, keep_days: 14, home: None, windows: false };
        agent.s.images.insert(AttachmentId(1), "iVBORw0K".into());
        agent.turn("one");
        let image = Attachment::Image { id: AttachmentId(1), name: "shot.png".into(), kind: ImageType::Png, bytes: 6, at: None };
        let link = Attachment::Link { path: "/home/u/a.rs".into(), name: "a.rs".into(), at: None };
        let gone = Attachment::Text { id: AttachmentId(2), name: "log".into(), bytes: 9, at: None };
        let attachments = vec![image, link, gone];
        agent.cmd(Command::Prompt { text: "next".into(), attachments: attachments.clone() });
        let out = agent.cmd(Command::SendNow);
        assert_eq!(shape(&out.events), ["queue steering", "added notice"]);
        assert_eq!(agent.notices(), ["the attached text \"log\" is no longer kept, so the prompt went without it"]);
        assert_eq!(agent.slot().attachments(), attachments);
        assert_eq!(
            agent.last("_session/steering")["params"]["prompt"],
            json!([{"type": "text", "text": "next"},
                {"type": "image", "data": "iVBORw0K", "mimeType": "image/png"},
                {"type": "resource_link", "uri": "file:///home/u/a.rs", "name": "a.rs"}])
        );
        // The kept file stays referenced through the slot and the entry.
        assert!(agent.s.referenced().contains(&AttachmentId(1)));
        agent.feed(&outcome(steer_id(&agent), "injected"));
        assert!(matches!(agent.last_entry().1, Entry::User { text, attachments: kept, .. } if text == "next" && kept == attachments));
        assert_eq!(*agent.slot(), Slot::Empty);
        assert!(agent.s.referenced().contains(&AttachmentId(1)));
    }

    #[test]
    fn prompt_required_with_the_turn_over_sends_it_as_a_prompt_once() {
        let (mut agent, prompt, steer) = steering();
        let out = agent.end(prompt, "end_turn");
        assert_eq!(shape(&out.events), ["turn ended"], "the answer decides, not the turn's end");
        assert_eq!(*agent.slot(), sending("next", SendingHow::Steering));
        let out = agent.feed(&outcome(steer, "promptRequired"));
        assert_eq!(shape(&out.events), ["queue empty", "added user", "turn working"]);
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert_eq!(count(&agent, "session/prompt"), 2);
        assert_eq!(agent.entries(), [Entry::user("one"), Entry::user("next")], "a turn's prompt after all");
    }

    /// Codex compacting: its prompt is out, but it has no turn to take the
    /// message into.
    #[test]
    fn prompt_required_with_the_turn_running_waits_for_its_end() {
        let (mut agent, prompt, steer) = steering();
        let out = agent.feed(&outcome(steer, "promptRequired"));
        assert_eq!(shape(&out.events), ["added notice", "queue waiting"]);
        assert_eq!(agent.notices(), [AT_THE_TURNS_END]);
        assert_eq!(*agent.slot(), waiting("next"));
        agent.end(prompt, "end_turn");
        assert_eq!(users(&agent), ["one", "next"]);
        assert_eq!(count(&agent, "session/prompt"), 2);
    }

    /// Spec "Refused": with the agent's words, it waits while the turn
    /// runs, and is held when none does.
    #[test]
    fn a_refusal_waits_again_or_is_held_with_no_turn() {
        const WORDS: &str = "The current model does not support image input";
        let (mut agent, prompt, steer) = steering();
        let out = agent.feed(&error(steer, -32602, WORDS));
        assert_eq!(shape(&out.events), ["added notice", "queue waiting"]);
        assert_eq!(agent.notices(), [format!("the agent didn't take the queued message: {WORDS}")]);
        assert_eq!(*agent.slot(), waiting("next"));
        agent.end(prompt, "end_turn");
        assert_eq!(users(&agent), ["one", "next"], "the turn's end sends it");

        let (mut agent, prompt, steer) = steering();
        agent.end(prompt, "end_turn");
        let out = agent.feed(&error(steer, -32603, "gone\u{1b}[31m"));
        assert_eq!(shape(&out.events), ["added notice", "queue held"]);
        assert_eq!(agent.notices(), ["the agent didn't take the queued message: gone\u{fffd}[31m"]);
        assert_eq!(*agent.slot(), held("next", HoldReason::Failed));
        assert_eq!(times_sent(&agent), 1);
        assert_eq!(*agent.agent_state(), agent.client.agent().clone());
    }

    /// Spec "An unknown outcome": the agent may have it, so nothing sends
    /// it again but the person.
    #[test]
    fn an_answer_brindle_cant_read_holds_it_and_the_turns_end_sends_nothing() {
        let unread = "the agent may have received the queued message: its answer about it isn't one Brindle can read";
        for turn_over in [false, true] {
            for answer in [
                json!({"outcome": "startedTurn"}),
                json!({}),
                json!(null),
                json!("injected"),
                json!({"outcome": 7}),
            ] {
                let (mut agent, prompt, steer) = steering();
                if turn_over {
                    agent.end(prompt, "end_turn");
                }
                let out = agent.feed(&result(steer, answer.clone()));
                assert_eq!(shape(&out.events), ["added notice", "queue held"], "{answer}");
                assert_eq!(agent.notices(), [unread]);
                assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed));
                if !turn_over {
                    agent.end(prompt, "end_turn");
                }
                assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed));
                assert_eq!(times_sent(&agent), 1, "{answer}");
                // The person can.
                assert_eq!(agent.cmd(Command::Resend).reply, Some(Ok(())));
                assert_eq!(times_sent(&agent), 2);
            }
        }
        // A broken answer, and one past the line's bound.
        let (mut agent, _, steer) = steering();
        agent.feed(&bad_answer(steer));
        assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed));
        let (mut agent, _, steer) = steering();
        agent.small_lines();
        agent.feed(&long_answer(steer));
        assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed));
        assert_eq!(
            agent.notices(),
            [format!("the agent may have received the queued message: its answer about it {}", long_cause(steer))]
        );
    }

    /// A permission request open when the message goes stays open, and is
    /// answered by the person alone.
    #[test]
    fn a_steer_leaves_an_open_permission_request_waiting() {
        let mut agent = steerable();
        agent.turn("one");
        let entry = agent.ask(json!("p"), &ALLOW_REJECT);
        agent.prompt("next");
        let sent = agent.sent.len();
        agent.cmd(Command::SendNow);
        assert_eq!(agent.sent_since(sent).len(), 1, "the steer alone");
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
        agent.feed(&outcome(steer_id(&agent), "injected"));
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
        let out = agent.cmd(Command::Answer { entry, option: Some("allow-once".into()) });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(*agent.turn_state(), TurnState::Working);
    }

    /// While the message is with the agent the slot is taken, whether or
    /// not a turn runs.
    #[test]
    fn a_steered_message_keeps_the_slot_until_it_is_settled() {
        let (mut agent, prompt, _) = steering();
        let again = |agent: &mut Agent| {
            assert_eq!(agent.prompt("third").reply, Some(Err(Refused::AlreadyQueued)));
            assert_eq!(agent.cmd(Command::SendNow).reply, Some(Err(Refused::NothingQueued)));
            assert_eq!(agent.cmd(Command::Resend).reply, Some(Err(Refused::NoneHeld)));
            assert_eq!(*agent.slot(), sending("next", SendingHow::Steering));
        };
        again(&mut agent);
        let user = agent.user_entry("one");
        assert_eq!(agent.cmd(Command::Retry { entry: user }).reply, Some(Err(Refused::TurnRunning)));
        agent.end(prompt, "end_turn");
        again(&mut agent);
        assert_eq!(agent.cmd(Command::Retry { entry: user }).reply, Some(Err(Refused::AlreadyQueued)));
        agent.step(Input::Tick);
        assert_eq!(times_sent(&agent), 1);
    }

    #[test]
    fn a_steered_message_is_discarded_only_once_no_turn_runs() {
        let (mut agent, prompt, steer) = steering();
        let out = agent.cmd(Command::Unqueue);
        assert_eq!(out.reply, Some(Err(Refused::WithTheAgent)));
        assert!(out.events.is_empty());
        assert_eq!(
            Refused::WithTheAgent.to_string(),
            "the queued message is with the agent, which hasn't said whether it took it"
        );
        agent.end(prompt, "end_turn");
        let out = agent.cmd(Command::Unqueue);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["added notice", "queue empty"]);
        assert_eq!(out.checkpoint, Some(Moment::QueueChanged));
        assert_eq!(
            agent.notices(),
            ["the agent may have received the queued message: it was discarded before the agent said whether it took it"]
        );
        // The input is free, and a late answer changes nothing.
        let third = agent.turn("third");
        for late in [outcome(steer, "injected"), outcome(steer, "promptRequired"), error(steer, -32603, "no")] {
            let out = agent.feed(&late);
            assert!(out.events.is_empty() && out.stdin.is_empty());
        }
        agent.end(third, "end_turn");
        assert_eq!(users(&agent), ["one", "third"]);
        assert_eq!(times_sent(&agent), 1);
    }

    /// Decision 4: the user's stop goes out, and the answer still decides.
    #[test]
    fn a_stop_while_a_steer_is_out_leaves_the_answer_to_decide() {
        let (mut agent, prompt, steer) = steering();
        let out = agent.cmd(Command::Cancel);
        assert_eq!(shape(&out.events), ["turn cancelling"], "not held");
        assert_eq!(agent.sent_methods().last(), Some(&"session/cancel"));
        agent.feed(&outcome(steer, "injected"));
        assert_eq!(*agent.slot(), Slot::Empty);
        agent.end(prompt, "cancelled");
        assert_eq!(users(&agent), ["one", "next"]);
        // Not taken by a turn being stopped: held, as a stop holds it.
        for answer in [|id| outcome(id, "promptRequired"), |id| error(id, -32603, "no")] {
            let (mut agent, prompt, steer) = steering();
            agent.cmd(Command::Cancel);
            agent.feed(&answer(steer));
            assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled));
            assert!(!agent.notices().contains(&AT_THE_TURNS_END.to_owned()), "it won't be sent");
            agent.end(prompt, "cancelled");
            assert_eq!(times_sent(&agent), 1);
        }
    }

    /// Spec "Stopped, and not taken": nothing starts a turn after the
    /// person's stop, whichever answer comes first and however the stopped
    /// turn ends.
    #[test]
    fn a_message_not_taken_after_the_persons_stop_is_held_however_the_turn_ended() {
        for stop in ["cancelled", "end_turn", "max_tokens"] {
            for answer in [|id| outcome(id, "promptRequired"), |id| error(id, -32603, "no")] {
                let (mut agent, prompt, steer) = steering();
                agent.cmd(Command::Cancel);
                agent.end(prompt, stop);
                assert_eq!(*agent.slot(), sending("next", SendingHow::Steering));
                let out = agent.feed(&answer(steer));
                assert!(out.stdin.is_empty(), "{stop}");
                assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled), "{stop}");
                assert_eq!((times_sent(&agent), users(&agent)), (1, vec!["one".to_owned()]));
                // The person can still send it.
                assert_eq!(agent.cmd(Command::Resend).reply, Some(Ok(())));
                assert_eq!(times_sent(&agent), 2);
            }
        }
        // The stopped turn failed.
        let (mut agent, prompt, steer) = steering();
        agent.cmd(Command::Cancel);
        agent.feed(&error(prompt, -32603, "overloaded"));
        agent.feed(&outcome(steer, "promptRequired"));
        assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled));
        // The turn ended as the stop travelled: there is nothing to cancel,
        // and the stop still counts.
        let (mut agent, prompt, steer) = steering();
        agent.end(prompt, "end_turn");
        let out = agent.cmd(Command::Cancel);
        assert!(out.stdin.is_empty() && out.events.is_empty());
        assert!(out.checkpoint.is_some(), "a core restart keeps it");
        agent.feed(&outcome(steer, "promptRequired"));
        assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled));
        // Taken, it is a user entry as ever.
        let (mut agent, prompt, steer) = steering();
        agent.cmd(Command::Cancel);
        agent.end(prompt, "cancelled");
        agent.feed(&outcome(steer, "injected"));
        assert_eq!((agent.slot(), users(&agent)), (&Slot::Empty, vec!["one".to_owned(), "next".to_owned()]));
        // The agent's own turn, stopped.
        let mut agent = steerable();
        agent.feed(&status("active"));
        agent.prompt("next");
        agent.cmd(Command::SendNow);
        agent.cmd(Command::Cancel);
        agent.feed(&status("idle"));
        agent.feed(&outcome(steer_id(&agent), "promptRequired"));
        assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled));
        assert_eq!(count(&agent, "session/prompt"), 0);
    }

    /// Without a stop of the person's, any ending leaves the message to be
    /// sent: they asked for it now. A `cancelled` of the agent's own
    /// (Codex after a rejected permission) is no stop of theirs.
    #[test]
    fn a_message_not_taken_by_a_turn_nobody_stopped_is_sent_whatever_the_ending() {
        for stop in ["end_turn", "max_tokens", "refusal", "cancelled"] {
            let (mut agent, prompt, steer) = steering();
            agent.end(prompt, stop);
            agent.feed(&outcome(steer, "promptRequired"));
            assert_eq!(count(&agent, "session/prompt"), 2, "{stop}");
            assert_eq!(*agent.slot(), Slot::Empty, "{stop}");
        }
    }

    #[test]
    fn an_exit_a_loss_or_a_fault_mid_steer_holds_it_saying_the_agent_may_have_it() {
        let fault = "the agent may have received the queued message: the terminal server's ACP handling failed before it said whether it took it";
        for (what, input, says) in [
            ("exit", Input::Exited { code: Some(1), stderr: b"" }, STOPPED),
            ("lost", Input::Lost { message: "its holder ended" }, STOPPED),
            ("fault", Input::Fault { reason: "boom".into() }, fault),
        ] {
            for turn_over in [false, true] {
                let (mut agent, prompt, steer) = steering();
                if turn_over {
                    agent.end(prompt, "end_turn");
                }
                let out = agent.step(input.clone());
                assert_eq!(shape(&out.events)[..2], ["added notice", "queue held"], "{what}");
                assert_eq!(agent.notices(), [says], "{what}");
                assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed), "{what}");
                let out = agent.feed(&outcome(steer, "injected"));
                assert!(out.events.is_empty(), "{what}");
            }
        }
    }

    /// Spec "The agent exits mid-steer": continuing the conversation sends
    /// nothing.
    #[test]
    fn a_continued_conversation_isnt_sent_a_message_the_last_agent_may_have() {
        let (mut agent, _, _) = steering();
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert!(matches!(agent.agent_state(), AgentState::Ready { steering: false, .. }), "the new agent's own");
        assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed));
        assert_eq!(times_sent(&agent), 1);
    }

    /// Spec "The answer lost".
    #[test]
    fn lost_output_holds_a_steered_message_as_unconfirmed() {
        let (mut agent, _, _) = steering();
        let out = agent.step(Input::OutputLost);
        assert_eq!(shape(&out.events), ["added notice", "added notice", "queue held", "turn failed"]);
        assert_eq!(
            agent.notices()[1],
            "the agent may have received the queued message: its answer was lost while the terminal server restarted"
        );
        assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed));
        assert!(!agent.s.rpc().steering());
        // With its turn over, too.
        let (mut agent, prompt, _) = steering();
        agent.end(prompt, "end_turn");
        agent.step(Input::OutputLost);
        assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed));
        assert_eq!(times_sent(&agent), 1);
    }

    /// The turn's own answer asked for a login while the steer was out.
    #[test]
    fn a_login_demanded_meanwhile_holds_a_message_the_agent_didnt_take() {
        let start = || {
            let (mut agent, prompt, steer) = steering();
            let out = agent.feed(&error(prompt, AUTH_REQUIRED, "log in"));
            assert_eq!(shape(&out.events), ["turn failed", "agent login required"]);
            (agent, steer)
        };
        for answer in [|id| outcome(id, "promptRequired"), |id| error(id, AUTH_REQUIRED, "log in")] {
            let (mut agent, steer) = start();
            agent.feed(&answer(steer));
            assert_eq!(*agent.slot(), held("next", HoldReason::LoginRequired));
        }
        let (mut agent, steer) = start();
        agent.feed(&outcome(steer, "injected"));
        assert_eq!(users(&agent), ["one", "next"]);
        // A login meanwhile sends nothing on its own.
        let (mut agent, steer) = start();
        agent.step(Input::Authenticated);
        assert!(matches!(agent.agent_state(), AgentState::Ready { steering: true, .. }), "{:?}", agent.agent_state());
        assert_eq!(times_sent(&agent), 1);
        agent.feed(&outcome(steer, "injected"));
        assert_eq!(*agent.slot(), Slot::Empty);
        assert_eq!(times_sent(&agent), 1);
        // A restart for the login ends the process that had it.
        let (mut agent, _) = start();
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        assert_eq!(*agent.slot(), held("next", HoldReason::Unconfirmed));
        assert_eq!(agent.notices()[0], STOPPED);
    }

    #[test]
    fn a_clear_waits_for_the_answer_about_a_steered_message() {
        let (mut agent, prompt, steer) = steering();
        let out = agent.cmd(Command::Clear);
        assert_eq!(out.reply, Some(Err(Refused::WithTheAgent)));
        assert!(out.events.is_empty() && out.stdin.is_empty(), "the turn isn't stopped");
        agent.feed(&outcome(steer, "injected"));
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        agent.end(prompt, "cancelled");
        assert_eq!(agent.sent_methods().last(), Some(&"session/new"));
    }

    /// Decision 5: a steer whose line doesn't fit isn't written.
    #[test]
    fn a_message_past_the_room_waits_on_with_a_notice() {
        let mut agent = steerable();
        let prompt = agent.turn("one");
        agent.prompt("next");
        let next = agent.s.rpc().next_id();
        agent.s.room = 64;
        let out = agent.cmd(Command::SendNow);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(agent.notices(), [NO_ROOM]);
        assert!(out.stdin.is_empty());
        assert_eq!(agent.s.rpc().next_id(), next, "no id is taken");
        assert_eq!(*agent.slot(), waiting("next"));
        // Pressed again with nothing said since: once is enough.
        assert!(agent.cmd(Command::SendNow).events.is_empty());
        agent.feed(&said("Working on it."));
        assert_eq!(shape(&agent.cmd(Command::SendNow).events), ["added notice"], "out of sight by now");
        agent.s.room = share::EMPTY_ROOM;
        agent.end(prompt, "end_turn");
        assert_eq!(times_sent(&agent), 1);
        // One waiting for room with nothing running goes as a prompt.
        let mut agent = steerable();
        agent.s.room = 64;
        agent.prompt("next");
        agent.s.room = share::EMPTY_ROOM;
        assert_eq!(agent.cmd(Command::SendNow).reply, Some(Ok(())));
        assert_eq!((times_sent(&agent), count(&agent, "session/prompt")), (1, 1));
        assert_eq!(*agent.turn_state(), TurnState::Working);
    }

    #[test]
    fn nothing_waiting_or_an_agent_not_ready_is_refused_and_sends_nothing() {
        let mut agent = steerable();
        assert_eq!(agent.cmd(Command::SendNow).reply, Some(Err(Refused::NothingQueued)));
        let prompt = agent.turn("one");
        agent.prompt("next");
        agent.end(prompt, "max_tokens");
        let out = agent.cmd(Command::SendNow);
        assert_eq!(out.reply, Some(Err(Refused::NothingQueued)), "a held one is sent again instead");
        assert!(out.stdin.is_empty() && out.events.is_empty());
        // Spec "The turn ended meanwhile".
        let mut agent = steerable();
        let prompt = agent.turn("one");
        agent.prompt("next");
        agent.end(prompt, "end_turn");
        assert_eq!(agent.cmd(Command::SendNow).reply, Some(Err(Refused::NothingQueued)));
        assert_eq!(times_sent(&agent), 1);
        // Starting.
        let mut agent = Agent::new();
        agent.spawned();
        agent.prompt("next");
        assert_eq!(agent.cmd(Command::SendNow).reply, Some(Err(Refused::SentOnceReady)));
        assert_eq!(*agent.slot(), waiting("next"));
        // A clear out, whose new conversation gets it.
        let mut agent = steerable();
        agent.cmd(Command::Clear);
        agent.prompt("next");
        assert_eq!(agent.cmd(Command::SendNow).reply, Some(Err(Refused::SentOnceReady)));
        let mut agent = steerable();
        let prompt = agent.turn("one");
        agent.cmd(Command::Clear);
        agent.prompt("next");
        assert_eq!(agent.cmd(Command::SendNow).reply, Some(Err(Refused::SentOnceReady)), "waiting for the turn's end");
        agent.end(prompt, "cancelled");
        assert_eq!(*agent.slot(), waiting("next"));
    }

    // --- by stopping the turn --------------------------------------------

    /// A turn running with `next` waiting, on an agent without steering,
    /// then `AGENT_SEND_NOW`: the agent and its prompt's id.
    fn stopping() -> (Agent, u64) {
        let mut agent = Agent::ready_with_methods();
        let prompt = agent.turn("one");
        agent.prompt("next");
        let out = agent.cmd(Command::SendNow);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["queue stopping", "turn cancelling"]);
        assert!(out.checkpoint.is_some());
        assert_eq!(agent.sent_methods().last(), Some(&"session/cancel"));
        assert_eq!(*agent.slot(), sending("next", SendingHow::Stopping));
        (agent, prompt)
    }

    /// Spec "Stopped, then sent", by any ending, never held between.
    #[test]
    fn the_stopped_turns_end_sends_it_whatever_the_ending() {
        for stop in ["cancelled", "end_turn", "max_tokens", "refusal", "later"] {
            let (mut agent, prompt) = stopping();
            let out = agent.end(prompt, stop);
            assert_eq!(shape(&out.events), ["turn ended", "queue empty", "added user", "turn working"], "{stop}");
            assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
            assert_eq!((times_sent(&agent), count(&agent, "session/cancel")), (1, 1));
        }
        for answer in [|id| error(id, -32603, "overloaded"), |id| result(id, json!({"stopReason": 3})), |id| bad_answer(id)] {
            let (mut agent, prompt) = stopping();
            let out = agent.feed(&answer(prompt));
            assert_eq!(shape(&out.events), ["turn failed", "queue empty", "added user", "turn working"]);
            assert_eq!(times_sent(&agent), 1);
        }
    }

    /// Nothing is approved by it: an open permission request and question,
    /// in the main log, are answered cancelled as a stop answers them.
    #[test]
    fn stopping_for_it_answers_open_requests_cancelled() {
        let mut agent = Agent::ready();
        let prompt = agent.turn("one");
        let permission = agent.ask(json!("p"), &ALLOW_REJECT);
        agent.feed(
            &json!({"jsonrpc": "2.0", "id": "q", "method": "elicitation/create",
                    "params": {"sessionId": "s1", "mode": "form", "message": "Pick",
                               "requestedSchema": {"type": "object", "properties": {"b": {"type": "boolean"}}}}})
            .to_string(),
        );
        agent.prompt("next");
        let sent = agent.sent.len();
        let out = agent.cmd(Command::SendNow);
        assert_eq!(shape(&out.events), ["queue stopping", "answered", "replied", "turn cancelling"]);
        let lines = agent.sent_since(sent);
        assert_eq!(lines[0]["method"], json!("session/cancel"));
        assert_eq!((&lines[1]["id"], &lines[1]["result"]["outcome"]["outcome"]), (&json!("p"), &json!("cancelled")));
        assert_eq!((&lines[2]["id"], &lines[2]["result"]["action"]), (&json!("q"), &json!("cancel")));
        assert!(matches!(
            agent.s.transcript.entry(permission),
            Some(Entry::Permission { outcome: Some(PermissionOutcome::Cancelled), .. })
        ));
        agent.end(prompt, "cancelled");
        assert_eq!(times_sent(&agent), 1);
    }

    /// Spec "Already stopping": also with an agent that takes steering.
    #[test]
    fn a_turn_already_being_cancelled_isnt_cancelled_again() {
        for mut agent in [Agent::ready(), steerable()] {
            let prompt = agent.turn("one");
            agent.cmd(Command::Cancel);
            agent.prompt("next");
            let out = agent.cmd(Command::SendNow);
            assert_eq!(out.reply, Some(Ok(())));
            assert_eq!(shape(&out.events), ["queue stopping"]);
            assert!(out.stdin.is_empty());
            agent.end(prompt, "cancelled");
            assert_eq!((times_sent(&agent), count(&agent, "session/cancel")), (1, 1));
        }
    }

    /// A stop while it is stopping changes nothing: the message still goes,
    /// and removing it is how it is kept back.
    #[test]
    fn a_stop_while_stopping_changes_nothing_and_a_removal_leaves_the_turn_stopping() {
        let (mut agent, prompt) = stopping();
        let out = agent.cmd(Command::Cancel);
        assert!(out.events.is_empty() && out.stdin.is_empty());
        assert_eq!(agent.prompt("third").reply, Some(Err(Refused::AlreadyQueued)));
        let out = agent.cmd(Command::Unqueue);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["queue empty"]);
        assert_eq!(*agent.turn_state(), TurnState::Cancelling);
        let out = agent.end(prompt, "cancelled");
        assert_eq!(shape(&out.events), ["turn ended"]);
        assert_eq!(times_sent(&agent), 0);
    }

    /// An agent that is no longer ready keeps it held: it was never sent,
    /// so no notice says it was.
    #[test]
    fn an_agent_lost_while_stopping_holds_it() {
        let (mut agent, _) = stopping();
        agent.exit();
        assert_eq!(*agent.slot(), held("next", HoldReason::AgentStopped));
        let (mut agent, _) = stopping();
        agent.step(Input::Fault { reason: "boom".into() });
        assert_eq!(*agent.slot(), held("next", HoldReason::AgentStopped));
        assert!(agent.notices().is_empty());
        let (mut agent, prompt) = stopping();
        agent.feed(&error(prompt, AUTH_REQUIRED, "log in"));
        assert_eq!(*agent.slot(), held("next", HoldReason::LoginRequired));
        let (mut agent, _) = stopping();
        let out = agent.step(Input::OutputLost);
        assert_eq!(shape(&out.events), ["added notice", "queue held", "turn failed"]);
        assert_eq!(*agent.slot(), held("next", HoldReason::OutputLost));
        assert_eq!(times_sent(&agent), 0);
    }

    /// Decision 4: a clear takes the turn's end, and the message goes to
    /// the new conversation.
    #[test]
    fn a_clear_while_stopping_sends_it_to_the_new_conversation() {
        let (mut agent, prompt) = stopping();
        let out = agent.cmd(Command::Clear);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["queue waiting"]);
        agent.end(prompt, "cancelled");
        let new = agent.last("session/new")["id"].as_u64().expect("an id");
        agent.feed(&result(new, json!({"sessionId": "s2"})));
        assert_eq!(times_sent(&agent), 1);
        assert_eq!(agent.last("session/prompt")["params"]["sessionId"], json!("s2"));
        assert_eq!(users(&agent), ["next"]);
    }

    // --- never lost, never sent twice --------------------------------------

    struct XorShift(u64);

    impl XorShift {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    /// The slot's text, if it holds a prompt.
    fn slot_text(agent: &Agent) -> Option<String> {
        match agent.slot() {
            Slot::Empty => None,
            Slot::Waiting { text, .. } | Slot::Held { text, .. } | Slot::Sending { text, .. } => Some(text.clone()),
        }
    }

    /// Random prompts, sends now, stops, removals, resends, answers of
    /// every kind, exits, logins, and lost output, with and without
    /// steering. After every step each prompt taken is in exactly one
    /// place, the slot or the log, unless the person removed it; and one
    /// went to the agent again only after the agent said it doesn't have
    /// it, or because the person sent it again.
    #[test]
    fn over_random_steps_no_message_is_lost_or_sent_twice() {
        let mut rng = XorShift(0x5e2d_0b0e_0001);
        let (mut steers, mut unconfirmed, mut again) = (0, 0, 0);
        for round in 0..1200 {
            let mut agent = if round % 3 == 0 { Agent::ready_with_methods() } else { steerable() };
            // The texts taken and not removed; those the agent has or may
            // have.
            let mut taken: Vec<String> = Vec::new();
            let mut with_agent: BTreeSet<String> = BTreeSet::new();
            for at in 0..50 {
                let before = slot_text(&agent);
                let prompt = agent.s.rpc().awaited(Purpose::Prompt);
                let steer = agent.s.rpc().steer_out();
                let sent = agent.sent.len();
                match rng.below(16) {
                    0..=2 => {
                        let text = format!("m{round}-{at}");
                        if agent.prompt(&text).reply == Some(Ok(())) {
                            taken.push(text);
                        }
                    }
                    3 | 4 => {
                        agent.cmd(Command::SendNow);
                    }
                    5 => {
                        agent.cmd(Command::Cancel);
                    }
                    6 => {
                        if agent.cmd(Command::Unqueue).reply == Some(Ok(())) {
                            taken.retain(|text| Some(text) != before.as_ref());
                        }
                    }
                    // The person's own doing, at once or at the turn's end.
                    7 => {
                        let had = before.as_ref().is_some_and(|text| with_agent.contains(text));
                        if had && let Some(text) = &before {
                            with_agent.remove(text);
                        }
                        let resent = agent.cmd(Command::Resend).reply == Some(Ok(()));
                        again += usize::from(had && resent);
                        if had && !resent && let Some(text) = before {
                            with_agent.insert(text);
                        }
                    }
                    8 | 9 => {
                        if let Some(id) = prompt {
                            let stop = ["end_turn", "end_turn", "cancelled", "max_tokens"][rng.below(4)];
                            agent.end(id, stop);
                        }
                    }
                    10 => {
                        if let Some(id) = prompt {
                            let code = if rng.below(2) == 0 { AUTH_REQUIRED } else { -32603 };
                            agent.feed(&error(id, code, "no"));
                        }
                    }
                    11..=13 => {
                        if let Some(id) = steer {
                            steers += 1;
                            let answer = match rng.below(5) {
                                0 => outcome(id, "injected"),
                                1 => outcome(id, "promptRequired"),
                                2 => error(id, -32603, "no"),
                                3 => bad_answer(id),
                                _ => outcome(id, "later"),
                            };
                            // It says it doesn't have it.
                            if (answer.contains("promptRequired") || answer.contains("\"message\":\"no\""))
                                && let Some(text) = &before
                            {
                                with_agent.remove(text);
                            }
                            agent.feed(&answer);
                        }
                    }
                    14 => {
                        agent.step(Input::Authenticated);
                    }
                    _ => match rng.below(3) {
                        0 => {
                            agent.step(Input::OutputLost);
                            agent.feed("the lost line's rest");
                        }
                        1 => {
                            agent.ask(json!(format!("p{at}")), &ALLOW_REJECT);
                        }
                        _ => {
                            agent.exit();
                            let id = agent.restart();
                            agent.feed(&initialized(id, both()));
                            let id = agent.last("session/resume")["id"].as_u64().expect("an id");
                            agent.feed(&result(id, json!({})));
                        }
                    },
                }
                for line in agent.sent_since(sent) {
                    let Some(text) = line["params"]["prompt"][0]["text"].as_str() else { continue };
                    assert!(with_agent.insert(text.to_owned()), "round {round}, step {at}: {text} went twice");
                }
                if let Slot::Held { reason: HoldReason::Unconfirmed, .. } = agent.slot() {
                    unconfirmed += 1;
                }
                let logged = users(&agent);
                let held = slot_text(&agent);
                for text in &taken {
                    let places = logged.iter().filter(|user| *user == text).count() + usize::from(held.as_ref() == Some(text));
                    assert_eq!(places, 1, "round {round}, step {at}: {text} in the slot {held:?} or {logged:?}");
                }
            }
        }
        assert!(steers > 200 && unconfirmed > 20 && again > 0, "{steers} {unconfirmed} {again}");
    }

    // --- the agent's own turn (`agents-form-elicitation`, decision 14) ---

    fn status(kind: &str) -> String {
        update(json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"threadStatus": {"type": kind}}}}))
    }

    #[test]
    fn the_agents_own_turn_is_steered_or_stopped_too() {
        let mut agent = steerable();
        agent.feed(&status("active"));
        agent.prompt("next");
        assert_eq!(agent.cmd(Command::SendNow).reply, Some(Ok(())));
        // Its turn ends first: the message is sent once the agent says it
        // has none to take it into.
        agent.feed(&status("idle"));
        assert_eq!(*agent.slot(), sending("next", SendingHow::Steering));
        agent.feed(&outcome(steer_id(&agent), "promptRequired"));
        assert_eq!(count(&agent, "session/prompt"), 1);

        let mut agent = Agent::ready();
        agent.feed(&status("active"));
        agent.prompt("next");
        let out = agent.cmd(Command::SendNow);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(*agent.slot(), sending("next", SendingHow::Stopping));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
        assert_eq!(count(&agent, "session/cancel"), 1);
        agent.feed(&status("idle"));
        assert_eq!((times_sent(&agent), agent.slot()), (1, &Slot::Empty));

        // A clear opens the new conversation at once, which gets it.
        let mut agent = Agent::ready();
        agent.feed(&status("active"));
        agent.prompt("next");
        agent.cmd(Command::SendNow);
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        assert_eq!(*agent.slot(), waiting("next"));
        let new = agent.last("session/new")["id"].as_u64().expect("an id");
        agent.feed(&result(new, json!({"sessionId": "s2"})));
        assert_eq!(times_sent(&agent), 1);
        // The old conversation's log was empty, and its turn went with it.
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
    }

    /// A turn left blocked with no prompt out ends with the cancel itself,
    /// and the message goes in the same step.
    #[test]
    fn a_turn_with_no_prompt_out_is_stopped_and_followed_at_once() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.s.rpc.forget(Purpose::Prompt);
        agent.prompt("next");
        let out = agent.cmd(Command::SendNow);
        assert_eq!(shape(&out.events), ["queue stopping", "turn ended", "queue empty", "added user", "turn working"]);
        assert_eq!(times_sent(&agent), 1);
    }
}
