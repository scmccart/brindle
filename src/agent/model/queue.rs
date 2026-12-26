//! The queue row: the slot's waiting or held prompt, why it is held, and
//! what remove and send-again do.

use gpui::SharedString;

use crate::agent::transcript::{AgentState, AgentTurn, HoldReason, SendingHow, Slot, StopReason, TurnState};

use super::{ChatModel, Sent, SessionHandle};
use super::phase::{AgentPhase, HOLDER_LOST, Link, SessionLife};

/// Whether a value may be resent from the queue row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resend {
    Available,
    /// Disabled, with the tooltip saying why.
    Unavailable(SharedString),
}

/// The row above the prompt input: the queue slot as the zone shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueRow {
    None,
    /// Queued: sent when the running turn ends normally. `attachments` is
    /// how many it has (OpenSpec change `agents-prompt-context`).
    Waiting { text: SharedString, attachments: usize },
    /// On its way to the agent, which hasn't said whether it took it
    /// (OpenSpec change `agents-prompt-ghost-text-send-now`): given to the
    /// running turn, or sent once the stopped turn ends. `removal` says
    /// whether the row can be taken away.
    Sending { text: SharedString, attachments: usize, how: SendingHow, removal: Removal },
    /// Not sent, with why in words, and whether send-again works.
    Held { text: SharedString, attachments: usize, reason: HoldReason, why: SharedString, resend: Resend },
}

/// Whether the row of a message on its way to the agent has a button that
/// takes it away, and what it is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// None: the message is with the running turn's agent, and the core
    /// refuses to take it back.
    No,
    /// `Remove queued prompt`: the stopped turn's end sends it, so taking it
    /// away keeps it back.
    Remove,
    /// `Discard`: the agent hasn't answered, no turn runs any more, and the
    /// person may give the message up (the agent may have received it).
    Discard,
}

/// What `Send now` will do, which its tooltip says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendNowHow {
    /// The agent takes the message into the turn it runs.
    Steer,
    /// The turn is stopped, then the message is sent as the next turn.
    Stop,
}

impl SendNowHow {
    /// The button's tooltip.
    pub fn tooltip(self) -> &'static str {
        match self {
            SendNowHow::Steer => "Give it to the agent now",
            SendNowHow::Stop => "Stop the turn, then send",
        }
    }
}

/// What the queue row's `Send now` offers, `None` when it doesn't show: a
/// prompt `slot` waits while something runs (Brindle's `turn`, or the
/// agent's own, `agent_turn`) in a ready agent (`ready`), the session can be
/// sent to (`can_send`: connected, open and running) and its server takes
/// the request (`offered`). With the agent advertising `steering` and no
/// stop under way, the message joins the turn; otherwise the turn is
/// stopped first. Nothing running: nothing to send now, the prompt goes on
/// its own.
pub fn send_now_offer(
    slot: &Slot,
    turn: &TurnState,
    agent_turn: &AgentTurn,
    steering: bool,
    ready: bool,
    can_send: bool,
    offered: bool,
) -> Option<SendNowHow> {
    let waiting = match slot {
        Slot::Waiting { .. } => true,
        Slot::Empty | Slot::Sending { .. } | Slot::Held { .. } => false,
    };
    if !(waiting && ready && can_send && offered) {
        return None;
    }
    let stopping = match turn {
        TurnState::Cancelling => true,
        TurnState::Working | TurnState::Blocked | TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. } => false,
    };
    let working = match turn {
        TurnState::Working | TurnState::Blocked => true,
        TurnState::Cancelling | TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. } => false,
    };
    let agents = match agent_turn {
        AgentTurn::Running => true,
        AgentTurn::Idle | AgentTurn::Stopping => false,
    };
    let agent_stopping = match agent_turn {
        AgentTurn::Stopping => true,
        AgentTurn::Idle | AgentTurn::Running => false,
    };
    match (working || agents, stopping || agent_stopping) {
        (true, false) if steering => Some(SendNowHow::Steer),
        (true, false) => Some(SendNowHow::Stop),
        (_, true) => Some(SendNowHow::Stop),
        (false, false) => None,
    }
}

/// Whether a turn runs: Brindle's, or the agent's own, a stopping one too.
pub fn turn_runs(turn: &TurnState, agent_turn: &AgentTurn) -> bool {
    let ours = match turn {
        TurnState::Working | TurnState::Blocked | TurnState::Cancelling => true,
        TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. } => false,
    };
    let theirs = match agent_turn {
        AgentTurn::Running | AgentTurn::Stopping => true,
        AgentTurn::Idle => false,
    };
    ours || theirs
}

/// The core's refusal of `AGENT_SEND_NOW` as the notice line says it.
pub fn send_now_refused(why: &str) -> String {
    format!("the message wasn't sent now: {}", without_session(why))
}

/// The queue row's words for a prompt's `count` attachments, when it has
/// any: `1 attachment`, `2 attachments`.
pub fn attachment_count(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 attachment".into()),
        n => Some(format!("{n} attachments")),
    }
}

