//! The prompt input: what a submit does, and the launch's first prompt.

use crate::FirstPrompt;
use crate::agent::commands::{self, Local, RenameRoute, Unoffered, ZoneRun};
use crate::agent::shared::StatusFrom;
use crate::agent::transcript::{AgentState, Slot};
use brindle_remote_protocol::client::OptionValue;

use super::attach::{Attached, Mark, Outgoing, outgoing};
use super::{ChatModel, SessionHandle};
use super::phase::{AgentPhase, DisabledWhy, Link, PromptStatus, SessionLife};
use super::queue::NEEDS_LOGIN;

/// Why enter sends nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// An IME composition is open: enter commits it.
    Composing,
    Blank,
    NotReady(DisabledWhy),
    /// A prompt is on its way, and this goes as one but isn't remembered:
    /// a rename by the agent's own command.
    InFlight,
    /// A turn runs and the slot holds a prompt.
    AlreadyQueued,
    /// An option command named none of its option's choices (OpenSpec
    /// change `agents-commands`): the text stays, with the reason.
    NoSuchChoice,
    /// A zone command with text after its name (OpenSpec change
    /// `agents-exit-command`): the text stays, with the reason.
    TakesNothing,
    /// `/brindle:rename` where the conversation can't be renamed (OpenSpec
    /// change `agents-clear-rename`): the text stays, with the reason.
    NoRename,
    /// `/clear` where the server can't clear, or while a clear is under
    /// way: the text stays, with the reason.
    NoClear,
    /// A Brindle command with a pasted text's marker in the input
    /// (`agents-prompt-paste-attachment`): it doesn't run, which would drop
    /// the attachment; the text stays, with the reason.
    CommandWithPaste,
}

/// The words for a Brindle command kept because a pasted text's marker is in
/// the input with it.
pub const COMMAND_WITH_PASTE: &str =
    "a Brindle command takes no pasted text: take its marker out of the input, or send the text to the agent as a prompt";

/// The words for a prompt kept because one is already queued.
pub const ALREADY_QUEUED: &str = "a prompt is already queued";

/// The refusal shown when a request couldn't be sent at all
/// ([`ChatModel::not_sent`]).
pub const UNSENT: &str = "the agent session isn't connected; nothing was sent";

/// The words the server refuses a prompt with while its agent isn't ready:
/// an older core's, which the model hears as "hold it again".
pub(super) const NOT_READY: &str = "the agent isn't ready";

/// Whether a refusal of an early prompt the client handed over returns it
/// to holding: an older core's [`NOT_READY`], or [`NEEDS_LOGIN`], when the
/// agent asked for a login while the prompt was on its way. The client
/// hands it over while the agent starts, the server refuses a prompt
/// during a login, and the prompt is held through the login and handed
/// again once the agent is ready (`agent-zones`' "A launch's first
/// prompt", issue #215).
pub(super) fn holds_again(why: &str) -> bool {
    why.ends_with(NOT_READY) || why.ends_with(NEEDS_LOGIN)
}

/// A prompt the client holds, or has handed to the server, while the agent
/// starts (OpenSpec change `agents-fast-start`, decision 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Early {
    None,
    /// The launch's `-p` prompt, held until the session runs.
    Launch(FirstPrompt),
    /// An enter pressed before the session runs: its text, which also
    /// stays in the input.
    Typed(String),
    /// Sent to the server and not answered yet: never handed again.
    Handed(Origin),
    /// The launch's prompt, taken by the server, which may hold it as
    /// waiting while the agent starts: put back as the draft if a login the
    /// zone can't run strands it.
    Queued(String),
}

/// Where a handed prompt came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    Launch,
    Typed,
}

impl Early {
    /// Whether a prompt of the launch's is held or handed: it is the
    /// queue's waiting prompt as far as the user can tell.
    pub(super) fn launch_text(&self) -> Option<&str> {
        match self {
            Self::Launch(first) => Some(first.text()),
            Self::None | Self::Typed(_) | Self::Handed(_) | Self::Queued(_) => None,
        }
    }

    /// Whether a prompt is held, or on its way, from before the agent was
    /// ready: another can't be sent beside it.
    pub(super) fn occupied(&self) -> bool {
        match self {
            // The server's slot holds it, and refuses a second.
            Self::None | Self::Queued(_) => false,
            Self::Launch(_) | Self::Typed(_) | Self::Handed(_) => true,
        }
    }
}

/// What decides whether an early prompt is handed over: the session and the
/// agent's state, as the model holds them.
#[derive(Debug, Clone, Copy)]
pub(super) struct Handover<'a> {
    pub handle: SessionHandle,
    pub link: Link,
    pub life: SessionLife,
    pub phase: &'a AgentPhase,
}

/// An early prompt to send now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Hand {
    Launch(String),
    Typed(String),
}

