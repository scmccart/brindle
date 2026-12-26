use std::time::{Duration, Instant};

use brindle_transcript::{
    AgentTurn, Attachment, Entry, EntryId, Event, Failure as FailureRecord, HoldReason, LimitHit, MAX_ATTACHMENTS, NoticeLevel,
    NoticeWeight, QuestionOutcome, SendingHow, Severity, Slot, StopReason, TurnState, clean,
};

use crate::acp::air::AirRecord;
use crate::acp::forms::{Activity, Answered, Failure, Request};
use crate::acp::limits::MAX_PROMPT;

use super::lifecycle::{Ending, Phase};
use super::text::bound;
use super::{Answer, Moment, Refused, Step, attach, failures, queues_early};

/// How long the agent's own turn, or a change of Remote Control, has been
/// stopping before another stop counts as the second, which ends it
/// (OpenSpec changes `agents-stop-own-turn`, decision 6, and
/// `agents-remote-control`, decision 4). One sooner is the same press: a
/// double click, a key's repeats, or presses that a slow link held up.
pub const STOP_AGAIN_AFTER: Duration = Duration::from_secs(1);

/// When the person last stopped the agent's own turn or a change of Remote
/// Control, or ended either by a second stop: `None` once a turn that this
/// press can't have meant runs.
/// Never checkpointed: one restored while it stops was stopped before a
/// restart of the core, so the next stop counts as the second. Always
/// equal, as [`StandardSeen`](super::StandardSeen) is, so a restored
/// session equals the live one it came from.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::acp) struct OwnStop(Option<Instant>);

impl OwnStop {
    /// Whether a stop at `now` is of the same press as that one.
    fn same_press(self, now: Instant) -> bool {
        self.0.is_some_and(|at| now.saturating_duration_since(at) < STOP_AGAIN_AFTER)
    }
}

impl PartialEq for OwnStop {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// What a stop found and did, for the core's log (OpenSpec change
/// `agents-stop-own-turn`, decision 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped {
    pub of: StopOf,
    pub did: StopDid,
}

/// What a stop was of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopOf {
    /// A prompt's turn.
    Prompt,
    /// The agent's own turn.
    Own,
    /// A request waiting on the person with no prompt out, as one that
    /// outlived its turn.
    Request,
    /// A change of Remote Control, with no turn running (OpenSpec change
    /// `agents-remote-control`, decision 4).
    RemoteControl,
    Login,
    /// No turn ran.
    Nothing,
}

/// What a stop had sent to the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopDid {
    Asked,
    /// Once more, and the agent's own turn, or the change of Remote
    /// Control, is over without its word.
    AskedAgain,
    /// Nothing: a stop before it is under way, or there was none to make.
    Already,
    /// Nothing: it is of the same press as the stop before it
    /// ([`STOP_AGAIN_AFTER`]).
    TooSoon,
    /// Nothing: no conversation is open to name.
    NoSession,
}