/// The name a stop reason has in the dump and the hold's words.
pub fn stop_word(stop: &StopReason) -> &str {
    match stop {
        StopReason::EndTurn => "end_turn",
        StopReason::MaxTokens => "max_tokens",
        StopReason::MaxTurnRequests => "max_turn_requests",
        StopReason::Refusal => "refusal",
        StopReason::Cancelled => "cancelled",
        StopReason::Other { name } => name,
    }
}

/// Why a prompt is held, in words: after "not sent · ", but for one the
/// agent may have, whose row reads these words alone.
pub fn hold_words(reason: &HoldReason) -> String {
    match reason {
        HoldReason::Cancelled => "you stopped the turn".into(),
        HoldReason::Failed => "the turn failed".into(),
        HoldReason::Stopped { stop } => format!("the turn ended: {}", stop_word(stop)),
        HoldReason::LoginRequired => "the agent needs a login".into(),
        HoldReason::AgentStopped => "the agent stopped".into(),
        HoldReason::OutputLost => "output was lost while the terminal server restarted".into(),
        HoldReason::Unconfirmed => "the agent may have received it".into(),
    }
}

/// The dump's word for a hold reason.
pub(super) fn hold_word(reason: &HoldReason) -> String {
    match reason {
        HoldReason::Cancelled => "cancelled".into(),
        HoldReason::Failed => "failed".into(),
        HoldReason::Stopped { stop } => format!("stopped:{}", stop_word(stop)),
        HoldReason::LoginRequired => "login-required".into(),
        HoldReason::AgentStopped => "agent-stopped".into(),
        HoldReason::OutputLost => "output-lost".into(),
        HoldReason::Unconfirmed => "unconfirmed".into(),
    }
}

pub(super) const EXITED: &str = "the agent has exited";

pub(super) const NEEDS_LOGIN: &str = "the agent needs a login";

pub(super) const LOGGING_IN: &str = "the agent is logging in";

/// A choosing agent's reason line (`agents-session-list` decision 6).
pub(super) const CHOOSING: &str = "choose a conversation, or start a new one";