/// Whether the early prompt goes to the server now (decision 6): once the
/// session runs, its link is up and open, and the agent is starting,
/// choosing or ready, the states the server queues or sends in. During a
/// login it keeps holding. A prompt already handed is never handed again.
pub(super) fn hand_early(early: &Early, at: Handover<'_>) -> Option<Hand> {
    let goes = at.handle == SessionHandle::Running
        && at.link == Link::Up
        && at.life == SessionLife::Open
        && match at.phase {
            AgentPhase::Live(AgentState::Starting { .. } | AgentState::Choosing { .. } | AgentState::Ready { .. }) => true,
            AgentPhase::Connecting
            | AgentPhase::NotStarted(_)
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. }
            | AgentPhase::Live(
                AgentState::LoggingIn { .. }
                | AgentState::LoginRequired { .. }
                | AgentState::Failed { .. }
                | AgentState::Exited { .. }
                | AgentState::Lost { .. },
            ) => false,
        };
    match early {
        Early::Launch(first) if goes => Some(Hand::Launch(first.text().to_string())),
        Early::Typed(text) if goes => Some(Hand::Typed(text.clone())),
        Early::None | Early::Launch(_) | Early::Typed(_) | Early::Handed(_) | Early::Queued(_) => None,
    }
}

/// What enter does with the prompt input's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Submit {
    /// Send this as a prompt (the server sends it, or queues it during a
    /// turn); the input keeps it until the server accepts it.
    Send(String),
    /// An option command (OpenSpec change `agents-commands`, decision 6):
    /// ask the server to set option `option` (named `name`) to `value`,
    /// the input emptied, nothing sent to the agent or queued.
    Set { option: String, name: String, value: OptionValue },
    /// An option command alone: show option `option`'s choices, the input
    /// emptied.
    Choose { option: String },
    /// A zone command (`/exit`, OpenSpec change `agents-exit-command`;
    /// `/clear` and `/rename`, `agents-clear-rename`): the input emptied,
    /// and nothing typed sent to the agent or queued.
    Zone(ZoneRun),
    /// The session doesn't run yet (OpenSpec change `agents-fast-start`):
    /// the prompt is kept, the input holding its text as sent, and goes
    /// once it does.
    Held,
    /// A prompt waits for its answer (OpenSpec change
    /// `agents-enter-while-sending`): the enter is remembered behind it, the
    /// input holding its text, until [`ChatModel::release`].
    Behind,
    Nothing(Why),
}

/// What an early prompt does now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum First {
    /// The launch's prompt goes to the server now, once.
    Send(String),
    /// A prompt typed before the session ran goes now, with the
    /// attachments of its enter.
    SendTyped(String),
    /// The launch's prompt can't be sent: it becomes the prompt input's
    /// draft, unsent.
    Draft(String),
    /// The launch's prompt the server holds as waiting can't go (a login
    /// the zone can't run): taken out of the queue (`AGENT_UNQUEUE`) and
    /// made the draft.
    Unqueue(String),
}

impl ChatModel {
    /// The early prompt (decision 6): the launch's, held until the session
    /// runs and then handed over once; or one typed before. Left as the
    /// draft on a failure, or when a replay is what shows the agent ready;
    /// held through a login, a failed or cancelled one included.
    pub(super) fn settle_early(&mut self, status_from: StatusFrom) -> Option<First> {
        let (text, launch) = match &self.early {
            Early::None | Early::Handed(_) => return None,
            Early::Queued(text) => {
                let text = text.clone();
                return self.settle_queued(text);
            }
            Early::Launch(first) => (first.text().to_string(), true),
            Early::Typed(text) => (text.clone(), false),
        };
        let dead = match (self.session.phase(), self.session.life()) {
            (_, SessionLife::Ended) => true,
            (AgentPhase::Live(AgentState::Ready { .. }), SessionLife::Open) => status_from == StatusFrom::Replay,
            (AgentPhase::Live(AgentState::LoginRequired { .. }), SessionLife::Open) => !self.logins_usable(),
            (
                AgentPhase::NotStarted(_)
                | AgentPhase::Live(AgentState::Failed { .. } | AgentState::Exited { .. } | AgentState::Lost { .. })
                | AgentPhase::Lost { .. }
                | AgentPhase::Broken { .. },
                SessionLife::Open,
            ) => true,
            (
                AgentPhase::Connecting
                | AgentPhase::Live(AgentState::Starting { .. } | AgentState::LoggingIn { .. } | AgentState::Choosing { .. }),
                SessionLife::Open,
            ) => false,
        };
        if dead {
            self.early = Early::None;
            self.outbox.forget_submitted();
            // A typed prompt's text is in the input already.
            return launch.then_some(First::Draft(text));
        }
        let session = &self.session;
        let handover =
            Handover { handle: session.handle(), link: session.link(), life: session.life(), phase: session.phase() };
        match hand_early(&self.early, handover)? {
            Hand::Launch(text) => {
                self.early = Early::Handed(Origin::Launch);
                Some(First::Send(text))
            }
            Hand::Typed(text) => {
                self.early = Early::Handed(Origin::Typed);
                Some(First::SendTyped(text))
            }
        }
    }

