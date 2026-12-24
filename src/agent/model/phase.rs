//! The agent's phase and the session's life: whether the agent may start,
//! its state as the zone shows it, the failure alert and the prompt input's
//! status.

use crate::agent::shared::StatusFrom;
use crate::agent::transcript::{Activity, AgentState, AgentTurn, Conversation, Slot, TurnState};
use crate::server::named_place;

use super::change::SessionCopy;
use super::{Absorbed, AgentTurnEnd, ChatModel, Due, RequestId, StartFailure, too_old_text};
use super::ledger::{Sent, Taken};
use super::queue::{CHOOSING, EXITED, LOGGING_IN, NEEDS_LOGIN};

/// Where the zone's agent is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPhase {
    /// The session is being started or attached; nothing folded yet.
    Connecting,
    /// The session never started.
    NotStarted(StartFailure),
    /// The agent's state, as the last `Agent` event folded says.
    Live(AgentState),
    /// The session can't be got back.
    Lost { reason: String },
    /// Brindle can't follow the session any more; it was detached.
    Broken { reason: String },
}

/// The connection to the session's endpoint, beside the phase: a reconnect
/// keeps the conversation shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Up,
    Reconnecting,
}

/// Whether the session still runs on its server, beside the phase: it
/// ends on the session's exit (an agent that exited, or one hung up for
/// its ACP version, whose last state stays `Failed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionLife {
    Open,
    Ended,
}

/// Whether the session's thread has handed the zone the running session
/// (decision 2): until it has, nothing can be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionHandle {
    Starting,
    Running,
}

/// The facts about the session most of the model's concerns read (OpenSpec
/// change `agents-model-state-ownership`, decision 1): written only by
/// [`ChatModel`], through the writers named for the event that changes
/// them, and handed to a concern by reference.
#[derive(Debug, Clone)]
pub(super) struct Session {
    phase: AgentPhase,
    link: Link,
    life: SessionLife,
    /// Whether the session's thread handed over the running session
    /// ([`ChatModel::session_running`]); a respawn starts it over.
    handle: SessionHandle,
    turn: TurnState,
    activity: Activity,
    slot: Slot,
    /// The agent's conversation as the zone last knew it: the transcript's,
    /// kept while a new session's transcript has none yet.
    conversation: Option<Conversation>,
    /// The agent's own name, from the last `Ready` that gave one: the
    /// failure texts' (`agent_label`), never the title.
    agent_name: Option<String>,
    /// The agent's own turn, as the transcript last had it (OpenSpec change
    /// `agents-form-elicitation`, decision 14).
    agent_turn: AgentTurn,
    /// How the agent's own turn last ended, until a turn starts again:
    /// what the zone's status shows after it.
    agent_turn_end: Option<AgentTurnEnd>,
}

/// What applying a [`SessionCopy`] moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Moved {
    /// The turn of Brindle's prompt changed.
    pub turn: bool,
}

impl Session {
    /// A zone's session before anything is folded.
    pub(super) fn new() -> Self {
        Self {
            phase: AgentPhase::Connecting,
            link: Link::Up,
            life: SessionLife::Open,
            handle: SessionHandle::Starting,
            turn: TurnState::Idle,
            activity: Activity::Idle,
            slot: Slot::Empty,
            conversation: None,
            agent_name: None,
            agent_turn: AgentTurn::Idle,
            agent_turn_end: None,
        }
    }

    pub(super) fn phase(&self) -> &AgentPhase {
        &self.phase
    }

    pub(super) fn link(&self) -> Link {
        self.link
    }

    pub(super) fn life(&self) -> SessionLife {
        self.life
    }

    /// Whether the session can still report on a subagent: the agent's
    /// phase is live and the session open. Once it is lost, broken, or
    /// ended, no event will end a record that still reads running
    /// (`agents-subagent-spawn-line`, review S5).
    pub(super) fn reports(&self) -> bool {
        matches!(self.phase, AgentPhase::Live(_)) && self.life == SessionLife::Open
    }

    pub(super) fn handle(&self) -> SessionHandle {
        self.handle
    }