impl Step<'_> {
    pub(super) fn prompted(&mut self, result: Answer<'_>) {
        match result {
            Answer::Result(result) => match self.s.rpc.dialect().prompt_result(&result) {
                Ok(Answered { stop, failure, usage }) => {
                    // The turn's usage for the ledger (`agents-usage-ledger`,
                    // decision 6), before anything the turn's end sends.
                    self.report_answer(usage);
                    let stop = match stop {
                        StopReason::Other { name } => StopReason::Other {
                            name: bound(clean(&name)),
                        },
                        stop @ (StopReason::EndTurn
                        | StopReason::MaxTokens
                        | StopReason::MaxTurnRequests
                        | StopReason::Refusal
                        | StopReason::Cancelled) => stop,
                    };
                    // The entry first, then the turn's end (decision 7).
                    let ending = answer_ending(stop, &failure);
                    if let AirRecord::Read(failure) = failure {
                        self.record_failure(failure);
                    }
                    self.end_turn(ending);
                }
                Err(_) => self.end_turn(Ending::Failed(
                    "the agent's answer to the prompt isn't one Brindle can read".to_owned(),
                )),
            },
            Answer::Error(error) if self.s.rpc.dialect().failure(error) == Failure::AuthRequired => {
                self.prompt_needs_login(error)
            }
            Answer::Error(error) => match self.s.rpc.dialect().failure(error) {
                // Refused at a usage limit (`agents-quota-status`, decision
                // 5): the agent's words, and the limit it named.
                Failure::QuotaExceeded { pool, meter, resets_at } => self.end_turn(Ending::Refused(
                    bound(clean(&error.message)),
                    LimitHit { pool: pool.map(bound), meter: meter.map(bound), resets_at },
                )),
                Failure::AuthRequired | Failure::VersionRefused { .. } | Failure::InvalidParams | Failure::Other => {
                    self.end_turn(Ending::Error(bound(clean(&error.message))))
                }
            },
            Answer::Unread(unread) => self.end_turn(Ending::Failed(format!(
                "the agent's answer to the prompt {}",
                unread.cause()
            ))),
        }
    }

    /// The prompt's answer ends the turn: a waiting prompt is sent after
    /// `end_turn` with the agent ready, and held after any other ending
    /// (decision 10). One the turn was stopped for is sent after any ending
    /// (OpenSpec change `agents-prompt-ghost-text-send-now`, decision 4);
    /// one given to the turn waits for the agent's answer about it.
    pub(super) fn end_turn(&mut self, ending: Ending) {
        self.s.process.run = None;
        // Before a waiting prompt is the log's last (`agents-remote-control`,
        // decision 3).
        self.typed_remote_ended(Some(&ending));
        // For the process's quota watch (`agents-quota-status`, decision
        // 4), before a waiting prompt starts the next turn.
        self.out.turn_ended = true;
        let cancelling = *self.s.transcript.turn() == TurnState::Cancelling;
        if !cancelling && ending.by_itself() {
            self.judge_tools();
        }
        // By any ending: Codex writes the turn's limits before its answer
        // (`agents-usage-codex`, decision 4 and capture C2).
        self.ask_read();
        let ready = self.readiness().is_ok();
        // A clear waiting for this end keeps a waiting prompt for the new
        // conversation (`agents-clear-rename`, decision 3).
        let clearing = self.s.pending_clear;
        let ended = self.stopping() || matches!(ending, Ending::Stop(StopReason::EndTurn));
        let sends = ready && !clearing && ended;
        if let Some((text, attachments)) = self.unsent() {
            if sends {
                self.turn(ending.state());
                self.emit(Event::Queue { slot: Slot::Empty });
                self.mark(Moment::QueueChanged);
                self.send_prompt(text, attachments);
                return;
            }
            if !clearing {
                self.hold_unsent(hold_reason(&ending, cancelling));
            }
        }
        self.turn(ending.state());
        self.mark(Moment::TurnEnded);
        self.clear_after_turn();
    }

    /// Sends `text` as a new turn: its user entry, the turn working, and
    /// the `session/prompt` line, checkpointed before it is written.
    pub(super) fn send_prompt(&mut self, text: String, attachments: Vec<Attachment>) {
        let Phase::Ready { session } = &self.s.phase else {
            return;
        };
        let session = session.clone();
        // A sent prompt makes the predicted one stale
        // (`agents-air-extensions`, decision 8).
        if self.s.transcript.suggestion().is_some() {
            self.emit(Event::Suggested { text: None });
        }
        let (parts, missing) = self.parts_now(&text, &attachments);
        // A prompt whose line wouldn't fit what its process has room for
        // waits in the slot, its turn not running, until a later step has
        // room (OpenSpec change `agents-shared-process`, decision 12).
        let forms: Vec<_> = parts.iter().map(attach::Part::form).collect();
        let Some(line) = self.s.rpc.prompt_within(&session, &forms, self.s.room) else {
            self.emit(Event::Queue {
                slot: Slot::Waiting { text, attachments },
            });
            self.mark(Moment::QueueChanged);
            return;
        };
        self.add_prompt(&text, super::UserParts { attachments, steered: false });
        self.went_without(missing);
        // A prompt is no run the agent's chunks extend, and a stop from
        // here on is of its turn.
        self.s.process.run = None;
        self.s.process.own_stop = OwnStop::default();
        self.turn(TurnState::Working);
        self.out.stdin.extend(line);
        // For the process's quota watch (`agents-quota-status`, decision 4).
        self.out.turn_began = true;
        self.mark(Moment::BeforeRequest);
    }

    /// A prompt's `text` and `attachments` as the parts the agent takes, and
    /// what of them is no longer kept. Built at send time (OpenSpec change
    /// `agents-prompt-context`, decision 6): a queued prompt may go long
    /// after it was attached, to another agent than the one it was queued
    /// for.
    pub(super) fn parts_now(&self, text: &str, attachments: &[Attachment]) -> (Vec<attach::Part>, Vec<String>) {
        attach::parts(
            text,
            attachments,
            attach::Read {
                texts: &self.s.texts,
                images: &self.s.images,
            },
            &self.s.store,
            &self.s.cwd,
            self.s.prompts,
        )
    }

    /// Says which attachments a prompt just sent had to leave out.
    pub(super) fn went_without(&mut self, missing: Vec<String>) {
        for what in missing {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!("{what} is no longer kept, so the prompt went without it"),
            );
        }
    }

    pub(super) fn prompt(&mut self, text: &str, attachments: Vec<Attachment>) -> Result<(), Refused> {
        if attachments.len() > MAX_ATTACHMENTS {
            return Err(Refused::TooManyAttachments {
                count: attachments.len(),
            });
        }
        // Before anything is logged or queued (`agents-prompt-images`,
        // task 2.4).
        attach::within_image_bound(&attachments)?;
        // While the agent starts the prompt is queued (OpenSpec change
        // `agents-fast-start`, decision 1), and `become_ready` sends it.
        let early = queues_early(&self.s.phase);
        if !early {
            self.readiness()?;
        }
        // The places move with the text as it is cleaned; they take none of
        // the bound (OpenSpec change `agents-prompt-paste-attachment`).
        let (text, attachments) = attach::placed(text, attachments)?;
        if text.len() > MAX_PROMPT {
            return Err(Refused::TooLong { len: text.len() });
        }
        let attachments = attach::cleaned(attachments)?;
        // A message given to a turn that ended first is still the agent's to
        // answer about, and keeps its place (OpenSpec change
        // `agents-prompt-ghost-text-send-now`, decision 4).
        let sending = matches!(self.s.transcript.slot(), Slot::Sending { .. });
        if !early && !sending && !self.holds_prompts() {
            // A held prompt stays held, untouched (decision 10).
            self.send_prompt(text, attachments);
            return Ok(());
        }
        match self.s.transcript.slot() {
            Slot::Empty => {
                self.emit(Event::Queue {
                    slot: Slot::Waiting { text, attachments },
                });
                self.mark(Moment::QueueChanged);
                Ok(())
            }
            Slot::Waiting { .. } | Slot::Held { .. } | Slot::Sending { .. } => Err(Refused::AlreadyQueued),
        }
    }

    /// `AGENT_RETRY` (OpenSpec change `agents-air-extensions`, decision
    /// 13): user entry `entry`'s text and attachments sent again as a new
    /// prompt, its new user entry one more reference to the kept files.
    /// Refused, saying why, unless the entry is a user entry the log holds,
    /// the agent is ready, no turn runs and the slot is empty.
    pub(super) fn retry(&mut self, entry: EntryId) -> Result<(), Refused> {
        let (text, attachments) = match self.s.transcript.entry(entry) {
            Some(Entry::User { text, attachments, .. }) => (text.clone(), attachments.clone()),
            Some(
                Entry::Agent { .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. },
            )
            | None => return Err(Refused::NotAPrompt { entry }),
        };
        self.readiness()?;
        if self.occupied() {
            return Err(Refused::TurnRunning);
        }
        // Not before a rewind out is answered (`agents-air-session-management`,
        // decision 4).
        if self.s.rpc.rewinding().is_some() {
            return Err(Refused::ManageBusy);
        }
        if self.changing_remote() {
            return Err(Refused::RemoteChanging);
        }
        match self.s.transcript.slot() {
            Slot::Empty => {}
            Slot::Waiting { .. } | Slot::Held { .. } | Slot::Sending { .. } => return Err(Refused::AlreadyQueued),
        }
        self.send_prompt(text, attachments);
        Ok(())
    }

    pub(super) fn unqueue(&mut self) -> Result<(), Refused> {
        match self.s.transcript.slot() {
            Slot::Empty => Err(Refused::NothingQueued),
            Slot::Sending { how: SendingHow::Steering, .. } => self.discard_steered(),
            // One the turn is being stopped for hasn't gone anywhere: the
            // turn still stops.
            Slot::Waiting { .. } | Slot::Held { .. } | Slot::Sending { how: SendingHow::Stopping, .. } => {
                self.emit(Event::Queue { slot: Slot::Empty });
                self.mark(Moment::QueueChanged);
                Ok(())
            }
        }
    }

    /// `AGENT_RESEND`: the held prompt goes at once, or waits while a turn
    /// runs. A stop holds the prompt before the agent has answered it, so
    /// this can come while the turn is still stopping: the prompt then goes
    /// at that turn's end, as one the turn is stopped for (issue #346). Only
    /// waiting, it would be held again by the cancelled end, and the
    /// person's press lost. With a clear waiting for that end it waits, for
    /// the new conversation.
    pub(super) fn resend(&mut self) -> Result<(), Refused> {
        let Slot::Held {
            text, attachments, ..
        } = self.s.transcript.slot()
        else {
            return Err(Refused::NoneHeld);
        };
        let (text, attachments) = (text.clone(), attachments.clone());
        self.readiness()?;
        if *self.s.transcript.turn() == TurnState::Cancelling && !self.s.pending_clear {
            self.emit(Event::Queue {
                slot: Slot::Sending { text, attachments, how: SendingHow::Stopping },
            });
            self.mark(Moment::QueueChanged);
        } else if self.holds_prompts() {
            self.emit(Event::Queue {
                slot: Slot::Waiting { text, attachments },
            });
            self.mark(Moment::QueueChanged);
        } else {
            self.emit(Event::Queue { slot: Slot::Empty });
            self.mark(Moment::QueueChanged);
            self.send_prompt(text, attachments);
        }
        Ok(())
    }

    /// Decision 8: a waiting prompt is held first, then `session/cancel`,
    /// then `cancelled` for each waiting permission request, and the turn
    /// is cancelling until the prompt's answer ends it. With no prompt out
    /// (decision 11's known gap) the turn ends here. While logging in, it
    /// cancels the login (`agents-login` decision 4).
    ///
    /// The agent's own turn (`agents-form-elicitation`, decision 14) is
    /// stopped the same way, with no prompt in flight: it is `stopping`
    /// until the agent says it is idle, or the person stops it again
    /// ([`Self::stop`]).
    ///
    /// A prompt being sent isn't held (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`, decision 4): this is how one
    /// goes after stopping the turn, and one given to the turn is the
    /// agent's to answer about. A stop with one of those out is kept beside
    /// it, also when the turn ended as the stop travelled: if the agent
    /// didn't take it, it starts no turn.
    ///
    /// With no turn running, a change of Remote Control that is out is
    /// stopped (OpenSpec change `agents-remote-control`, decision 4): asked
    /// here once, a waiting prompt held, and over at the agent's answer, or
    /// at a second stop ([`Self::stop`]).
    pub(super) fn cancel(&mut self) {
        if self.s.rpc.stop_steer() {
            self.mark(Moment::QueueChanged);
        }
        let change = self.stop_change();
        if change {
            self.s.process.own_stop = OwnStop(Some(self.now));
            self.mark(Moment::RemoteControl);
        }
        if let Phase::LoggingIn { login, .. } = &self.s.phase {
            let login = login.clone();
            self.out.stop = Some(Stopped { of: StopOf::Login, did: StopDid::Asked });
            return self.cancel_login(login);
        }
        let own = self.s.transcript.agent_turn() == AgentTurn::Running;
        let prompts = match self.s.transcript.turn() {
            TurnState::Working | TurnState::Blocked => true,
            TurnState::Idle
            | TurnState::Cancelling
            | TurnState::Ended { .. }
            | TurnState::Failed { .. } => false,
        };
        let of = match (prompts, own) {
            // A request of its own turn's waits, or none does.
            (true | false, true) => StopOf::Own,
            (true, false) if self.prompt_awaited() || *self.s.transcript.turn() == TurnState::Working => StopOf::Prompt,
            (true, false) => StopOf::Request,
            // A change is out only while no prompt's turn is.
            (false, false) if change && self.s.transcript.agent_turn() == AgentTurn::Idle => StopOf::RemoteControl,
            (false, false) => {
                let of = if *self.s.transcript.turn() == TurnState::Cancelling {
                    StopOf::Prompt
                } else if self.s.transcript.agent_turn() == AgentTurn::Stopping {
                    StopOf::Own
                } else if self.changing_remote() {
                    StopOf::RemoteControl
                } else {
                    StopOf::Nothing
                };
                self.out.stop = Some(Stopped { of, did: StopDid::Already });
                return;
            }
        };
        // Not only once ready: the agent's own turn can start while a
        // continued conversation's values are set back (OpenSpec change
        // `agents-stop-own-turn`, decision 3).
        let Some(session) = self.s.conversation_id().map(str::to_owned) else {
            self.out.stop = Some(Stopped { of, did: StopDid::NoSession });
            return;
        };
        self.out.stop = Some(Stopped { of, did: StopDid::Asked });
        if matches!(self.s.transcript.slot(), Slot::Waiting { .. }) {
            self.hold_unsent(HoldReason::Cancelled);
        }
        self.write_cancel(&session);
        if own {
            self.s.process.own_stop = OwnStop(Some(self.now));
            self.agent_turn(AgentTurn::Stopping);
        }
        if !prompts {
            return;
        }
        if self.prompt_awaited() {
            self.turn(TurnState::Cancelling);
            self.mark(Moment::Permission);
        } else {
            self.end_unprompted();
        }
    }

    /// The turn's state ends cancelled with the stop itself, no prompt's
    /// answer being out to end it.
    pub(super) fn end_unprompted(&mut self) {
        self.s.process.run = None;
        self.turn(TurnState::Ended {
            stop: StopReason::Cancelled,
        });
        self.mark(Moment::TurnEnded);
    }

    /// `AGENT_CANCEL`, the person's stop: [`Self::cancel`], but a stop while
    /// the agent's own turn is stopping already ends it here (OpenSpec
    /// change `agents-stop-own-turn`). No request of Brindle's waits on that
    /// turn, only the agent's word that it is idle, which may never come. The
    /// agent is asked once more, and what it says later counts as ever.
    ///
    /// The same goes for a change of Remote Control that was stopped already
    /// (OpenSpec change `agents-remote-control`, decision 4): the agent may
    /// never answer it, and it is over as if answered with nothing said.
    ///
    /// A stop of the same press as the one before it does nothing
    /// ([`STOP_AGAIN_AFTER`], decision 6): neither to that turn, nor to the
    /// message it was stopped for, which its end has just sent.
    pub(super) fn stop(&mut self) {
        // No prompt is out while the agent's own turn is stopping, but in a
        // session taken over from a core that could send one beside it. That
        // prompt's turn is then stopped as any.
        let prompt = self.prompt_awaited();
        let stopping = self.s.transcript.agent_turn() == AgentTurn::Stopping && !prompt;
        let change = self.s.rpc.remote_control().is_some_and(|change| change.stopped);
        if (stopping || prompt || change) && self.s.process.own_stop.same_press(self.now) {
            let of = match (prompt, stopping) {
                (true, _) => StopOf::Prompt,
                (false, true) => StopOf::Own,
                (false, false) => StopOf::RemoteControl,
            };
            self.out.stop = Some(Stopped { of, did: StopDid::TooSoon });
            return;
        }
        // Before the turn's own stop, which holds a waiting prompt: ending
        // the change sends none.
        if change && self.end_stopped_change(stopping) {
            return;
        }
        let session = self.s.conversation_id().filter(|_| stopping).map(str::to_owned);
        let Some(session) = session else {
            return self.cancel();
        };
        self.out.stop = Some(Stopped { of: StopOf::Own, did: StopDid::AskedAgain });
        self.s.process.own_stop = OwnStop(Some(self.now));
        if matches!(self.s.transcript.slot(), Slot::Waiting { .. }) {
            self.hold_unsent(HoldReason::Cancelled);
        }
        self.write_cancel(&session);
        self.agent_turn(AgentTurn::Idle);
        // Blocked on a request that came while it was stopping, which the
        // cancel answered.
        if self.running() {
            self.end_unprompted();
        }
        self.send_waiting();
    }

    /// A stop was made now: another within [`STOP_AGAIN_AFTER`] is the same
    /// press.
    pub(super) fn stopped_now(&mut self) {
        self.s.process.own_stop = OwnStop(Some(self.now));
    }

    /// `session/cancel` for ACP session `session`, then the answer to every
    /// request waiting on a person: the main log's, and the running
    /// subagents', which the cancel reaches too (B8;
    /// `agents-air-background-work`, decision 8).
    pub(super) fn write_cancel(&mut self, session: &str) {
        self.out.stdin.extend(self.s.rpc.dialect().encode(Request::Cancel { session }));
        for cancelled in self.s.rpc.cancel_waiting() {
            self.out.stdin.extend(cancelled.answer);
            let _moment = self.record_cancelled(cancelled.entry, cancelled.ask, QuestionOutcome::Cancelled);
        }
        self.cancel_children_waiting(true);
    }

    /// The agent's own turn takes `state`, checkpointed.
    pub(super) fn agent_turn(&mut self, state: AgentTurn) {
        self.emit(Event::AgentTurn { state });
        self.mark(Moment::AgentTurn);
    }

    /// The agent says whether it works (decision 14): `Active` with no
    /// prompt of Brindle's out starts its own turn, `Inactive` ends it and
    /// sends a waiting prompt; while a prompt is out, both are that
    /// prompt's turn and change nothing.
    pub(super) fn activity(&mut self, activity: Activity) {
        if self.prompt_awaited() {
            return;
        }
        match (activity, self.s.transcript.agent_turn()) {
            (Activity::Active, AgentTurn::Idle) => self.agent_turn(AgentTurn::Running),
            (Activity::Inactive, AgentTurn::Running | AgentTurn::Stopping) => {
                self.agent_turn(AgentTurn::Idle);
                self.send_waiting();
            }
            (Activity::Active, AgentTurn::Running | AgentTurn::Stopping) | (Activity::Inactive, AgentTurn::Idle) => {}
        }
    }

    /// The agent's own turn ends with its process (an exit, a hang-up, a
    /// handling fault): idle, in the step that records the asks cancelled.
    pub(super) fn end_agent_turn(&mut self) {
        if self.s.transcript.agent_turn() != AgentTurn::Idle {
            self.agent_turn(AgentTurn::Idle);
        }
    }

    /// A prompt waiting in the slot is sent once no turn runs, with the
    /// agent ready and no clear waiting (decision 14): at the agent's own
    /// turn's end, or when the last request waiting on a person with no
    /// prompt out is answered, or a rewind's answer
    /// (`agents-air-session-management`, decision 4). So is one the agent's
    /// own turn was stopped for (`agents-prompt-ghost-text-send-now`,
    /// decision 4).
    pub(super) fn send_waiting(&mut self) {
        if self.holds_prompts() || self.s.pending_clear || self.readiness().is_err() {
            return;
        }
        // The press that let a message go doesn't stop it too (OpenSpec
        // change `agents-stop-own-turn`, decision 6).
        let press = if self.stopping() { self.s.process.own_stop } else { OwnStop::default() };
        if let Some((text, attachments)) = self.unsent() {
            self.emit(Event::Queue { slot: Slot::Empty });
            self.mark(Moment::QueueChanged);
            self.send_prompt(text, attachments);
            self.s.process.own_stop = press;
        }
    }
}