    /// The launch's prompt the server took: while the agent needs a login
    /// the zone can't run and the server still holds it as waiting, it
    /// comes back as the draft, whichever of the handover and the login
    /// demand came first (the user's decision of 2026-12-15). Forgotten
    /// once the agent is past starting and logging in.
    pub(super) fn settle_queued(&mut self, text: String) -> Option<First> {
        let waiting = matches!(self.session.slot(), Slot::Waiting { text: queued, .. } if queued.as_str() == text);
        let open = self.session.life() == SessionLife::Open;
        match self.session.phase() {
            AgentPhase::Live(AgentState::LoginRequired { .. }) if open && waiting && !self.logins_usable() => {
                self.early = Early::None;
                Some(First::Unqueue(text))
            }
            AgentPhase::Live(
                AgentState::Starting { .. }
                | AgentState::Choosing { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::LoginRequired { .. },
            ) if open => None,
            AgentPhase::Connecting
            | AgentPhase::NotStarted(_)
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. }
            | AgentPhase::Live(
                AgentState::Starting { .. }
                | AgentState::Choosing { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::LoginRequired { .. }
                | AgentState::Ready { .. }
                | AgentState::Failed { .. }
                | AgentState::Exited { .. }
                | AgentState::Lost { .. },
            ) => {
                self.early = Early::None;
                None
            }
        }
    }

    /// Enter in the prompt input with `draft`, `composing` when an IME
    /// composition is open. During a turn with the slot empty it sends (the
    /// server queues it); while a turn runs with the slot taken it keeps
    /// the text with the reason; with no turn, a held prompt doesn't block.
    pub fn submit(&mut self, draft: &str, composing: bool) -> Submit {
        self.submit_marked(draft, &[], composing)
    }

    /// [`ChatModel::submit`] with the input's inline tokens (OpenSpec change
    /// `agents-prompt-paste-attachment`, decision 3): `draft` holds a token
    /// character in each one's place and `tokens` are their ids in order.
    /// The prompt is the text with them taken out, and each marked
    /// attachment goes at the place its token stood. A token alone is a
    /// prompt: its text is empty and its attachment goes alone. While a
    /// prompt waits for its answer the enter is remembered behind it; one of
    /// Brindle's commands is carried out at once.
    pub fn submit_marked(&mut self, draft: &str, tokens: &[u64], composing: bool) -> Submit {
        let out = outgoing(draft, tokens);
        if composing {
            return self.enter(out, None, composing);
        }
        if !self.ahead_waits() {
            self.forget_enter();
        } else if self.local(&out.text).is_none() {
            return self.enter_while_waiting(out);
        }
        self.enter(out, None, composing)
    }

    /// Enter with a typed prompt that waits for its answer still in the
    /// input ([`ChatModel::typed_ahead`]), `rest` being what it holds
    /// besides: remembered, whatever it is, for the input as a whole is no
    /// command.
    pub fn submit_rest(&mut self, rest: &str, tokens: &[u64], composing: bool) -> Submit {
        if composing || !self.ahead_waits() {
            return self.submit_marked(rest, tokens, composing);
        }
        self.enter_while_waiting(outgoing(rest, tokens))
    }

    /// What an enter with `out` does now, no prompt waiting: with the
    /// attachments `fixed` at a remembered enter, else the input's.
    pub(super) fn enter(&mut self, out: Outgoing, fixed: Option<Vec<Attached>>, composing: bool) -> Submit {
        let Outgoing { text: draft, marks } = out;
        let draft = draft.as_str();
        // An option command is Brindle's (OpenSpec change `agents-commands`,
        // decision 6): carried out during a turn too, never queued.
        if !composing && let Some(local) = self.local(draft) {
            // None of Brindle's commands takes an attachment, and running
            // one would drop the paste without a word.
            if !marks.is_empty() {
                self.refusal = Some(COMMAND_WITH_PASTE.into());
                return Submit::Nothing(Why::CommandWithPaste);
            }
            return match local {
                Local::Set { option, name, value } => {
                    self.refusal = None;
                    Submit::Set { option, name, value }
                }
                Local::Choose { option } => {
                    self.refusal = None;
                    Submit::Choose { option }
                }
                Local::Zone(run) => self.zone_submit(run, draft),
                Local::NoSuchChoice { .. } => {
                    self.refusal = local.reason();
                    Submit::Nothing(Why::NoSuchChoice)
                }
                Local::TakesNothing { .. } => {
                    self.refusal = local.reason();
                    Submit::Nothing(Why::TakesNothing)
                }
                Local::Unavailable { why, .. } => {
                    self.refusal = local.reason();
                    Submit::Nothing(match why {
                        Unoffered::NoRename => Why::NoRename,
                        Unoffered::NoServerClear | Unoffered::ClearUnderWay | Unoffered::MessageWithAgent => Why::NoClear,
                    })
                }
            };
        }
        let why = self.prompt_refusal(draft, !marks.is_empty(), composing);
        match why {
            Some(why) => {
                if why == Why::AlreadyQueued {
                    self.refusal = Some(self.already_queued().into());
                }
                Submit::Nothing(why)
            }
            None => {
                self.refusal = None;
                // A command goes without the whitespace typed before it,
                // and what the places are counted from goes with it.
                let text = commands::command_text(draft).unwrap_or(draft).to_string();
                let cut = draft.len() - text.len();
                let attached = fixed.unwrap_or_else(|| self.outbox.entered(&marks, &[]));
                self.outbox.submit(marks.iter().map(|mark| Mark { at: mark.at.saturating_sub(cut), ..*mark }).collect(), attached);
                if self.prompt_status() == PromptStatus::Starting && self.session.handle() == SessionHandle::Starting {
                    self.early = Early::Typed(text);
                    return Submit::Held;
                }
                Submit::Send(text)
            }
        }
    }

    /// Drops a held prompt that has neither words nor a pasted text any
    /// more, its pasted text removed from the row since its enter: it is
    /// blank, and a blank prompt isn't sent.
    pub(super) fn drop_held_if_empty(&mut self) {
        if matches!(&self.early, Early::Typed(text) if text.trim().is_empty()) && !self.outbox.submitted_paste() {
            self.early = Early::None;
            self.outbox.forget_submitted();
        }
    }

    /// The words for a prompt kept because one is already queued: a message
    /// with the agent says so.
    fn already_queued(&self) -> &'static str {
        if self.with_agent() { commands::WITH_AGENT } else { ALREADY_QUEUED }
    }