    pub(super) fn turn(&self) -> &TurnState {
        &self.turn
    }

    /// The transcript's activity, as copied (the zone's status reads
    /// [`ChatModel::activity`]).
    pub(super) fn activity(&self) -> Activity {
        self.activity
    }

    pub(super) fn slot(&self) -> &Slot {
        &self.slot
    }

    pub(super) fn conversation(&self) -> Option<&Conversation> {
        self.conversation.as_ref()
    }

    pub(super) fn agent_name(&self) -> Option<&str> {
        self.agent_name.as_deref()
    }

    pub(super) fn agent_turn(&self) -> AgentTurn {
        self.agent_turn
    }

    pub(super) fn agent_turn_end(&self) -> Option<AgentTurnEnd> {
        self.agent_turn_end
    }

    /// Whether a turn runs: Brindle's prompt's, or the agent's own
    /// (OpenSpec change `agents-form-elicitation`, decision 14).
    pub(super) fn turn_running(&self) -> bool {
        super::running(&self.turn) || !matches!(self.agent_turn, AgentTurn::Idle)
    }

    /// Takes an absorb's copy of the session's values: the turns and the
    /// activity; the agent's state, unless the phase is one no event moves
    /// (an unstarted, lost or broken session); the agent's name from a
    /// `Ready` that gives one; and the conversation, kept when the copy has
    /// none.
    pub(super) fn apply(&mut self, copy: SessionCopy) -> Moved {
        let (turn, agent_turn, activity, agent, conversation) = copy.into_parts();
        let moved = Moved { turn: turn != self.turn };
        if moved.turn {
            // A turn of Brindle's moved on: the agent's own turn's end no
            // longer says what the zone shows.
            self.agent_turn_end = None;
        }
        self.turn = turn;
        self.agent_turn_end = match (self.agent_turn, agent_turn) {
            (AgentTurn::Running, AgentTurn::Idle) => Some(AgentTurnEnd::Done),
            (AgentTurn::Stopping, AgentTurn::Idle) => Some(AgentTurnEnd::Stopped),
            (_, AgentTurn::Running | AgentTurn::Stopping) => None,
            (AgentTurn::Idle, AgentTurn::Idle) => self.agent_turn_end,
        };
        self.agent_turn = agent_turn;
        self.activity = activity;
        match &self.phase {
            AgentPhase::Connecting | AgentPhase::Live(_) => self.phase = AgentPhase::Live(agent),
            AgentPhase::NotStarted(_) | AgentPhase::Lost { .. } | AgentPhase::Broken { .. } => {}
        }
        if let AgentPhase::Live(AgentState::Ready { name: Some(name), .. }) = &self.phase {
            self.agent_name = Some(name.clone());
        }
        if let Some(conversation) = conversation {
            self.conversation = Some(conversation);
        }
        moved
    }

    /// A life event moved the phase.
    pub(super) fn set_phase(&mut self, phase: AgentPhase) {
        self.phase = phase;
    }

    pub(super) fn set_link(&mut self, link: Link) {
        self.link = link;
    }

    pub(super) fn set_life(&mut self, life: SessionLife) {
        self.life = life;
    }

    pub(super) fn set_handle(&mut self, handle: SessionHandle) {
        self.handle = handle;
    }

    pub(super) fn set_slot(&mut self, slot: Slot) {
        self.slot = slot;
    }

    /// The conversation the zone knew is no longer its own.
    pub(super) fn forget_conversation(&mut self) {
        self.conversation = None;
    }

    /// A respawn: the new session connects, open, on a link that is up,
    /// with no turn, an empty slot, and not yet handed over. The
    /// conversation, the agent's name and its own turn are kept.
    pub(super) fn start_over(&mut self) {
        self.phase = AgentPhase::Connecting;
        self.life = SessionLife::Open;
        self.link = Link::Up;
        self.turn = TurnState::Idle;
        self.slot = Slot::Empty;
        self.handle = SessionHandle::Starting;
    }

    /// Sets the turn alone, for a test that builds a phase and a turn the
    /// events wouldn't.
    #[cfg(test)]
    pub(super) fn set_turn(&mut self, turn: TurnState) {
        self.turn = turn;
    }
}

