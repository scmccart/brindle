//! The queue row: the slot's waiting or held prompt, why it is held, and
//! what remove and send-again do.

use gpui::SharedString;

use crate::agent::transcript::{AgentState, AgentTurn, HoldReason, Slot, StopReason, TurnState};

use super::{ChatModel, SessionHandle};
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
    /// Not sent, with why in words, and whether send-again works.
    Held { text: SharedString, attachments: usize, reason: HoldReason, why: SharedString, resend: Resend },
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

/// Why a prompt is held, in words ("not sent · …").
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

/// The queue row for `slot` in `phase` with the session's `life`.
pub fn queue_row(slot: &Slot, phase: &AgentPhase, life: SessionLife) -> QueueRow {
    match slot {
        Slot::Empty => QueueRow::None,
        Slot::Waiting { text, attachments } => {
            QueueRow::Waiting { text: text.clone().into(), attachments: attachments.len() }
        }
        // Nothing asks for it yet, so it reads as queued; its own row comes
        // with the button (OpenSpec change
        // `agents-prompt-ghost-text-send-now`, task 4.2).
        Slot::Sending { text, attachments, how: _ } => {
            QueueRow::Waiting { text: text.clone().into(), attachments: attachments.len() }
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
                let mut row = queue_row(session.slot(), session.phase(), session.life());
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

    /// Whether the held prompt can be sent again now (`agent_resend`).
    pub fn resend(&self) -> bool {
        matches!(&self.queue, QueueRow::Held { resend: Resend::Available, .. }) && self.can_send()
    }

    /// Whether a stop (escape, the stop button, `agent_cancel`) has a turn
    /// to stop: Brindle's, or the agent's own while it runs and isn't
    /// stopping already (OpenSpec change `agents-form-elicitation`,
    /// decision 14).
    pub fn cancel(&self) -> bool {
        let turn = match self.session.turn() {
            TurnState::Working | TurnState::Blocked => true,
            TurnState::Idle | TurnState::Cancelling | TurnState::Ended { .. } | TurnState::Failed { .. } => false,
        };
        let agent_turn = match self.session.agent_turn() {
            AgentTurn::Running => true,
            AgentTurn::Idle | AgentTurn::Stopping => false,
        };
        (turn || agent_turn) && self.can_send()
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
                assert_eq!(queue_row(&Slot::Empty, &phase, life), QueueRow::None);
                assert_eq!(queue_row(&waiting(), &phase, life), QueueRow::Waiting { text: "next".into(), attachments: 0 });
                for reason in &EVERY_HOLD {
                    let QueueRow::Held { text, reason: shown, why, resend, .. } =
                        queue_row(&held(reason.clone()), &phase, life)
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
        let kept = |id| Attachment::Text { id: AttachmentId(id), name: "out".into(), bytes: 2 };
        let phase = AgentPhase::Live(AgentState::Ready { name: None, version: None, steering: false });
        let waiting = Slot::Waiting { text: "next".into(), attachments: vec![kept(1), kept(2)] };
        let row = queue_row(&waiting, &phase, SessionLife::Open);
        assert_eq!(row, QueueRow::Waiting { text: "next".into(), attachments: 2 });
        let held = Slot::Held { text: "next".into(), reason: HoldReason::Cancelled, attachments: vec![kept(1)] };
        assert!(matches!(queue_row(&held, &phase, SessionLife::Open), QueueRow::Held { attachments: 1, .. }));
        assert_eq!(attachment_count(0), None);
        assert_eq!(attachment_count(1).as_deref(), Some("1 attachment"));
        assert_eq!(attachment_count(2).as_deref(), Some("2 attachments"));
    }
}