    /// A zone command to run: a rename by the agent's own command goes as
    /// a prompt would, so one that couldn't is kept, as a prompt is
    /// (OpenSpec change `agents-clear-rename`, decision 7).
    fn zone_submit(&mut self, run: ZoneRun, draft: &str) -> Submit {
        let forwarded = matches!(run, ZoneRun::Rename(Some(_))) && self.zone_offers().rename == Some(RenameRoute::AgentCommand);
        let why = if forwarded { self.prompt_refusal(draft, false, false) } else { None };
        match why {
            Some(why) => {
                if why == Why::AlreadyQueued {
                    self.refusal = Some(self.already_queued().into());
                }
                Submit::Nothing(why)
            }
            None => {
                self.refusal = None;
                Submit::Zone(run)
            }
        }
    }

    /// Why prompt `draft` can't be sent now, if it can't. A prompt of no
    /// text is blank unless it `marked`: holds an attachment's token.
    fn prompt_refusal(&self, draft: &str, marked: bool, composing: bool) -> Option<Why> {
        if composing {
            Some(Why::Composing)
        } else if draft.trim().is_empty() && !marked {
            Some(Why::Blank)
        } else {
            match self.prompt_status() {
                PromptStatus::Disabled(why) => Some(Why::NotReady(why)),
                // The server queues it while the agent starts, one at a
                // time; the session not running yet, the model holds it.
                PromptStatus::Starting if self.early.occupied() || self.in_flight() || self.sending().is_some() => {
                    Some(Why::AlreadyQueued)
                }
                PromptStatus::Starting => match self.session.slot() {
                    Slot::Empty => None,
                    Slot::Waiting { .. } | Slot::Held { .. } | Slot::Sending { .. } => Some(Why::AlreadyQueued),
                },
                PromptStatus::Submitted | PromptStatus::Sending { .. } => Some(Why::InFlight),
                PromptStatus::Streaming => match self.session.slot() {
                    Slot::Empty => None,
                    Slot::Waiting { .. } | Slot::Held { .. } | Slot::Sending { .. } => Some(Why::AlreadyQueued),
                },
                // A message with the agent, which hasn't said whether it
                // took it, holds the one place even when no turn runs: the
                // core refuses a second one as already queued.
                PromptStatus::Ready => match self.session.slot() {
                    Slot::Sending { .. } => Some(Why::AlreadyQueued),
                    Slot::Empty | Slot::Waiting { .. } | Slot::Held { .. } => None,
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::transcript::{Event, HoldReason};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    fn two_methods() -> Vec<crate::agent::transcript::LoginMethod> {
        let method = |id: &str, name: &str| crate::agent::transcript::LoginMethod {
            id: id.into(),
            name: name.into(),
            description: None,
            kind: crate::agent::transcript::LoginKind::Agent,
        };
        vec![method("google", "Google"), method("api-key", "API Key")]
    }

    fn login_required(methods: Vec<crate::agent::transcript::LoginMethod>) -> Event {
        agent_state(AgentState::LoginRequired { message: "run agent login".into(), methods })
    }

    fn logging_in(method: &str, name: &str) -> Event {
        agent_state(AgentState::LoggingIn { method: method.into(), name: name.into() })
    }

    /// `agents-fast-start` decision 6: the launch's prompt is handed over
    /// once, as soon as the session runs and the agent is starting.
    #[test]
    fn the_launch_prompt_is_handed_once_when_the_session_runs_and_the_agent_starts() {
        let mut zone = Zone::new(Some("run the tests"));
        assert_eq!(zone.model.queue(), &QueueRow::Waiting { text: "run the tests".into(), attachments: 0 }, "held, as waiting");
        assert_eq!(zone.feed(&[agent_state(AgentState::starting())]).first, Some(First::Send("run the tests".into())));
        assert_eq!(zone.feed(&[ready()]).first, None, "once");
        assert_eq!(zone.model.ended().first, None);

        // Held until the session runs, then handed at the next change.
        let mut zone = Zone::starting(Some("run the tests"));
        assert_eq!(zone.feed(&[agent_state(AgentState::starting())]).first, None, "the session isn't running yet");
        assert_eq!(zone.model.session_running().first, Some(First::Send("run the tests".into())));

        // Held while the link is down.
        let mut zone = Zone::new(Some("run the tests"));
        zone.model.set_link(Link::Reconnecting);
        assert_eq!(zone.feed(&[agent_state(AgentState::starting())]).first, None, "held back while reconnecting");
        assert_eq!(zone.model.set_link(Link::Up).first, Some(First::Send("run the tests".into())));

        let mut zone = Zone::new(None);
        assert_eq!(zone.feed(&[ready()]).first, None, "a restored or attached zone has none");
    }

    /// Decision 6: it goes at a choosing agent too, and keeps holding
    /// through a login.
    #[test]
    fn the_launch_prompt_goes_at_choosing_and_holds_through_a_login() {
        let mut zone = Zone::new(Some("hi"));
        let choosing = AgentState::Choosing { message: None };
        assert_eq!(zone.feed(&[agent_state(choosing)]).first, Some(First::Send("hi".into())));

        let mut zone = Zone::new(Some("hi"));
        assert_eq!(zone.feed(&[login_required(two_methods())]).first, None, "held, not shown");
        assert_eq!(zone.model.queue(), &QueueRow::Waiting { text: "hi".into(), attachments: 0 });
        assert_eq!(zone.feed(&[logging_in("google", "Google")]).first, None);
        assert_eq!(zone.feed(&[login_required(two_methods())]).first, None, "a cancelled login");
        assert_eq!(zone.feed(&[logging_in("google", "Google"), agent_state(AgentState::starting())]).first, Some(First::Send("hi".into())));
    }

    /// Decision 6: a replay never hands it; every failure leaves it as the
    /// draft.
    #[test]
    fn the_launch_prompt_becomes_the_draft_on_a_failure_or_a_replay() {
        let draft = Some(First::Draft("run the tests".into()));
        let mut zone = Zone::new(Some("run the tests"));
        assert_eq!(zone.replay(&[ready()]).first, draft, "never sent from a replay");

        let failed = [
            AgentState::Failed { message: "bad".into() },
            AgentState::Exited { code: Some(1), stderr: String::new() },
        ];
        for state in failed {
            let mut zone = Zone::starting(Some("run the tests"));
            assert_eq!(zone.feed(&[agent_state(state.clone())]).first, draft, "{state:?}");
            assert_eq!(zone.model.session_running().first, None, "and never sent later");
        }
        // A login the zone can't run.
        let mut zone = Zone::new(Some("run the tests"));
        assert_eq!(zone.feed(&[login_required(Vec::new())]).first, draft);
        let mut zone = Zone::new(Some("run the tests"));
        assert_eq!(zone.model.not_started(StartFailure::NoServer("no helper".into())).first, draft);
        let mut zone = Zone::new(Some("run the tests"));
        assert_eq!(zone.model.lost("gone").first, draft);
        let mut zone = Zone::new(Some("run the tests"));
        assert_eq!(zone.model.broken("bad event").first, draft);
        let mut zone = Zone::new(Some("run the tests"));
        zone.feed(&[login_required(two_methods())]);
        assert_eq!(zone.model.ended().first, draft, "a session that never ran");
        assert_eq!(zone.model.queue(), &QueueRow::None, "and nothing waits");
    }

    /// Decision 6: the server's answers to the handed prompt.
    #[test]
    fn a_handed_prompt_is_answered_once_and_never_handed_twice() {
        let mut zone = Zone::new(Some("run the tests"));
        assert_eq!(zone.feed(&[agent_state(AgentState::starting())]).first, Some(First::Send("run the tests".into())));
        zone.model.sent(7, zone.model.sent_prompt("run the tests", true));
        assert_eq!(zone.model.prompt_status(), PromptStatus::Starting);
        assert_eq!(zone.model.queue(), &QueueRow::None, "the server's queue event shows it now");
        // A reconnect and its replay hand nothing again.
        assert_eq!(zone.model.set_link(Link::Reconnecting).first, None);
        assert_eq!(zone.model.set_link(Link::Up).first, None);
        assert_eq!(zone.model.replied(7, Ok(())), Replied::Nothing);
        assert_eq!(zone.feed(&[ready()]).first, None);

        // An older core's NotReady holds it again, handed at the next change.
        let mut zone = Zone::new(Some("run the tests"));
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.sent(7, zone.model.sent_prompt("run the tests", true));
        let not_ready = ReplyError::Failed("session 3: the agent isn't ready".into());
        assert_eq!(zone.model.replied(7, Err(not_ready)), Replied::Nothing);
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(zone.model.queue(), &QueueRow::Waiting { text: "run the tests".into(), attachments: 0 });
        assert_eq!(zone.feed(&[ready()]).first, Some(First::Send("run the tests".into())));

        // Any other refusal makes it the draft, with the reason.
        let mut zone = Zone::new(Some("run the tests"));
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.sent(7, zone.model.sent_prompt("run the tests", true));
        let refused = ReplyError::Failed("session 3: the agent can't take prompts".into());
        assert_eq!(zone.model.replied(7, Err(refused)), Replied::SetDraft("run the tests".into()));
        assert_eq!(zone.model.refusal(), Some("session 3: the agent can't take prompts"));
        assert_eq!(zone.feed(&[ready()]).first, None, "and never sent later");
    }

    /// Issue #215: the launch's prompt is handed over while the agent
    /// starts, and the agent asks for a login before it arrives, so the
    /// server refuses it. It is held through the login, shown as queued,
    /// and sent once after it (`agent-zones`' "A launch's first prompt"),
    /// whichever of the refusal and the login demand the zone hears first.
    #[test]
    fn a_launch_prompt_refused_for_a_login_meanwhile_waits_through_it() {
        let needs_login = || ReplyError::Failed("session 3: the agent needs a login".into());
        let waiting = QueueRow::Waiting { text: "hi".into(), attachments: 0 };
        for demand_first in [true, false] {
            let mut zone = Zone::new(Some("hi"));
            assert_eq!(zone.feed(&[agent_state(AgentState::starting())]).first, Some(First::Send("hi".into())));
            zone.model.sent(7, zone.model.sent_prompt("hi", true));
            if demand_first {
                assert_eq!(zone.feed(&[login_required(two_methods())]).first, None);
            }
            assert_eq!(zone.model.replied(7, Err(needs_login())), Replied::Nothing, "demand first: {demand_first}");
            assert_eq!(zone.model.refusal(), None, "no reason shown: it isn't refused");
            if !demand_first {
                assert_eq!(zone.feed(&[login_required(two_methods())]).first, None);
            }
            assert_eq!(zone.model.queue(), &waiting, "queued through the login");
            assert_eq!(zone.feed(&[logging_in("google", "Google")]).first, None);
            assert_eq!(zone.feed(&[ready()]).first, Some(First::Send("hi".into())), "sent after the login");
            assert_eq!(zone.feed(&[ready()]).first, None, "once");
        }

        // A login the zone can't run: the draft, with the reason, as a
        // start that asks for one does.
        let mut zone = Zone::new(Some("hi"));
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.sent(7, zone.model.sent_prompt("hi", true));
        assert_eq!(zone.feed(&[login_required(Vec::new())]).first, None, "handed already");
        assert_eq!(zone.model.replied(7, Err(needs_login())), Replied::SetDraft("hi".into()));
        assert_eq!(zone.model.refusal(), Some("session 3: the agent needs a login"));
        assert_eq!(zone.feed(&[ready()]).first, None, "never sent");
        // The refusal first, then a login the zone can't run: the draft.
        let mut zone = Zone::new(Some("hi"));
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.sent(7, zone.model.sent_prompt("hi", true));
        assert_eq!(zone.model.replied(7, Err(needs_login())), Replied::Nothing);
        assert_eq!(zone.feed(&[login_required(Vec::new())]).first, Some(First::Draft("hi".into())));
    }

    /// Decision 6: an enter before the session runs is kept and handed once
    /// it does; the input holds the text meanwhile.
    #[test]
    fn a_prompt_typed_before_the_session_runs_is_held_then_handed() {
        let mut zone = Zone::starting(None);
        assert_eq!(zone.model.prompt_status(), PromptStatus::Starting);
        assert_eq!(zone.model.submit("early", false), Submit::Held);
        assert_eq!(zone.model.submit("again", false), Submit::Nothing(Why::AlreadyQueued), "one at a time");
        assert_eq!(zone.feed(&[agent_state(AgentState::starting())]).first, None, "not running yet");
        assert_eq!(zone.model.session_running().first, Some(First::SendTyped("early".into())));
        assert_eq!(zone.model.session_running().first, None, "once");
        zone.model.sent(3, zone.model.sent_prompt("early", false));
        assert_eq!(zone.model.replied(3, Ok(())), Replied::Taken);
        // The server's queue event, then no more blocking once it is sent.
        zone.feed(&[queue(waiting())]);
        assert_eq!(zone.model.submit("again", false), Submit::Nothing(Why::AlreadyQueued));
        zone.feed(&[queue(Slot::Empty), ready()]);
        assert_eq!(zone.model.submit("again", false), Submit::Send("again".into()));
    }

    /// `agents-prompt-paste-attachment`: a draft of one token alone is a
    /// prompt of no text, on each path a prompt takes: held until the
    /// session runs, sent at once, and sent while a turn runs.
    #[test]
    fn a_token_alone_is_sent_held_and_queued() {
        use super::super::attach::SendStep;
        let token = brindle_ui::TOKEN_CHAR.to_string();
        let mut zone = Zone::starting(None);
        zone.model.attach_paste("pasted\n", 1, &[]).unwrap();
        assert_eq!(zone.model.submit_marked(&token, &[1], false), Submit::Held, "held, its text empty");
        assert_eq!(zone.model.submit_marked(&token, &[1], false), Submit::Nothing(Why::AlreadyQueued));
        zone.feed(&[agent_state(AgentState::starting())]);
        assert_eq!(zone.model.session_running().first, Some(First::SendTyped(String::new())));
        assert!(matches!(zone.model.start_send(""), SendStep::Upload(_)), "the attachment goes alone");

        // During a turn it is queued, as any prompt is.
        let mut zone = Zone::ready();
        zone.feed(&[turn(TurnState::Working)]);
        zone.model.attach_paste("pasted\n", 1, &[]).unwrap();
        assert_eq!(zone.model.submit_marked(&token, &[1], false), Submit::Send(String::new()));
        // And what is no more than white space still isn't one.
        assert_eq!(zone.model.submit_marked(" \n", &[], false), Submit::Nothing(Why::Blank));
    }

    /// Decision 6: a typed prompt refused by an older core's NotReady is held
    /// again; another refusal leaves it in the input with the reason; the
    /// session never running leaves it in the input too.
    #[test]
    fn a_typed_prompt_is_held_again_on_not_ready_and_kept_on_another_refusal() {
        let mut zone = Zone::starting(None);
        zone.model.submit("early", false);
        zone.model.session_running();
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.sent(3, zone.model.sent_prompt("early", false));
        let not_ready = ReplyError::Failed("session 3: the agent isn't ready".into());
        assert_eq!(zone.model.replied(3, Err(not_ready)), Replied::Nothing);
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(zone.feed(&[ready()]).first, Some(First::SendTyped("early".into())));
        zone.model.sent(4, zone.model.sent_prompt("early", false));
        assert_eq!(zone.model.replied(4, Err(ReplyError::Failed("session 3: a prompt is already queued".into()))), Replied::Nothing);
        assert_eq!(zone.model.refusal(), Some("session 3: a prompt is already queued"));
        assert_eq!(zone.model.submit("early", false), Submit::Send("early".into()), "free to send again");

        // Refused for a login the agent asked for meanwhile (issue #215):
        // held through it and handed once the agent is ready.
        let mut zone = Zone::starting(None);
        zone.model.submit("early", false);
        zone.model.session_running();
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.sent(3, zone.model.sent_prompt("early", false));
        zone.feed(&[login_required(two_methods())]);
        let needs_login = ReplyError::Failed("session 3: the agent needs a login".into());
        assert_eq!(zone.model.replied(3, Err(needs_login)), Replied::Nothing);
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(zone.feed(&[logging_in("google", "Google"), ready()]).first, Some(First::SendTyped("early".into())));

        let mut zone = Zone::starting(None);
        zone.model.submit("early", false);
        assert_eq!(zone.model.not_started(StartFailure::NoServer("no helper".into())).first, None, "its text is in the input");
        assert_eq!(zone.model.session_running().first, None);
    }

    /// Decision 6: `hand_early` hands a prompt only when running, up, open,
    /// and starting, choosing or ready.
    #[test]
    fn an_early_prompt_is_handed_only_when_everything_allows() {
        let launch = Early::Launch(FirstPrompt::new("hi".to_string()).unwrap());
        let typed = Early::Typed("hi".into());
        let ready = AgentPhase::Live(AgentState::Ready { name: None, version: None, steering: false });
        let starting = AgentPhase::Live(AgentState::starting());
        let at = |handle, link, life, phase| Handover { handle, link, life, phase };
        fn all(phase: &AgentPhase) -> Handover<'_> {
            Handover { handle: SessionHandle::Running, link: Link::Up, life: SessionLife::Open, phase }
        }
        assert_eq!(hand_early(&launch, all(&starting)), Some(Hand::Launch("hi".into())));
        assert_eq!(hand_early(&launch, all(&ready)), Some(Hand::Launch("hi".into())));
        assert_eq!(hand_early(&typed, all(&ready)), Some(Hand::Typed("hi".into())));
        let choosing = AgentPhase::Live(AgentState::Choosing { message: None });
        assert_eq!(hand_early(&launch, all(&choosing)), Some(Hand::Launch("hi".into())));
        for held in [
            AgentPhase::Connecting,
            AgentPhase::Live(AgentState::LoggingIn { method: "m".into(), name: "M".into() }),
            AgentPhase::Live(AgentState::LoginRequired { message: String::new(), methods: Vec::new() }),
            AgentPhase::Live(AgentState::Failed { message: String::new() }),
        ] {
            assert_eq!(hand_early(&launch, all(&held)), None, "{held:?}");
        }
        assert_eq!(hand_early(&launch, at(SessionHandle::Starting, Link::Up, SessionLife::Open, &ready)), None);
        assert_eq!(hand_early(&launch, at(SessionHandle::Running, Link::Reconnecting, SessionLife::Open, &ready)), None);
        assert_eq!(hand_early(&launch, at(SessionHandle::Running, Link::Up, SessionLife::Ended, &ready)), None);
        assert_eq!(hand_early(&Early::Handed(Origin::Launch), all(&ready)), None, "never twice");
        assert_eq!(hand_early(&Early::None, all(&ready)), None);
    }

    /// Decision 9: a new prompt beside a held one is sent with no turn and
    /// kept during one; a waiting one blocks it during a turn too.
    #[test]
    fn a_new_prompt_beside_the_slot() {
        let mut zone = Zone::ready();
        zone.feed(&[queue(held(HoldReason::Cancelled))]);
        assert_eq!(zone.model.submit("again", false), Submit::Send("again".into()), "no turn: held doesn't block");
        zone.feed(&[turn(TurnState::Working)]);
        assert_eq!(zone.model.prompt_status(), PromptStatus::Streaming);
        assert_eq!(zone.model.submit("again", false), Submit::Nothing(Why::AlreadyQueued));
        assert_eq!(zone.model.refusal(), Some(ALREADY_QUEUED));
        zone.feed(&[queue(waiting())]);
        assert_eq!(zone.model.submit("again", false), Submit::Nothing(Why::AlreadyQueued));
        zone.feed(&[queue(Slot::Empty)]);
        assert_eq!(zone.model.refusal(), None, "the note goes when the queued prompt is sent");
        assert_eq!(zone.model.submit("again", false), Submit::Send("again".into()), "the server queues it");
        assert_eq!(zone.model.refusal(), None);

        assert_eq!(zone.model.submit("again", true), Submit::Nothing(Why::Composing));
        assert_eq!(zone.model.submit(" \n", false), Submit::Nothing(Why::Blank));
        zone.model.sent(1, zone.model.sent_prompt("again", false));
        assert_eq!(zone.model.submit("again", false), Submit::Behind);
        assert!(zone.model.forget_enter());
        assert_eq!(zone.model.replied(1, Ok(())), Replied::Taken);
        zone.model.sent(2, zone.model.sent_prompt("again", false));
        assert_eq!(zone.model.replied(2, Err("no".into())), Replied::Nothing, "a refused prompt keeps the draft");
        assert_eq!(zone.model.refusal(), Some("no"));
        assert_eq!(zone.model.replied(2, Ok(())), Replied::Nothing, "answered once");
        zone.model.set_link(Link::Reconnecting);
        assert_eq!(zone.model.submit("again", false), Submit::Nothing(Why::NotReady(DisabledWhy::Reconnecting)));
        assert_eq!(Zone::new(None).model.submit("hi", false), Submit::Send("hi".into()), "the server queues it while the agent starts");
    }

    /// Decision 9: no slot change touches the prompt input's draft.
    #[test]
    fn no_slot_change_alters_the_draft() {
        let mut zone = Zone::new(Some("first"));
        assert_eq!(zone.feed(&[ready()]).first, Some(First::Send("first".into())));
        let mut slots = vec![Slot::Empty, waiting()];
        slots.extend(EVERY_HOLD.iter().cloned().map(held));
        for slot in slots.iter().chain(slots.iter().rev()) {
            let absorbed = zone.feed(&[queue(slot.clone())]);
            assert_eq!(absorbed.first, None, "{slot:?}");
            assert!(absorbed.splices.is_empty() && absorbed.status.is_none(), "{slot:?}");
        }
        zone.model.sent(3, Sent::Unqueue);
        zone.model.sent(4, Sent::Resend);
        assert_eq!(zone.model.replied(3, Ok(())), Replied::Nothing);
        assert_eq!(zone.model.replied(4, Err("no prompt is held".into())), Replied::Nothing);
    }
}