/// What a zone that can't take prompts says above its input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub text: String,
    /// Drawn as a destructive alert (else the default one).
    pub destructive: bool,
    /// The agent's own words (its message, or the end of its standard
    /// error), shown under the text.
    pub detail: Option<String>,
    /// A command to show on a line of its own in the monospace font (a
    /// Windows batch file's `cmd /c …` form).
    pub mono: Option<String>,
}

/// What the alert names: the agent (its name, else its profile's), the
/// profile's command and the endpoint.
#[derive(Debug, Clone, Copy)]
pub struct Names<'a> {
    pub agent: &'a str,
    pub command: &'a str,
    pub endpoint: &'a str,
}

/// The `cmd /c …` form a Windows batch file's spawn error suggests, from
/// the server's words (`… run it as \`cmd /c npx …\``).
fn batch_form(cause: &str) -> Option<String> {
    let rest = &cause[cause.find("`cmd /c ")? + 1..];
    Some(rest[..rest.find('`')?].to_string())
}

/// The alert for `phase` and the session's `life`, or none while the zone
/// works (design.md decision 13): the action, then the cause. The two
/// `Failed` rows differ only by `life`: ended, it is a version mismatch's,
/// never worded as an exit. A login is done from the zone when `logins`
/// (a method Brindle can run is offered, OpenSpec change `agents-login`
/// decision 6), else through the agent's own command line.
pub fn failure_text(phase: &AgentPhase, life: SessionLife, names: Names<'_>, logins: bool) -> Option<Alert> {
    let alert = |text: String, destructive, detail: Option<&str>| Alert {
        text,
        destructive,
        detail: detail.map(str::to_string).filter(|d| !d.is_empty()),
        mono: None,
    };
    let agent = names.agent;
    match phase {
        AgentPhase::Connecting => None,
        AgentPhase::NotStarted(StartFailure::NoServer(cause)) => {
            Some(alert(format!("Brindle could not start the agent {}: {cause}", names.command), true, None))
        }
        AgentPhase::NotStarted(StartFailure::Refused { command, cause }) => {
            let cause = named_place(cause, names.endpoint);
            Some(Alert {
                mono: batch_form(&cause),
                ..alert(format!("Brindle could not start the agent {command}: {cause}"), true, None)
            })
        }
        AgentPhase::NotStarted(StartFailure::TooOld { endpoint }) => Some(alert(too_old_text(endpoint), true, None)),
        // A login running says so on its row, not in an alert.
        AgentPhase::Live(
            AgentState::Starting { .. } | AgentState::Ready { .. } | AgentState::LoggingIn { .. } | AgentState::Choosing { .. },
        ) => match life {
            SessionLife::Open => None,
            SessionLife::Ended => {
                Some(alert(format!("the agent session on {} has ended", names.endpoint), true, None))
            }
        },
        AgentPhase::Live(AgentState::LoginRequired { message, .. }) if logins => {
            Some(alert(format!("{agent} needs you to log in."), false, Some(message)))
        }
        AgentPhase::Live(AgentState::LoginRequired { message, .. }) => Some(alert(
            format!(
                "{agent} needs you to log in. Log in through the agent's own command line, then open the profile again."
            ),
            false,
            Some(message),
        )),
        AgentPhase::Live(AgentState::Failed { message }) => match life {
            SessionLife::Open => {
                Some(alert(format!("Brindle's terminal server failed handling {agent}: {message}"), true, None))
            }
            SessionLife::Ended => Some(alert(format!("{agent} can't be used: {message}"), true, None)),
        },
        AgentPhase::Live(AgentState::Exited { code, stderr }) => {
            let text = match code {
                Some(code) => format!("{agent} exited with status {code}"),
                None => format!("{agent} was ended by a signal"),
            };
            Some(alert(text, true, Some(stderr)))
        }
        AgentPhase::Live(AgentState::Lost { message }) => {
            Some(alert(format!("{agent} was lost with its terminal server's holder"), true, Some(message)))
        }
        AgentPhase::Lost { reason } => {
            Some(alert(format!("the agent session on {} was lost: {reason}", names.endpoint), true, None))
        }
        AgentPhase::Broken { reason } => Some(alert(
            "Brindle can't show this agent session any more; attach it again from Attach Session…".into(),
            true,
            Some(reason),
        )),
    }
}