/// A core refusal's words without the `session N: ` it starts with, for a
/// list's failure, which the palette shows in place of rows.
pub(super) fn without_session(why: &str) -> &str {
    why.strip_prefix("session ")
        .and_then(|rest| rest.split_once(": "))
        .filter(|(id, _)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .map_or(why, |(_, words)| words)
}

/// Whether a held prompt can be sent again, for the phase and the
/// session's life: only to a ready agent whose session is open.
fn resend_of(phase: &AgentPhase, life: SessionLife) -> Resend {
    let why = match life {
        SessionLife::Ended => EXITED,
        SessionLife::Open => match phase {
            AgentPhase::Live(AgentState::Ready { .. }) => return Resend::Available,
            AgentPhase::Live(AgentState::Starting { .. }) => "the agent is starting",
            AgentPhase::Live(AgentState::Choosing { .. }) => CHOOSING,
            AgentPhase::Live(AgentState::LoggingIn { .. }) => LOGGING_IN,
            AgentPhase::Live(AgentState::LoginRequired { .. }) => NEEDS_LOGIN,
            AgentPhase::Live(AgentState::Failed { .. }) => "the agent failed",
            AgentPhase::Live(AgentState::Exited { .. }) => EXITED,
            AgentPhase::Live(AgentState::Lost { .. }) => HOLDER_LOST,
            AgentPhase::Connecting | AgentPhase::NotStarted(_) => "the agent isn't ready",
            AgentPhase::Lost { .. } => "the agent session was lost",
            AgentPhase::Broken { .. } => "Brindle can't show this agent session any more",
        },
    };
    Resend::Unavailable(why.into())
}

/// The queue row for `slot` in `phase` with the session's `life`, while a
/// turn runs or not (`running`, [`turn_runs`]).
pub fn queue_row(slot: &Slot, phase: &AgentPhase, life: SessionLife, running: bool) -> QueueRow {
    match slot {
        Slot::Empty => QueueRow::None,
        Slot::Waiting { text, attachments } => {
            QueueRow::Waiting { text: text.clone().into(), attachments: attachments.len() }
        }
        // A message the stopped turn's end sends can be taken back at any
        // time. One given to the running turn can't be, while it runs; once
        // none does, or the session is gone, it can be discarded.
        Slot::Sending { text, attachments, how } => {
            let gone = life == SessionLife::Ended || matches!(phase, AgentPhase::Lost { .. });
            let removal = match how {
                SendingHow::Stopping => Removal::Remove,
                SendingHow::Steering if running && !gone => Removal::No,
                SendingHow::Steering => Removal::Discard,
            };
            QueueRow::Sending { text: text.clone().into(), attachments: attachments.len(), how: *how, removal }
        }
        Slot::Held { text, reason, attachments } => QueueRow::Held {
            text: text.clone().into(),
            attachments: attachments.len(),
            reason: reason.clone(),
            why: hold_words(reason).into(),
            resend: resend_of(phase, life),
        },
    }
}

impl ChatModel {
    /// The queue row now: the slot's, or, while the slot is empty, the
    /// launch's `-p` prompt the client holds, as waiting (OpenSpec change
    /// `agents-fast-start`, decision 6).
    pub(super) fn queue_now(&self) -> QueueRow {
        let session = &self.session;
        match (session.slot(), self.early.launch_text()) {
            (Slot::Empty, Some(text)) => QueueRow::Waiting { text: text.to_string().into(), attachments: 0 },
            (Slot::Empty | Slot::Waiting { .. } | Slot::Held { .. } | Slot::Sending { .. }, _) => {
                let running = turn_runs(session.turn(), &session.agent_turn());
                let mut row = queue_row(session.slot(), session.phase(), session.life(), running);
                // A prompt held by a turn refused at a limit says which
                // (OpenSpec change `agents-quota-status`, decision 5); no
                // clock here, so without the time to the reset.
                if let QueueRow::Held { reason: HoldReason::Failed, why, .. } = &mut row
                    && let Some(words) = self.limit_failure(None)
                {
                    *why = words.into();
                }
                row
            }
        }
    }

    /// Whether the session's core takes `AGENT_SEND_NOW` (its `WELCOME`'s
    /// `send_now`): true when it changed, so the zone draws again.
    pub fn set_send_now_offered(&mut self, offered: bool) -> bool {
        let changed = self.send_now_offered != offered;
        self.send_now_offered = offered;
        changed
    }

    /// What the queue row's `Send now` offers now ([`send_now_offer`]), none
    /// while the request is out: a second press does nothing, and the
    /// button goes at the first.
    pub fn send_now_offer(&self) -> Option<SendNowHow> {
        let session = &self.session;
        let (ready, steering) = match session.phase() {
            AgentPhase::Live(AgentState::Ready { steering, .. }) => (true, *steering),
            AgentPhase::Live(
                AgentState::Starting { .. }
                | AgentState::Choosing { .. }
                | AgentState::LoginRequired { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::Failed { .. }
                | AgentState::Exited { .. }
                | AgentState::Lost { .. },
            )
            | AgentPhase::Connecting
            | AgentPhase::NotStarted(_)
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. } => (false, false),
        };
        let asked = self.ledger.holds(|sent| matches!(sent, Sent::SendNow));
        send_now_offer(
            session.slot(),
            session.turn(),
            &session.agent_turn(),
            steering,
            ready,
            self.can_send(),
            self.send_now_offered,
        )
        .filter(|_| !asked)
    }

    /// The queue row as drawn at `now`: a prompt held by a turn refused at
    /// a usage limit says the time to the limit's reset too (spec "A turn
    /// refused at a limit says so"), which [`Self::queue`], kept without a
    /// clock, can't. The view passes the `now` its limit sections redraw
    /// with (`fcis R2`).
    pub fn queue_at(&self, now: super::EpochSeconds) -> QueueRow {
        let mut row = self.queue().clone();
        if let QueueRow::Held { reason: HoldReason::Failed, why, .. } = &mut row
            && let Some(words) = self.limit_failure(Some(now))
        {
            *why = words.into();
        }
        row
    }

    /// The words of the turn's failure when the agent refused it at a usage
    /// limit (`agents-quota-status`, decision 5): the window it names, from
    /// the conversation's quota, and with `now` the time to its reset.
    pub fn limit_failure(&self, now: Option<super::EpochSeconds>) -> Option<String> {
        let TurnState::Failed { limit: Some(limit), .. } = self.session.turn() else {
            return None;
        };
        let quota = self.session.conversation().and_then(|conversation| conversation.details.quota.as_ref());
        Some(super::quota::limit_reached_words(limit, quota, now))
    }
}

/// What `Send now` does for a press (`agent_send_now`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendNow {
    /// Send `AGENT_SEND_NOW`; the row changes when the server's `Queue` comes.
    Send,
    /// Nothing to do, silently: the prompt goes on its own, or the press was
    /// already made.
    Nothing,
    /// Not done, for this reason, which goes to the window's notice line.
    Refused(String),
}

/// `agent_send_now` with nothing queued.
pub const NOTHING_QUEUED: &str = "nothing is queued";
/// `agent_send_now` while the agent isn't ready to take a message.
pub const NOT_READY: &str = "the agent isn't ready; the queued message is sent once it is";
/// `agent_send_now` on a server without the request (`railway R6`).
pub const NO_SERVER_SEND_NOW: &str = "this server can't send a queued message during a turn";
/// `agent_send_now` on a held message, which waits for the person's choice.
pub const NOT_WAITING: &str = "the queued message wasn't sent; send it again or discard it";

/// What the queue row's remove (or discard) does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unqueue {
    /// Send `AGENT_UNQUEUE`; the row goes when the server's `Queue` comes.
    Send,
    /// The session has ended or was lost: the row was cleared here, and
    /// nothing is sent.
    Cleared,
    /// Nothing to remove, or nothing can be sent now.
    Nothing,
}