/// Why a waiting prompt is held when its turn ends as `ending` (decision
/// 10). A `cancelled` stop the user didn't ask for (Codex ends a turn so
/// after a rejected permission) is a stop reason, not the user's cancel.
/// How a prompt's answer with stop reason `stop` and AIR's `failure` ends
/// the turn (OpenSpec change `agents-air-extensions`, decision 7): an error
/// record fails it with its title, so a waiting prompt is held as after a
/// JSON-RPC error; a warning ends it by its stop reason; a record Brindle
/// couldn't read fails it, so nothing is sent after a failure unseen.
pub(super) fn answer_ending(stop: StopReason, failure: &AirRecord<FailureRecord>) -> Ending {
    match failure {
        AirRecord::Absent => Ending::Stop(stop),
        AirRecord::Read(record) => match record.severity {
            Severity::Error => Ending::Failed(failures::bounded(record.clone()).title),
            Severity::Warning => Ending::Stop(stop),
        },
        AirRecord::Unread { .. } => Ending::Failed(failures::UNREAD_FAILURE.to_owned()),
    }
}

fn hold_reason(ending: &Ending, cancelling: bool) -> HoldReason {
    match ending {
        // Reached only when the agent isn't ready.
        Ending::Stop(StopReason::EndTurn) => HoldReason::AgentStopped,
        Ending::Stop(StopReason::Cancelled) if cancelling => HoldReason::Cancelled,
        Ending::Stop(stop) => HoldReason::Stopped { stop: stop.clone() },
        Ending::Failed(_) | Ending::Error(_) | Ending::Refused(..) => HoldReason::Failed,
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::PermissionOutcome;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    // --- prompts --------------------------------------------------------

    /// A prompt whose line wouldn't fit its process's room waits in the
    /// slot, its turn not running and no id taken (OpenSpec change
    /// `agents-shared-process`, decision 12); a tick with room sends it.
    #[test]
    fn a_prompt_past_the_room_waits_in_the_slot_until_a_tick_with_room() {
        let mut agent = Agent::ready();
        let next = agent.s.rpc().next_id();
        agent.s.room = 64;
        let out = agent.prompt("a prompt longer than the room left for it");
        assert_eq!(out.reply, Some(Ok(())));
        assert!(out.stdin.is_empty(), "nothing is written");
        assert!(matches!(agent.slot(), Slot::Waiting { text, .. } if text == "a prompt longer than the room left for it"));
        assert_eq!(*agent.s.transcript().turn(), TurnState::Idle);
        assert_eq!(agent.s.rpc().next_id(), next, "no id is taken");
        let users = |agent: &Agent| {
            agent.s.transcript().entries().filter(|(_, entry)| matches!(entry, Entry::User { .. })).count()
        };
        assert_eq!(users(&agent), 0, "no user entry yet");
        // Still no room: it waits on.
        assert!(agent.step(Input::Tick).stdin.is_empty());
        agent.s.room = crate::acp::share::EMPTY_ROOM;
        let out = agent.step(Input::Tick);
        assert!(!out.stdin.is_empty());
        assert_eq!(agent.sent_methods().last(), Some(&"session/prompt"));
        assert_eq!(users(&agent), 1);
        assert_eq!(*agent.slot(), Slot::Empty);
        assert_eq!(*agent.s.transcript().turn(), TurnState::Working);
        assert_eq!(agent.prompt_id(), next);
    }

    #[test]
    fn a_prompt_when_idle_is_sent_as_a_turn() {
        let mut agent = Agent::ready();
        let out = agent.prompt("hi");
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["added user", "turn working"]);
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"session/prompt\",\"params\":{\"sessionId\":\"s1\",\"prompt\":[{\"type\":\"text\",\"text\":\"hi\"}]}}\n"
        );
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
    }

    #[test]
    fn a_turn_gives_the_user_message_the_agent_message_and_the_end_in_order() {
        let mut agent = Agent::ready();
        let id = agent.turn("hi");
        agent.feed(&said("hello"));
        let out = agent.end(id, "end_turn");
        assert_eq!(out.checkpoint, Some(Moment::TurnEnded));
        assert_eq!(
            agent.entries(),
            [
                Entry::user("hi"),
                Entry::agent("hello")
            ]
        );
        assert_eq!(*agent.turn_state(), ended(StopReason::EndTurn));
    }

    #[test]
    fn chunks_of_one_kind_merge_into_one_entry() {
        let mut agent = Agent::ready();
        agent.turn("hi");
        agent.feed(&said("Hel"));
        agent.feed(&said("lo"));
        let out = agent.feed(&said("!"));
        assert_eq!(shape(&out.events), ["appended"]);
        assert_eq!(
            agent.last_entry().1,
            Entry::agent("Hello!")
        );
    }

    #[test]
    fn a_prompt_during_a_turn_waits_in_the_slot() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.prompt("two");
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(*agent.slot(), waiting("two"));
        assert_eq!(out.checkpoint, Some(Moment::QueueChanged));
        assert!(out.stdin.is_empty());
    }

    #[test]
    fn a_third_prompt_is_refused_as_already_queued() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.prompt("two");
        let out = agent.prompt("three");
        assert_eq!(out.reply, Some(Err(Refused::AlreadyQueued)));
        assert!(out.events.is_empty() && out.stdin.is_empty());
        assert_eq!(*agent.slot(), waiting("two"));
    }

    #[test]
    fn a_prompt_over_256_kib_is_refused_naming_the_limit() {
        let mut agent = Agent::ready();
        let out = agent.prompt(&"x".repeat(300 * 1024));
        assert_eq!(out.reply, Some(Err(Refused::TooLong { len: 300 * 1024 })));
        assert!(
            Refused::TooLong { len: 300 * 1024 }
                .to_string()
                .contains("256 KiB")
        );
        assert!(out.events.is_empty());
        assert!(agent.prompt(&"x".repeat(MAX_PROMPT)).reply == Some(Ok(())));
    }

    #[test]
    fn a_prompt_error_fails_the_turn_with_the_agents_message() {
        let mut agent = Agent::ready();
        let id = agent.turn("hi");
        agent.feed(&error(id, -32603, "rate limited"));
        assert_eq!(
            *agent.turn_state(),
            TurnState::failed("rate limited")
        );
        assert_eq!(
            agent.prompt("again").reply,
            Some(Ok(())),
            "the agent is still ready"
        );
    }

    #[test]
    fn a_login_demanded_by_a_prompt_fails_the_turn_holds_the_waiting_prompt_then_needs_the_login() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        assert_eq!(id, 3, "the fixture answers id 3");
        agent.prompt("two");
        let out = agent.feed(&fixture_line("prompt-auth-required", 0));
        assert_eq!(
            shape(&out.events),
            ["queue held", "turn failed", "agent login required"]
        );
        assert_eq!(*agent.slot(), held("two", HoldReason::LoginRequired));
        assert_eq!(
            *agent.turn_state(),
            TurnState::failed("Authentication required")
        );
        assert_eq!(
            *agent.agent_state(),
            AgentState::LoginRequired {
                message: "Authentication required".into(),
                methods: Vec::new(),
            }
        );
        assert_eq!(
            agent
                .sent_methods()
                .iter()
                .filter(|m| **m == "session/prompt")
                .count(),
            1
        );
    }

    #[test]
    fn once_a_login_is_needed_prompts_and_resends_are_refused_and_unqueue_still_discards() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        agent.feed(&error(id, -32000, "session expired"));
        assert_eq!(
            agent.prompt("three").reply,
            Some(Err(Refused::LoginRequired))
        );
        assert_eq!(
            agent.cmd(Command::Resend).reply,
            Some(Err(Refused::LoginRequired))
        );
        assert_eq!(agent.cmd(Command::Unqueue).reply, Some(Ok(())));
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    #[test]
    fn a_session_whose_handling_failed_refuses_prompts() {
        let mut agent = Agent::ready();
        agent.step(Input::Fault {
            reason: "boom".into(),
        });
        let refused = agent.prompt("hi").reply;
        assert_eq!(
            refused,
            Some(Err(Refused::Failed {
                message: "ACP handling failed: boom".into()
            }))
        );
    }

    #[test]
    fn a_prompt_after_the_agent_exited_is_refused() {
        let mut agent = Agent::ready();
        agent.step(Input::Exited {
            code: Some(0),
            stderr: b"",
        });
        assert_eq!(agent.prompt("hi").reply, Some(Err(Refused::Exited)));
    }

    // --- the slot (decision 10's table, row by row) ---------------------

    #[test]
    fn a_waiting_prompt_is_sent_after_end_turn_as_the_next_turn() {
        let mut agent = Agent::ready();
        let first = agent.turn("one");
        agent.prompt("two");
        let out = agent.end(first, "end_turn");
        assert_eq!(
            shape(&out.events),
            ["turn ended", "queue empty", "added user", "turn working"]
        );
        assert_eq!(agent.prompt_id(), first + 1);
        assert_eq!(
            agent.last("session/prompt")["params"]["prompt"][0]["text"],
            "two"
        );
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
    }

    #[test]
    fn a_cancel_holds_a_waiting_prompt_before_session_cancel_is_sent() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.prompt("two");
        let out = agent.cmd(Command::Cancel);
        assert_eq!(shape(&out.events), ["queue held", "turn cancelling"]);
        assert_eq!(*agent.slot(), held("two", HoldReason::Cancelled));
        assert_eq!(agent.sent_methods().last(), Some(&"session/cancel"));
    }

    /// `agents-bounds-no-silent-loss` task 2.1, the scenarios "A prompt's
    /// answer too long" and "An answer that doesn't read".
    #[test]
    fn a_prompt_answer_too_long_fails_the_turn_saying_so_and_holds_a_waiting_prompt() {
        let mut agent = Agent::ready();
        agent.small_lines();
        let id = agent.turn("one");
        agent.prompt("two");
        let out = agent.feed(&long_answer(id));
        assert_eq!(shape(&out.events), ["queue held", "turn failed"]);
        assert_eq!(*agent.slot(), held("two", HoldReason::Failed));
        assert_eq!(
            *agent.turn_state(),
            TurnState::failed(format!("the agent's answer to the prompt {}", long_cause(id)))
        );
        assert!(agent.notices().is_empty(), "no drop notice: {:?}", agent.notices());
    }

    #[test]
    fn a_prompt_answered_with_both_result_and_error_fails_the_turn() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        let out = agent.feed(&bad_answer(id));
        assert_eq!(shape(&out.events), ["turn failed"]);
        assert_eq!(
            *agent.turn_state(),
            TurnState::failed("the agent's answer to the prompt isn't one Brindle can read")
        );
        assert!(agent.notices().is_empty(), "not a bad line: {:?}", agent.notices());
        assert!(agent.s.process.bad.is_none());
        // An id Brindle never sent only adds to the bad-line count
        // (`agents-bounds-no-silent-loss` task 2.4).
        let out = agent.feed(&bad_answer(999));
        assert!(out.events.is_empty());
        assert_eq!(agent.s.process.bad.map(|bad| bad.lines), Some(1));
    }

    #[test]
    fn a_failed_turn_holds_a_waiting_prompt() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        let out = agent.feed(&error(id, -32603, "rate limited"));
        assert_eq!(shape(&out.events), ["queue held", "turn failed"]);
        assert_eq!(*agent.slot(), held("two", HoldReason::Failed));
        assert_eq!(
            agent
                .sent_methods()
                .iter()
                .filter(|m| **m == "session/prompt")
                .count(),
            1
        );
    }

    /// `agents-quota-status`, decision 5: a prompt refused at a usage limit
    /// fails the turn with the agent's words and the limit it named; the
    /// next prompt waits, nothing retried.
    #[test]
    fn a_prompt_refused_at_a_limit_fails_the_turn_naming_the_limit() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        let refusal = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32003, "message": "Usage limit reached",
            "data": {"poolId": "plan", "meterId": "five_hour", "resetsAt": "2026-12-18T07:10:00.000Z"}}});
        let out = agent.feed(&refusal.to_string());
        assert_eq!(shape(&out.events), ["queue held", "turn failed"]);
        assert_eq!(
            *agent.turn_state(),
            TurnState::Failed {
                message: "Usage limit reached".into(),
                limit: Some(LimitHit {
                    pool: Some("plan".into()),
                    meter: Some("five_hour".into()),
                    resets_at: Some(1_797_577_800),
                }),
            }
        );
        assert_eq!(*agent.slot(), held("two", HoldReason::Failed));
        // Without data, the limit names nothing.
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.feed(&error(id, -32003, "Usage limit reached"));
        assert_eq!(
            *agent.turn_state(),
            TurnState::Failed { message: "Usage limit reached".into(), limit: Some(LimitHit::default()) }
        );
        assert!(out.turn_ended);
    }

    #[test]
    fn every_other_stop_reason_holds_a_waiting_prompt_with_that_reason() {
        for (name, stop) in [
            ("max_tokens", StopReason::MaxTokens),
            ("max_turn_requests", StopReason::MaxTurnRequests),
            ("refusal", StopReason::Refusal),
            (
                "paused_for_review",
                StopReason::Other {
                    name: "paused_for_review".into(),
                },
            ),
        ] {
            let mut agent = Agent::ready();
            let id = agent.turn("one");
            agent.prompt("two");
            let out = agent.end(id, name);
            assert_eq!(shape(&out.events), ["queue held", "turn ended"], "{name}");
            assert_eq!(
                *agent.slot(),
                held("two", HoldReason::Stopped { stop: stop.clone() })
            );
            assert_eq!(*agent.turn_state(), ended(stop));
        }
    }

    #[test]
    fn a_cancelled_stop_nobody_asked_for_holds_as_a_stop_reason_not_as_a_cancel() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        agent.end(id, "cancelled");
        assert_eq!(
            *agent.slot(),
            held(
                "two",
                HoldReason::Stopped {
                    stop: StopReason::Cancelled
                }
            )
        );
    }

    #[test]
    fn an_agent_exit_holds_a_waiting_prompt_before_the_exit() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.prompt("two");
        let out = agent.step(Input::Exited {
            code: Some(1),
            stderr: b"",
        });
        assert_eq!(
            shape(&out.events),
            ["queue held", "turn failed", "agent exited"]
        );
        assert_eq!(*agent.slot(), held("two", HoldReason::AgentStopped));
    }

    #[test]
    fn a_handling_fault_holds_a_waiting_prompt_before_the_failure() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.prompt("two");
        let out = agent.step(Input::Fault {
            reason: "boom".into(),
        });
        assert_eq!(
            shape(&out.events),
            ["queue held", "turn failed", "agent failed"]
        );
        assert_eq!(*agent.slot(), held("two", HoldReason::AgentStopped));
    }

    /// `agents-bounds-no-silent-loss` task 3.4 (decision 4): the agent may
    /// wait on something it asked in the lost bytes, so the failed turn is
    /// cancelled and what waits on a person answered as a Stop answers it.
    #[test]
    fn lost_output_cancels_the_turn_it_failed_and_answers_what_waits() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = agent.ask(json!(7), &ALLOW_REJECT);
        let out = agent.step(Input::OutputLost);
        let sent: Vec<Value> = String::from_utf8_lossy(&out.stdin)
            .lines()
            .map(|line| brindle_remote_protocol::serde_json::from_str(line).expect("a JSON line"))
            .collect();
        assert_eq!(
            sent,
            [
                json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": "s1"}}),
                json!({"jsonrpc": "2.0", "id": 7, "result": {"outcome": {"outcome": "cancelled"}}}),
            ]
        );
        assert!(matches!(
            agent.s.transcript.entry(entry),
            Some(Entry::Permission { outcome: Some(PermissionOutcome::Cancelled), .. })
        ));
        assert!(agent.s.rpc().waiting().is_empty());
        assert!(matches!(agent.turn_state(), TurnState::Failed { .. }));
        // With no prompt out, nothing is cancelled.
        let mut agent = Agent::ready();
        let out = agent.step(Input::OutputLost);
        assert!(out.stdin.is_empty());
    }

    #[test]
    fn lost_output_fails_the_turn_and_holds_a_waiting_prompt() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.prompt("two");
        let out = agent.step(Input::OutputLost);
        assert_eq!(
            shape(&out.events),
            ["added notice", "queue held", "turn failed"]
        );
        assert_eq!(*agent.slot(), held("two", HoldReason::OutputLost));
        assert_eq!(
            *agent.turn_state(),
            TurnState::failed("output was lost while the terminal server restarted")
        );
        assert!(
            agent.s.rpc().outgoing().is_empty(),
            "the prompt is forgotten"
        );
        let next = agent.feed(&said("tail of a lost line"));
        assert!(
            next.events.is_empty(),
            "the rest of the cut line is dropped"
        );
        assert_eq!(
            agent.turn("three"),
            4,
            "the next prompt works, its id never reused"
        );
    }

    #[test]
    fn unqueue_discards_a_waiting_prompt_which_is_then_never_sent() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        let out = agent.cmd(Command::Unqueue);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["queue empty"]);
        agent.end(id, "end_turn");
        assert_eq!(
            agent
                .sent_methods()
                .iter()
                .filter(|m| **m == "session/prompt")
                .count(),
            1
        );
    }

    #[test]
    fn unqueue_discards_a_held_prompt() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        agent.end(id, "max_tokens");
        assert_eq!(agent.cmd(Command::Unqueue).reply, Some(Ok(())));
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    #[test]
    fn resend_when_idle_sends_the_held_prompt_as_a_new_turn() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        agent.end(id, "refusal");
        let out = agent.cmd(Command::Resend);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(
            shape(&out.events),
            ["queue empty", "added user", "turn working"]
        );
        assert_eq!(
            agent.last("session/prompt")["params"]["prompt"][0]["text"],
            "two"
        );
    }

    #[test]
    fn resend_during_a_turn_queues_the_held_prompt_again() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        agent.end(id, "refusal");
        let third = agent.turn("three");
        let out = agent.cmd(Command::Resend);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(*agent.slot(), waiting("two"));
        agent.end(third, "end_turn");
        assert_eq!(
            agent.last("session/prompt")["params"]["prompt"][0]["text"],
            "two"
        );
    }

    #[test]
    fn resend_while_the_agent_isnt_ready_is_refused_and_keeps_it_held() {
        // A held prompt while starting comes only from a restored session.
        let mut agent = Agent::new();
        agent.spawned();
        agent
            .s
            .transcript
            .apply(&Event::Queue {
                slot: held("two", HoldReason::OutputLost),
            })
            .expect("a queue event");
        agent.client = agent.s.transcript.clone();
        let out = agent.cmd(Command::Resend);
        assert_eq!(out.reply, Some(Err(Refused::NotReady)));
        assert!(out.events.is_empty());
        assert_eq!(*agent.slot(), held("two", HoldReason::OutputLost));

        let mut broken = Agent::ready();
        let id = broken.turn("one");
        broken.prompt("two");
        broken.end(id, "max_tokens");
        broken.step(Input::Fault {
            reason: "boom".into(),
        });
        assert!(matches!(
            broken.cmd(Command::Resend).reply,
            Some(Err(Refused::Failed { .. }))
        ));
        assert!(matches!(broken.slot(), Slot::Held { .. }));
    }

    #[test]
    fn a_new_prompt_with_one_held_and_no_turn_is_sent_and_leaves_it_held() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        agent.end(id, "max_tokens");
        let out = agent.prompt("three");
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["added user", "turn working"]);
        assert_eq!(
            *agent.slot(),
            held(
                "two",
                HoldReason::Stopped {
                    stop: StopReason::MaxTokens
                }
            )
        );
    }

    #[test]
    fn a_new_prompt_with_one_waiting_or_held_during_a_turn_is_refused() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        assert_eq!(agent.prompt("x").reply, Some(Err(Refused::AlreadyQueued)));
        agent.end(id, "max_tokens");
        agent.turn("three");
        assert_eq!(agent.prompt("x").reply, Some(Err(Refused::AlreadyQueued)));
        assert!(matches!(agent.slot(), Slot::Held { .. }));
    }

    #[test]
    fn unqueue_or_resend_with_an_empty_slot_is_refused() {
        let mut agent = Agent::ready();
        assert_eq!(
            agent.cmd(Command::Unqueue).reply,
            Some(Err(Refused::NothingQueued))
        );
        assert_eq!(
            agent.cmd(Command::Resend).reply,
            Some(Err(Refused::NoneHeld))
        );
        assert_eq!(Refused::NothingQueued.to_string(), "nothing is queued");
        assert_eq!(Refused::NoneHeld.to_string(), "no prompt is held");
    }

    #[test]
    fn resend_of_a_waiting_prompt_is_refused() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.prompt("two");
        assert_eq!(
            agent.cmd(Command::Resend).reply,
            Some(Err(Refused::NoneHeld))
        );
        assert_eq!(*agent.slot(), waiting("two"));
    }

    // --- cancel ---------------------------------------------------------

    #[test]
    fn cancel_sends_session_cancel_then_cancels_each_waiting_permission() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = agent.ask(json!(0), &ALLOW_REJECT);
        let out = agent.cmd(Command::Cancel);
        assert_eq!(out.reply, None);
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"method\":\"session/cancel\",\"params\":{\"sessionId\":\"s1\"}}\n{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"outcome\":{\"outcome\":\"cancelled\"}}}\n"
        );
        assert_eq!(shape(&out.events), ["answered", "turn cancelling"]);
        assert!(matches!(
            agent.s.transcript.entry(entry),
            Some(Entry::Permission {
                outcome: Some(PermissionOutcome::Cancelled),
                ..
            })
        ));
    }

    #[test]
    fn a_cancelled_turn_ends_when_the_agent_answers_the_prompt() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.cmd(Command::Cancel);
        assert_eq!(*agent.turn_state(), TurnState::Cancelling);
        agent.end(id, "cancelled");
        assert_eq!(*agent.turn_state(), ended(StopReason::Cancelled));
    }

    /// Issue #346: the prompt is held at the stop, before the agent has
    /// answered it, so the person can send it again in between. The stopped
    /// turn's end doesn't undo that, however it ends, and the prompt goes
    /// once.
    #[test]
    fn a_held_prompt_sent_again_while_the_turn_is_stopping_goes_at_its_end() {
        for stop in ["cancelled", "end_turn", "max_tokens"] {
            let mut agent = Agent::ready();
            let id = agent.turn("one");
            agent.prompt("two");
            agent.cmd(Command::Cancel);
            assert_eq!(*agent.slot(), held("two", HoldReason::Cancelled));
            let out = agent.cmd(Command::Resend);
            assert_eq!(out.reply, Some(Ok(())));
            assert!(out.stdin.is_empty(), "nothing goes while the turn is stopping");
            let out = agent.end(id, stop);
            assert_eq!(shape(&out.events), ["turn ended", "queue empty", "added user", "turn working"], "{stop}");
            assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "two");
            assert_eq!(agent.sent_methods().iter().filter(|method| **method == "session/prompt").count(), 2);
        }
    }

    /// As above, with the turn stopped for a clear, which would leave a held
    /// prompt behind: it goes to the new conversation, as a waiting one does.
    #[test]
    fn a_held_prompt_sent_again_while_a_clear_stops_the_turn_waits_for_the_new_conversation() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.prompt("two");
        agent.cmd(Command::Cancel);
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        assert_eq!(agent.cmd(Command::Resend).reply, Some(Ok(())));
        assert_eq!(*agent.slot(), waiting("two"));
        let out = agent.end(id, "cancelled");
        assert!(!shape(&out.events).contains(&"queue held".to_owned()), "{:?}", out.events);
        assert_eq!(*agent.slot(), waiting("two"));
    }

    #[test]
    fn a_cancel_with_no_turn_running_produces_nothing() {
        // But for what the core's log says of it.
        let stop = Some(Stopped { of: StopOf::Nothing, did: StopDid::Already });
        let nothing = Output { stop, ..Output::default() };
        let mut agent = Agent::ready();
        assert_eq!(agent.cmd(Command::Cancel), nothing);
        let id = agent.turn("one");
        agent.end(id, "end_turn");
        assert_eq!(agent.cmd(Command::Cancel), nothing);
    }

    #[test]
    fn a_cancel_with_no_prompt_out_ends_the_turn_here() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.s.rpc.forget(Purpose::Prompt);
        let out = agent.cmd(Command::Cancel);
        assert_eq!(*agent.turn_state(), ended(StopReason::Cancelled));
        assert_eq!(out.checkpoint, Some(Moment::TurnEnded));
    }

    // --- the agent's own turn (`agents-form-elicitation`, decision 14) --

    /// Codex's thread status `status` in a session info update.
    fn status(status: Value) -> String {
        update(json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"threadStatus": status}}}))
    }

    /// `events`' shape but for the conversation, which keeps each status
    /// with the rest of the update as sent.
    fn moved(events: &[Event]) -> Vec<String> {
        shape(events).into_iter().filter(|kind| kind != "conversation").collect()
    }

    fn active() -> String {
        status(json!({"type": "active"}))
    }

    fn idle() -> String {
        status(json!({"type": "idle"}))
    }

    #[test]
    fn active_with_no_prompt_out_starts_the_agents_turn_and_idle_ends_it() {
        let mut agent = Agent::ready();
        let out = agent.feed(&active());
        assert_eq!(moved(&out.events), ["agent turn running"]);
        assert_eq!(out.checkpoint, Some(Moment::AgentTurn));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Running);
        assert!(moved(&agent.feed(&active()).events).is_empty(), "already running");
        let out = agent.feed(&idle());
        assert_eq!(moved(&out.events), ["agent turn idle"]);
        assert_eq!(out.checkpoint, Some(Moment::AgentTurn));
        assert!(moved(&agent.feed(&idle()).events).is_empty(), "already idle");
    }

    #[test]
    fn a_status_during_a_prompt_or_an_unreadable_one_changes_nothing() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        assert!(moved(&agent.feed(&active()).events).is_empty());
        assert!(moved(&agent.feed(&idle()).events).is_empty());
        agent.end(id, "end_turn");
        for unreadable in [json!({"type": 3}), json!("active"), json!(null)] {
            let out = agent.feed(&status(unreadable.clone()));
            assert!(!moved(&out.events).iter().any(|kind| kind.starts_with("agent turn")), "{unreadable}");
        }
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
    }

    #[test]
    fn a_prompt_during_the_agents_turn_waits_and_is_sent_at_its_end() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        let out = agent.prompt("two");
        assert_eq!(out.reply, Some(Ok(())));
        assert!(out.stdin.is_empty());
        assert_eq!(*agent.slot(), waiting("two"));
        let out = agent.feed(&idle());
        assert_eq!(moved(&out.events), ["agent turn idle", "queue empty", "added user", "turn working"]);
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], json!("two"));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
    }

    #[test]
    fn a_retry_is_refused_while_the_agents_turn_runs() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.end(id, "end_turn");
        let (user, _) = agent
            .s
            .transcript
            .entries()
            .find(|(_, entry)| matches!(entry, Entry::User { .. }))
            .expect("a user entry");
        agent.feed(&active());
        assert_eq!(agent.cmd(Command::Retry { entry: user }).reply, Some(Err(Refused::TurnRunning)));
    }

    #[test]
    fn a_stop_during_the_agents_turn_cancels_with_no_prompt_and_waits_for_idle() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        let permission = agent.ask(json!("p"), &ALLOW_REJECT);
        agent.cmd(Command::Answer {
            entry: permission,
            option: Some("allow-once".into()),
        });
        agent.end(id, "end_turn");
        agent.feed(&active());
        agent.ask(json!("p2"), &ALLOW_REJECT);
        agent.prompt("waiting");
        let sent = agent.sent.len();
        let out = agent.cmd(Command::Cancel);
        assert_eq!(
            moved(&out.events),
            ["queue held", "answered", "agent turn stopping", "turn ended"]
        );
        assert_eq!(*agent.slot(), held("waiting", HoldReason::Cancelled));
        let lines = agent.sent_since(sent);
        assert_eq!(lines[0]["method"], json!("session/cancel"));
        assert_eq!(lines[1]["id"], json!("p2"));
        assert_eq!(lines[1]["result"]["outcome"]["outcome"], json!("cancelled"));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
        // Idle ends it; the held prompt stays held.
        let out = agent.feed(&idle());
        assert_eq!(moved(&out.events), ["agent turn idle"]);
        assert_eq!(*agent.slot(), held("waiting", HoldReason::Cancelled));
    }

    /// OpenSpec change `agents-stop-own-turn`: an agent that never says it
    /// is idle after a stop doesn't hold the conversation for ever.
    #[test]
    fn a_second_stop_ends_the_agents_turn_without_its_word() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        agent.cmd(Command::Cancel);
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
        // Sent while it stops: waits, and the second stop holds it.
        agent.prompt("next");
        assert_eq!(*agent.slot(), waiting("next"));
        let sent = agent.sent.len();
        agent.now += STOP_AGAIN_AFTER;
        let out = agent.cmd(Command::Cancel);
        assert_eq!(moved(&out.events), ["queue held", "agent turn idle"]);
        assert_eq!(out.checkpoint, Some(Moment::AgentTurn));
        let lines = agent.sent_since(sent);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0]["method"], json!("session/cancel"), "asked once more");
        assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled));
        // The person's send again goes at once.
        assert_eq!(agent.cmd(Command::Resend).reply, Some(Ok(())));
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], json!("next"));
        assert_eq!(*agent.turn_state(), TurnState::Working);
        // The agent's late word is the prompt's turn's.
        assert!(moved(&agent.feed(&idle()).events).is_empty());
    }

    /// The second stop answers what the agent asked while it stopped, and a
    /// late idle, or a new turn of the agent's own, counts as ever.
    #[test]
    fn a_second_stop_answers_a_late_form_and_the_agents_next_turn_runs() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        agent.cmd(Command::Cancel);
        agent.feed(
            &json!({"jsonrpc": "2.0", "id": "q", "method": "elicitation/create",
                    "params": {"sessionId": "s1", "mode": "form", "message": "Pick",
                               "requestedSchema": {"type": "object", "properties": {"b": {"type": "boolean"}}}}})
            .to_string(),
        );
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
        let sent = agent.sent.len();
        // One stop ends both the wait and the turn.
        agent.now += STOP_AGAIN_AFTER;
        let out = agent.cmd(Command::Cancel);
        assert_eq!(moved(&out.events), ["replied", "agent turn idle", "turn ended"]);
        assert_eq!(out.stop, Some(Stopped { of: StopOf::Own, did: StopDid::AskedAgain }));
        let lines = agent.sent_since(sent);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0]["method"], json!("session/cancel"));
        assert_eq!(lines[1]["result"]["action"], json!("cancel"));
        assert!(moved(&agent.feed(&idle()).events).is_empty(), "idle already");
        assert_eq!(moved(&agent.feed(&active()).events), ["agent turn running"]);
    }

    /// `presses` stops `every` apart, the first at once.
    fn stops(agent: &mut Agent, presses: u32, every: Duration) {
        for press in 0..presses {
            if press > 0 {
                agent.now += every;
            }
            agent.cmd(Command::Cancel);
        }
    }

    /// Decision 6: a double click, and an old client's key repeats within
    /// the first second, are one stop.
    #[test]
    fn stops_that_follow_at_once_are_the_same_press() {
        for (presses, every) in [(2, Duration::ZERO), (2, Duration::from_millis(200)), (30, Duration::from_millis(33))] {
            let mut agent = Agent::ready();
            agent.feed(&active());
            agent.prompt("next");
            let sent = agent.sent.len();
            stops(&mut agent, presses, every);
            assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping, "{presses} every {every:?}");
            assert_eq!(agent.sent_since(sent).len(), 1, "one session/cancel");
            let out = agent.cmd(Command::Cancel);
            assert_eq!(out, Output { stop: Some(Stopped { of: StopOf::Own, did: StopDid::TooSoon }), ..Output::default() });
            // The second counts from the turn's stop, however many came.
            agent.now += STOP_AGAIN_AFTER;
            agent.cmd(Command::Cancel);
            assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
            assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled));
        }
    }

    /// `Send now`, then a double stop: at once, or after the second that
    /// lets its first end the turn. The message goes, and stays.
    #[test]
    fn a_double_stop_after_send_now_doesnt_cancel_the_message() {
        for (waited, sent_by_the_stop) in [(Duration::ZERO, false), (STOP_AGAIN_AFTER, true)] {
            let mut agent = Agent::ready();
            agent.feed(&active());
            agent.prompt("mine");
            assert_eq!(agent.cmd(Command::SendNow).reply, Some(Ok(())));
            agent.now += waited;
            stops(&mut agent, 2, Duration::from_millis(150));
            assert_eq!(*agent.slot() == Slot::Empty, sent_by_the_stop);
            // Without the stop, the agent's word sends it; a last click of
            // the same press may still follow.
            agent.feed(&idle());
            agent.cmd(Command::Cancel);
            assert_eq!(*agent.turn_state(), TurnState::Working, "{waited:?}");
            assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], json!("mine"));
            assert_eq!(*agent.slot(), Slot::Empty);
            // A deliberate one later stops it, as any prompt's turn.
            agent.now += STOP_AGAIN_AFTER;
            agent.cmd(Command::Cancel);
            assert_eq!(*agent.turn_state(), TurnState::Cancelling);
        }
    }

    /// Only the message the turn was stopped for is spared: a prompt sent
    /// by hand, and another turn of the agent's own, stop at once.
    #[test]
    fn a_stop_soon_after_another_reaches_a_new_turn() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        agent.cmd(Command::Cancel);
        agent.feed(&idle());
        agent.prompt("next");
        agent.cmd(Command::Cancel);
        assert_eq!(*agent.turn_state(), TurnState::Cancelling);

        let mut agent = Agent::ready();
        agent.feed(&active());
        agent.cmd(Command::Cancel);
        agent.feed(&idle());
        agent.feed(&active());
        agent.cmd(Command::Cancel);
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
    }

    /// The moment of the stop isn't kept: a turn restored while stopping
    /// was stopped long enough ago, so the next stop ends it.
    #[test]
    fn a_stop_of_a_turn_restored_while_stopping_ends_it() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        agent.cmd(Command::Cancel);
        agent.s = agent.round_trip();
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
        agent.cmd(Command::Cancel);
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
    }

    /// A question that outlived its turn, with nothing running: the log
    /// calls it no prompt's turn.
    #[test]
    fn a_stop_of_a_request_with_no_turn_is_told_apart() {
        let mut agent = Agent::ready();
        agent.ask(json!("p"), &ALLOW_REJECT);
        let out = agent.cmd(Command::Cancel);
        assert_eq!(out.stop, Some(Stopped { of: StopOf::Request, did: StopDid::Asked }));
    }

    /// A message the turn is being stopped for goes at the second stop, as
    /// at any end of that turn; `Send now` alone doesn't end it.
    #[test]
    fn a_second_stop_sends_the_message_the_agents_turn_is_stopped_for() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        agent.cmd(Command::Cancel);
        agent.prompt("next");
        let sent = agent.sent.len();
        assert_eq!(agent.cmd(Command::SendNow).reply, Some(Ok(())));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
        assert_eq!(agent.sent.len(), sent, "stopping already");
        agent.now += STOP_AGAIN_AFTER;
        agent.cmd(Command::Cancel);
        let lines = agent.sent_since(sent);
        assert_eq!(lines[0]["method"], json!("session/cancel"));
        assert_eq!(lines[1]["method"], json!("session/prompt"));
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    #[test]
    fn a_stop_of_the_agents_turn_alone_answers_a_waiting_form_cancel() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        agent.feed(
            &json!({"jsonrpc": "2.0", "id": "q", "method": "elicitation/create",
                    "params": {"sessionId": "s1", "mode": "form", "message": "Pick",
                               "requestedSchema": {"type": "object", "properties": {"b": {"type": "boolean"}}}}})
            .to_string(),
        );
        let sent = agent.sent.len();
        let out = agent.cmd(Command::Cancel);
        assert_eq!(out.stop, Some(Stopped { of: StopOf::Own, did: StopDid::Asked }), "no prompt's turn");
        assert_eq!(moved(&out.events), ["replied", "agent turn stopping", "turn ended"]);
        let lines = agent.sent_since(sent);
        assert_eq!(lines[0]["method"], json!("session/cancel"));
        assert_eq!(lines[1]["result"]["action"], json!("cancel"));
    }

    #[test]
    fn a_prompt_waiting_behind_a_form_with_no_prompt_out_is_sent_when_it_is_answered() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        let entry = agent.ask(json!("p"), &ALLOW_REJECT);
        agent.feed(&idle());
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
        agent.prompt("after");
        assert_eq!(*agent.slot(), waiting("after"), "a request still waits");
        let out = agent.cmd(Command::Answer {
            entry,
            option: Some("allow-once".into()),
        });
        assert_eq!(moved(&out.events), ["answered", "turn idle", "queue empty", "added user", "turn working"]);
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], json!("after"));
    }

    #[test]
    fn an_exit_a_fault_and_a_hang_up_end_the_agents_turn() {
        let mut agent = Agent::ready();
        agent.feed(&active());
        let out = agent.exit();
        assert!(moved(&out.events).contains(&"agent turn idle".to_owned()), "{:?}", moved(&out.events));
        let mut agent = Agent::ready();
        agent.feed(&active());
        let out = agent.step(Input::Fault {
            reason: "panicked".into(),
        });
        assert!(moved(&out.events).contains(&"agent turn idle".to_owned()), "{:?}", moved(&out.events));
        let mut agent = Agent::ready_with_methods();
        let id = agent.turn("one");
        agent.feed(&error(id, AUTH_REQUIRED, "expired"));
        agent.feed(&active());
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Running);
        let out = agent.step(Input::Restart);
        assert!(out.release.is_some());
        assert!(moved(&out.events).contains(&"agent turn idle".to_owned()), "{:?}", moved(&out.events));
    }
}