/// Why the prompt input takes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisabledWhy {
    NotStarted,
    /// The agent waits for a conversation to be chosen (OpenSpec change
    /// `agents-session-list`).
    Choosing,
    /// The agent needs a login, which the zone's login row offers.
    LoginRequired,
    /// The agent needs a login the zone can't run: it offers no method
    /// Brindle can (OpenSpec change `agents-login` decision 6).
    LoginElsewhere,
    LoggingIn,
    Failed,
    Exited,
    /// The agent was lost with the holder that ran it (`AgentState::Lost`).
    HolderLost,
    Lost,
    Broken,
    Reconnecting,
}

impl DisabledWhy {
    /// The prompt input's reason line.
    pub fn text(self) -> &'static str {
        match self {
            Self::NotStarted => "the agent didn't start",
            Self::Choosing => CHOOSING,
            Self::LoginRequired => NEEDS_LOGIN,
            Self::LoginElsewhere => {
                "the agent needs a login; log in through its own command line, then open the profile again"
            }
            Self::LoggingIn => LOGGING_IN,
            Self::Failed => "the agent can't be used",
            Self::Exited => EXITED,
            Self::HolderLost => HOLDER_LOST,
            Self::Lost => "the agent session was lost",
            Self::Broken => "Brindle can't show this agent session any more",
            Self::Reconnecting => "reconnecting to the terminal server",
        }
    }
}

pub(super) const HOLDER_LOST: &str = "the agent was lost with its holder";

/// What the prompt input's submit button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptStatus {
    /// Send (disabled by the component while the text is blank).
    Ready,
    /// A prompt is on its way.
    Submitted,
    /// A turn runs: the button stops it.
    Streaming,
    /// A prompt's attachments are on their way to the server (OpenSpec
    /// change `agents-prompt-images`, decision 6): `sent` bytes of
    /// `total`; the button stops the send. The turn is still idle.
    Sending { sent: u64, total: u64 },
    /// The zone is connecting, or its agent is starting (OpenSpec change
    /// `agents-fast-start`, decision 7): the input takes a prompt, which
    /// the server queues and sends once the agent is ready. The view draws
    /// it as `Ready`.
    Starting,
    Disabled(DisabledWhy),
}

impl PromptStatus {
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Submitted => "submitted",
            Self::Streaming => "streaming",
            Self::Sending { .. } => "sending",
            Self::Starting => "starting",
            Self::Disabled(_) => "disabled",
        }
    }
}

impl ChatModel {
    /// The session's start failed.
    pub fn not_started(&mut self, failure: StartFailure) -> Absorbed {
        let absorbed = self.life_event(|model| model.session.set_phase(AgentPhase::NotStarted(failure)));
        self.nothing_will_replay(absorbed)
    }

    /// Nothing will replay the session now: a prompt whose answer was lost
    /// with the link can't be told taken or not.
    fn nothing_will_replay(&mut self, absorbed: Absorbed) -> Absorbed {
        let replied = self.ledger.take_uncertain().map(|uncertain| self.settle_uncertain(uncertain, Some(Taken::CantTell)));
        Absorbed { replied, ..absorbed }
    }

    /// The session ended on its server (`EXIT`): the agent state shown
    /// stays the last folded.
    pub fn ended(&mut self) -> Absorbed {
        self.sent_unanswered();
        self.life_event(|model| model.session.set_life(SessionLife::Ended))
    }

    /// The session can't be got back.
    pub fn lost(&mut self, reason: impl Into<String>) -> Absorbed {
        let reason = reason.into();
        self.sent_unanswered();
        let absorbed = self.life_event(|model| model.session.set_phase(AgentPhase::Lost { reason }));
        self.nothing_will_replay(absorbed)
    }