impl ChatModel {
    /// Whether anything can be sent to the session now.
    pub(super) fn can_send(&self) -> bool {
        let session = &self.session;
        let live = match session.phase() {
            AgentPhase::Live(_) => true,
            AgentPhase::Connecting | AgentPhase::NotStarted(_) | AgentPhase::Lost { .. } | AgentPhase::Broken { .. } => false,
        };
        live && session.life() == SessionLife::Open
            && session.link() == Link::Up
            && session.handle() == SessionHandle::Running
    }

    /// The queue row's remove, or a held prompt's discard
    /// (`agent_unqueue`). After the session ended or was lost the row is
    /// only cleared here.
    pub fn unqueue(&mut self) -> Unqueue {
        match self.session.slot() {
            Slot::Empty => return Unqueue::Nothing,
            Slot::Waiting { .. } | Slot::Held { .. } | Slot::Sending { .. } => {}
        }
        let gone = self.session.life() == SessionLife::Ended || matches!(self.session.phase(), AgentPhase::Lost { .. });
        // A message given to the running turn stays with the agent: the core
        // refuses to take it back, so nothing is asked.
        if let QueueRow::Sending { removal: Removal::No, .. } = self.queue {
            return Unqueue::Nothing;
        }
        if gone {
            self.session.set_slot(Slot::Empty);
            self.queue = QueueRow::None;
            Unqueue::Cleared
        } else if self.can_send() {
            Unqueue::Send
        } else {
            Unqueue::Nothing
        }
    }

    /// Whether a message given to the running turn waits for the agent's
    /// answer: the core refuses a second prompt and a clear until it comes.
    pub(super) fn with_agent(&self) -> bool {
        matches!(self.session.slot(), Slot::Sending { how: SendingHow::Steering, .. })
    }

    /// The queue row's `Send now` or `agent_send_now`: whether to ask the
    /// core, and what to tell the person when not. A press while the
    /// request is out, or on a message already on its way, does nothing.
    pub fn send_now(&self) -> SendNow {
        if self.send_now_offer().is_some() {
            return SendNow::Send;
        }
        let asked = self.ledger.holds(|sent| matches!(sent, Sent::SendNow));
        match self.session.slot() {
            // The launch's `-p` prompt shows as queued while the zone holds
            // it ([`Self::queue_now`]).
            Slot::Empty if self.early.launch_text().is_some() => SendNow::Refused(NOT_READY.into()),
            Slot::Empty => SendNow::Refused(NOTHING_QUEUED.into()),
            Slot::Sending { .. } => SendNow::Nothing,
            Slot::Held { .. } => SendNow::Refused(NOT_WAITING.into()),
            Slot::Waiting { .. } if asked => SendNow::Nothing,
            Slot::Waiting { .. } if !self.can_send() => SendNow::Refused(super::LINK_DOWN.into()),
            Slot::Waiting { .. } => match self.session.phase() {
                AgentPhase::Live(AgentState::Ready { .. }) if !self.send_now_offered => {
                    SendNow::Refused(NO_SERVER_SEND_NOW.into())
                }
                AgentPhase::Live(AgentState::Ready { .. }) => SendNow::Nothing,
                AgentPhase::Live(_)
                | AgentPhase::Connecting
                | AgentPhase::NotStarted(_)
                | AgentPhase::Lost { .. }
                | AgentPhase::Broken { .. } => SendNow::Refused(NOT_READY.into()),
            },
        }
    }

    /// Whether the held prompt can be sent again now (`agent_resend`).
    pub fn resend(&self) -> bool {
        matches!(&self.queue, QueueRow::Held { resend: Resend::Available, .. }) && self.can_send()
    }

    /// Whether a stop (escape, the stop button, `agent_cancel`) has a turn
    /// to stop: Brindle's, or the agent's own (OpenSpec change
    /// `agents-form-elicitation`, decision 14), also while it is stopping,
    /// since a second stop ends one the agent never ends (OpenSpec change
    /// `agents-stop-own-turn`). A change of Remote Control counts as one,
    /// though it is no turn and shows no stop button (OpenSpec change
    /// `agents-remote-control`, decision 4).
    pub fn cancel(&self) -> bool {
        let turn = match self.session.turn() {
            TurnState::Working | TurnState::Blocked => true,
            TurnState::Idle | TurnState::Cancelling | TurnState::Ended { .. } | TurnState::Failed { .. } => false,
        };
        let agent_turn = match self.session.agent_turn() {
            AgentTurn::Running | AgentTurn::Stopping => true,
            AgentTurn::Idle => false,
        };
        (turn || agent_turn || self.remote_changing()) && self.can_send()
    }