    /// Brindle can't follow the session any more.
    pub fn broken(&mut self, reason: impl Into<String>) -> Absorbed {
        let reason = reason.into();
        self.sent_unanswered();
        let absorbed = self.life_event(|model| model.session.set_phase(AgentPhase::Broken { reason }));
        self.nothing_will_replay(absorbed)
    }

    /// An `AGENT_RESTART` went out as `request` (an [`Offer::Restart`]): the
    /// zone says the agent is starting until the server's events say more,
    /// and shows the ended agent again if it is refused.
    pub fn restarting(&mut self, request: RequestId) -> Absorbed {
        let was = match self.session.phase() {
            AgentPhase::Live(state) => state.clone(),
            AgentPhase::Connecting | AgentPhase::NotStarted(_) | AgentPhase::Lost { .. } | AgentPhase::Broken { .. } => {
                return Absorbed::default();
            }
        };
        self.ledger.sent(request, Sent::Restart { was });
        self.life_event(|model| {
            model.refusal = None;
            model.session.set_phase(AgentPhase::Live(AgentState::starting()));
        })
    }

    /// The zone continues its conversation in a new session (an
    /// [`Offer::Respawn`]): it connects again, keeping the conversation it
    /// shows until the new session's first events replace it
    /// ([`crate::agent::shared::AgentShared::start_over`]). The old
    /// session's requests, slot and uncertain prompt went with it, and so
    /// did the rows' and thoughts' toggles: the new log's entries take the
    /// same ids (decision 9). The new session isn't running until its
    /// thread says so.
    pub fn respawning(&mut self) -> Absorbed {
        let before = self.before();
        // What the updates marked is drawn first (OpenSpec change
        // `agents-absorb-cost`, decision 4).
        let mut splices = self.draw(Due::All);
        {
            let model = &mut *self;
            model.session.start_over();
            model.ledger.forget();
            model.refusal = None;
            model.early = super::prompt::Early::None;
            model.forget_enter();
            model.set_sheet(super::ZoneSheet::Closed);
            // A read on its way went with the old session, and a download
            // with it (`agents-sent-files`).
            model.sent.start_over();
            // A send in progress went with the old session's connection.
            model.outbox.end_send();
            // A choice made in the old conversation isn't the new one's
            // (`agents-option-memory`, decision 2).
            model.drop_chosen();
        }
        // A new conversation reuses the old one's ids (decision 9): the
        // list forgets its toggles and rows. The idle turn finishes the
        // tool calls that ran, and the old conversation's thoughts, still
        // shown, are drawn as the turn now says, as its rows are; the
        // working row's splice comes last.
        let (list, context) = self.list_in_context();
        splices.extend(list.new_log(&context));
        self.finish(before, splices, StatusFrom::Unchanged)
    }

    /// What the prompt input's button is, and whether it takes prompts.
    pub fn prompt_status(&self) -> PromptStatus {
        let disabled = |why| PromptStatus::Disabled(why);
        match self.session.phase() {
            AgentPhase::Connecting => PromptStatus::Starting,
            AgentPhase::NotStarted(_) => disabled(DisabledWhy::NotStarted),
            AgentPhase::Lost { .. } => disabled(DisabledWhy::Lost),
            AgentPhase::Broken { .. } => disabled(DisabledWhy::Broken),
            AgentPhase::Live(AgentState::Starting { .. }) => PromptStatus::Starting,
            AgentPhase::Live(AgentState::Choosing { .. }) => disabled(DisabledWhy::Choosing),
            AgentPhase::Live(AgentState::LoggingIn { .. }) => disabled(DisabledWhy::LoggingIn),
            AgentPhase::Live(AgentState::LoginRequired { .. }) if self.login.terminal().is_some() => {
                disabled(DisabledWhy::LoggingIn)
            }
            AgentPhase::Live(AgentState::LoginRequired { .. }) if self.logins_usable() => {
                disabled(DisabledWhy::LoginRequired)
            }
            AgentPhase::Live(AgentState::LoginRequired { .. }) => disabled(DisabledWhy::LoginElsewhere),
            AgentPhase::Live(AgentState::Failed { .. }) => disabled(DisabledWhy::Failed),
            AgentPhase::Live(AgentState::Exited { .. }) => disabled(DisabledWhy::Exited),
            AgentPhase::Live(AgentState::Lost { .. }) => disabled(DisabledWhy::HolderLost),
            AgentPhase::Live(AgentState::Ready { .. }) => match (self.session.life(), self.session.link()) {
                (SessionLife::Ended, _) => disabled(DisabledWhy::Exited),
                (SessionLife::Open, Link::Reconnecting) => disabled(DisabledWhy::Reconnecting),
                // Ready, but the session isn't handed over yet (decision 2).
                (SessionLife::Open, Link::Up) if self.session.handle() == SessionHandle::Starting => PromptStatus::Starting,
                (SessionLife::Open, Link::Up) if let Some((sent, total)) = self.sending() => {
                    PromptStatus::Sending { sent, total }
                }
                (SessionLife::Open, Link::Up) if self.in_flight() => PromptStatus::Submitted,
                (SessionLife::Open, Link::Up) if self.turn_running() => PromptStatus::Streaming,
                (SessionLife::Open, Link::Up) => PromptStatus::Ready,
            },
        }
    }

    /// The alert for the zone's phase, if any ([`failure_text`]).
    pub fn alert(&self, command: &str, endpoint: &str) -> Option<Alert> {
        let agent = self.agent_label();
        failure_text(self.session.phase(), self.session.life(), Names { agent: &agent, command, endpoint }, self.logins_usable())
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::transcript::NoticeLevel;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    fn copy(turn: TurnState, agent_turn: AgentTurn, agent: AgentState, conversation: Option<Conversation>) -> SessionCopy {
        SessionCopy::new(turn, agent_turn, Activity::Idle, agent, conversation)
    }

    fn ready_named(name: Option<&str>) -> AgentState {
        AgentState::Ready { name: name.map(str::to_string), version: None, steering: false }
    }

    /// OpenSpec change `agents-model-state-ownership`, decision 1: `apply`
    /// says when the turn of Brindle's prompt moved, and a moved turn ends
    /// what the agent's own turn's end said.
    #[test]
    fn applying_a_session_copy_says_whether_the_turn_moved() {
        let mut session = Session::new();
        let moved = session.apply(copy(TurnState::Working, AgentTurn::Idle, ready_named(None), None));
        assert_eq!(moved, Moved { turn: true });
        assert_eq!(session.turn(), &TurnState::Working);
        let moved = session.apply(copy(TurnState::Working, AgentTurn::Running, ready_named(None), None));
        assert_eq!(moved, Moved { turn: false });
        assert!(session.turn_running());
        session.apply(copy(TurnState::Working, AgentTurn::Idle, ready_named(None), None));
        assert_eq!(session.agent_turn_end(), Some(AgentTurnEnd::Done), "the agent's own turn ended");
        let moved = session.apply(copy(TurnState::Idle, AgentTurn::Idle, ready_named(None), None));
        assert_eq!(moved, Moved { turn: true });
        assert_eq!(session.agent_turn_end(), None, "a turn of Brindle's moved on");
        session.apply(copy(TurnState::Idle, AgentTurn::Stopping, ready_named(None), None));
        session.apply(copy(TurnState::Idle, AgentTurn::Idle, ready_named(None), None));
        assert_eq!(session.agent_turn_end(), Some(AgentTurnEnd::Stopped));
        assert!(!session.turn_running());
    }

    /// Decision 1: a copy with no conversation (a new session's log before
    /// its first) keeps the one the zone knew.
    #[test]
    fn a_copy_without_a_conversation_keeps_the_one_the_zone_knew() {
        use crate::agent::transcript::Continuation;
        let mut session = Session::new();
        let known = Conversation { title: Some("Old".into()), ..conversation(Continuation::Resume) };
        session.apply(copy(TurnState::Idle, AgentTurn::Idle, ready_named(None), Some(known.clone())));
        session.apply(copy(TurnState::Idle, AgentTurn::Idle, AgentState::starting(), None));
        assert_eq!(session.conversation(), Some(&known));
        session.forget_conversation();
        assert_eq!(session.conversation(), None);
    }

    /// Decision 1: the agent's name comes from a `Ready` that gives one and
    /// is kept through a `Ready` without one and an exit.
    #[test]
    fn a_ready_with_a_name_names_the_agent_and_an_exit_keeps_it() {
        let mut session = Session::new();
        assert_eq!(session.agent_name(), None);
        session.apply(copy(TurnState::Idle, AgentTurn::Idle, ready_named(Some("Fake Agent")), None));
        assert_eq!(session.agent_name(), Some("Fake Agent"));
        session.apply(copy(TurnState::Idle, AgentTurn::Idle, ready_named(None), None));
        assert_eq!(session.agent_name(), Some("Fake Agent"), "a Ready with no name");
        let exited = AgentState::Exited { code: Some(0), stderr: String::new() };
        session.apply(copy(TurnState::Idle, AgentTurn::Idle, exited.clone(), None));
        assert_eq!(session.phase(), &AgentPhase::Live(exited));
        assert_eq!(session.agent_name(), Some("Fake Agent"));
    }

    /// Decision 1: an unstarted, lost or broken session's phase is the
    /// zone's own, which no copy moves; a connecting or live one takes the
    /// copy's agent.
    #[test]
    fn a_copy_leaves_a_lost_broken_or_unstarted_phase_alone() {
        for phase in [
            AgentPhase::NotStarted(StartFailure::NoServer("no helper".into())),
            AgentPhase::Lost { reason: "gone".into() },
            AgentPhase::Broken { reason: "x".into() },
        ] {
            let mut session = Session::new();
            session.set_phase(phase.clone());
            session.apply(copy(TurnState::Working, AgentTurn::Idle, ready_named(Some("Fake Agent")), None));
            assert_eq!(session.phase(), &phase);
            assert_eq!(session.turn(), &TurnState::Working, "{phase:?}: the turn still follows");
            assert_eq!(session.agent_name(), None, "{phase:?}");
        }
        let mut session = Session::new();
        session.apply(copy(TurnState::Idle, AgentTurn::Idle, AgentState::starting(), None));
        assert_eq!(session.phase(), &AgentPhase::Live(AgentState::starting()), "connecting takes it");
    }

    /// Decision 13: a version mismatch's `Failed`, then the session's exit,
    /// stays `Live(Failed)` and is never worded as an exit.
    #[test]
    fn a_version_mismatch_stays_failed_after_the_session_ends() {
        let mut zone = Zone::new(None);
        let message = "the agent supports ACP versions 2; Brindle speaks 1";
        zone.feed(&[
            agent_state(AgentState::Failed { message: message.into() }),
            added(1, Entry::Notice { level: NoticeLevel::Warning, weight: crate::agent::transcript::NoticeWeight::Normal, text: "stderr tail".into() }),
        ]);
        zone.model.ended();
        assert_eq!(zone.model.phase(), &AgentPhase::Live(AgentState::Failed { message: message.into() }));
        assert_eq!(zone.model.life(), SessionLife::Ended);
        let alert = zone.model.alert("fake-acp", "this machine").unwrap();
        assert_eq!(alert.text, format!("Fake can't be used: {message}"));
        assert!(!alert.text.contains("exit"));
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.starts_with(&format!("--- agent zone=1 state=failed message={message:?} turn=idle")), "{dump}");
        assert!(dump.contains(" session=ended continue=none:not-ended\n"), "{dump}");
        assert_eq!(zone.model.prompt_status(), PromptStatus::Disabled(DisabledWhy::Failed));
    }