    /// `copy_queued_prompt`: the slot's text, whatever it waits for.
    pub fn queued_text(&self) -> Option<&str> {
        match self.session.slot() {
            Slot::Empty => None,
            Slot::Waiting { text, .. } | Slot::Held { text, .. } | Slot::Sending { text, .. } => Some(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::super::*;
    use super::*;
    use crate::agent::commands::ZoneRun;
    use crate::agent::transcript::Event;
    use super::super::prompt::{ALREADY_QUEUED, Why};

    /// `agents-quota-status`, decision 5: a prompt held by a turn the agent
    /// refused at a usage limit says so, naming the window when the
    /// conversation's quota has it; any other failure keeps its words.
    #[test]
    fn a_prompt_held_by_a_refusal_at_a_limit_says_so() {
        let mut zone = Zone::ready();
        zone.feed(&[queue(held(HoldReason::Failed)), turn(TurnState::failed("boom"))]);
        let QueueRow::Held { why, .. } = zone.model.queue() else { panic!("{:?}", zone.model.queue()) };
        assert_eq!(why.as_ref(), "the turn failed");
        let limit = crate::agent::transcript::LimitHit { pool: Some("plan".into()), meter: Some("five_hour".into()), resets_at: None };
        zone.feed(&[turn(TurnState::Failed { message: "Usage limit reached".into(), limit: Some(limit.clone()) })]);
        let QueueRow::Held { why, .. } = zone.model.queue() else { panic!("{:?}", zone.model.queue()) };
        assert_eq!(why.as_ref(), "Usage limit reached", "no quota names the window");
        // Drawn at a time, it says the time to the reset (review S1).
        const NOW: u64 = 1_797_570_000;
        let limit = crate::agent::transcript::LimitHit { resets_at: Some(NOW + 2 * 3_600 + 600), ..limit };
        zone.feed(&[turn(TurnState::Failed { message: "Usage limit reached".into(), limit: Some(limit) })]);
        let QueueRow::Held { why, .. } = zone.model.queue_at(super::super::EpochSeconds(NOW)) else { panic!("held") };
        assert_eq!(why.as_ref(), "Usage limit reached \u{b7} resets 2h");
        let QueueRow::Held { why, .. } = zone.model.queue() else { panic!("held") };
        assert_eq!(why.as_ref(), "Usage limit reached", "the row kept without a clock");
    }

    /// Decisions 8 and 9: every slot and hold reason with each phase, and
    /// the session's life.
    #[test]
    fn every_slot_and_hold_reason_with_each_phase() {
        let words = [
            "you stopped the turn",
            "the turn failed",
            "the turn ended: max_tokens",
            "the turn ended: max_turn_requests",
            "the turn ended: refusal",
            "the turn ended: cancelled",
            "the agent needs a login",
            "the agent stopped",
            "output was lost while the terminal server restarted",
            "the agent may have received it",
        ];
        assert_eq!(EVERY_HOLD.len(), words.len());
        for (reason, words) in EVERY_HOLD.iter().zip(words) {
            assert_eq!(hold_words(reason), words);
        }
        for phase in every_phase() {
            for life in [SessionLife::Open, SessionLife::Ended] {
                assert_eq!(queue_row(&Slot::Empty, &phase, life, false), QueueRow::None);
                assert_eq!(queue_row(&waiting(), &phase, life, false), QueueRow::Waiting { text: "next".into(), attachments: 0 });
                for reason in &EVERY_HOLD {
                    let QueueRow::Held { text, reason: shown, why, resend, .. } =
                        queue_row(&held(reason.clone()), &phase, life, false)
                    else {
                        panic!("{phase:?} {reason:?}")
                    };
                    assert_eq!((text.as_ref(), &shown, why.to_string()), ("next", reason, hold_words(reason)));
                    let ready = matches!(phase, AgentPhase::Live(AgentState::Ready { .. }));
                    let expected = match (ready, life) {
                        (true, SessionLife::Open) => Resend::Available,
                        (_, SessionLife::Ended) => Resend::Unavailable("the agent has exited".into()),
                        (false, SessionLife::Open) => resend_of(&phase, life),
                    };
                    assert_eq!(resend, expected, "{phase:?} {life:?}");
                    assert_ne!(resend == Resend::Available, !ready || life == SessionLife::Ended);
                }
            }
        }
        let login = AgentPhase::Live(AgentState::LoginRequired { message: "log in".into(), methods: Vec::new() });
        assert_eq!(resend_of(&login, SessionLife::Open), Resend::Unavailable("the agent needs a login".into()));
        let logging_in = AgentPhase::Live(AgentState::LoggingIn { method: "g".into(), name: "Google".into() });
        assert_eq!(resend_of(&logging_in, SessionLife::Open), Resend::Unavailable("the agent is logging in".into()));
        assert_eq!(resend_of(&AgentPhase::Live(AgentState::starting()), SessionLife::Open), Resend::Unavailable("the agent is starting".into()));
        assert_eq!(
            resend_of(&AgentPhase::Live(AgentState::Failed { message: "x".into() }), SessionLife::Open),
            Resend::Unavailable("the agent failed".into())
        );
    }

    /// Decision 9: unqueue and resend send requests while the session is
    /// open, and after it ended (or was lost) only clear the row here.
    #[test]
    fn unqueue_and_resend() {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.unqueue(), Unqueue::Nothing);
        assert!(!zone.model.resend());
        zone.feed(&[queue(waiting())]);
        assert_eq!(zone.model.unqueue(), Unqueue::Send);
        assert!(!zone.model.resend(), "only a held prompt is sent again");
        let absorbed = zone.feed(&[queue(held(HoldReason::Failed))]);
        assert!(absorbed.queue_changed);
        assert!(zone.model.resend());
        assert_eq!(zone.model.unqueue(), Unqueue::Send);
        assert_eq!(zone.model.queued_text(), Some("next"));

        zone.feed(&[agent_state(AgentState::Exited { code: Some(0), stderr: String::new() })]);
        zone.model.ended();
        let QueueRow::Held { resend, .. } = zone.model.queue() else { panic!("{:?}", zone.model.queue()) };
        assert_eq!(resend, &Resend::Unavailable("the agent has exited".into()), "the zone keeps its copy");
        assert!(!zone.model.resend());
        assert_eq!(zone.model.unqueue(), Unqueue::Cleared);
        assert_eq!(zone.model.queue(), &QueueRow::None);
        assert_eq!(zone.model.queued_text(), None);

        let mut zone = Zone::ready();
        zone.feed(&[queue(held(HoldReason::AgentStopped))]);
        zone.model.lost("gone");
        assert_eq!(zone.model.unqueue(), Unqueue::Cleared);
        let mut zone = Zone::ready();
        zone.feed(&[queue(waiting())]);
        zone.model.set_link(Link::Reconnecting);
        assert_eq!(zone.model.unqueue(), Unqueue::Nothing, "nothing is sent while reconnecting");
    }

    /// `agents-prompt-context` 4.4: the row counts a waiting or held
    /// prompt's attachments.
    #[test]
    fn the_queue_row_counts_its_prompts_attachments() {
        use crate::agent::transcript::{Attachment, AttachmentId};
        let kept = |id| Attachment::Text { id: AttachmentId(id), name: "out".into(), bytes: 2, at: None };
        let phase = AgentPhase::Live(AgentState::Ready { name: None, version: None, steering: false });
        let waiting = Slot::Waiting { text: "next".into(), attachments: vec![kept(1), kept(2)] };
        let row = queue_row(&waiting, &phase, SessionLife::Open, false);
        assert_eq!(row, QueueRow::Waiting { text: "next".into(), attachments: 2 });
        let held = Slot::Held { text: "next".into(), reason: HoldReason::Cancelled, attachments: vec![kept(1)] };
        assert!(matches!(queue_row(&held, &phase, SessionLife::Open, false), QueueRow::Held { attachments: 1, .. }));
        assert_eq!(attachment_count(0), None);
        assert_eq!(attachment_count(1).as_deref(), Some("1 attachment"));
        assert_eq!(attachment_count(2).as_deref(), Some("2 attachments"));
    }

    // --- OpenSpec change `agents-prompt-ghost-text-send-now` ---------------

    fn sending(how: SendingHow) -> Slot {
        Slot::Sending { text: "next".into(), attachments: Vec::new(), how }
    }

    fn steering_ready() -> Event {
        agent_state(AgentState::Ready { name: Some("Fake Agent".into()), version: None, steering: true })
    }

    /// The offer for each state of the turn and the agent, whether the
    /// agent steers or not: while something runs, join it or stop it; with
    /// nothing running the prompt goes by itself.
    #[test]
    fn send_now_is_offered_only_while_something_runs() {
        let waiting = Slot::waiting("next");
        let offer = |turn: &TurnState, agent: &AgentTurn, steering| send_now_offer(&waiting, turn, agent, steering, true, true, true);
        for steering in [false, true] {
            let how = if steering { SendNowHow::Steer } else { SendNowHow::Stop };
            assert_eq!(offer(&TurnState::Working, &AgentTurn::Idle, steering), Some(how));
            assert_eq!(offer(&TurnState::Blocked, &AgentTurn::Idle, steering), Some(how));
            assert_eq!(offer(&TurnState::Idle, &AgentTurn::Running, steering), Some(how), "the agent's own turn");
            // A turn already being stopped can only be waited out.
            assert_eq!(offer(&TurnState::Cancelling, &AgentTurn::Idle, steering), Some(SendNowHow::Stop));
            assert_eq!(offer(&TurnState::Idle, &AgentTurn::Stopping, steering), Some(SendNowHow::Stop));
            assert_eq!(offer(&TurnState::Idle, &AgentTurn::Idle, steering), None, "nothing runs: it goes by itself");
        }
        assert_eq!(SendNowHow::Steer.tooltip(), "Give it to the agent now");
        assert_eq!(SendNowHow::Stop.tooltip(), "Stop the turn, then send");
    }

    /// Every other condition takes the button away: a slot that isn't
    /// waiting, an agent that isn't ready, no way to send, and a server
    /// that doesn't take the request.
    #[test]
    fn send_now_needs_a_waiting_prompt_a_ready_agent_a_link_and_a_server_that_takes_it() {
        let working = TurnState::Working;
        let idle = AgentTurn::Idle;
        let with = |slot: &Slot, ready, can_send, offered| send_now_offer(slot, &working, &idle, true, ready, can_send, offered);
        let waiting = Slot::waiting("next");
        assert_eq!(with(&waiting, true, true, true), Some(SendNowHow::Steer));
        assert_eq!(with(&Slot::Empty, true, true, true), None);
        assert_eq!(with(&sending(SendingHow::Steering), true, true, true), None, "already going");
        assert_eq!(with(&sending(SendingHow::Stopping), true, true, true), None, "already going");
        assert_eq!(with(&Slot::held("next", HoldReason::Cancelled), true, true, true), None, "held asks the person");
        assert_eq!(with(&waiting, false, true, true), None, "the agent isn't ready");
        assert_eq!(with(&waiting, true, false, true), None, "nothing can be sent");
        assert_eq!(with(&waiting, true, true, false), None, "an older server");
    }

    /// The model reads each of those from the session: the agent's
    /// steering, the link, the agent's state, the server's offer, and the
    /// request already out.
    #[test]
    fn the_model_offers_send_now_from_the_session() {
        let mut zone = Zone::ready();
        zone.model.set_send_now_offered(true);
        zone.feed(&[turn(TurnState::Working), queue(waiting())]);
        assert_eq!(zone.model.send_now_offer(), Some(SendNowHow::Stop), "an agent that doesn't steer: stop the turn");
        assert_eq!(zone.model.send_now(), SendNow::Send);

        zone.feed(&[steering_ready()]);
        assert_eq!(zone.model.send_now_offer(), Some(SendNowHow::Steer));

        // The request out: a second press does nothing, and the button goes.
        zone.model.sent(5, Sent::SendNow);
        assert_eq!(zone.model.send_now_offer(), None);
        assert_eq!(zone.model.send_now(), SendNow::Nothing);
        assert_eq!(zone.model.replied(5, Ok(())), Replied::Nothing);
        assert_eq!(zone.model.send_now_offer(), Some(SendNowHow::Steer), "the answer changes nothing: the slot's events do");

        // A refusal says so on the notice line, with the button back.
        zone.model.sent(6, Sent::SendNow);
        assert_eq!(
            zone.model.replied(6, Err(ReplyError::Failed("session 2: the agent is busy".into()))),
            Replied::SendNowRefused("the message wasn't sent now: the agent is busy".into())
        );
        assert_eq!(zone.model.send_now_offer(), Some(SendNowHow::Steer));

        // Disconnected, or an older server: no button, and the keyboard's
        // press says why or does nothing.
        zone.model.set_link(Link::Reconnecting);
        assert_eq!(zone.model.send_now_offer(), None);
        assert_eq!(zone.model.send_now(), SendNow::Refused(LINK_DOWN.into()));
        zone.model.set_link(Link::Up);
        assert!(zone.model.set_send_now_offered(false));
        assert_eq!(zone.model.send_now_offer(), None);
        assert_eq!(
            zone.model.send_now(),
            SendNow::Refused("this server can't send a queued message during a turn".into()),
            "an older server has no such request"
        );
        // Its link down is said first: the next one may be able to.
        zone.model.set_link(Link::Reconnecting);
        assert_eq!(zone.model.send_now(), SendNow::Refused(LINK_DOWN.into()));
    }

    /// A link that drops after the request was written loses its answer, not
    /// the request: the core may have sent the message, which the
    /// reconnect's replay shows, so nothing says it wasn't. A request that
    /// never left says so.
    #[test]
    fn a_send_now_whose_answer_was_lost_isnt_called_a_refusal() {
        let mut zone = Zone::ready();
        zone.model.set_send_now_offered(true);
        zone.feed(&[steering_ready(), turn(TurnState::Working), queue(waiting())]);
        zone.model.sent(5, Sent::SendNow);
        let lost = "the terminal server went away (the relay ended)";
        assert_eq!(zone.model.replied(5, Err(ReplyError::Unanswered(lost.into()))), Replied::Nothing);
        // The replay: the core gave it to the turn.
        zone.feed(&[queue(sending(SendingHow::Steering))]);
        assert_eq!(zone.model.send_now(), SendNow::Nothing);

        zone.feed(&[queue(waiting())]);
        zone.model.sent(6, Sent::SendNow);
        assert_eq!(
            zone.model.replied(6, Err(ReplyError::Failed(lost.into()))),
            Replied::SendNowRefused(format!("the message wasn't sent now: {lost}"))
        );
    }

    /// The button's states beside the other rows: held and sending rows
    /// have none, nothing queued says so, and an agent that starts says it
    /// takes the message when it is ready.
    #[test]
    fn a_press_where_there_is_nothing_to_send_says_why() {
        let mut zone = Zone::ready();
        zone.model.set_send_now_offered(true);
        assert_eq!(zone.model.send_now(), SendNow::Refused(NOTHING_QUEUED.into()));
        zone.feed(&[turn(TurnState::Working), queue(held(HoldReason::Cancelled))]);
        assert_eq!(zone.model.send_now(), SendNow::Refused(NOT_WAITING.into()));
        zone.feed(&[queue(sending(SendingHow::Steering))]);
        assert_eq!(zone.model.send_now(), SendNow::Nothing, "already on its way");

        let mut zone = Zone::new(None);
        zone.model.set_send_now_offered(true);
        zone.feed(&[agent_state(AgentState::starting()), turn(TurnState::Working), queue(waiting())]);
        assert_eq!(zone.model.send_now_offer(), None, "not while the agent starts");
        assert_eq!(zone.model.send_now(), SendNow::Refused(NOT_READY.into()));
        // On an older server too: the agent's readiness sends it.
        zone.model.set_send_now_offered(false);
        assert_eq!(zone.model.send_now(), SendNow::Refused(NOT_READY.into()));

        // A launch's `-p` prompt, which the zone holds and shows as queued
        // while the server's slot is still empty.
        let zone = Zone::starting(Some("hello"));
        assert!(matches!(zone.model.queue_now(), QueueRow::Waiting { .. }));
        assert_eq!(zone.model.send_now(), SendNow::Refused(NOT_READY.into()));
    }

    /// The row of a message on its way: `Sending…`, and what can be done
    /// with it. A stopped turn's message can be taken back at any time; one
    /// given to the running turn can't be until no turn runs, then it can
    /// be discarded, and the session's end clears it.
    #[test]
    fn a_sending_row_can_be_removed_only_when_the_agent_cant_have_it() {
        let mut zone = Zone::ready();
        zone.feed(&[turn(TurnState::Working), queue(sending(SendingHow::Steering))]);
        let row = |zone: &Zone| match zone.model.queue() {
            QueueRow::Sending { removal, how, .. } => (*how, *removal),
            other => panic!("{other:?}"),
        };
        assert_eq!(row(&zone), (SendingHow::Steering, Removal::No), "with the agent while its turn runs");
        assert_eq!(zone.model.unqueue(), Unqueue::Nothing, "the core would refuse it");
        zone.feed(&[agent_turn(AgentTurn::Running)]);
        assert_eq!(row(&zone), (SendingHow::Steering, Removal::No), "the agent's own turn counts");
        zone.feed(&[turn(TurnState::Idle), agent_turn(AgentTurn::Idle)]);
        assert_eq!(row(&zone), (SendingHow::Steering, Removal::Discard), "no turn, no answer: discard it");
        assert_eq!(zone.model.unqueue(), Unqueue::Send);

        zone.feed(&[turn(TurnState::Working), queue(sending(SendingHow::Stopping))]);
        assert_eq!(row(&zone), (SendingHow::Stopping, Removal::Remove), "nothing was sent: take it back");
        assert_eq!(zone.model.unqueue(), Unqueue::Send);
        zone.feed(&[turn(TurnState::Cancelling)]);
        assert_eq!(row(&zone), (SendingHow::Stopping, Removal::Remove));

        zone.feed(&[turn(TurnState::Working), queue(sending(SendingHow::Steering))]);
        zone.model.lost("gone");
        assert_eq!(zone.model.unqueue(), Unqueue::Cleared, "after the session's end only the row goes");
    }

    /// A prompt typed while a message is with the agent is kept with words
    /// that say so, also with no turn running, where the core refuses it as
    /// already queued; `/clear` says the same.
    #[test]
    fn a_prompt_while_a_message_is_with_the_agent_is_kept_with_why() {
        let mut zone = Zone::ready();
        zone.model.set_clears(true);
        zone.feed(&[queue(sending(SendingHow::Steering))]);
        assert_eq!(zone.model.submit("again", false), Submit::Nothing(Why::AlreadyQueued), "no turn runs");
        assert_eq!(zone.model.refusal(), Some(crate::agent::commands::WITH_AGENT));
        assert_eq!(zone.model.submit("/clear", false), Submit::Nothing(Why::NoClear));
        assert_eq!(zone.model.refusal(), Some(crate::agent::commands::WITH_AGENT));
        zone.feed(&[queue(sending(SendingHow::Stopping))]);
        assert_eq!(zone.model.submit("/clear", false), Submit::Zone(ZoneRun::Clear), "a stopped turn's message waits and follows");
        assert_eq!(zone.model.submit("again", false), Submit::Nothing(Why::AlreadyQueued));
        assert_eq!(zone.model.refusal(), Some(ALREADY_QUEUED));
        zone.feed(&[queue(Slot::Empty)]);
        assert!(matches!(zone.model.submit("again", false), Submit::Send(_)));
    }
}