    /// Decision 13: each failure's alert, the action then the cause.
    #[test]
    fn each_failure_has_its_alert() {
        let names = Names { agent: "Fake Agent", command: "fake-acp", endpoint: "A8" };
        let text = |phase: AgentPhase, life| failure_text(&phase, life, names, false).map(|alert| alert.text);
        assert_eq!(text(AgentPhase::Connecting, SessionLife::Open), None);
        assert_eq!(text(AgentPhase::Live(AgentState::Ready { name: None, version: None, steering: false }), SessionLife::Open), None);
        assert_eq!(text(AgentPhase::Live(AgentState::starting()), SessionLife::Open), None);
        assert_eq!(
            text(AgentPhase::NotStarted(StartFailure::NoServer("no helper".into())), SessionLife::Open).unwrap(),
            "Brindle could not start the agent fake-acp: no helper"
        );
        assert_eq!(
            text(AgentPhase::NotStarted(StartFailure::TooOld { endpoint: "A8".into() }), SessionLife::Open).unwrap(),
            too_old_text("A8")
        );
        assert_eq!(
            text(AgentPhase::Live(AgentState::Failed { message: "bad".into() }), SessionLife::Open).unwrap(),
            "Brindle's terminal server failed handling Fake Agent: bad"
        );
        let exited = failure_text(
            &AgentPhase::Live(AgentState::Exited { code: Some(3), stderr: "boom".into() }),
            SessionLife::Ended,
            names,
            false,
        )
        .unwrap();
        assert_eq!((exited.text.as_str(), exited.detail.as_deref()), ("Fake Agent exited with status 3", Some("boom")));
        assert_eq!(
            text(AgentPhase::Live(AgentState::Exited { code: None, stderr: String::new() }), SessionLife::Ended).unwrap(),
            "Fake Agent was ended by a signal"
        );
        assert_eq!(
            text(AgentPhase::Lost { reason: "the holder crashed".into() }, SessionLife::Open).unwrap(),
            "the agent session on A8 was lost: the holder crashed"
        );
        assert_eq!(
            text(AgentPhase::Broken { reason: "x".into() }, SessionLife::Open).unwrap(),
            "Brindle can't show this agent session any more; attach it again from Attach Session…"
        );
        assert_eq!(
            text(AgentPhase::Live(AgentState::Ready { name: None, version: None, steering: false }), SessionLife::Ended).unwrap(),
            "the agent session on A8 has ended"
        );

        let cause = "npx is a batch file (C:/npx.cmd); run it as `cmd /c npx acp`";
        let refused = StartFailure::Refused { command: "npx".into(), cause: cause.into() };
        let alert = failure_text(&AgentPhase::NotStarted(refused), SessionLife::Open, names, false).unwrap();
        assert_eq!(alert.text, format!("Brindle could not start the agent npx: {cause}"));
        assert_eq!(alert.mono.as_deref(), Some("cmd /c npx acp"));
        assert!(alert.destructive);
        // A directory a person chose that is gone: the zone names its endpoint.
        let gone = StartFailure::Refused { command: "fake".into(), cause: "/srv/old isn't a directory here".into() };
        let alert = failure_text(&AgentPhase::NotStarted(gone), SessionLife::Open, names, false).unwrap();
        assert_eq!(alert.text, "Brindle could not start the agent fake: /srv/old isn't a directory on A8");
        let plain = StartFailure::Refused { command: "fake".into(), cause: "not found".into() };
        assert_eq!(failure_text(&AgentPhase::NotStarted(plain), SessionLife::Open, names, false).unwrap().mono, None);

        // `agents-login` decision 6: the two login texts.
        let login = AgentPhase::Live(AgentState::LoginRequired { message: "run agent login".into(), methods: Vec::new() });
        let elsewhere = failure_text(&login, SessionLife::Open, names, false).unwrap();
        assert_eq!(
            elsewhere.text,
            "Fake Agent needs you to log in. Log in through the agent's own command line, then open the profile again."
        );
        assert_eq!(elsewhere.detail.as_deref(), Some("run agent login"));
        assert!(!elsewhere.destructive);
        let here = failure_text(&login, SessionLife::Open, names, true).unwrap();
        assert_eq!((here.text.as_str(), here.detail.as_deref()), ("Fake Agent needs you to log in.", Some("run agent login")));
        let logging_in = AgentPhase::Live(AgentState::LoggingIn { method: "g".into(), name: "Google".into() });
        assert_eq!(failure_text(&logging_in, SessionLife::Open, names, true), None);
    }
}
