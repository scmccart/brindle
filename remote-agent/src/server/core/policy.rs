//! The server core's policies, as pure functions of what its loop gathers
//! (`fcis R1`): the handlers in `core.rs` and `core/` read their state,
//! call these, and apply what comes back. `now` is always an argument.
//!
//! - **Lifecycle** ([`Lifecycle`]): when clients are first accepted, the
//!   reconnect grace for adopted sessions' owners, and when the core exits.
//! - **Clients:** what a `HELLO` asks for ([`client_options`]), the holder
//!   protocols a `WELCOME` names ([`holder_protocols`]), and the marks a
//!   client's queue crosses ([`queue_mark`]).
//! - **Holders:** where waiting spawns go ([`placement`]), whether the
//!   holder the core started was reached ([`holder_reached`]), and whether
//!   an adopted holder drains ([`adoption`]).
//! - **Sessions:** what a client's leaving ([`gone_fate`]), a program's exit
//!   ([`exit_fate`]) and the end of the grace period ([`grace_fate`]) do to
//!   a session, which `ATTACH`es are refused ([`attach_refusal`]) and which
//!   sessions a returning owner gets back ([`returning`]).
//! - **Process info:** which sessions a look reads ([`look`]), and whether
//!   a foreground program changed ([`foreground_changed`]).
//! - **Agent sessions** (OpenSpec change `agents-sessions`): when one is
//!   checkpointed ([`agent_checkpoint_due`]), that its spawns go only to a
//!   holder that negotiated H1 3 ([`placement`] with
//!   [`SpawnMode::Pipes`]), and what a client below protocol 4 is refused
//!   ([`shown`], [`agent_request_refusal`], and [`attach_refusal`] and
//!   [`returning`] by the session's [`SessionKind`]). With change
//!   `agents-session-recovery`: what an agent's end does ([`end_fate`]),
//!   what a client's leaving and a `DETACH` do to an ended one
//!   ([`ended_gone_fate`], [`detach_ends`]), and which `AGENT_RESTART`s are
//!   refused ([`restart_refusal`]). With change `agents-log-paging`: how
//!   a checkpoint is written, whole or appended to what the holder stores
//!   ([`Stored`], [`agent_checkpoint_form`]), the budget of a replay's or
//!   a fetch's page ([`page_budget`]), and which `AGENT_FETCH`es are
//!   refused ([`agent_fetch_refusal`]). With change
//!   `agents-checkpoint-partial-line`: a line still arriving counts beside
//!   the base ([`SegmentSize`], [`live_after`]), and a holder that
//!   negotiated H1 3 is appended to whatever its build
//!   ([`holder_appends`]). With change `agents-shared-process`: the agent
//!   processes zones share ([`processes`]).

use std::fmt;
use std::time::{Duration, Instant};

use brindle_remote_protocol::client::{
    Hello, MAX_DIR_PATH, MAX_STARTING_OPTIONS, MAX_STARTING_TEXT, Policy, StartingOption, StartingValue, ToCore,
};
use brindle_remote_protocol::{MAX_FRAME_PAYLOAD_SIZE, RequestId, SessionId};
use brindle_remote_protocol::holder::{APPEND_PROTOCOL, MAX_CHECKPOINT_LEN, SpawnMode};
use brindle_term_core::directory::normal_dir;
use brindle_term_core::shell_integration::{PathStyle, is_absolute_path};
use brindle_term_core::status::is_text_control;
use brindle_transcript::PAGE_BYTES;

use super::clients::ClientToken;
use super::sessions::{CHECKPOINT_AFTER, Life, Ownership, RestartStage};
use crate::acp::checkpoint::{LineWritten, Written, WrittenChanges};
use crate::acp::reduce::{KeptValue, Moment, brought_refusal};
use super::{CLIENT_QUEUE_HIGH, CLIENT_QUEUE_LOW, MAX_LINGER, RECONNECT_GRACE, UNUSED_LIMIT};
use crate::pty::Foreground;
use crate::server::event_loop::Token;

/// Activity this recent at a look keeps the session flagged for the next.
pub(super) const ACTIVITY_SETTLE: Duration = Duration::from_millis(250);

/// A connection must send its first message within this long, and one that
/// hasn't yet keeps an unused core for no longer.
pub(super) const GREETING_LIMIT: Duration = Duration::from_secs(5);

/// Where the core is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    /// Adopting the holders found at startup: clients wait, so that
    /// returning clients find their sessions.
    Adopting,
    /// Accepting clients.
    Serving,
}

/// The core's lifecycle: when it starts accepting clients, the grace period
/// its adopted sessions' owners have to come back, and since when it has
/// had nothing to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Lifecycle {
    phase: Phase,
    /// While the owners of adopted sessions may still come back.
    grace_until: Option<Instant>,
    /// Since when it has been idle (nothing in [`Seen::busy`]).
    idle_since: Option<Instant>,
    /// [`Seen::greeting`] at the last tick.
    greeting: bool,
}

/// What the core's loop gathers for [`Lifecycle::tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Seen {
    /// The holders found at startup are adopted, or have had long enough.
    pub(super) startup_adopted: bool,
    /// Some adopted session's owner hasn't come back yet.
    pub(super) awaiting_owner: bool,
    /// It has sessions, clients, spawns waiting for a holder, or a holder
    /// starting.
    pub(super) busy: bool,
    /// A connection hasn't said yet what it is. It may be a client, so the
    /// core waits for it, but never longer than [`GREETING_LIMIT`] in all:
    /// connections that say nothing, or turn out to be a tool's (OpenSpec
    /// change `agents-mcp-server`), don't keep it however many come.
    pub(super) greeting: bool,
}

/// What a [`Lifecycle::tick`] tells the loop to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Tick {
    pub(super) accept: Accept,
    /// The grace period is over: adopted sessions whose owners didn't come
    /// back meet their [`grace_fate`].
    pub(super) end_grace: bool,
}

/// Whether the core starts accepting clients at this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Accept {
    No,
    /// From now on; with `grace`, the grace period started too.
    Now { grace: bool },
}

/// What is ending the core, for [`Lifecycle::should_exit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    No,
    /// A `STOP`: it exits once every session has ended.
    Stopping { sessions_left: bool },
    /// A `STEP_DOWN`: it exits at once, for the next core.
    SteppingDown,
}

/// Whether an exit that is due waits for the agent processes the core
/// still holds (OpenSpec change `agents-shared-process`, question 12): a
/// stop and an unused exit hang warm ones up and wait for their exits, or
/// their holder, left with a session and no core, would start a core for
/// them; a step-down hands them to the next core.
pub(super) fn exit_waits(ending: Ending, processes_held: bool) -> bool {
    processes_held
        && match ending {
            Ending::No | Ending::Stopping { .. } => true,
            Ending::SteppingDown => false,
        }
}

impl Lifecycle {
    /// A core that has just started: adopting, with no grace period, and
    /// not idle yet.
    pub(super) fn new() -> Self {
        Self {
            phase: Phase::Adopting,
            grace_until: None,
            idle_since: None,
            greeting: false,
        }
    }

    pub(super) fn accepting(&self) -> bool {
        match self.phase {
            Phase::Adopting => false,
            Phase::Serving => true,
        }
    }

    /// One turn of the loop at `now`. Clients are accepted once the startup
    /// adoption is done, and then, when an adopted session waits for its
    /// owner, the grace period of [`RECONNECT_GRACE`] starts. The grace
    /// period ends once. The idle time counts from the first tick at which
    /// the core isn't [`Seen::busy`].
    pub(super) fn tick(&mut self, now: Instant, seen: Seen) -> Tick {
        let accept = match self.phase {
            Phase::Adopting if seen.startup_adopted => {
                self.phase = Phase::Serving;
                let grace = seen.awaiting_owner;
                if grace {
                    self.grace_until = Some(now + RECONNECT_GRACE);
                }
                Accept::Now { grace }
            }
            Phase::Adopting | Phase::Serving => Accept::No,
        };
        let end_grace = self.grace_until.is_some_and(|until| now >= until);
        if end_grace {
            self.grace_until = None;
        }
        self.idle_since = match (seen.busy, self.idle_since) {
            (true, _) => None,
            (false, Some(since)) => Some(since),
            (false, None) => Some(now),
        };
        self.greeting = seen.greeting;
        Tick { accept, end_grace }
    }

    /// A holder found after startup gave the core sessions at `now`: their
    /// owners get a grace period of their own, which never shortens one
    /// already running. While the core is still adopting, the grace period
    /// that starts with accepting covers them.
    pub(super) fn holder_adopted(&mut self, now: Instant) {
        match self.phase {
            Phase::Adopting => {}
            Phase::Serving => {
                let until = now + RECONNECT_GRACE;
                self.grace_until = Some(self.grace_until.map_or(until, |grace| grace.max(until)));
            }
        }
    }

    /// Whether the core exits now: at once after a `STEP_DOWN`, once a
    /// `STOP` has ended every session, or after [`UNUSED_LIMIT`] idle, with
    /// [`GREETING_LIMIT`] more while a connection hasn't said what it is.
    pub(super) fn should_exit(&self, now: Instant, ending: Ending) -> bool {
        let limit = if self.greeting { UNUSED_LIMIT + GREETING_LIMIT } else { UNUSED_LIMIT };
        match ending {
            Ending::SteppingDown | Ending::Stopping { sessions_left: false } => true,
            Ending::Stopping { sessions_left: true } | Ending::No => {
                self.idle_since.is_some_and(|since| now.duration_since(since) >= limit)
            }
        }
    }
}

/// What a client's `HELLO` asked for, as the core grants it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ClientOptions {
    /// How long its `kill` sessions wait for it once its connection ends:
    /// its `linger_secs`, at most [`MAX_LINGER`].
    pub(super) linger: Duration,
    /// It is told of its sessions' foreground programs (`PROCESS`): it
    /// asked, and the connection speaks protocol 2 or later.
    pub(super) process_info: bool,
}

/// What a `HELLO` that negotiated `protocol` gets.
pub(super) fn client_options(protocol: u32, hello: &Hello) -> ClientOptions {
    ClientOptions {
        linger: Duration::from_secs(hello.linger_secs.into()).min(MAX_LINGER),
        process_info: protocol >= 2 && hello.process_info,
    }
}

/// The H1 versions a `WELCOME` names: those of the holders that have
/// welcomed the core (`None` for one that hasn't), each once, in order.
pub(super) fn holder_protocols(holders: impl IntoIterator<Item = Option<u32>>) -> Vec<u32> {
    let mut protocols: Vec<u32> = holders.into_iter().flatten().collect();
    protocols.sort_unstable();
    protocols.dedup();
    protocols
}

/// A mark a client's queue crossed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    /// Past [`CLIENT_QUEUE_HIGH`]: its sessions are paused in their holders.
    Pause,
    /// Back under [`CLIENT_QUEUE_LOW`]: they are resumed.
    Resume,
}

/// The mark a client's queue of `queued` bytes crossed, given whether it
/// was `over` its marks: it goes over past the high mark and stays over
/// until it is under the low one (`process R9`).
pub(super) fn queue_mark(over: bool, queued: usize) -> Option<Mark> {
    match over {
        false if queued > CLIENT_QUEUE_HIGH => Some(Mark::Pause),
        true if queued < CLIENT_QUEUE_LOW => Some(Mark::Resume),
        false | true => None,
    }
}

/// Whether the core reads and handles a client's frames, given whether its
/// queue is `over` its marks and whether a write to it `failed`
/// (OpenSpec change `agents-client-request-marks`): not while it is over,
/// so the answers to its own requests wait under the same marks as its
/// sessions' output (`process R9`); always once its write failed, since
/// what it sent before it went still counts (`process R10`).
pub(super) fn takes_frames(over: bool, failed: bool) -> bool {
    failed || !over
}

/// The first H1 version with sessions on plain pipes (`SPAWN_PIPES`).
pub(super) const PIPES_PROTOCOL: u32 = 3;

/// What [`placement`] reads of a holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HolderView<'a> {
    /// The build its files name; `None` when their name says none.
    pub(super) named: Option<&'a str>,
    pub(super) stage: Stage<'a>,
    /// The H1 version it negotiated, once it has welcomed the core.
    pub(super) protocol: Option<u32>,
}

/// How far the core has got with a holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage<'a> {
    /// Connected; its `WELCOME` hasn't come yet.
    Connected,
    /// It welcomed the core as a holder of `build`; its sessions'
    /// checkpoints and tails are still coming.
    Adopting { build: &'a str },
    /// It and its sessions are adopted.
    Adopted { build: &'a str },
}

impl HolderView<'_> {
    /// Whether it is of `build`: by its `WELCOME`, or before that by the
    /// name of its files.
    fn of_build(&self, build: &str) -> bool {
        match self.stage {
            Stage::Connected => self.named == Some(build),
            Stage::Adopting { build: own } | Stage::Adopted { build: own } => own == build,
        }
    }

    /// Whether spawns of `mode` may go to it: it is adopted, of `build`,
    /// and for pipe sessions it negotiated [`PIPES_PROTOCOL`] (a holder of
    /// the core's build always does; the check keeps a pipe spawn from
    /// ever reaching a holder that would drop it).
    fn takes_spawns(&self, build: &str, mode: SpawnMode) -> bool {
        let runs = match mode {
            SpawnMode::Pty => true,
            SpawnMode::Pipes | SpawnMode::Record => self
                .protocol
                .is_some_and(|protocol| protocol >= PIPES_PROTOCOL),
        };
        match self.stage {
            Stage::Adopted { build: own } => own == build && runs,
            Stage::Connected | Stage::Adopting { .. } => false,
        }
    }
}

/// Where the spawns waiting for a holder go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Placement {
    /// To this one of the holders given.
    Spawn(usize),
    /// The core starts a holder of its build.
    Start,
    /// They wait: a holder of the core's build hasn't welcomed it yet, or
    /// one is starting.
    Wait,
}

/// Where the core's waiting spawns of `mode` go: to the first adopted
/// holder of its `build` in `holders`' order (for [`SpawnMode::Pipes`],
/// one that negotiated [`PIPES_PROTOCOL`]), else they wait for one of its
/// build that is connected but hasn't welcomed the core yet, or for the
/// one `starting`; with neither, the core starts one.
pub(super) fn placement(
    holders: &[HolderView],
    build: &str,
    starting: bool,
    mode: SpawnMode,
) -> Placement {
    if let Some(index) = holders
        .iter()
        .position(|holder| holder.takes_spawns(build, mode))
    {
        return Placement::Spawn(index);
    }
    let coming = holders
        .iter()
        .any(|holder| holder.of_build(build) && holder.stage == Stage::Connected);
    if coming || starting {
        Placement::Wait
    } else {
        Placement::Start
    }
}

/// After the holder the core started said it was listening and the core
/// looked for it: whether a holder of `build` takes spawns or is still
/// being adopted. If not, the waiting spawns fail.
pub(super) fn holder_reached(holders: &[HolderView], build: &str) -> bool {
    holders.iter().any(|holder| {
        // A holder of the core's build runs both kinds of session.
        holder.takes_spawns(build, SpawnMode::Pty)
            || (holder.of_build(build) && !matches!(holder.stage, Stage::Adopted { .. }))
    })
}

/// What becomes of a holder that welcomed the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Adoption {
    /// It is of the core's build, and takes new sessions.
    Keep,
    /// It is of another build: told to `DRAIN`, it takes no new sessions
    /// and exits after its last one.
    Drain,
}

pub(super) fn adoption(holder_build: &str, core_build: &str) -> Adoption {
    if holder_build == core_build {
        Adoption::Keep
    } else {
        Adoption::Drain
    }
}

/// What becomes of a session whose client's connection ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    HangUp,
    /// It keeps running this long, waiting for its client to come back.
    Linger(Duration),
    /// It keeps running with no client.
    Keep,
}

/// A client's connection ended: its `detach` sessions keep running, and its
/// `kill` sessions are hung up, or wait for it the `linger` it asked for.
/// A `kill` session still `starting` is hung up even then: its client never
/// learns of it.
pub(super) fn gone_fate(policy: Policy, starting: bool, linger: Duration) -> Fate {
    match policy {
        Policy::Kill if linger.is_zero() || starting => Fate::HangUp,
        Policy::Kill => Fate::Linger(linger),
        Policy::Detach => Fate::Keep,
    }
}

/// What a session's program exiting does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExitFate {
    /// Its owner may still come back, so the exit is kept for it.
    KeepForOwner,
    /// Its client, if it has one, is told (after the replay it waits for,
    /// if any), and the session is gone.
    Report,
}

/// An adopted or lingering session whose owner may still come back keeps
/// its exit for it, unless it was hung up: then the hang-up ended it.
pub(super) fn exit_fate(ownership: &Ownership, life: &Life) -> ExitFate {
    if ownership.owner_may_return() && !life.is_hung_up() {
        ExitFate::KeepForOwner
    } else {
        ExitFate::Report
    }
}

/// What the end of the grace period does to an adopted session whose
/// owner didn't come back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GraceFate {
    /// Its program exited meanwhile: it is forgotten.
    Forget,
    /// A `kill` session: hung up.
    HangUp,
    /// A `detach` session: it keeps running with no client.
    LeaveDetached,
}

/// What an agent session's agent ending (exiting, or lost with its holder)
/// does (OpenSpec change `agents-session-recovery`, decision 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EndFate {
    /// The session stays, ended ([`Life::AgentEnded`]), for its client to
    /// continue the conversation, or for its owner to come back to.
    Keep,
    /// As [`ExitFate::KeepForOwner`]: only the exit is kept, for the owner.
    KeepForOwner,
    /// As [`ExitFate::Report`].
    Report,
}

/// What an agent session's end does: one that can be `continuable` and
/// isn't being hung up is kept while a client has it attached or its owner
/// may come back; any other ends as [`exit_fate`] says.
pub(super) fn end_fate(ownership: &Ownership, life: &Life, continuable: bool) -> EndFate {
    let wanted = ownership.client().is_some() || ownership.owner_may_return();
    if continuable && wanted && !life.is_hung_up() {
        return EndFate::Keep;
    }
    match exit_fate(ownership, life) {
        ExitFate::KeepForOwner => EndFate::KeepForOwner,
        ExitFate::Report => EndFate::Report,
    }
}

/// What a client's connection ending does to an ended agent session
/// ([`Life::AgentEnded`]): it waits for a lingering client, as a running
/// `kill` session does, and otherwise ends ([`Fate::HangUp`]), since only
/// an owner that may come back keeps one (decision 3).
pub(super) fn ended_gone_fate(policy: Policy, linger: Duration) -> Fate {
    match gone_fate(policy, false, linger) {
        Fate::Linger(linger) => Fate::Linger(linger),
        Fate::HangUp | Fate::Keep => Fate::HangUp,
    }
}

/// Whether a client's `DETACH` ends the session rather than leaving it
/// detached: an ended agent session's does (decision 3), since no one is
/// left to continue it.
pub(super) fn detach_ends(life: &Life) -> bool {
    match life {
        Life::AgentEnded { .. } => true,
        Life::Starting { .. }
        | Life::Restarting { .. }
        | Life::Running { .. }
        | Life::HungUp { .. }
        | Life::ExitedAwaitingOwner { .. } => false,
    }
}

/// Why an `AGENT_RESTART` is refused once the client and its protocol are
/// vetted; its text is the `ERROR`'s, after the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RestartRefusal {
    /// The agent runs, or is starting.
    NotEnded,
    /// The conversation can't be continued (unreachable while [`end_fate`]
    /// ends such sessions).
    CannotContinue,
    NoCommand,
}

impl fmt::Display for RestartRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotEnded => f.write_str("the agent hasn't ended"),
            Self::CannotContinue => f.write_str("the agent can't continue this conversation"),
            Self::NoCommand => f.write_str("AGENT_RESTART needs a command"),
        }
    }
}

/// Why an `AGENT_RESTART` of `command` for a session in `life` is refused:
/// only an ended agent whose conversation is `continuable`, or a running
/// one that `needs_login` (OpenSpec change `agents-login`, decision 8), is
/// started again, and it needs a command.
pub(super) fn restart_refusal(
    life: &Life,
    continuable: bool,
    needs_login: bool,
    command: &str,
) -> Option<RestartRefusal> {
    match life {
        Life::AgentEnded { .. } if !continuable => return Some(RestartRefusal::CannotContinue),
        Life::AgentEnded { .. } => {}
        Life::Running { .. } if needs_login => {}
        Life::Starting { .. }
        | Life::Restarting { .. }
        | Life::Running { .. }
        | Life::HungUp { .. }
        | Life::ExitedAwaitingOwner { .. } => return Some(RestartRefusal::NotEnded),
    }
    command
        .trim()
        .is_empty()
        .then_some(RestartRefusal::NoCommand)
}

pub(super) fn grace_fate(policy: Policy, life: &Life) -> GraceFate {
    match (life, policy) {
        (
            Life::ExitedAwaitingOwner { .. } | Life::AgentEnded { .. },
            Policy::Kill | Policy::Detach,
        ) => GraceFate::Forget,
        (
            Life::Starting { .. } | Life::Restarting { .. } | Life::Running { .. } | Life::HungUp { .. },
            Policy::Kill,
        ) => GraceFate::HangUp,
        (
            Life::Starting { .. } | Life::Restarting { .. } | Life::Running { .. } | Life::HungUp { .. },
            Policy::Detach,
        ) => GraceFate::LeaveDetached,
    }
}

/// What a holder's loss does to one of its sessions (OpenSpec change
/// `agents-process-lifecycle`, decision 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LostFate {
    /// It isn't in the holder (an ended agent, a restart not placed):
    /// nothing to do.
    Unheld,
    /// A placed restart for an attached client: back to waiting, placed
    /// again.
    PlaceAgain,
    /// A placed restart otherwise: the agent ends again, lost.
    EndRestart,
    /// A new spawn for an attached client: removed and queued again (an
    /// empty holder exits, and may not have read it).
    Requeue,
    /// A new spawn with no client: removed.
    Forget,
    /// An exit kept for its owner: the holder already reported it, and
    /// its loss changes nothing (an agent's exit adopted with the holder
    /// and not yet stepped is stepped now, with its code).
    KeepExit,
    /// A running agent: its log says it is lost, then [`after_loss`].
    AgentLost,
    /// A terminal with its client attached: its replay, then `EXIT` with
    /// `lost`.
    ReportLost,
    /// A terminal with no client: an owner that may return ([`exit_fate`])
    /// is told then that it was lost.
    LostAway,
}

/// What a holder's loss does to a session in `life` of `kind`, whose
/// client is `attached` or not.
pub(super) fn lost_fate(life: &Life, kind: SessionKind, attached: bool) -> LostFate {
    match life {
        Life::AgentEnded { .. }
        | Life::Restarting {
            stage: RestartStage::Waiting,
            ..
        } => LostFate::Unheld,
        Life::Restarting {
            stage: RestartStage::Placed { hung_up: false },
            ..
        } if attached => LostFate::PlaceAgain,
        Life::Restarting {
            stage: RestartStage::Placed { .. },
            ..
        } => LostFate::EndRestart,
        Life::Starting { .. } if attached => LostFate::Requeue,
        Life::Starting { .. } => LostFate::Forget,
        Life::ExitedAwaitingOwner { .. } => LostFate::KeepExit,
        Life::Running { .. } | Life::HungUp { .. } => {
            match kind {
                SessionKind::Agent => LostFate::AgentLost,
                SessionKind::Terminal if attached => LostFate::ReportLost,
                SessionKind::Terminal => LostFate::LostAway,
            }
        }
    }
}

/// What follows an agent's loss once its log says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AfterLoss {
    /// Kept, ended, for its conversation ([`EndFate::Keep`]).
    Keep,
    /// Its attached client is told it was lost.
    ReportLost,
    /// As [`LostFate::LostAway`].
    LostAway,
}

/// The second half of [`LostFate::AgentLost`]: an agent that can continue
/// is kept as [`end_fate`] says; otherwise its client is told it was lost,
/// now or, when it is away and may return, then.
pub(super) fn after_loss(ownership: &Ownership, life: &Life, continuable: bool) -> AfterLoss {
    match end_fate(ownership, life, continuable) {
        EndFate::Keep => AfterLoss::Keep,
        EndFate::KeepForOwner | EndFate::Report if ownership.client().is_some() => {
            AfterLoss::ReportLost
        }
        EndFate::KeepForOwner | EndFate::Report => AfterLoss::LostAway,
    }
}

/// The first client protocol with agent sessions.
pub(super) const AGENT_PROTOCOL: u32 = 4;

/// What a session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionKind {
    /// A program on a PTY, with an emulator in the core.
    Terminal,
    /// An ACP agent on plain pipes, with its transcript in the core.
    Agent,
}

/// Whether a client on `protocol` is shown sessions of `kind`: listed,
/// given back when it returns, attachable. Below [`AGENT_PROTOCOL`] it
/// knows nothing of agent sessions (decision 9), so they don't exist for
/// it; `KILL` and `STOP` still end them, as any session.
pub(super) fn shown(kind: SessionKind, protocol: u32) -> bool {
    match kind {
        SessionKind::Terminal => true,
        SessionKind::Agent => protocol >= AGENT_PROTOCOL,
    }
}

/// When the core checkpoints an agent session (decision 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AgentCheckpoint {
    /// After `acp::reduce::step`, with the moment it asked to checkpoint
    /// at: a start, a request about to be written (a prompt's entry and
    /// id reach the holder before its bytes), a turn's end, a change of
    /// the queue slot, a permission request arriving or answered, the agent
    /// stopping.
    Stepped(Option<Moment>),
    /// The core is about to step down for an upgrade.
    StepDown,
    /// The session's client detached it.
    Detach,
}

/// Whether an agent session with `since` bytes of stdout fed since its
/// last checkpoint is checkpointed now: at every moment the reducer names,
/// before a step-down and on a detach, and otherwise past
/// [`CHECKPOINT_AFTER`] (512 KiB), as a terminal is.
pub(super) fn agent_checkpoint_due(at: AgentCheckpoint, since: u64) -> bool {
    match at {
        AgentCheckpoint::Stepped(Some(
            Moment::Started
            | Moment::BeforeRequest
            | Moment::TurnEnded
            | Moment::QueueChanged
            | Moment::Permission
            | Moment::Question
            | Moment::AgentTurn
            | Moment::Stopped
            | Moment::Login
            | Moment::Answered
            | Moment::Dismissed
            | Moment::Read
            | Moment::Rewound
            | Moment::Tools
            | Moment::RemoteControl
            | Moment::Rules,
        ))
        | AgentCheckpoint::StepDown
        | AgentCheckpoint::Detach => true,
        AgentCheckpoint::Stepped(None) => since > CHECKPOINT_AFTER,
    }
}

/// What an agent session's holder stores of its checkpoint, as far as the
/// core knows (OpenSpec change `agents-log-paging`, decision 9). Kept on
/// the core's `Agent` only: a core restart starts again at `Unknown`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stored {
    /// Nothing written to this holder session yet, an adopted session, a
    /// restarted one, or the holder sent an `ERROR` naming the session:
    /// only a whole checkpoint is safe.
    Unknown,
    /// A base of `base` bytes (header included), then `appended` bytes of
    /// segments, the last numbered `seq`; `written` is what those records
    /// leave for the next segment (`agents-checkpoint-deltas` decision 5).
    /// `live` is the bytes of the line still arriving that the segments
    /// hold, not counting any of it in the base, so `live <= appended`
    /// (`agents-checkpoint-partial-line` decision 2). It is refreshed on
    /// every append ([`Stored::appended`], by [`live_after`]) and is 0
    /// after a whole checkpoint ([`Stored::whole`]).
    Known {
        base: u64,
        appended: u64,
        live: u64,
        seq: u32,
        written: Written,
    },
}

/// What [`agent_checkpoint_form`] and [`Stored::appended`] read of an
/// encoded segment: its length, and what it wrote of the partial line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SegmentSize {
    pub(super) len: u64,
    pub(super) line: LineWritten,
}

/// The bytes of the line still arriving that the segments hold, after
/// appending one that wrote `line` to segments holding `live` of it: a
/// segment that doesn't continue the line leaves the old line's bytes
/// dead (`agents-checkpoint-partial-line` decision 3).
pub(super) fn live_after(live: u64, line: LineWritten) -> u64 {
    match line {
        LineWritten::None => 0,
        LineWritten::Whole { len } => len,
        LineWritten::Continued { added } => live.saturating_add(added),
    }
}

impl Stored {
    /// The sequence number the next segment takes.
    pub(super) fn next_seq(&self) -> u32 {
        match self {
            Self::Unknown => 1,
            Self::Known { seq, .. } => seq.saturating_add(1),
        }
    }

    /// After a whole checkpoint of `len` bytes, which left `written`: the
    /// base holds the partial line, so no segment holds any of it.
    pub(super) fn whole(len: u64, written: Written) -> Self {
        Self::Known {
            base: len,
            appended: 0,
            live: 0,
            seq: 0,
            written,
        }
    }

    /// After `segment`, which wrote `changes`, is appended; `Unknown` stays
    /// so.
    pub(super) fn appended(self, segment: SegmentSize, changes: WrittenChanges) -> Self {
        match self {
            Self::Unknown => Self::Unknown,
            Self::Known {
                base,
                appended,
                live,
                seq,
                mut written,
            } => {
                written.apply(changes);
                let appended = appended.saturating_add(segment.len);
                Self::Known {
                    base,
                    appended,
                    live: live_after(live, segment.line).min(appended),
                    seq: seq.saturating_add(1),
                    written,
                }
            }
        }
    }
}

/// How a due agent checkpoint is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CheckpointForm {
    /// A header and a base: `CHECKPOINT_BEGIN`, replacing what is stored.
    Whole,
    /// One segment record: `CHECKPOINT_APPEND`, added to what is stored.
    Append,
}

/// Whether a holder takes appended agent checkpoints
/// (`agents-checkpoint-partial-line` decision 3), whatever its build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HolderAppends {
    /// It negotiated H1 [`APPEND_PROTOCOL`] or later, which has
    /// `CHECKPOINT_APPEND`.
    Takes,
    /// It hasn't welcomed the core, or negotiated below H1 3.
    WholeOnly,
}

/// Whether a holder driven in H1 `protocol` (`None` before its
/// `WELCOME`) takes appended checkpoints.
pub(super) fn holder_appends(protocol: Option<u32>) -> HolderAppends {
    if protocol.is_some_and(|protocol| protocol >= APPEND_PROTOCOL) {
        HolderAppends::Takes
    } else {
        HolderAppends::WholeOnly
    }
}

/// Whether `events`, the main log's since the last checkpoint, trimmed it,
/// which makes the next checkpoint whole, so what is stored shrinks with
/// the log. A subagent log's trim or cut isn't asked about: with 64
/// subagents streaming, one short log or another trims all the time, and
/// each whole checkpoint would write every log again (OpenSpec change
/// `agents-breadcrumb-menus`, decision 6). A segment carries it as any
/// event, and [`chain_form`] bounds what stays stored beside it.
pub(super) fn trims_main(events: &[brindle_transcript::Event]) -> bool {
    events.iter().any(|event| matches!(event, brindle_transcript::Event::Trimmed { .. }))
}

/// Whether a segment is worth encoding for a checkpoint due `at`: what is
/// stored is known, it isn't a step-down, nothing was trimmed since, and
/// the holder takes appends (any build that negotiated H1 3). Otherwise
/// the checkpoint is whole whatever the segment's length.
pub(super) fn agent_appendable(
    stored: &Stored,
    at: AgentCheckpoint,
    trimmed: bool,
    holder: HolderAppends,
) -> bool {
    let known = match stored {
        Stored::Unknown => false,
        Stored::Known { .. } => true,
    };
    let stepping_down = match at {
        AgentCheckpoint::StepDown => true,
        AgentCheckpoint::Stepped(_) | AgentCheckpoint::Detach => false,
    };
    let takes = match holder {
        HolderAppends::Takes => true,
        HolderAppends::WholeOnly => false,
    };
    known && !stepping_down && !trimmed && takes
}

/// How an agent checkpoint due `at` is written (`agents-log-paging`
/// decision 9, `agents-checkpoint-partial-line` decision 2): appended when
/// [`agent_appendable`] and the segment (`None` when none was encoded or
/// it was too large) keeps both of these, whole otherwise:
///
/// - the segments' overhead, what they hold beyond the line still
///   arriving, no larger than the base and that line together
///   (`appended' - live' <= base + live'`), so the stored chain stays
///   within about twice what a whole checkpoint written now would hold,
///   and a line's own bytes never make it whole;
/// - the whole blob within [`MAX_CHECKPOINT_LEN`].
pub(super) fn agent_checkpoint_form(
    stored: &Stored,
    at: AgentCheckpoint,
    segment: Option<SegmentSize>,
    trimmed: bool,
    holder: HolderAppends,
) -> CheckpointForm {
    if !agent_appendable(stored, at, trimmed, holder) {
        return CheckpointForm::Whole;
    }
    let (&Stored::Known { base, appended, live, .. }, Some(segment)) = (stored, segment) else {
        return CheckpointForm::Whole;
    };
    chain_form(base, appended, live, segment)
}

/// The size rule a stored base of `base` bytes and `appended` bytes of
/// segments, `live` of them a line still arriving, keeps when `segment`
/// is appended (`agents-checkpoint-partial-line` decision 2): an append
/// while the segments' overhead stays within the base and the live line,
/// and the whole chain within [`MAX_CHECKPOINT_LEN`]. An agent session's
/// checkpoint and a process's connection checkpoint both follow it.
pub(super) fn chain_form(base: u64, appended: u64, live: u64, segment: SegmentSize) -> CheckpointForm {
    let segments = appended.saturating_add(segment.len);
    let live = live_after(live, segment.line).min(segments);
    let overhead = segments.saturating_sub(live);
    if overhead > base.saturating_add(live) || base.saturating_add(segments) > MAX_CHECKPOINT_LEN {
        CheckpointForm::Whole
    } else {
        CheckpointForm::Append
    }
}

/// The page a replay or a fetch sends, in bytes of entries: what the
/// client `asked` for (`ATTACH.page`, `AGENT_FETCH.max_bytes`), at most
/// [`PAGE_BYTES`], which is also the budget when it asked nothing
/// (decision 5). Even 0 gives the newest entry.
pub(super) fn page_budget(asked: Option<u32>) -> usize {
    asked.map_or(PAGE_BYTES, |asked| {
        usize::try_from(asked).map_or(PAGE_BYTES, |asked| asked.min(PAGE_BYTES))
    })
}

/// What [`agent_fetch_refusal`] reads of the session a fetch names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FetchView {
    pub(super) kind: SessionKind,
    /// It is attached to the client that fetches.
    pub(super) attached_here: bool,
    /// That client still waits for its replay (an adoption's rebuild
    /// included).
    pub(super) replay_pending: bool,
}

/// Why an `AGENT_FETCH` is refused; its text is the `ERROR`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FetchRefusal {
    NoSession(SessionId),
    NotAgent(SessionId),
    NotAttached(SessionId),
    ReplayPending(SessionId),
}

impl fmt::Display for FetchRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSession(id) => write!(f, "no session {id}"),
            Self::NotAgent(id) => write!(f, "session {id} isn't an agent session"),
            Self::NotAttached(id) => write!(f, "session {id} isn't attached to this client"),
            Self::ReplayPending(id) => write!(f, "session {id}'s replay hasn't ended"),
        }
    }
}

/// Why a client can't fetch from session `id` (`session`, if there is
/// one): only the client it is attached to may, once that client has its
/// replay (decision 5). A fetch reads the core's log, so the agent's phase
/// doesn't matter. Its protocol is `handle_client`'s gate's
/// ([`agent_request`]).
pub(super) fn agent_fetch_refusal(
    id: SessionId,
    session: Option<FetchView>,
) -> Option<FetchRefusal> {
    let Some(session) = session else {
        return Some(FetchRefusal::NoSession(id));
    };
    match session.kind {
        SessionKind::Terminal => return Some(FetchRefusal::NotAgent(id)),
        SessionKind::Agent => {}
    }
    if !session.attached_here {
        return Some(FetchRefusal::NotAttached(id));
    }
    session.replay_pending.then_some(FetchRefusal::ReplayPending(id))
}

/// What the core answers a start whose required directory (`cwd_required`,
/// on `SPAWN` or `SPAWN_AGENT`) `wanted` isn't a directory here: the text
/// the client sent, without control characters and cut to 200 characters,
/// which the client rewords to name its host.
pub(super) fn not_a_directory(wanted: Option<&str>) -> String {
    let shown: String = wanted.unwrap_or_default().chars().filter(|c| !c.is_control()).take(200).collect();
    format!("{shown} isn't a directory here")
}

/// Why a `SPAWN_AGENT` of `command` with starting values `options` is
/// refused before anything starts: an agent session has no login-shell
/// default, so it needs a command, and its starting values keep the
/// protocol's bounds (OpenSpec change `agents-option-defaults`, decision
/// 11), as do the `kept` values its conversation brings (OpenSpec change
/// `agents-option-restore-fresh`, decision 7).
pub(super) fn agent_spawn_refusal(command: &str, options: &[StartingOption], kept: &[KeptValue]) -> Option<&'static str> {
    if command.trim().is_empty() {
        return Some("an agent session needs a command");
    }
    // The values a continued conversation brings (`agents-option-restore-fresh`,
    // decision 7).
    if let Some(why) = brought_refusal(kept) {
        return Some(why);
    }
    if options.len() > MAX_STARTING_OPTIONS {
        return Some("a session takes at most 32 starting values");
    }
    let texts = || {
        options.iter().flat_map(|wanted| {
            let text = match &wanted.value {
                StartingValue::Text { text } => Some(text.as_str()),
                StartingValue::Flag { .. } => None,
            };
            std::iter::once(wanted.option.as_str()).chain(text)
        })
    };
    if options.iter().any(|wanted| wanted.option.is_empty()) {
        Some("a starting value needs an option")
    } else if texts().any(|text| text.len() > MAX_STARTING_TEXT) {
        Some("a starting value's option or text is over 1 KiB")
    } else if texts().any(|text| text.chars().any(char::is_control)) {
        Some("a starting value's option or text holds a control character")
    } else {
        None
    }
}

/// A client protocol 4 message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AgentRequest {
    Spawn,
    Prompt,
    Cancel,
    Permission,
    Unqueue,
    Resend,
    /// `AGENT_SEND_NOW` (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`).
    SendNow,
    /// `AGENT_REMOTE` (OpenSpec change `agents-remote-control`).
    RemoteControl,
    /// `AGENT_RULES` (OpenSpec change `agents-permission-rules`).
    Rules,
    /// `AGENT_RULES_PAUSE` (`agents-permission-rules`).
    RulesPause,
    /// `AGENT_RULE_TRY` (`agents-permission-rules`).
    RuleTry,
    Restart,
    Login,
    Fetch,
    List,
    Choose,
    /// `AGENT_SET_OPTION` (OpenSpec change `agents-commands`).
    SetOption,
    /// `AGENT_UPLOAD_BEGIN` (OpenSpec change `agents-prompt-images`).
    UploadBegin,
    /// `AGENT_UPLOAD_CHUNK` (`agents-prompt-images`).
    UploadChunk,
    /// `AGENT_UPLOAD_END` (`agents-prompt-images`).
    UploadEnd,
    /// `AGENT_READ_ATTACHMENT` (`agents-prompt-context`).
    ReadAttachment,
    /// `AGENT_FIND_FILES` (`agents-file-mentions`).
    FindFiles,
    /// `AGENT_SET_TITLE` (OpenSpec change `agents-session-info`).
    SetTitle,
    /// `AGENT_DISMISS_PLAN` (OpenSpec change `agents-plans`).
    DismissPlan,
    /// `FIND_DIRS` (OpenSpec change `agents-directory-picker`).
    FindDirs,
    /// `AGENT_RETRY` (OpenSpec change `agents-air-extensions`).
    Retry,
    /// `AGENT_CLEAR` (OpenSpec change `agents-clear-rename`).
    Clear,
    /// `AGENT_REPLY` (OpenSpec change `agents-form-elicitation`).
    Reply,
    /// `USAGE` (OpenSpec change `agents-usage-ledger`).
    Usage,
    /// `AGENT_REWIND` (OpenSpec change `agents-air-session-management`).
    Rewind,
    /// `AGENT_FORK` (`agents-air-session-management`).
    Fork,
    /// `AGENT_ARCHIVE` (`agents-air-session-management`).
    Archive,
    /// `AGENT_RENAME` (`agents-air-session-management`).
    Rename,
    /// `AGENT_WATCH` (OpenSpec change `agents-air-background-work`).
    Watch,
    /// `AGENT_STOP_TASK` (`agents-air-background-work`).
    StopTask,
    /// `AGENT_GOAL` (`agents-air-background-work`).
    Goal,
    /// `QUOTA_READ` (OpenSpec change `agents-quota-status`).
    QuotaRead,
    /// `GIT_STATUS` (OpenSpec change `agents-git-status`).
    GitStatus,
}

impl AgentRequest {
    fn name(self) -> &'static str {
        match self {
            Self::Spawn => "SPAWN_AGENT",
            Self::Prompt => "AGENT_PROMPT",
            Self::Cancel => "AGENT_CANCEL",
            Self::Permission => "AGENT_PERMISSION",
            Self::Unqueue => "AGENT_UNQUEUE",
            Self::Resend => "AGENT_RESEND",
            Self::SendNow => "AGENT_SEND_NOW",
            Self::RemoteControl => "AGENT_REMOTE",
            Self::Rules => "AGENT_RULES",
            Self::RulesPause => "AGENT_RULES_PAUSE",
            Self::RuleTry => "AGENT_RULE_TRY",
            Self::Restart => "AGENT_RESTART",
            Self::Login => "AGENT_LOGIN",
            Self::Fetch => "AGENT_FETCH",
            Self::List => "AGENT_LIST",
            Self::Choose => "AGENT_CHOOSE",
            Self::SetOption => "AGENT_SET_OPTION",
            Self::UploadBegin => "AGENT_UPLOAD_BEGIN",
            Self::UploadChunk => "AGENT_UPLOAD_CHUNK",
            Self::UploadEnd => "AGENT_UPLOAD_END",
            Self::ReadAttachment => "AGENT_READ_ATTACHMENT",
            Self::FindFiles => "AGENT_FIND_FILES",
            Self::SetTitle => "AGENT_SET_TITLE",
            Self::DismissPlan => "AGENT_DISMISS_PLAN",
            Self::FindDirs => "FIND_DIRS",
            Self::Retry => "AGENT_RETRY",
            Self::Clear => "AGENT_CLEAR",
            Self::Reply => "AGENT_REPLY",
            Self::Usage => "USAGE",
            Self::Rewind => "AGENT_REWIND",
            Self::Fork => "AGENT_FORK",
            Self::Archive => "AGENT_ARCHIVE",
            Self::Rename => "AGENT_RENAME",
            Self::Watch => "AGENT_WATCH",
            Self::StopTask => "AGENT_STOP_TASK",
            Self::Goal => "AGENT_GOAL",
            Self::QuotaRead => "QUOTA_READ",
            Self::GitStatus => "GIT_STATUS",
        }
    }
}

/// An agent message on a connection below [`AGENT_PROTOCOL`]; its text is
/// the `ERROR`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NeedsAgentProtocol(AgentRequest);

impl fmt::Display for NeedsAgentProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} needs client protocol {AGENT_PROTOCOL}", self.0.name())
    }
}

/// Why a client on `protocol` can't send `request`: only a connection
/// that negotiated [`AGENT_PROTOCOL`] may (`process R5`; a correct client
/// below it never sends one).
pub(super) fn agent_request_refusal(
    protocol: u32,
    request: AgentRequest,
) -> Option<NeedsAgentProtocol> {
    (protocol < AGENT_PROTOCOL).then_some(NeedsAgentProtocol(request))
}

/// A client protocol 4 message, as the gate in `handle_client` reads it:
/// which it is, and the request and session its `ERROR` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Gated {
    pub(super) request: AgentRequest,
    pub(super) req: Option<RequestId>,
    pub(super) session: Option<SessionId>,
}

/// The gate `message` passes, when it is an agent message; `None` for
/// every other. Exhaustive, so a new message is classified to compile.
pub(super) fn agent_request(message: &ToCore) -> Option<Gated> {
    let gated = |request, req, session| {
        Some(Gated {
            request,
            req,
            session,
        })
    };
    match message {
        ToCore::Hello(_)
        | ToCore::Spawn(_)
        | ToCore::Data(_)
        | ToCore::Resize(_)
        | ToCore::Close(_)
        | ToCore::Attach(_)
        | ToCore::Detach(_)
        | ToCore::List(_)
        | ToCore::Kill(_)
        | ToCore::Status(_)
        | ToCore::Stop(_)
        | ToCore::StepDown(_)
        | ToCore::Reparent(_)
        | ToCore::SetLayout(_) => None,
        ToCore::SpawnAgent(spawn) => gated(AgentRequest::Spawn, Some(spawn.req), None),
        ToCore::AgentPrompt(prompt) => {
            gated(AgentRequest::Prompt, Some(prompt.req), Some(prompt.session))
        }
        ToCore::AgentCancel(target) => gated(AgentRequest::Cancel, None, Some(target.session)),
        ToCore::AgentPermission(answer) => {
            gated(AgentRequest::Permission, Some(answer.req), Some(answer.session))
        }
        ToCore::AgentUnqueue(request) => {
            gated(AgentRequest::Unqueue, Some(request.req), Some(request.session))
        }
        ToCore::AgentResend(request) => {
            gated(AgentRequest::Resend, Some(request.req), Some(request.session))
        }
        ToCore::AgentSendNow(request) => {
            gated(AgentRequest::SendNow, Some(request.req), Some(request.session))
        }
        ToCore::AgentRemote(remote) => {
            gated(AgentRequest::RemoteControl, Some(remote.req), Some(remote.session))
        }
        ToCore::AgentRules(rules) => gated(AgentRequest::Rules, Some(rules.req), rules.session),
        ToCore::AgentRulesPause(pause) => {
            gated(AgentRequest::RulesPause, Some(pause.req), Some(pause.session))
        }
        ToCore::AgentRuleTry(ask) => gated(AgentRequest::RuleTry, Some(ask.req), Some(ask.session)),
        ToCore::AgentRestart(restart) => {
            gated(AgentRequest::Restart, Some(restart.req), Some(restart.session))
        }
        ToCore::AgentLogin(login) => {
            gated(AgentRequest::Login, Some(login.req), Some(login.session))
        }
        ToCore::AgentFetch(fetch) => {
            gated(AgentRequest::Fetch, Some(fetch.req), Some(fetch.session))
        }
        ToCore::AgentList(list) => gated(AgentRequest::List, Some(list.req), Some(list.session)),
        ToCore::AgentChoose(choose) => {
            gated(AgentRequest::Choose, Some(choose.req), Some(choose.session))
        }
        ToCore::AgentSetOption(set) => {
            gated(AgentRequest::SetOption, Some(set.req), Some(set.session))
        }
        ToCore::AgentUploadBegin(begin) => {
            gated(AgentRequest::UploadBegin, Some(begin.req), Some(begin.session))
        }
        ToCore::AgentUploadChunk(chunk) => gated(AgentRequest::UploadChunk, None, Some(chunk.session)),
        ToCore::AgentUploadEnd(end) => gated(AgentRequest::UploadEnd, Some(end.req), Some(end.session)),
        ToCore::AgentReadAttachment(read) => {
            gated(AgentRequest::ReadAttachment, Some(read.req), Some(read.session))
        }
        ToCore::AgentFindFiles(find) => {
            gated(AgentRequest::FindFiles, Some(find.req), Some(find.session))
        }
        ToCore::AgentSetTitle(set) => {
            gated(AgentRequest::SetTitle, Some(set.req), Some(set.session))
        }
        ToCore::AgentDismissPlan(dismiss) => {
            gated(AgentRequest::DismissPlan, Some(dismiss.req), Some(dismiss.session))
        }
        ToCore::FindDirs(find) => gated(AgentRequest::FindDirs, Some(find.req), None),
        ToCore::AgentRetry(retry) => {
            gated(AgentRequest::Retry, Some(retry.req), Some(retry.session))
        }
        ToCore::AgentClear(clear) => {
            gated(AgentRequest::Clear, Some(clear.req), Some(clear.session))
        }
        ToCore::AgentReply(reply) => {
            gated(AgentRequest::Reply, Some(reply.req), Some(reply.session))
        }
        ToCore::Usage(usage) => gated(AgentRequest::Usage, Some(usage.req), None),
        ToCore::AgentRewind(rewind) => {
            gated(AgentRequest::Rewind, Some(rewind.req), Some(rewind.session))
        }
        ToCore::AgentFork(fork) => gated(AgentRequest::Fork, Some(fork.req), Some(fork.session)),
        ToCore::AgentArchive(archive) => {
            gated(AgentRequest::Archive, Some(archive.req), Some(archive.session))
        }
        ToCore::AgentRename(rename) => {
            gated(AgentRequest::Rename, Some(rename.req), Some(rename.session))
        }
        ToCore::AgentWatch(watch) => {
            gated(AgentRequest::Watch, Some(watch.req), Some(watch.session))
        }
        ToCore::AgentStopTask(stop) => {
            gated(AgentRequest::StopTask, Some(stop.req), Some(stop.session))
        }
        ToCore::AgentGoal(goal) => gated(AgentRequest::Goal, Some(goal.req), Some(goal.session)),
        ToCore::QuotaRead(read) => gated(AgentRequest::QuotaRead, Some(read.req), None),
        ToCore::GitStatus(status) => gated(AgentRequest::GitStatus, Some(status.req), None),
    }
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `QUOTA_READ` (`WELCOME`'s `quota`, OpenSpec change
/// `agents-quota-status`): only on [`AGENT_PROTOCOL`] and later.
pub(super) fn offers_quota(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Whether a connection that negotiated `protocol` is told the core reads
/// git state (`WELCOME`'s `git`, OpenSpec change `agents-git-status`): only
/// on [`AGENT_PROTOCOL`] and later, where `GIT_STATUS` may be sent.
pub(super) fn offers_git(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// The home directory a connection that negotiated `protocol` is told
/// (`WELCOME`'s `home`, OpenSpec change `agents-remote-home-paths`,
/// decision 2): `home`, what this host expands `~` with, in `style`'s
/// normal form, only on [`AGENT_PROTOCOL`] and later. One that no client
/// would take (not absolute, over [`MAX_DIR_PATH`] bytes, or with a control
/// character) isn't said.
pub(super) fn home_said(protocol: u32, home: Option<&str>, style: PathStyle) -> Option<String> {
    let home = home.filter(|home| protocol >= AGENT_PROTOCOL && home.len() <= MAX_DIR_PATH)?;
    let whole = is_absolute_path(home, style) && !home.chars().any(is_text_control);
    whole.then(|| normal_dir(home, style))
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `AGENT_FIND_FILES` (`WELCOME`'s `find_files`, OpenSpec change
/// `agents-file-mentions`): only on [`AGENT_PROTOCOL`] and later, where the
/// message may be sent.
pub(super) fn offers_file_search(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `FIND_DIRS` (`WELCOME`'s `find_dirs`, OpenSpec change
/// `agents-directory-picker`): only on [`AGENT_PROTOCOL`] and later.
pub(super) fn offers_dir_lookup(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `AGENT_CLEAR` (`WELCOME`'s `clear`, OpenSpec change
/// `agents-clear-rename`, decision 2): only on [`AGENT_PROTOCOL`] and
/// later.
pub(super) fn offers_clear(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `AGENT_SEND_NOW` (`WELCOME`'s `send_now`, OpenSpec change
/// `agents-prompt-ghost-text-send-now`, decision 7): only on
/// [`AGENT_PROTOCOL`] and later.
pub(super) fn offers_send_now(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `AGENT_REMOTE` (`WELCOME`'s `remote`, OpenSpec change
/// `agents-remote-control`, decision 5): only on [`AGENT_PROTOCOL`] and
/// later.
pub(super) fn offers_remote_control(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `AGENT_RULES`, `AGENT_RULES_PAUSE`, `AGENT_RULE_TRY`, and a start's rules (`WELCOME`'s
/// `rules`, OpenSpec change `agents-permission-rules`, decision 8): only on
/// [`AGENT_PROTOCOL`] and later.
pub(super) fn offers_rules(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// The most bytes of permission rules that a session's meta has, and those of
/// all the sessions of a holder together. A holder says every meta in its
/// `WELCOME`, one frame of at most `MAX_FRAME_PAYLOAD_SIZE`, and all of them
/// but the rules have the other half of it.
pub(super) const MAX_SESSION_RULES: usize = 160 * 1024;
pub(super) const MAX_HOLDER_RULES: usize = MAX_FRAME_PAYLOAD_SIZE / 2;

/// Whether a holder keeps a session's `wanted` bytes of permission rules
/// beside the `others` of its other sessions.
pub(super) fn keeps_rules(wanted: usize, others: usize) -> bool {
    wanted <= MAX_SESSION_RULES && wanted.saturating_add(others) <= MAX_HOLDER_RULES
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// paced transfers (`WELCOME`'s `paced`, OpenSpec change
/// `remotes-pace-transfers`, decision 8): the acknowledgements of an upload
/// that asks for them, and a read's length. Only on [`AGENT_PROTOCOL`] and
/// later.
pub(super) fn offers_paced(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Whether a connection that negotiated `protocol` is told the core makes
/// small pictures (`WELCOME`'s `small_pictures`, OpenSpec change
/// `agents-small-thumbnails`, decision 8): only on [`AGENT_PROTOCOL`] and
/// later, and on a host whose platform `makes` them.
pub(super) fn offers_small_pictures(protocol: u32, makes: bool) -> bool {
    protocol >= AGENT_PROTOCOL && makes
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `AGENT_REWIND`, `AGENT_FORK`, `AGENT_ARCHIVE` and `AGENT_RENAME`
/// (`WELCOME`'s `manage`, OpenSpec change `agents-air-session-management`,
/// decision 13): only on [`AGENT_PROTOCOL`] and later.
pub(super) fn offers_manage(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `AGENT_WATCH`, `AGENT_STOP_TASK`, `AGENT_GOAL` and threads (`WELCOME`'s
/// `background`, OpenSpec change `agents-air-background-work`, decision
/// 14): only on [`AGENT_PROTOCOL`] and later.
pub(super) fn offers_background(protocol: u32) -> bool {
    protocol >= AGENT_PROTOCOL
}

/// Why a watch or a fetch of subagent thread `thread` of `session` is
/// refused (`agents-air-background-work`, decision 14): the session holds
/// no such subagent. Every one it holds has a log
/// (`agents-breadcrumb-menus`, decision 5). Its text is the `ERROR`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NoThread {
    pub(super) session: SessionId,
    pub(super) thread: u32,
}

impl fmt::Display for NoThread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { session, thread } = self;
        write!(f, "session {session}: no subagent thread {thread}")
    }
}

/// Whether a connection that negotiated `protocol` is told the core takes
/// `USAGE` (`WELCOME`'s `usage`, OpenSpec change `agents-usage-ledger`,
/// decision 11): only on [`AGENT_PROTOCOL`] and later, by a core that
/// `keeps` a ledger.
pub(super) fn offers_usage(protocol: u32, keeps: bool) -> bool {
    keeps && protocol >= AGENT_PROTOCOL
}

/// What [`attach_refusal`] and [`returning`] read of a session.
#[derive(Debug, Clone, Copy)]
pub(super) struct SessionView<'a> {
    pub(super) life: &'a Life,
    pub(super) ownership: &'a Ownership,
    pub(super) owner: Option<&'a ClientToken>,
    pub(super) kind: SessionKind,
}

/// Why an `ATTACH` is refused; its text is the `ERROR`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    NoSession(SessionId),
    /// An agent session, to a client below [`AGENT_PROTOCOL`].
    NeedsAgentProtocol(SessionId),
    AttachedHere(SessionId),
    AttachedElsewhere(SessionId),
    Ending(SessionId),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSession(id) => write!(f, "no session {id}"),
            Self::NeedsAgentProtocol(id) => write!(
                f,
                "session {id} is an agent session, which needs client protocol {AGENT_PROTOCOL}"
            ),
            Self::AttachedHere(id) => write!(f, "session {id} is already attached to this client"),
            Self::AttachedElsewhere(id) => write!(f, "session {id} is attached to another client"),
            Self::Ending(id) => write!(f, "session {id} is ending"),
        }
    }
}

/// Why `client`, on client `protocol`, can't attach session `id`
/// (`session`, if there is one): only a session it is [`shown`] with no
/// client that isn't being hung up is given. An agent session is refused
/// to a client below protocol 4 before anything else is said of it.
pub(super) fn attach_refusal(
    id: SessionId,
    session: Option<SessionView<'_>>,
    client: Token,
    protocol: u32,
) -> Option<Refusal> {
    let session = match session {
        None => return Some(Refusal::NoSession(id)),
        Some(session) => session,
    };
    if !shown(session.kind, protocol) {
        return Some(Refusal::NeedsAgentProtocol(id));
    }
    match session.ownership.client() {
        Some(attached) if attached == client => Some(Refusal::AttachedHere(id)),
        Some(_) => Some(Refusal::AttachedElsewhere(id)),
        None if session.life.is_hung_up() => Some(Refusal::Ending(id)),
        None => None,
    }
}

/// The sessions a client with `token`, on client `protocol`, gets back
/// when it connects: those it owns, is [`shown`], that have no client. One
/// still starting isn't given back (its `SPAWN`'s answer went to a
/// connection that is gone, so the client doesn't know it), nor one being
/// hung up.
pub(super) fn returning(
    sessions: &[(SessionId, SessionView<'_>)],
    token: &ClientToken,
    protocol: u32,
) -> Vec<SessionId> {
    sessions
        .iter()
        .filter(|(_, session)| {
            shown(session.kind, protocol)
                && session.ownership.client().is_none()
                && !session.life.is_starting()
                && !session.life.is_hung_up()
                && session.owner == Some(token)
        })
        .map(|&(id, _)| id)
        .collect()
}

/// What a look at the foreground programs does with a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// It had output or input that has settled: it is looked at, and isn't
    /// flagged for the next look.
    Read,
    /// It had activity younger than [`ACTIVITY_SETTLE`]: it is looked at,
    /// and stays flagged for the next look, since the echo of the key that
    /// starts a program comes before the shell makes that program the
    /// foreground.
    Keep,
    /// It had no output or input since the last look.
    Skip,
}

/// Whether a look at `now` reads a session that is `active` (flagged since
/// the last look), with its last output or input at `active_at`.
pub(super) fn look(active: bool, active_at: Instant, now: Instant) -> Look {
    if !active {
        Look::Skip
    } else if now.saturating_duration_since(active_at) < ACTIVITY_SETTLE {
        Look::Keep
    } else {
        Look::Read
    }
}

/// Whether the foreground program `seen` is news to a client last told of
/// `last`.
pub(super) fn foreground_changed(last: Option<&Foreground>, seen: &Foreground) -> bool {
    last != Some(seen)
}

pub(super) mod processes {
    //! Agent processes shared by the zones they serve (OpenSpec change
    //! `agents-shared-process`): which process a start joins
    //! ([`process_for`], decision 2), when one is joinable ([`joinable`]),
    //! what a member's leaving does ([`leave`], decision 6), how long a
    //! process with no members stays and when it ends ([`WARM`],
    //! [`warm_ends`], decision 7), what its end tells each member
    //! ([`process_end`]), when its stream is paused ([`process_paused`],
    //! decision 11), and what its checkpoints cover ([`connection_base`],
    //! [`checkpoint_due`], [`long_line_checkpoint`]; decisions 11 and 14).
    //! With change `agents-checkpoint-partial-line`: whether the connection
    //! checkpoint is appended ([`ConnectionStored`],
    //! [`connection_checkpoint_form`]).

    use std::collections::BTreeMap;
    use std::fmt;
    use std::time::{Duration, Instant};

    use brindle_remote_protocol::SessionId;
    use brindle_remote_protocol::holder::SpawnPipes;

    use super::{CheckpointForm, HolderAppends, Mark, SegmentSize, chain_form, live_after};
    use crate::acp::checkpoint::connection::HeldLine;

    /// What a process's holder stores of its connection checkpoint, as far
    /// as the core knows (`agents-checkpoint-partial-line`). Kept on the
    /// process entry only: a new process, an adopted one, and a holder
    /// `ERROR` naming the process start at `Unknown`, so the next is whole.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in crate::server::core) enum ConnectionStored {
        Unknown,
        Known(StoredChain),
    }

    /// A stored connection checkpoint the core knows, built only by
    /// [`ConnectionStored::whole`] and [`ConnectionStored::appended`], so
    /// `live <= appended` holds.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in crate::server::core) struct StoredChain {
        /// The base's bytes, header included.
        base: u64,
        /// The segments' bytes after it.
        appended: u64,
        /// How many of them are the line still arriving, not counting any
        /// of it in the base: refreshed on every append, 0 after a whole
        /// checkpoint.
        live: u64,
        /// What the records hold of that line, for the next segment's
        /// delta.
        held: Option<HeldLine>,
    }

    impl ConnectionStored {
        /// After a whole checkpoint of `len` bytes, holding `held`.
        pub(in crate::server::core) fn whole(len: u64, held: Option<HeldLine>) -> Self {
            Self::Known(StoredChain {
                base: len,
                appended: 0,
                live: 0,
                held,
            })
        }

        /// After `segment` is appended, its records then holding `held`;
        /// `Unknown` stays so.
        pub(in crate::server::core) fn appended(self, segment: SegmentSize, held: Option<HeldLine>) -> Self {
            match self {
                Self::Unknown => Self::Unknown,
                Self::Known(chain) => {
                    let appended = chain.appended.saturating_add(segment.len);
                    Self::Known(StoredChain {
                        base: chain.base,
                        appended,
                        live: live_after(chain.live, segment.line).min(appended),
                        held,
                    })
                }
            }
        }

        /// What the stored records hold of the line in progress, for the
        /// next segment's delta; none when nothing stored is known.
        pub(in crate::server::core) fn held(&self) -> Option<HeldLine> {
            match self {
                Self::Unknown => None,
                Self::Known(chain) => chain.held,
            }
        }
    }

    /// Whether a segment is worth encoding for a connection checkpoint: what
    /// is stored is known, it isn't a step-down (the next core adopts one
    /// compact base), and the holder takes appends.
    pub(in crate::server::core) fn connection_appendable(
        stored: &ConnectionStored,
        stepping_down: bool,
        holder: HolderAppends,
    ) -> bool {
        let known = match stored {
            ConnectionStored::Unknown => false,
            ConnectionStored::Known(_) => true,
        };
        let takes = match holder {
            HolderAppends::Takes => true,
            HolderAppends::WholeOnly => false,
        };
        known && !stepping_down && takes
    }

    /// How a connection checkpoint is written: appended when
    /// [`connection_appendable`] and the segment (`None` when none was
    /// encoded) keeps the size rule an agent session's checkpoint keeps
    /// ([`chain_form`]); whole otherwise.
    pub(in crate::server::core) fn connection_checkpoint_form(
        stored: &ConnectionStored,
        stepping_down: bool,
        segment: Option<SegmentSize>,
        holder: HolderAppends,
    ) -> CheckpointForm {
        if !connection_appendable(stored, stepping_down, holder) {
            return CheckpointForm::Whole;
        }
        let (ConnectionStored::Known(chain), Some(segment)) = (stored, segment) else {
            return CheckpointForm::Whole;
        };
        chain_form(chain.base, chain.appended, chain.live, segment)
    }
    use crate::acp::reduce::Restart;
    use crate::acp::share::Sharing;

    /// How long a shared process whose last member left stays for a start
    /// to join it (decision 7, question 6). `BRINDLE_TEST_AGENT_WARM_MS`
    /// shortens it in debug builds; the shell passes the one in force.
    pub(in crate::server::core) const WARM: Duration = Duration::from_secs(60);

    /// An agent process, by its holder session's id (`types R3`, `R4`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub(in crate::server::core) struct ProcessId(SessionId);

    impl ProcessId {
        pub(in crate::server::core) fn new(session: SessionId) -> Self {
            Self(session)
        }

        pub(in crate::server::core) fn session(self) -> SessionId {
            self.0
        }
    }

    /// Everything that reaches an agent process's spawn or `initialize`:
    /// two starts share a process only when their keys are equal whole
    /// (decision 2). The directory isn't in it (each ACP session has its
    /// own `cwd`). It is compared in memory and never stored, so no
    /// environment reaches a meta or a checkpoint.
    #[derive(Clone, PartialEq, Eq)]
    pub(in crate::server::core) struct ProcessKey {
        profile: Option<String>,
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        terminals: bool,
    }

    impl ProcessKey {
        pub(in crate::server::core) fn new(
            profile: Option<&str>,
            command: &str,
            args: &[String],
            env: &BTreeMap<String, String>,
            terminals: bool,
        ) -> Self {
            Self {
                profile: profile.map(str::to_owned),
                command: command.to_owned(),
                args: args.to_vec(),
                env: env.clone(),
                terminals,
            }
        }
    }

    /// The environment's values stay out of logs: only their count shows.
    impl fmt::Debug for ProcessKey {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("ProcessKey")
                .field("profile", &self.profile)
                .field("command", &self.command)
                .field("args", &self.args.len())
                .field("env", &self.env.len())
                .field("terminals", &self.terminals)
                .finish()
        }
    }

    /// Where an agent process is in its life (decision 7). Whether it is
    /// retired is a separate fact, since a retired process still runs.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(in crate::server::core) enum ProcessLife {
        /// Its `SPAWN_PIPES` is out, until the holder reports the program
        /// (`SPAWNED`) or that it couldn't start it. A holder that goes away
        /// first takes the process with it (`processes_lost`), its members
        /// lost with their records; the spawn kept here isn't sent again.
        Starting { spawn: SpawnPipes },
        /// Running, its `initialize` not answered yet.
        Greeting,
        /// Running and greeted.
        Ready,
        /// Running with no member, joinable until `until`.
        Warm { until: Instant },
        /// The core told its holder to hang it up; its `EXITED` follows.
        HungUp,
        /// Its program exited, or its holder was lost.
        Ended,
    }

    impl ProcessLife {
        /// The program runs, or is about to: a fork's continue still joins
        /// it.
        fn runs(&self) -> bool {
            match self {
                Self::Starting { .. } | Self::Greeting | Self::Ready | Self::Warm { .. } => true,
                Self::HungUp | Self::Ended => false,
            }
        }

        /// When the loop should next look at a warm process.
        pub(in crate::server::core) fn warm_until(&self) -> Option<Instant> {
            match self {
                Self::Warm { until } => Some(*until),
                Self::Starting { .. } | Self::Greeting | Self::Ready | Self::HungUp | Self::Ended => None,
            }
        }
    }

    /// Whether a start may join a process by its key (decision 2): it runs
    /// or is warm, isn't retired (a login restart moved a member away, a
    /// core adopted it, or its greeting failed), and its holder isn't
    /// draining.
    pub(in crate::server::core) fn joinable(life: &ProcessLife, retired: bool, draining: bool) -> bool {
        life.runs() && !retired && !draining
    }

    /// What [`process_for`] reads of a process.
    #[derive(Debug, Clone)]
    pub(in crate::server::core) struct ProcessView<'a> {
        pub(in crate::server::core) id: ProcessId,
        /// What it was started with; none for a process a core adopted,
        /// whose key was never stored (question 9).
        pub(in crate::server::core) key: Option<&'a ProcessKey>,
        pub(in crate::server::core) sharing: Sharing,
        pub(in crate::server::core) life: &'a ProcessLife,
        /// Retired, an adopted process included.
        pub(in crate::server::core) retired: bool,
        /// Its holder drains.
        pub(in crate::server::core) draining: bool,
        /// The conversations its connection recorded forks of.
        pub(in crate::server::core) forks: Vec<&'a str>,
    }

    /// Where a start goes.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in crate::server::core) enum Placement {
        Join(ProcessId),
        /// A new process; [`Sharing::Alone`] makes it exclusive.
        Start,
    }

    /// Which process a start of `key` joins (decision 2), `processes`
    /// oldest first. There is no cap on members.
    /// - `Alone` joins nothing, a fork's continue included (question 3).
    /// - A shared continue of a conversation a process recorded a fork of
    ///   joins that process while it runs or is warm, even retired,
    ///   adopted (with no key), or on a draining holder (decisions 3 and 8,
    ///   question 9).
    /// - Otherwise the oldest joinable shared process of an equal key,
    ///   else a new one. An adopted process has no key, so none matches.
    pub(in crate::server::core) fn process_for<'a>(
        key: &ProcessKey,
        sharing: Sharing,
        fork: Option<&str>,
        processes: impl IntoIterator<Item = ProcessView<'a>>,
    ) -> Placement {
        match sharing {
            Sharing::Alone => return Placement::Start,
            Sharing::Shared => {}
        }
        let shared: Vec<ProcessView<'a>> = processes
            .into_iter()
            .filter(|process| match process.sharing {
                Sharing::Shared => true,
                Sharing::Alone => false,
            })
            .collect();
        let forked = fork.and_then(|fork| {
            shared.iter().find(|process| process.life.runs() && process.forks.contains(&fork))
        });
        if let Some(process) = forked {
            return Placement::Join(process.id);
        }
        shared
            .iter()
            .find(|process| process.key == Some(key) && joinable(process.life, process.retired, process.draining))
            .map_or(Placement::Start, |process| Placement::Join(process.id))
    }

    /// What [`leave`] reads of the leaving member and its process.
    #[derive(Debug, Clone, Copy)]
    pub(in crate::server::core) struct Leaving<'a> {
        /// The members that stay.
        pub(in crate::server::core) others: usize,
        /// The ACP session the member holds, if any.
        pub(in crate::server::core) session: Option<&'a str>,
        /// The agent's greeting offered `session/close`.
        pub(in crate::server::core) close_offered: bool,
        /// A request to the agent is unanswered: a turn running, or a
        /// cancel not answered (question 13).
        pub(in crate::server::core) unanswered: bool,
        pub(in crate::server::core) sharing: Sharing,
        pub(in crate::server::core) life: &'a ProcessLife,
        /// Retired, an adopted process included.
        pub(in crate::server::core) retired: bool,
        pub(in crate::server::core) draining: bool,
    }

    /// What a member's leaving does to its process (decision 6).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(in crate::server::core) enum Leave {
        /// Others stay: its ACP session is closed under slot 0.
        Close { session: String },
        /// Others stay, and there is nothing to close.
        Forget,
        /// The last member of a joinable shared process: the process stays
        /// for a start to join until `until`, its ACP session closed as for
        /// [`Leave::Close`] when there is one to close.
        Warm { until: Instant, close: Option<String> },
        /// The last member of a process nothing could join: it is hung up.
        EndProcess,
    }

    /// What a member's leaving at `now` does (decisions 6 and 7), `warm`
    /// the [`WARM`] in force. A process that is exclusive, retired
    /// (adopted included), on a draining holder, or whose last member left
    /// with a request unanswered ends at once.
    pub(in crate::server::core) fn leave(leaving: Leaving<'_>, now: Instant, warm: Duration) -> Leave {
        let close = leaving.session.filter(|_| leaving.close_offered).map(str::to_owned);
        if leaving.others > 0 {
            return close.map_or(Leave::Forget, |session| Leave::Close { session });
        }
        let shared = match leaving.sharing {
            Sharing::Shared => true,
            Sharing::Alone => false,
        };
        if shared && !leaving.unanswered && joinable(leaving.life, leaving.retired, leaving.draining) {
            Leave::Warm { until: now + warm, close }
        } else {
            Leave::EndProcess
        }
    }

    /// Whether a warm process is hung up at `now`: its minute is over, or
    /// the core is exiting (unused, stopping, or stepping down), since a
    /// warm process keeps no core alive (question 12).
    pub(in crate::server::core) fn warm_ends(life: &ProcessLife, now: Instant, core_exiting: bool) -> bool {
        life.warm_until().is_some_and(|until| core_exiting || now >= until)
    }

    /// The notice a process's end adds to each member's exit notice
    /// (decision 6, question 7): only for an end the core didn't cause (a
    /// crash, a kill from outside, a lost holder), naming the `others`
    /// that stopped with it.
    pub(in crate::server::core) fn process_end(life: &ProcessLife, others: usize) -> Option<String> {
        let caused = match life {
            ProcessLife::HungUp => true,
            ProcessLife::Starting { .. }
            | ProcessLife::Greeting
            | ProcessLife::Ready
            | ProcessLife::Warm { .. }
            | ProcessLife::Ended => false,
        };
        match others {
            _ if caused => None,
            0 => None,
            1 => Some("one other zone used this agent process and stopped with it".to_owned()),
            n => Some(format!("{n} other zones used this agent process and stopped with it")),
        }
    }

    /// How a member that let its process go is started again.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in crate::server::core) enum StartAgain {
        /// Once its agent has exited, by the login's restart (`agents-login`
        /// decision 8).
        AfterExit,
        /// At once, alone, with the restart its clear carried.
        NowWithClear,
        /// At once, alone, with its own start's command.
        NowWithOwnStart,
    }

    /// What the core does when a member lets its process go to start
    /// again (`types R1`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in crate::server::core) struct RestartPlan {
        /// Its process takes no new zone from then on (decision 2).
        pub(in crate::server::core) retire: bool,
        pub(in crate::server::core) start: StartAgain,
    }

    /// What a member's [`Restart`] does to its process and to it
    /// (decisions 9 and 10; `agents-clear-rename` decision 3):
    /// - a login's restart retires the process, one account serving it,
    ///   and the member starts again once its agent has exited;
    /// - a clear the agent refused retires it too, since the agent serves
    ///   one conversation, and the member starts at once on its own;
    /// - a refused joiner leaves the process as it was, serving the
    ///   others, and starts at once on its own.
    pub(in crate::server::core) fn restart_plan(restart: Restart) -> RestartPlan {
        match restart {
            Restart::Login => RestartPlan { retire: true, start: StartAgain::AfterExit },
            Restart::Clear => RestartPlan { retire: true, start: StartAgain::NowWithClear },
            Restart::Alone => RestartPlan { retire: false, start: StartAgain::NowWithOwnStart },
        }
    }

    /// The base of a process's connection checkpoint (decision 11; decision
    /// 14, amended overnight): the tail before it is covered. `offset` is
    /// the connection's, `line_start` where its line in progress starts
    /// (`offset` when none is), `lowest` the lowest stream its members'
    /// stored checkpoints hold (none with no member), and `stored` the
    /// base of the checkpoint stored before. Once every member's stored
    /// stream reaches the line in progress, or the stored checkpoint
    /// already covered part of it, the base is `offset` and the checkpoint
    /// holds the line; otherwise it is the lowest stream, never below what
    /// was stored.
    ///
    /// A line of at most `tail_keeps` bytes is left to the holder's tail,
    /// the base its start (OpenSpec change `agents-billing-plan`, decision
    /// 1): an auth status comes right behind the greeting's answer, which
    /// checkpoints, and carries the account's email, so what a checkpoint
    /// stores of a line is only of one too long to be one.
    pub(in crate::server::core) fn connection_base(
        offset: u64,
        line_start: u64,
        lowest: Option<u64>,
        stored: u64,
        tail_keeps: u64,
    ) -> u64 {
        let lowest = lowest.unwrap_or(offset);
        if stored > line_start {
            offset
        } else if lowest < line_start {
            lowest.max(stored)
        } else if offset.saturating_sub(line_start) <= tail_keeps {
            line_start
        } else {
            offset
        }
    }

    /// Whether a member's checkpoint is due (decision 11): its `stream` ran
    /// more than `after` bytes past the stream its stored checkpoint holds,
    /// so the holder's tail can drop what lies between.
    pub(in crate::server::core) fn checkpoint_due(stream: u64, checkpointed: u64, after: u64) -> bool {
        stream.saturating_sub(checkpointed) > after
    }

    /// The members to checkpoint before the connection while a long line
    /// arrives (decision 14, amended overnight): none (`None`) unless a
    /// line is in progress (`line_start` short of `offset`) and the tail
    /// grew more than `after` bytes past the stored `base`; then each
    /// member whose stored stream (`members`: id and stream) is short of
    /// the line's start, so the connection's base can pass it.
    pub(in crate::server::core) fn long_line_checkpoint(
        offset: u64,
        line_start: u64,
        base: u64,
        after: u64,
        members: impl IntoIterator<Item = (SessionId, u64)>,
    ) -> Option<Vec<SessionId>> {
        if line_start >= offset || offset.saturating_sub(base) <= after {
            return None;
        }
        Some(members.into_iter().filter(|&(_, checkpointed)| checkpointed < line_start).map(|(id, _)| id).collect())
    }

    /// Whether a shared process's stream changes its pause (decision 11):
    /// paused while any attached member's client is over its marks
    /// ([`super::queue_mark`]), resumed once none is.
    pub(in crate::server::core) fn process_paused(
        paused: bool,
        members_over: impl IntoIterator<Item = bool>,
    ) -> Option<Mark> {
        let over = members_over.into_iter().any(|over| over);
        match (paused, over) {
            (false, true) => Some(Mark::Pause),
            (true, false) => Some(Mark::Resume),
            (false, false) | (true, true) => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn key(profile: &str, env: &[(&str, &str)]) -> ProcessKey {
            let env = env.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
            ProcessKey::new(Some(profile), "claude-agent-acp", &["--x".to_owned()], &env, false)
        }

        fn spawn() -> SpawnPipes {
            SpawnPipes {
                session: 7,
                command: "agent".into(),
                args: Vec::new(),
                cwd: None,
                env: BTreeMap::new(),
                meta: brindle_remote_protocol::serde_json::Value::Null,
            }
        }

        fn view<'a>(id: SessionId, key: &'a ProcessKey, life: &'a ProcessLife) -> ProcessView<'a> {
            ProcessView {
                id: ProcessId::new(id),
                key: Some(key),
                sharing: Sharing::Shared,
                life,
                retired: false,
                draining: false,
                forks: Vec::new(),
            }
        }

        #[test]
        fn a_process_is_joinable_while_it_runs_or_is_warm_and_isnt_retired_or_draining() {
            assert_eq!(ProcessId::new(7).session(), 7);
            let now = Instant::now();
            for life in [
                ProcessLife::Starting { spawn: spawn() },
                ProcessLife::Greeting,
                ProcessLife::Ready,
                ProcessLife::Warm { until: now },
            ] {
                assert!(joinable(&life, false, false), "{life:?}");
                assert!(!joinable(&life, true, false), "retired {life:?}");
                assert!(!joinable(&life, false, true), "draining {life:?}");
            }
            assert!(!joinable(&ProcessLife::HungUp, false, false));
            assert!(!joinable(&ProcessLife::Ended, false, false));
        }

        /// Decision 2's table, keys differing only in environment included.
        #[test]
        fn a_start_joins_the_oldest_joinable_shared_process_of_an_equal_key() {
            let ready = ProcessLife::Ready;
            let a = key("claude", &[("HOME", "/h")]);
            let other_env = key("claude", &[("HOME", "/h"), ("TOKEN", "x")]);
            let other_profile = key("codex", &[("HOME", "/h")]);
            assert_ne!(a, other_env, "keys differing only in environment");
            let terminals = ProcessKey::new(Some("claude"), "claude-agent-acp", &["--x".to_owned()], &BTreeMap::from([("HOME".to_owned(), "/h".to_owned())]), true);
            assert_ne!(a, terminals);

            // None yet: a new one.
            assert_eq!(process_for(&a, Sharing::Shared, None, []), Placement::Start);
            // The oldest of two equal keys; another key is never joined.
            let processes = || vec![view(3, &other_env, &ready), view(4, &other_profile, &ready), view(5, &a, &ready), view(6, &a, &ready)];
            assert_eq!(process_for(&a, Sharing::Shared, None, processes()), Placement::Join(ProcessId::new(5)));
            assert_eq!(process_for(&other_env, Sharing::Shared, None, processes()), Placement::Join(ProcessId::new(3)));
            // Alone joins nothing.
            assert_eq!(process_for(&a, Sharing::Alone, None, processes()), Placement::Start);
            // An exclusive process takes nothing; a retired one, one on a
            // draining holder, and one hung up neither.
            let hung = ProcessLife::HungUp;
            let mut exclusive = view(5, &a, &ready);
            exclusive.sharing = Sharing::Alone;
            let mut retired = view(6, &a, &ready);
            retired.retired = true;
            let mut draining = view(7, &a, &ready);
            draining.draining = true;
            let ended = view(8, &a, &hung);
            assert_eq!(process_for(&a, Sharing::Shared, None, [exclusive, retired, draining, ended]), Placement::Start);
            // A warm process is joined.
            let warm = ProcessLife::Warm { until: Instant::now() };
            assert_eq!(process_for(&a, Sharing::Shared, None, [view(9, &a, &warm)]), Placement::Join(ProcessId::new(9)));
        }

        /// A fork's continue (decisions 2 and 8).
        #[test]
        fn a_forks_continue_joins_its_source_even_retired_or_draining_unless_alone() {
            let ready = ProcessLife::Ready;
            let a = key("claude", &[]);
            let other = key("claude", &[("X", "1")]);
            let mut source = view(3, &other, &ready);
            source.forks = vec!["f1"];
            source.retired = true;
            source.draining = true;
            let processes = || vec![view(2, &a, &ready), source.clone()];
            // Its source, though retired, draining, and of another key.
            assert_eq!(process_for(&a, Sharing::Shared, Some("f1"), processes()), Placement::Join(ProcessId::new(3)));
            // Alone obeys the opt-out.
            assert_eq!(process_for(&a, Sharing::Alone, Some("f1"), processes()), Placement::Start);
            // A conversation no process forked goes by key.
            assert_eq!(process_for(&a, Sharing::Shared, Some("f2"), processes()), Placement::Join(ProcessId::new(2)));
            // A warm source is joined; an ended one isn't.
            let warm = ProcessLife::Warm { until: Instant::now() };
            let mut warm_source = view(4, &other, &warm);
            warm_source.forks = vec!["f1"];
            assert_eq!(process_for(&a, Sharing::Shared, Some("f1"), [warm_source]), Placement::Join(ProcessId::new(4)));
            let hung = ProcessLife::HungUp;
            let mut gone = view(5, &other, &hung);
            gone.forks = vec!["f1"];
            assert_eq!(process_for(&a, Sharing::Shared, Some("f1"), [gone]), Placement::Start);
        }

        /// Question 9: a process a core adopted has no key and is retired.
        /// It takes the continue of a fork its members made, and nothing by
        /// key, even a key equal to the one it was started with.
        #[test]
        fn an_adopted_process_takes_its_members_forks_and_nothing_by_key() {
            let ready = ProcessLife::Ready;
            let a = key("claude", &[]);
            let adopted = |id, forks: Vec<&'static str>, life| ProcessView {
                key: None,
                retired: true,
                forks,
                ..view(id, &a, life)
            };
            // Its members' fork.
            assert_eq!(
                process_for(&a, Sharing::Shared, Some("f1"), [adopted(3, vec!["f1"], &ready)]),
                Placement::Join(ProcessId::new(3))
            );
            // Not by key, though it was started with `a`.
            assert_eq!(process_for(&a, Sharing::Shared, None, [adopted(3, vec!["f1"], &ready)]), Placement::Start);
            assert_eq!(process_for(&a, Sharing::Shared, Some("f2"), [adopted(3, vec!["f1"], &ready)]), Placement::Start);
            // A keyless process that isn't retired is still never matched
            // by key.
            let keyless = ProcessView { key: None, ..view(4, &a, &ready) };
            assert_eq!(process_for(&a, Sharing::Shared, None, [keyless]), Placement::Start);
            // Alone obeys the opt-out; one hung up takes nothing.
            assert_eq!(process_for(&a, Sharing::Alone, Some("f1"), [adopted(3, vec!["f1"], &ready)]), Placement::Start);
            let hung = ProcessLife::HungUp;
            assert_eq!(process_for(&a, Sharing::Shared, Some("f1"), [adopted(3, vec!["f1"], &hung)]), Placement::Start);
            // Beside a keyed process of `a`, the fork still goes to the
            // adopted one, and a plain start to the keyed one.
            let both = || vec![view(2, &a, &ready), adopted(3, vec!["f1"], &ready)];
            assert_eq!(process_for(&a, Sharing::Shared, Some("f1"), both()), Placement::Join(ProcessId::new(3)));
            assert_eq!(process_for(&a, Sharing::Shared, None, both()), Placement::Join(ProcessId::new(2)));
        }

        fn leaving<'a>(others: usize, life: &'a ProcessLife) -> Leaving<'a> {
            Leaving {
                others,
                session: Some("s1"),
                close_offered: true,
                unanswered: false,
                sharing: Sharing::Shared,
                life,
                retired: false,
                draining: false,
            }
        }

        /// Decision 6's leaves, and decision 7's warmth and its ends.
        #[test]
        fn a_leaving_member_closes_forgets_warms_or_ends_its_process() {
            let now = Instant::now();
            let ready = ProcessLife::Ready;
            // Others stay: its session closed when the agent offers close.
            assert_eq!(leave(leaving(1, &ready), now, WARM), Leave::Close { session: "s1".into() });
            let no_close = Leaving { close_offered: false, ..leaving(2, &ready) };
            assert_eq!(leave(no_close, now, WARM), Leave::Forget);
            let no_session = Leaving { session: None, ..leaving(1, &ready) };
            assert_eq!(leave(no_session, now, WARM), Leave::Forget);
            // The last member of a joinable shared process: warm for the
            // minute in force, its session closed as for Close.
            assert_eq!(leave(leaving(0, &ready), now, WARM), Leave::Warm { until: now + WARM, close: Some("s1".into()) });
            let short = Duration::from_millis(200);
            assert_eq!(
                leave(Leaving { close_offered: false, ..leaving(0, &ready) }, now, short),
                Leave::Warm { until: now + short, close: None }
            );
            // No warmth for exclusive, retired (adopted), or draining
            // processes, or after a last member left mid-turn or with a
            // cancel unanswered.
            for (what, gone) in [
                ("exclusive", Leaving { sharing: Sharing::Alone, ..leaving(0, &ready) }),
                ("retired or adopted", Leaving { retired: true, ..leaving(0, &ready) }),
                ("draining", Leaving { draining: true, ..leaving(0, &ready) }),
                ("unanswered", Leaving { unanswered: true, ..leaving(0, &ready) }),
            ] {
                assert_eq!(leave(gone, now, WARM), Leave::EndProcess, "{what}");
            }
            // A process still greeting, left by its only member, warms too.
            let starting = ProcessLife::Greeting;
            assert!(matches!(leave(leaving(0, &starting), now, WARM), Leave::Warm { .. }));
        }

        #[test]
        fn a_warm_process_ends_at_its_minute_or_with_the_core() {
            let now = Instant::now();
            let warm = ProcessLife::Warm { until: now + WARM };
            assert_eq!(warm.warm_until(), Some(now + WARM));
            assert!(!warm_ends(&warm, now, false));
            assert!(!warm_ends(&warm, now + WARM - Duration::from_millis(1), false));
            assert!(warm_ends(&warm, now + WARM, false));
            // The unused core's exit (or a stop, or a step-down) ends it.
            assert!(warm_ends(&warm, now, true));
            // Nothing else is warm.
            assert!(!warm_ends(&ProcessLife::Ready, now + WARM, true));
            assert_eq!(ProcessLife::Ready.warm_until(), None);
        }

        #[test]
        fn only_an_end_the_core_didnt_cause_names_the_other_zones() {
            for life in [ProcessLife::Greeting, ProcessLife::Ready, ProcessLife::Ended] {
                assert_eq!(process_end(&life, 0), None, "no other zone");
                assert_eq!(
                    process_end(&life, 1).as_deref(),
                    Some("one other zone used this agent process and stopped with it")
                );
                assert_eq!(
                    process_end(&life, 2).as_deref(),
                    Some("2 other zones used this agent process and stopped with it")
                );
            }
            assert_eq!(process_end(&ProcessLife::HungUp, 3), None, "the core hung it up");
        }

        /// Decision 11: paused while any member's client is over its marks.
        #[test]
        fn a_shared_stream_pauses_while_any_members_client_is_over() {
            assert_eq!(process_paused(false, [false, true]), Some(Mark::Pause));
            assert_eq!(process_paused(true, [false, true]), None);
            assert_eq!(process_paused(true, [false, false]), Some(Mark::Resume));
            assert_eq!(process_paused(false, [false, false]), None);
            assert_eq!(process_paused(true, []), Some(Mark::Resume), "no attached member");
        }

        /// Decisions 9 and 10: each restart's retirement and start.
        #[test]
        fn each_restart_retires_its_process_and_starts_again_as_its_reason_says() {
            assert_eq!(restart_plan(Restart::Login), RestartPlan { retire: true, start: StartAgain::AfterExit });
            assert_eq!(restart_plan(Restart::Clear), RestartPlan { retire: true, start: StartAgain::NowWithClear });
            assert_eq!(restart_plan(Restart::Alone), RestartPlan { retire: false, start: StartAgain::NowWithOwnStart });
        }

        /// Decisions 11 and 14: the connection checkpoint's base.
        #[test]
        fn a_connection_checkpoint_covers_up_to_its_lowest_member_or_holds_the_line() {
            // No line in progress: the lowest member's stream, never below
            // the stored base; with no member, the offset.
            assert_eq!(connection_base(100, 100, Some(40), 0, 20), 40);
            assert_eq!(connection_base(100, 100, Some(40), 60, 20), 60);
            assert_eq!(connection_base(100, 100, None, 60, 20), 100);
            assert_eq!(connection_base(100, 100, Some(100), 0, 20), 100);
            // A line in progress from 70: a member short of it keeps the
            // base below it.
            assert_eq!(connection_base(100, 70, Some(40), 0, 20), 40);
            assert_eq!(connection_base(100, 70, Some(40), 70, 20), 70, "the stored base at the line's start");
            // Every member at or past its start: the checkpoint holds it.
            assert_eq!(connection_base(100, 70, Some(70), 0, 20), 100);
            assert_eq!(connection_base(100, 70, None, 0, 20), 100);
            // A stored checkpoint already covered part of it: it stays held.
            assert_eq!(connection_base(100, 70, Some(40), 80, 20), 100);
            // One the tail keeps whole isn't held (`agents-billing-plan`).
            assert_eq!(connection_base(90, 70, Some(70), 0, 20), 70);
            assert_eq!(connection_base(90, 70, None, 0, 20), 70);
            assert_eq!(connection_base(91, 70, None, 70, 20), 91);
            assert_eq!(connection_base(90, 70, None, 80, 20), 90, "held in part already");
        }

        /// `agents-billing-plan`, decision 1: a read that ends inside an
        /// auth status, as the greeting's answer is checkpointed, leaves
        /// nothing of the account in the stored bytes, and the next core
        /// reads the whole line from the tail.
        #[test]
        fn a_checkpoint_inside_an_auth_status_holds_none_of_it() {
            use crate::acp::checkpoint::connection as bacn;
            use crate::acp::share::Connection;
            use super::super::super::sessions::CHECKPOINT_AFTER;
            let status = include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-auth-status-old.json");
            let mut connection = Connection::new(Sharing::Shared);
            connection.route(b"{\"jsonrpc\":\"2.0\",\"method\":\"x\"}\n");
            let start = connection.offset();
            assert!(connection.route(&status[..status.len() - 8]).is_empty(), "still arriving");
            let base = connection_base(connection.offset(), connection.line_start(), None, 0, CHECKPOINT_AFTER);
            assert_eq!(base, start);
            for bytes in [
                bacn::encode(&connection, base).unwrap_or_else(|error| panic!("{error}")).bytes,
                bacn::encode_segment(&connection, base, None).unwrap_or_else(|error| panic!("{error}")).bytes,
            ] {
                let text = String::from_utf8_lossy(&bytes);
                assert!(!text.contains("example.invalid") && !text.contains("Example Org"), "{text}");
            }
            let encoded = bacn::encode(&connection, base).unwrap_or_else(|error| panic!("{error}"));
            let mut next = bacn::decode(&encoded.bytes).unwrap_or_else(|error| panic!("{error}"));
            let routed = next.route(status);
            assert_eq!(routed.len(), 1);
            assert!(next.read_connection_line(&routed[0], 0).login.is_some());
        }

        /// Decision 11: a member's checkpoint is due past `after`.
        #[test]
        fn a_members_checkpoint_is_due_once_its_stream_runs_past_the_spacing() {
            assert!(!checkpoint_due(100, 0, 100));
            assert!(checkpoint_due(101, 0, 100));
            assert!(!checkpoint_due(50, 80, 100), "a stream behind its checkpoint");
        }

        /// Decision 14, amended overnight: who is checkpointed while a long
        /// line arrives.
        #[test]
        fn a_long_line_checkpoints_the_members_short_of_its_start() {
            let members = || [(1, 10), (2, 70), (3, 90)];
            // No line in progress, or the tail not past the spacing: none.
            assert_eq!(long_line_checkpoint(200, 200, 0, 100, members()), None);
            assert_eq!(long_line_checkpoint(200, 70, 100, 100, members()), None);
            // Past it: the members short of the line's start at 70.
            assert_eq!(long_line_checkpoint(200, 70, 0, 100, members()), Some(vec![1]));
            assert_eq!(long_line_checkpoint(200, 95, 50, 100, members()), Some(vec![1, 2, 3]));
            // Every member there: none, but the connection is still due.
            assert_eq!(long_line_checkpoint(200, 5, 0, 100, members()), Some(Vec::new()));
        }

        #[test]
        fn a_keys_debug_shows_no_environment_value() {
            let shown = format!("{:?}", key("claude", &[("TOKEN", "secret")]));
            assert!(!shown.contains("secret") && !shown.contains("TOKEN"), "{shown}");
        }

        // agents-checkpoint-partial-line: the connection checkpoint's form.

        #[test]
        fn each_reason_to_write_a_connection_checkpoint_whole() {
            use crate::acp::checkpoint::LineWritten;
            let known = ConnectionStored::Known(StoredChain {
                base: 1000,
                appended: 400,
                live: 0,
                held: None,
            });
            let events = |len| {
                Some(SegmentSize {
                    len,
                    line: LineWritten::None,
                })
            };
            let takes = HolderAppends::Takes;
            assert_eq!(connection_checkpoint_form(&known, false, events(100), takes), CheckpointForm::Append);
            // Nothing stored known: new, adopted, or after a holder's ERROR.
            let unknown = ConnectionStored::Unknown;
            assert_eq!(connection_checkpoint_form(&unknown, false, events(1), takes), CheckpointForm::Whole);
            // A step-down: the next core adopts one compact base.
            assert_eq!(connection_checkpoint_form(&known, true, events(1), takes), CheckpointForm::Whole);
            // A holder that takes no appends, or no segment encoded.
            let whole_only = HolderAppends::WholeOnly;
            assert_eq!(connection_checkpoint_form(&known, false, events(1), whole_only), CheckpointForm::Whole);
            assert_eq!(connection_checkpoint_form(&known, false, None, takes), CheckpointForm::Whole);
            // The segments would outgrow the base, unless it is a line
            // still arriving.
            assert_eq!(connection_checkpoint_form(&known, false, events(601), takes), CheckpointForm::Whole);
            let line = SegmentSize {
                len: 1601,
                line: LineWritten::Whole { len: 1500 },
            };
            assert_eq!(connection_checkpoint_form(&known, false, Some(line), takes), CheckpointForm::Append);
            // What is stored after each.
            assert_eq!(ConnectionStored::Unknown.appended(line, None), ConnectionStored::Unknown);
            assert_eq!(
                known.appended(line, None),
                ConnectionStored::Known(StoredChain {
                    base: 1000,
                    appended: 2001,
                    live: 1500,
                    held: None
                })
            );
            assert_eq!(
                ConnectionStored::whole(77, None),
                ConnectionStored::Known(StoredChain {
                    base: 77,
                    appended: 0,
                    live: 0,
                    held: None
                })
            );
        }

        /// A connection's checkpoints while an 8 MiB line arrives in 64 KiB
        /// reads, every member at the line's start: after the first, each
        /// is a segment carrying only the line's new bytes, so the line is
        /// sent once; once it ends, the dead bytes make the next whole and
        /// small. A holder that takes no appends gets only whole ones.
        #[test]
        fn a_connection_checkpoints_a_long_line_by_appending_its_bytes_once() {
            use crate::acp::checkpoint::connection as bacn;
            use crate::acp::lines::{MAX_LINE, Partial};
            use crate::acp::share::Connection;
            use super::super::super::sessions::CHECKPOINT_AFTER;
            struct Run {
                connection: Connection,
                stored: ConnectionStored,
                base: u64,
                blob: Vec<u8>,
                written: u64,
                records: u64,
                wholes: u64,
                last: Option<(CheckpointForm, u64)>,
            }
            impl Run {
                fn checkpoint(&mut self, holder: HolderAppends) {
                    let offset = self.connection.offset();
                    let base = connection_base(offset, self.connection.line_start(), None, self.base, CHECKPOINT_AFTER);
                    let segment = if connection_appendable(&self.stored, false, holder) {
                        bacn::encode_segment(&self.connection, base, self.stored.held()).ok()
                    } else {
                        None
                    };
                    let size = |segment: &bacn::Segment| SegmentSize {
                        len: segment.bytes.len() as u64,
                        line: segment.line,
                    };
                    let form = connection_checkpoint_form(&self.stored, false, segment.as_ref().map(size), holder);
                    self.records += 1;
                    match (form, segment) {
                        (CheckpointForm::Append, Some(segment)) => {
                            self.stored = self.stored.appended(size(&segment), segment.held);
                            self.written += segment.bytes.len() as u64;
                            self.last = Some((CheckpointForm::Append, segment.bytes.len() as u64));
                            self.blob.extend_from_slice(&segment.bytes);
                        }
                        (CheckpointForm::Append, None) | (CheckpointForm::Whole, _) => {
                            let encoded = bacn::encode(&self.connection, base).unwrap_or_else(|error| panic!("{error}"));
                            let len = encoded.bytes.len() as u64;
                            self.stored = ConnectionStored::whole(len, encoded.held);
                            self.written += len;
                            self.wholes += 1;
                            self.last = Some((CheckpointForm::Whole, len));
                            self.blob = encoded.bytes;
                        }
                    }
                    self.base = base;
                    let restored = bacn::decode(&self.blob).unwrap_or_else(|error| panic!("{error}"));
                    assert_eq!(restored.lines().partial(), self.connection.lines().partial());
                    assert_eq!(restored.offset(), self.connection.offset());
                }
            }
            let run = |holder: HolderAppends| {
                let mut run = Run {
                    connection: Connection::new(Sharing::Shared),
                    stored: ConnectionStored::Unknown,
                    base: 0,
                    blob: Vec::new(),
                    written: 0,
                    records: 0,
                    wholes: 0,
                    last: None,
                };
                run.checkpoint(holder);
                let first = run.written;
                let mut line = br#"{"jsonrpc":"2.0","method":"session/update","params":{"pad":""#.to_vec();
                line.resize(MAX_LINE - 3, b'z');
                line.extend_from_slice(b"\"}}");
                let mut since = 0;
                for piece in line.chunks(64 * 1024) {
                    assert!(run.connection.route(piece).is_empty());
                    since += piece.len() as u64;
                    if since > CHECKPOINT_AFTER {
                        run.checkpoint(holder);
                        since = 0;
                    }
                }
                assert!(matches!(run.connection.lines().partial(), Partial::Collecting(bytes) if bytes.len() == MAX_LINE));
                let during = (run.written - first, run.records - 1, run.wholes - 1);
                assert_eq!(run.connection.route(b"\n").len(), 1);
                run.checkpoint(holder);
                (during, run.last)
            };
            let ((written, records, wholes), last) = run(HolderAppends::Takes);
            eprintln!("connection long line: written={written} records={records} wholes={wholes}");
            assert_eq!(wholes, 0, "no whole checkpoint while the line arrives");
            assert!(records >= 14, "{records} checkpoints");
            assert!(written <= MAX_LINE as u64 + 1024 * records, "{written} bytes in {records} records");
            let Some((CheckpointForm::Whole, len)) = last else {
                panic!("the line's end compacts it: {last:?}");
            };
            assert!(len < 1024, "a whole checkpoint of {len} bytes once the line ended");
            let ((written, records, wholes), _) = run(HolderAppends::WholeOnly);
            eprintln!("connection long line, whole only: written={written} records={records}");
            assert_eq!(wholes, records);
            assert!(written > 4 * MAX_LINE as u64, "whole, the line is written again each time: {written}");
        }
    }
}

pub(super) mod rule_tries {
    //! When a client's `AGENT_RULE_TRY` begins (OpenSpec change
    //! `agents-permission-rules`, decision 11). A try may take 10 ms of the
    //! core's one thread, which every session needs, so a client has at most a
    //! tenth of it: one try is held for each, a newer one takes the place of
    //! one that hasn't begun, and two of them begin [`APART`] or more. The
    //! newest is always answered.

    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    use brindle_remote_protocol::client::AgentRuleTry;

    use crate::server::event_loop::Token;

    /// The least time between the beginnings of a client's tries: 10 a second.
    pub(in super::super) const APART: Duration = Duration::from_millis(100);

    #[derive(Debug, Default)]
    struct Tries {
        held: Option<AgentRuleTry>,
        begun: Option<Instant>,
    }

    impl Tries {
        /// How long after `now` the held one may begin.
        fn wait(&self, now: Instant) -> Option<Duration> {
            self.held.as_ref()?;
            Some(self.begun.map_or(Duration::ZERO, |begun| (begun + APART).saturating_duration_since(now)))
        }
    }

    #[derive(Debug, Default)]
    pub(in super::super) struct RuleTries {
        clients: BTreeMap<Token, Tries>,
    }

    impl RuleTries {
        /// Holds `ask` of `client`, and gives the older one whose place it
        /// takes.
        pub(in super::super) fn ask(&mut self, client: Token, ask: AgentRuleTry) -> Option<AgentRuleTry> {
            self.clients.entry(client).or_default().held.replace(ask)
        }

        /// The tries that begin at `now`.
        pub(in super::super) fn due(&mut self, now: Instant) -> Vec<(Token, AgentRuleTry)> {
            let mut due = Vec::new();
            for (&client, tries) in &mut self.clients {
                if tries.wait(now) == Some(Duration::ZERO)
                    && let Some(ask) = tries.held.take()
                {
                    tries.begun = Some(now);
                    due.push((client, ask));
                }
            }
            due
        }

        /// How long after `now` the next one begins, if one is held.
        pub(in super::super) fn wait(&self, now: Instant) -> Option<Duration> {
            self.clients.values().filter_map(|tries| tries.wait(now)).min()
        }

        /// `client` is gone, and nothing answers it.
        pub(in super::super) fn forget(&mut self, client: Token) {
            self.clients.remove(&client);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const ONE: Token = 1;
        const TWO: Token = 2;
        const MS: Duration = Duration::from_millis(1);

        fn ask(req: u64) -> AgentRuleTry {
            AgentRuleTry { req, session: 9, entry: 1, thread: None, when: None }
        }

        fn requests(due: Vec<(Token, AgentRuleTry)>) -> Vec<(Token, u64)> {
            due.into_iter().map(|(client, ask)| (client, ask.req)).collect()
        }

        /// 1,000 tries, one each millisecond: 10 begin, 100 ms apart, each the
        /// newest of its time, and the last is answered. Every other one is
        /// given back to be refused.
        #[test]
        fn a_burst_begins_ten_a_second_and_ends_with_the_newest() {
            let start = Instant::now();
            let mut tries = RuleTries::default();
            let (mut begun, mut replaced) = (Vec::new(), 0);
            for n in 0..1_000 {
                replaced += usize::from(tries.ask(ONE, ask(n)).is_some());
                let now = start + MS * u32::try_from(n).expect("few");
                begun.extend(requests(tries.due(now)).into_iter().map(|(_, req)| req));
            }
            assert_eq!(begun, (0..10).map(|n| n * 100).collect::<Vec<_>>());
            let end = start + MS * 999;
            assert_eq!(tries.wait(end), Some(MS));
            assert_eq!(requests(tries.due(end + MS)), [(ONE, 999)]);
            assert_eq!((replaced + begun.len() + 1, tries.wait(end + MS)), (1_000, None));
        }

        /// All at once, as one read of a connection may bring them.
        #[test]
        fn a_burst_in_one_moment_costs_one_try() {
            let now = Instant::now();
            let mut tries = RuleTries::default();
            let replaced: Vec<u64> = (0..1_000).filter_map(|n| tries.ask(ONE, ask(n))).map(|ask| ask.req).collect();
            assert_eq!(replaced, (0..999).collect::<Vec<_>>());
            assert_eq!(requests(tries.due(now)), [(ONE, 999)]);
            assert!(tries.due(now + APART).is_empty());
        }

        #[test]
        fn a_lone_try_begins_at_once_and_each_client_has_its_own_pace() {
            let now = Instant::now();
            let mut tries = RuleTries::default();
            assert_eq!(tries.wait(now), None);
            assert_eq!(tries.ask(ONE, ask(1)), None);
            assert_eq!(tries.wait(now), Some(Duration::ZERO));
            assert_eq!(requests(tries.due(now)), [(ONE, 1)]);
            assert_eq!(tries.ask(ONE, ask(2)), None);
            assert_eq!(tries.ask(TWO, ask(3)), None);
            assert_eq!(requests(tries.due(now + MS)), [(TWO, 3)]);
            assert_eq!(tries.wait(now + MS), Some(APART - MS));
            tries.forget(ONE);
            assert_eq!(tries.wait(now + MS), None);
            assert!(tries.due(now + APART).is_empty());
            // Long after the last, at once again.
            assert_eq!(tries.ask(TWO, ask(4)), None);
            assert_eq!(requests(tries.due(now + APART * 9)), [(TWO, 4)]);
        }
    }
}

pub(super) mod quota_reads {
    //! A client's `QUOTA_READ` waiting for the agent processes it asked
    //! (OpenSpec change `agents-quota-status`, decision 7): answered once
    //! no process it waits on has its `quota/status` out any more
    //! (answered, let go, or ended), and no read of an agent's limits by
    //! its own CLI it started or joined runs any more (OpenSpec change
    //! `agents-usage-antigravity`, decision 4), or after [`QUOTA_WAIT`].
    //! One read in flight per client: a second joins the first and is
    //! answered with it.

    use std::collections::{BTreeMap, BTreeSet};
    use std::time::{Duration, Instant};

    use brindle_remote_protocol::RequestId;

    use super::processes::ProcessId;
    use crate::server::event_loop::Token;
    use crate::usage::readers::ReaderKey;

    /// The longest a `QUOTA_READ` waits for the agents it asked.
    pub(in super::super) const QUOTA_WAIT: Duration = Duration::from_secs(4);

    /// The processes a `QUOTA_READ` asks, of those offering quota
    /// (`offering`): every one, or, when it names a session (a zone's ask,
    /// OpenSpec change `agents-usage-antigravity`, decision 4), only the
    /// process that session runs in (`named`: none for a session in no
    /// process, or none known), so a zone's ask pokes no other agent.
    pub(in super::super) fn to_ask(offering: Vec<ProcessId>, named: Option<Option<ProcessId>>) -> Vec<ProcessId> {
        match named {
            None => offering,
            Some(process) => offering.into_iter().filter(|&offered| Some(offered) == process).collect(),
        }
    }

    /// One client's read: its requests, the processes and the CLI reads
    /// it waits on, and when it is answered whatever they do.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Waiting {
        reqs: Vec<RequestId>,
        asked: BTreeSet<ProcessId>,
        reading: BTreeSet<ReaderKey>,
        until: Instant,
    }

    /// The reads waiting, by client.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub(in super::super) struct QuotaReads {
        waiting: BTreeMap<Token, Waiting>,
    }

    impl QuotaReads {
        /// `client` sent `QUOTA_READ` `req` at `now`, `asked` are the
        /// processes with a `quota/status` out after it was stepped, and
        /// `reading` the CLI reads it started or joined: the requests to
        /// answer now, none when it waits. A read while the client's last
        /// waits joins it, with what it waits on.
        pub(in super::super) fn read(
            &mut self,
            client: Token,
            req: RequestId,
            asked: BTreeSet<ProcessId>,
            reading: BTreeSet<ReaderKey>,
            now: Instant,
        ) -> Vec<RequestId> {
            if let Some(waiting) = self.waiting.get_mut(&client) {
                waiting.reqs.push(req);
                waiting.asked.extend(asked);
                waiting.reading.extend(reading);
                return Vec::new();
            }
            if asked.is_empty() && reading.is_empty() {
                return vec![req];
            }
            self.waiting.insert(client, Waiting { reqs: vec![req], asked, reading, until: now + QUOTA_WAIT });
            Vec::new()
        }

        /// Whether any read waits.
        pub(in super::super) fn any(&self) -> bool {
            !self.waiting.is_empty()
        }

        /// The reads to answer at `now`: those past [`QUOTA_WAIT`], and
        /// those whose processes no longer have a request out
        /// (`out(process)` false) and whose CLI reads no longer run
        /// (`runs(key)` false).
        pub(in super::super) fn settle(
            &mut self,
            now: Instant,
            out: impl Fn(ProcessId) -> bool,
            runs: impl Fn(&ReaderKey) -> bool,
        ) -> Vec<(Token, Vec<RequestId>)> {
            let mut done = Vec::new();
            self.waiting.retain(|&client, waiting| {
                waiting.asked.retain(|&process| out(process));
                waiting.reading.retain(|key| runs(key));
                if (waiting.asked.is_empty() && waiting.reading.is_empty()) || now >= waiting.until {
                    done.push((client, std::mem::take(&mut waiting.reqs)));
                    false
                } else {
                    true
                }
            });
            done
        }

        /// `client` is gone: its read is answered to no one.
        pub(in super::super) fn forget(&mut self, client: Token) {
            self.waiting.remove(&client);
        }
    }

    #[cfg(test)]
    mod tests {
        use brindle_remote_protocol::SessionId;

        use super::*;

        fn process(id: SessionId) -> ProcessId {
            ProcessId::new(id)
        }

        const ONE: Token = 1;
        const TWO: Token = 2;

        fn none() -> BTreeSet<ReaderKey> {
            BTreeSet::new()
        }

        #[test]
        fn a_read_with_no_agent_asked_is_answered_at_once() {
            let mut reads = QuotaReads::default();
            assert_eq!(reads.read(ONE, 7, BTreeSet::new(), none(), Instant::now()), vec![7]);
            assert!(!reads.any());
        }

        #[test]
        fn a_read_is_answered_once_every_asked_process_answered() {
            let now = Instant::now();
            let mut reads = QuotaReads::default();
            assert!(reads.read(ONE, 7, BTreeSet::from([process(3), process(4)]), none(), now).is_empty());
            // 3 answered; 4 hasn't.
            assert!(reads.settle(now, |p| p == process(4), |_| false).is_empty());
            assert_eq!(reads.settle(now, |_| false, |_| false), vec![(ONE, vec![7])]);
            assert!(!reads.any());
        }

        #[test]
        fn a_read_asks_every_offering_process_and_a_sessions_read_its_own_alone() {
            let offering = vec![process(3), process(4)];
            assert_eq!(to_ask(offering.clone(), None), offering, "the Usage section's read");
            assert_eq!(to_ask(offering.clone(), Some(Some(process(4)))), vec![process(4)], "a zone's");
            // Its process offers no quota (an Antigravity zone's), or it
            // runs in none known: none is asked.
            assert_eq!(to_ask(offering.clone(), Some(Some(process(9)))), vec![]);
            assert_eq!(to_ask(offering, Some(None)), vec![]);
        }

        #[test]
        fn a_read_waits_for_the_cli_reads_it_started_or_joined() {
            let now = Instant::now();
            let agy = ReaderKey::Profile("Antigravity".into());
            let mut reads = QuotaReads::default();
            assert!(reads.read(ONE, 7, BTreeSet::new(), BTreeSet::from([agy.clone()]), now).is_empty());
            assert!(reads.settle(now, |_| false, |key| *key == agy).is_empty());
            assert_eq!(reads.settle(now, |_| false, |_| false), vec![(ONE, vec![7])]);
            // Or the wait's end, whatever runs.
            assert!(reads.read(ONE, 8, BTreeSet::new(), BTreeSet::from([agy]), now).is_empty());
            assert_eq!(reads.settle(now + QUOTA_WAIT, |_| true, |_| true), vec![(ONE, vec![8])]);
        }

        #[test]
        fn a_second_read_joins_the_first_and_both_go_after_the_wait() {
            let now = Instant::now();
            let mut reads = QuotaReads::default();
            assert!(reads.read(ONE, 7, BTreeSet::from([process(3)]), none(), now).is_empty());
            assert!(reads.read(ONE, 8, BTreeSet::new(), none(), now).is_empty());
            // Another client's read waits on its own.
            assert!(reads.read(TWO, 1, BTreeSet::from([process(3)]), none(), now).is_empty());
            assert!(reads.settle(now + QUOTA_WAIT - Duration::from_millis(1), |_| true, |_| true).is_empty());
            let mut done = reads.settle(now + QUOTA_WAIT, |_| true, |_| true);
            done.sort();
            assert_eq!(done, vec![(ONE, vec![7, 8]), (TWO, vec![1])]);
        }

        #[test]
        fn a_gone_clients_read_is_dropped() {
            let now = Instant::now();
            let mut reads = QuotaReads::default();
            assert!(reads.read(ONE, 7, BTreeSet::from([process(3)]), none(), now).is_empty());
            reads.forget(ONE);
            assert!(reads.settle(now + QUOTA_WAIT, |_| true, |_| true).is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::num::NonZeroU32;

    use brindle_remote_protocol::client::{AgentRestart, Spawn};

    use super::super::sessions::{ProgramEnd, Restart, RestartStage, SpawnRequest};
    use super::*;
    use brindle_term_core::shell_integration::PathStyle;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn a_stop_or_an_unused_exit_waits_for_held_agent_processes_and_a_step_down_doesnt() {
        for ending in [Ending::No, Ending::Stopping { sessions_left: false }] {
            assert!(exit_waits(ending, true), "{ending:?}");
            assert!(!exit_waits(ending, false), "{ending:?}");
        }
        assert!(!exit_waits(Ending::SteppingDown, true));
    }

    const QUIET: Seen = Seen {
        startup_adopted: true,
        awaiting_owner: false,
        busy: false,
        greeting: false,
    };

    // 3.1: the lifecycle.

    #[test]
    fn clients_are_accepted_once_the_startup_adoption_is_done() {
        let t0 = Instant::now();
        let mut life = Lifecycle::new();
        let adopting = Seen {
            startup_adopted: false,
            busy: true,
            ..QUIET
        };
        assert_eq!(life.tick(t0, adopting).accept, Accept::No);
        assert!(!life.accepting());
        let done = Seen { busy: true, ..QUIET };
        assert_eq!(life.tick(t0 + secs(1), done).accept, Accept::Now { grace: false });
        assert!(life.accepting());
        // Once.
        assert_eq!(life.tick(t0 + secs(2), done).accept, Accept::No);
        assert!(life.accepting());
    }

    #[test]
    fn the_grace_period_starts_with_accepting_and_ends_once() {
        let t0 = Instant::now();
        let mut life = Lifecycle::new();
        let awaiting = Seen {
            awaiting_owner: true,
            busy: true,
            ..QUIET
        };
        let tick = life.tick(t0, awaiting);
        assert_eq!(tick, Tick { accept: Accept::Now { grace: true }, end_grace: false });
        let before = t0 + RECONNECT_GRACE - Duration::from_millis(1);
        assert!(!life.tick(before, awaiting).end_grace);
        assert!(life.tick(t0 + RECONNECT_GRACE, awaiting).end_grace);
        assert!(!life.tick(t0 + RECONNECT_GRACE + secs(1), awaiting).end_grace);

        // Without an owner to wait for there is none.
        let mut life = Lifecycle::new();
        life.tick(t0, Seen { busy: true, ..QUIET });
        assert!(!life.tick(t0 + secs(60), QUIET).end_grace);
    }

    #[test]
    fn a_holder_adopted_later_gives_its_owners_a_grace_period_of_their_own() {
        let t0 = Instant::now();
        let busy = Seen { busy: true, ..QUIET };

        // While adopting, the grace period that starts with accepting is
        // theirs.
        let mut life = Lifecycle::new();
        life.holder_adopted(t0);
        life.tick(t0 + secs(1), Seen { startup_adopted: false, ..busy });
        assert!(!life.tick(t0 + RECONNECT_GRACE + secs(1), busy).end_grace);
        assert!(!life.tick(t0 + secs(60), busy).end_grace);

        // Once serving, one starts.
        let mut life = Lifecycle::new();
        life.tick(t0, busy);
        life.holder_adopted(t0 + secs(1));
        assert!(!life.tick(t0 + RECONNECT_GRACE, busy).end_grace);
        assert!(life.tick(t0 + secs(1) + RECONNECT_GRACE, busy).end_grace);

        // A later one never shortens one already running.
        let mut life = Lifecycle::new();
        life.tick(t0, Seen { awaiting_owner: true, ..busy });
        life.holder_adopted(t0 + secs(5));
        life.holder_adopted(t0 + secs(1));
        assert!(!life.tick(t0 + RECONNECT_GRACE, busy).end_grace);
        assert!(life.tick(t0 + secs(5) + RECONNECT_GRACE, busy).end_grace);
    }

    #[test]
    fn an_idle_core_exits_after_the_unused_limit() {
        let t0 = Instant::now();
        let mut life = Lifecycle::new();
        life.tick(t0, Seen { busy: true, ..QUIET });
        assert!(!life.should_exit(t0 + secs(60), Ending::No), "busy");
        // Idle from its first idle tick.
        life.tick(t0 + secs(1), QUIET);
        life.tick(t0 + secs(2), QUIET);
        let limit = t0 + secs(1) + UNUSED_LIMIT;
        assert!(!life.should_exit(limit - Duration::from_millis(1), Ending::No));
        assert!(life.should_exit(limit, Ending::No));
        // Anything busy starts it over.
        life.tick(t0 + secs(3), Seen { busy: true, ..QUIET });
        assert!(!life.should_exit(limit, Ending::No));
        life.tick(t0 + secs(4), QUIET);
        assert!(!life.should_exit(limit, Ending::No));
        assert!(life.should_exit(t0 + secs(4) + UNUSED_LIMIT, Ending::No));

        // A core still adopting is idle too.
        let mut life = Lifecycle::new();
        life.tick(t0, Seen { startup_adopted: false, ..QUIET });
        assert!(life.should_exit(t0 + UNUSED_LIMIT, Ending::No));
    }

    /// `agents-mcp-server`: a connection that hasn't said what it is may be
    /// a client, so it is waited for, and however many come one after the
    /// other, for no longer in all.
    #[test]
    fn connections_that_say_nothing_dont_keep_an_unused_core() {
        let t0 = Instant::now();
        let mut life = Lifecycle::new();
        let greeting = Seen { greeting: true, ..QUIET };
        life.tick(t0, QUIET);
        life.tick(t0 + UNUSED_LIMIT, greeting);
        assert!(!life.should_exit(t0 + UNUSED_LIMIT, Ending::No), "it may be a client");
        for n in 0..5 {
            life.tick(t0 + UNUSED_LIMIT + secs(n), greeting);
        }
        let limit = t0 + UNUSED_LIMIT + GREETING_LIMIT;
        assert!(!life.should_exit(limit - Duration::from_millis(1), Ending::No));
        assert!(life.should_exit(limit, Ending::No));
        // It was one: the core is used again.
        life.tick(limit, Seen { busy: true, ..QUIET });
        assert!(!life.should_exit(limit + secs(60), Ending::No));
        // It said something else, or went: the core exits as it would have.
        let mut life = Lifecycle::new();
        life.tick(t0, greeting);
        life.tick(t0 + UNUSED_LIMIT, QUIET);
        assert!(life.should_exit(t0 + UNUSED_LIMIT, Ending::No));
        assert!(life.should_exit(t0, Ending::SteppingDown));
    }

    #[test]
    fn a_stop_exits_once_the_sessions_ended_and_a_step_down_at_once() {
        let t0 = Instant::now();
        let mut life = Lifecycle::new();
        life.tick(t0, Seen { busy: true, ..QUIET });
        let cases = [
            (Ending::SteppingDown, true),
            (Ending::Stopping { sessions_left: false }, true),
            (Ending::Stopping { sessions_left: true }, false),
            (Ending::No, false),
        ];
        for (ending, exits) in cases {
            assert_eq!(life.should_exit(t0, ending), exits, "{ending:?}");
        }
        // A stopping core with sessions left still exits when idle long
        // enough, as any core does.
        life.tick(t0, QUIET);
        let stopping = Ending::Stopping { sessions_left: true };
        assert!(life.should_exit(t0 + UNUSED_LIMIT, stopping));
    }

    // 3.2: clients.

    #[test]
    fn a_hellos_linger_is_capped_and_process_info_needs_protocol_2() {
        let hello = |linger_secs, process_info| Hello {
            linger_secs,
            process_info,
            ..Hello::default()
        };
        let cases = [
            (1, hello(0, true), secs(0), false),
            (2, hello(0, true), secs(0), true),
            (3, hello(300, true), secs(300), true),
            (2, hello(300, false), secs(300), false),
            (2, hello(600, false), MAX_LINGER, false),
            (2, hello(u32::MAX, false), MAX_LINGER, false),
        ];
        for (protocol, hello, linger, process_info) in cases {
            assert_eq!(
                client_options(protocol, &hello),
                ClientOptions { linger, process_info },
                "{protocol} {hello:?}"
            );
        }
    }

    #[test]
    fn a_welcome_names_each_welcomed_holders_protocol_once() {
        assert_eq!(holder_protocols([]), Vec::<u32>::new());
        assert_eq!(holder_protocols([None]), Vec::<u32>::new());
        assert_eq!(holder_protocols([Some(2), None, Some(1), Some(2)]), [1, 2]);
    }

    #[test]
    fn a_clients_queue_pauses_past_the_high_mark_and_resumes_under_the_low() {
        let cases = [
            (false, 0, None),
            (false, CLIENT_QUEUE_HIGH, None),
            (false, CLIENT_QUEUE_HIGH + 1, Some(Mark::Pause)),
            (true, CLIENT_QUEUE_HIGH + 1, None),
            (true, CLIENT_QUEUE_LOW, None),
            (true, CLIENT_QUEUE_LOW - 1, Some(Mark::Resume)),
            (false, CLIENT_QUEUE_LOW - 1, None),
        ];
        for (over, queued, mark) in cases {
            assert_eq!(queue_mark(over, queued), mark, "over {over}, {queued} queued");
        }
    }

    #[test]
    fn frames_are_taken_under_the_mark_not_over_it_and_always_from_a_failed_client() {
        let cases = [
            (false, false, true),
            (true, false, false),
            (false, true, true),
            (true, true, true),
        ];
        for (over, failed, taken) in cases {
            assert_eq!(takes_frames(over, failed), taken, "over {over}, failed {failed}");
        }
    }

    // 3.2: holders.

    /// A holder that negotiated H1 3 once it welcomed the core.
    fn holder<'a>(named: Option<&'a str>, stage: Stage<'a>) -> HolderView<'a> {
        let protocol = match stage {
            Stage::Connected => None,
            Stage::Adopting { .. } | Stage::Adopted { .. } => Some(3),
        };
        HolderView { named, stage, protocol }
    }

    const MODES: [SpawnMode; 2] = [SpawnMode::Pty, SpawnMode::Pipes];

    #[test]
    fn spawns_go_to_the_first_adopted_holder_of_the_cores_build() {
        let other = holder(Some("b0"), Stage::Adopted { build: "b0" });
        let adopting = holder(Some("b1"), Stage::Adopting { build: "b1" });
        let own = holder(Some("b1"), Stage::Adopted { build: "b1" });
        // Its files may name another build than its WELCOME.
        let renamed = holder(Some("b0"), Stage::Adopted { build: "b1" });
        for mode in MODES {
            assert_eq!(placement(&[other, own], "b1", false, mode), Placement::Spawn(1));
            assert_eq!(placement(&[renamed, own], "b1", true, mode), Placement::Spawn(0));
            assert_eq!(placement(&[adopting, own], "b1", false, mode), Placement::Spawn(1));
        }
    }

    #[test]
    fn pipe_spawns_go_only_to_a_holder_that_negotiated_h1_3_else_one_starts() {
        let old = HolderView {
            named: Some("b1"),
            stage: Stage::Adopted { build: "b1" },
            protocol: Some(2),
        };
        let own = holder(Some("b1"), Stage::Adopted { build: "b1" });
        assert_eq!(placement(&[old, own], "b1", false, SpawnMode::Pipes), Placement::Spawn(1));
        assert_eq!(placement(&[old], "b1", false, SpawnMode::Pipes), Placement::Start);
        assert_eq!(placement(&[old], "b1", true, SpawnMode::Pipes), Placement::Wait);
        // A terminal's spawn goes to it as before.
        assert_eq!(placement(&[old, own], "b1", false, SpawnMode::Pty), Placement::Spawn(0));
    }

    #[test]
    fn without_one_they_wait_for_a_holder_coming_or_starting_else_one_starts() {
        let connected = holder(Some("b1"), Stage::Connected);
        let connected_other = holder(Some("b0"), Stage::Connected);
        let unnamed = holder(None, Stage::Connected);
        let adopting = holder(Some("b1"), Stage::Adopting { build: "b1" });
        let other = holder(Some("b0"), Stage::Adopted { build: "b0" });
        let cases: [(&[HolderView], bool, Placement); 8] = [
            (&[], false, Placement::Start),
            (&[], true, Placement::Wait),
            (&[connected], false, Placement::Wait),
            (&[connected_other, unnamed], false, Placement::Start),
            (&[other], false, Placement::Start),
            (&[other], true, Placement::Wait),
            // A holder of its build still adopting its sessions isn't
            // waited for: a holder starts.
            (&[adopting], false, Placement::Start),
            (&[adopting], true, Placement::Wait),
        ];
        for (holders, starting, expected) in cases {
            for mode in MODES {
                assert_eq!(
                    placement(holders, "b1", starting, mode),
                    expected,
                    "{holders:?} {starting} {mode:?}"
                );
            }
        }
    }

    #[test]
    fn a_started_holder_is_reached_once_one_of_the_build_takes_or_is_adopting() {
        let cases = [
            (vec![], false),
            (vec![holder(Some("b1"), Stage::Connected)], true),
            (vec![holder(Some("b0"), Stage::Connected)], false),
            (vec![holder(None, Stage::Connected)], false),
            (vec![holder(Some("b0"), Stage::Adopting { build: "b1" })], true),
            (vec![holder(Some("b1"), Stage::Adopting { build: "b0" })], false),
            (vec![holder(Some("b1"), Stage::Adopted { build: "b1" })], true),
            (vec![holder(Some("b1"), Stage::Adopted { build: "b0" })], false),
        ];
        for (holders, reached) in cases {
            assert_eq!(holder_reached(&holders, "b1"), reached, "{holders:?}");
        }
    }

    #[test]
    fn a_holder_of_another_build_drains() {
        assert_eq!(adoption("b1", "b1"), Adoption::Keep);
        assert_eq!(adoption("b0", "b1"), Adoption::Drain);
        assert_eq!(adoption("", "b1"), Adoption::Drain);
    }

    // 3.2: sessions.

    fn pid(pid: u32) -> NonZeroU32 {
        NonZeroU32::new(pid).unwrap()
    }

    fn spawn() -> SpawnRequest {
        SpawnRequest::Terminal(Spawn {
            req: 1,
            command: None,
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            cols: 80,
            rows: 24,
            cell_w: 0,
            cell_h: 0,
            scrollback: 100,
            policy: Policy::Kill,
            profile: None,
            cwd_required: false,
        })
    }

    /// A restart of an ended agent at `stage`.
    fn restarting(stage: RestartStage) -> Life {
        Life::Restarting {
            restart: Restart {
                restart: AgentRestart {
                    req: 1,
                    session: 2,
                    command: "agent".into(),
                    args: Vec::new(),
                    env: BTreeMap::new(),
                    terminals: false,
                    suggestions: Default::default(),
                    alone: false,
                    billing: Default::default(),
                    tools: false,
                },
                cwd: "/w".into(),
            },
            stage,
        }
    }

    /// One of each kind of life.
    fn lives() -> [Life; 9] {
        [
            Life::Starting { spawn: spawn(), hung_up: false },
            Life::Starting { spawn: spawn(), hung_up: true },
            restarting(RestartStage::Waiting),
            restarting(RestartStage::Placed { hung_up: false }),
            restarting(RestartStage::Placed { hung_up: true }),
            Life::Running { pid: pid(9) },
            Life::HungUp { pid: pid(9) },
            Life::ExitedAwaitingOwner { end: ProgramEnd::Exited { code: Some(0) }, pid: Some(pid(9)) },
            Life::AgentEnded { code: Some(1) },
        ]
    }

    // agents-process-lifecycle 3.1: what a holder's loss does.

    #[test]
    fn a_placed_restart_with_its_client_attached_is_placed_again() {
        let placed = restarting(RestartStage::Placed { hung_up: false });
        assert_eq!(lost_fate(&placed, SessionKind::Agent, true), LostFate::PlaceAgain);
    }

    #[test]
    fn a_placed_restart_with_no_client_ends_as_lost() {
        let placed = restarting(RestartStage::Placed { hung_up: false });
        assert_eq!(lost_fate(&placed, SessionKind::Agent, false), LostFate::EndRestart);
        // Hung up, it ends even with its client there.
        let hung_up = restarting(RestartStage::Placed { hung_up: true });
        assert_eq!(lost_fate(&hung_up, SessionKind::Agent, true), LostFate::EndRestart);
        assert_eq!(lost_fate(&hung_up, SessionKind::Agent, false), LostFate::EndRestart);
    }

    #[test]
    fn a_waiting_restart_is_untouched_by_a_holders_loss() {
        for attached in [false, true] {
            let waiting = restarting(RestartStage::Waiting);
            assert_eq!(lost_fate(&waiting, SessionKind::Agent, attached), LostFate::Unheld);
            let ended = Life::AgentEnded { code: None };
            assert_eq!(lost_fate(&ended, SessionKind::Agent, attached), LostFate::Unheld);
        }
    }

    #[test]
    fn a_starting_spawn_with_its_client_is_requeued_even_hung_up() {
        for hung_up in [false, true] {
            let starting = Life::Starting { spawn: spawn(), hung_up };
            for kind in [SessionKind::Terminal, SessionKind::Agent] {
                assert_eq!(lost_fate(&starting, kind, true), LostFate::Requeue);
                assert_eq!(lost_fate(&starting, kind, false), LostFate::Forget);
            }
        }
    }

    #[test]
    fn a_running_agent_is_stepped_lost() {
        for life in [Life::Running { pid: pid(9) }, Life::HungUp { pid: pid(9) }] {
            for attached in [false, true] {
                assert_eq!(lost_fate(&life, SessionKind::Agent, attached), LostFate::AgentLost);
            }
        }
    }

    /// C-4: a holder exits once its last session's exit is reported; the
    /// exit kept for the owner keeps its code.
    #[test]
    fn an_exit_kept_for_its_owner_outlives_its_holder() {
        let exited = Life::ExitedAwaitingOwner { end: ProgramEnd::Exited { code: Some(1) }, pid: Some(pid(9)) };
        for kind in [SessionKind::Terminal, SessionKind::Agent] {
            for attached in [false, true] {
                assert_eq!(lost_fate(&exited, kind, attached), LostFate::KeepExit);
            }
        }
    }

    #[test]
    fn a_terminal_with_its_client_is_reported_lost() {
        for life in [Life::Running { pid: pid(9) }, Life::HungUp { pid: pid(9) }] {
            assert_eq!(lost_fate(&life, SessionKind::Terminal, true), LostFate::ReportLost);
        }
    }

    #[test]
    fn a_terminal_with_no_client_is_lost_with_its_owner_away() {
        for life in [Life::Running { pid: pid(9) }, Life::HungUp { pid: pid(9) }] {
            assert_eq!(lost_fate(&life, SessionKind::Terminal, false), LostFate::LostAway);
        }
    }

    #[test]
    fn a_lost_agent_that_can_continue_is_kept_while_wanted() {
        let t0 = Instant::now();
        let running = Life::Running { pid: pid(9) };
        let [attached, lingering, awaiting, _] = ownerships(t0);
        for ownership in [attached, lingering, awaiting] {
            assert_eq!(after_loss(&ownership, &running, true), AfterLoss::Keep, "{ownership:?}");
        }
    }

    #[test]
    fn a_lost_agent_not_kept_is_reported_to_its_attached_client() {
        let running = Life::Running { pid: pid(9) };
        let hung_up = Life::HungUp { pid: pid(9) };
        let attached = Ownership::Attached(3);
        assert_eq!(after_loss(&attached, &running, false), AfterLoss::ReportLost);
        assert_eq!(after_loss(&attached, &hung_up, true), AfterLoss::ReportLost);
    }

    #[test]
    fn a_lost_agent_with_no_client_is_lost_with_its_owner_away() {
        let t0 = Instant::now();
        let running = Life::Running { pid: pid(9) };
        let [_, lingering, awaiting, detached] = ownerships(t0);
        assert_eq!(after_loss(&detached, &running, true), AfterLoss::LostAway);
        assert_eq!(after_loss(&detached, &running, false), AfterLoss::LostAway);
        assert_eq!(after_loss(&lingering, &running, false), AfterLoss::LostAway);
        assert_eq!(after_loss(&awaiting, &running, false), AfterLoss::LostAway);
    }

    /// One of each kind of ownership, and whether its owner may come back.
    fn ownerships(t0: Instant) -> [Ownership; 4] {
        [
            Ownership::Attached(3),
            Ownership::Lingering { until: t0, since: t0 },
            Ownership::AwaitingOwner { since: t0 },
            Ownership::Detached { since: t0 },
        ]
    }

    // agents-session-recovery 3.1.

    #[test]
    fn a_continuable_end_is_kept_while_attached_or_owned_unless_hung_up() {
        let t0 = Instant::now();
        for ownership in ownerships(t0) {
            for life in lives() {
                for continuable in [false, true] {
                    let wanted = match ownership {
                        Ownership::Attached(_)
                        | Ownership::Lingering { .. }
                        | Ownership::AwaitingOwner { .. } => true,
                        Ownership::Detached { .. } => false,
                    };
                    let expected = if continuable && wanted && !life.is_hung_up() {
                        EndFate::Keep
                    } else {
                        match exit_fate(&ownership, &life) {
                            ExitFate::KeepForOwner => EndFate::KeepForOwner,
                            ExitFate::Report => EndFate::Report,
                        }
                    };
                    assert_eq!(
                        end_fate(&ownership, &life, continuable),
                        expected,
                        "{ownership:?} {life:?} {continuable}"
                    );
                }
            }
        }
        // Spelled out for a running agent.
        let running = Life::Running { pid: pid(9) };
        let hung_up = Life::HungUp { pid: pid(9) };
        let [attached, lingering, awaiting, detached] = ownerships(t0);
        assert_eq!(end_fate(&attached, &running, true), EndFate::Keep);
        assert_eq!(end_fate(&lingering, &running, true), EndFate::Keep);
        assert_eq!(end_fate(&awaiting, &running, true), EndFate::Keep);
        assert_eq!(end_fate(&detached, &running, true), EndFate::Report);
        assert_eq!(end_fate(&attached, &hung_up, true), EndFate::Report);
        assert_eq!(end_fate(&attached, &running, false), EndFate::Report);
        assert_eq!(end_fate(&lingering, &running, false), EndFate::KeepForOwner);
        assert_eq!(end_fate(&lingering, &hung_up, true), EndFate::Report);
    }

    #[test]
    fn an_ended_agent_waits_only_for_a_lingering_client_and_a_detach_ends_it() {
        let cases = [
            (Policy::Kill, secs(0), Fate::HangUp),
            (Policy::Kill, secs(300), Fate::Linger(secs(300))),
            (Policy::Detach, secs(0), Fate::HangUp),
            (Policy::Detach, secs(300), Fate::HangUp),
        ];
        for (policy, linger, fate) in cases {
            assert_eq!(ended_gone_fate(policy, linger), fate, "{policy:?} {linger:?}");
        }
        for life in lives() {
            let ends = matches!(life, Life::AgentEnded { .. });
            assert_eq!(detach_ends(&life), ends, "{life:?}");
        }
    }

    #[test]
    fn a_restart_is_refused_unless_the_agent_ended_continuably_or_needs_a_login_with_a_command() {
        for life in lives() {
            for continuable in [false, true] {
                for needs_login in [false, true] {
                    for command in ["", " ", "fake-agent"] {
                        let no_command = command.trim().is_empty();
                        let expected = match (&life, continuable, needs_login, no_command) {
                            (Life::AgentEnded { .. }, true, _, false)
                            | (Life::Running { .. }, _, true, false) => None,
                            (Life::AgentEnded { .. }, true, _, true)
                            | (Life::Running { .. }, _, true, true) => {
                                Some("AGENT_RESTART needs a command")
                            }
                            (Life::AgentEnded { .. }, false, _, _) => {
                                Some("the agent can't continue this conversation")
                            }
                            (Life::Running { .. }, _, false, _)
                            | (
                                Life::Starting { .. }
                                | Life::Restarting { .. }
                                | Life::HungUp { .. }
                                | Life::ExitedAwaitingOwner { .. },
                                _,
                                _,
                                _,
                            ) => Some("the agent hasn't ended"),
                        };
                        let refusal = restart_refusal(&life, continuable, needs_login, command)
                            .map(|r| r.to_string());
                        assert_eq!(
                            refusal.as_deref(),
                            expected,
                            "{life:?} {continuable} {needs_login} {command:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_gone_clients_kill_sessions_hang_up_unless_they_linger() {
        let cases = [
            (Policy::Kill, false, secs(0), Fate::HangUp),
            (Policy::Kill, false, secs(300), Fate::Linger(secs(300))),
            (Policy::Kill, true, secs(300), Fate::HangUp),
            (Policy::Kill, true, secs(0), Fate::HangUp),
            (Policy::Detach, false, secs(0), Fate::Keep),
            (Policy::Detach, true, secs(0), Fate::Keep),
            (Policy::Detach, false, secs(300), Fate::Keep),
        ];
        for (policy, starting, linger, fate) in cases {
            assert_eq!(gone_fate(policy, starting, linger), fate, "{policy:?} {starting} {linger:?}");
        }
    }

    #[test]
    fn an_exit_is_kept_for_an_owner_that_may_come_back_unless_hung_up() {
        let t0 = Instant::now();
        let ownerships = [
            (Ownership::Attached(3), false),
            (Ownership::Lingering { until: t0, since: t0 }, true),
            (Ownership::AwaitingOwner { since: t0 }, true),
            (Ownership::Detached { since: t0 }, false),
        ];
        let running = Life::Running { pid: pid(9) };
        let hung_up = Life::HungUp { pid: pid(9) };
        for (ownership, may_return) in ownerships {
            let kept = if may_return { ExitFate::KeepForOwner } else { ExitFate::Report };
            assert_eq!(exit_fate(&ownership, &running), kept, "{ownership:?}");
            assert_eq!(exit_fate(&ownership, &hung_up), ExitFate::Report, "{ownership:?}");
        }
        // A session hung up as it started is hung up too.
        let starting = Life::Starting { spawn: spawn(), hung_up: true };
        let awaiting = Ownership::AwaitingOwner { since: t0 };
        assert_eq!(exit_fate(&awaiting, &starting), ExitFate::Report);
    }

    #[test]
    fn at_the_grace_periods_end_exits_are_forgotten_and_kill_sessions_hung_up() {
        for life in lives() {
            let (kill, detach) = match life {
                Life::ExitedAwaitingOwner { .. } | Life::AgentEnded { .. } => {
                    (GraceFate::Forget, GraceFate::Forget)
                }
                Life::Starting { .. }
                | Life::Restarting { .. }
                | Life::Running { .. }
                | Life::HungUp { .. } => (GraceFate::HangUp, GraceFate::LeaveDetached),
            };
            assert_eq!(grace_fate(Policy::Kill, &life), kill, "{life:?}");
            assert_eq!(grace_fate(Policy::Detach, &life), detach, "{life:?}");
        }
    }

    #[test]
    fn an_attach_is_refused_with_todays_texts() {
        let t0 = Instant::now();
        let running = Life::Running { pid: pid(9) };
        let hung_up = Life::HungUp { pid: pid(9) };
        let view = |life, ownership| SessionView {
            life,
            ownership,
            owner: None,
            kind: SessionKind::Terminal,
        };
        let detached = Ownership::Detached { since: t0 };
        let mine = Ownership::Attached(3);
        let theirs = Ownership::Attached(4);
        let cases = [
            (None, Some("no session 7")),
            (Some(view(&running, &mine)), Some("session 7 is already attached to this client")),
            (Some(view(&hung_up, &mine)), Some("session 7 is already attached to this client")),
            (Some(view(&running, &theirs)), Some("session 7 is attached to another client")),
            (Some(view(&hung_up, &detached)), Some("session 7 is ending")),
            (Some(view(&running, &detached)), None),
        ];
        // A terminal's attach is the same on every protocol.
        for protocol in 1..=AGENT_PROTOCOL {
            for (session, refused) in cases {
                let refusal =
                    attach_refusal(7, session, 3, protocol).map(|refusal| refusal.to_string());
                assert_eq!(refusal.as_deref(), refused, "{session:?} on {protocol}");
            }
        }
        // Whatever else they are, sessions with no client that aren't being
        // hung up are given: starting, exited, awaiting their owner.
        let awaiting = Ownership::AwaitingOwner { since: t0 };
        for life in lives() {
            let session = SessionView {
                life: &life,
                ownership: &awaiting,
                owner: None,
                kind: SessionKind::Terminal,
            };
            let refusal = attach_refusal(7, Some(session), 3, 3);
            assert_eq!(refusal.is_some(), life.is_hung_up(), "{life:?}");
        }
    }

    #[test]
    fn an_agent_session_is_refused_to_a_client_below_protocol_4_before_anything_else() {
        let t0 = Instant::now();
        let running = Life::Running { pid: pid(9) };
        let hung_up = Life::HungUp { pid: pid(9) };
        let agent = |life, ownership| SessionView {
            life,
            ownership,
            owner: None,
            kind: SessionKind::Agent,
        };
        let detached = Ownership::Detached { since: t0 };
        let theirs = Ownership::Attached(4);
        let text = "session 7 is an agent session, which needs client protocol 4";
        for session in [
            agent(&running, &detached),
            agent(&running, &theirs),
            agent(&hung_up, &detached),
        ] {
            for protocol in 1..AGENT_PROTOCOL {
                let refusal = attach_refusal(7, Some(session), 3, protocol);
                assert_eq!(refusal, Some(Refusal::NeedsAgentProtocol(7)));
                assert_eq!(refusal.map(|r| r.to_string()).as_deref(), Some(text));
            }
        }
        // On protocol 4 it is attached as a terminal is.
        assert_eq!(attach_refusal(7, Some(agent(&running, &detached)), 3, 4), None);
        assert_eq!(
            attach_refusal(7, Some(agent(&running, &theirs)), 3, 4),
            Some(Refusal::AttachedElsewhere(7))
        );
        // A session that doesn't exist is still "no session".
        assert_eq!(attach_refusal(7, None, 3, 3), Some(Refusal::NoSession(7)));
    }

    #[test]
    fn agent_sessions_are_shown_only_from_protocol_4_and_terminals_always() {
        for protocol in 1..=5 {
            assert!(shown(SessionKind::Terminal, protocol));
            assert_eq!(shown(SessionKind::Agent, protocol), protocol >= 4, "{protocol}");
        }
    }

    #[test]
    fn a_returning_owner_below_protocol_4_gets_no_agent_session_back() {
        let t0 = Instant::now();
        let token = ClientToken::from_wire("tok").unwrap();
        let running = Life::Running { pid: pid(9) };
        let awaiting = Ownership::AwaitingOwner { since: t0 };
        let view = |kind| SessionView {
            life: &running,
            ownership: &awaiting,
            owner: Some(&token),
            kind,
        };
        let sessions = [(1, view(SessionKind::Terminal)), (2, view(SessionKind::Agent))];
        assert_eq!(returning(&sessions, &token, 3), [1]);
        assert_eq!(returning(&sessions, &token, 4), [1, 2]);
    }

    #[test]
    fn agent_messages_below_protocol_4_are_refused_naming_the_message() {
        let cases = [
            (AgentRequest::Spawn, "SPAWN_AGENT needs client protocol 4"),
            (AgentRequest::Prompt, "AGENT_PROMPT needs client protocol 4"),
            (AgentRequest::Cancel, "AGENT_CANCEL needs client protocol 4"),
            (AgentRequest::Permission, "AGENT_PERMISSION needs client protocol 4"),
            (AgentRequest::Unqueue, "AGENT_UNQUEUE needs client protocol 4"),
            (AgentRequest::Resend, "AGENT_RESEND needs client protocol 4"),
            (AgentRequest::SendNow, "AGENT_SEND_NOW needs client protocol 4"),
            (AgentRequest::RemoteControl, "AGENT_REMOTE needs client protocol 4"),
            (AgentRequest::Rules, "AGENT_RULES needs client protocol 4"),
            (AgentRequest::RulesPause, "AGENT_RULES_PAUSE needs client protocol 4"),
            (AgentRequest::RuleTry, "AGENT_RULE_TRY needs client protocol 4"),
            (AgentRequest::Restart, "AGENT_RESTART needs client protocol 4"),
            (AgentRequest::Login, "AGENT_LOGIN needs client protocol 4"),
            (AgentRequest::Fetch, "AGENT_FETCH needs client protocol 4"),
            (AgentRequest::List, "AGENT_LIST needs client protocol 4"),
            (AgentRequest::Choose, "AGENT_CHOOSE needs client protocol 4"),
            (AgentRequest::SetOption, "AGENT_SET_OPTION needs client protocol 4"),
            (AgentRequest::UploadBegin, "AGENT_UPLOAD_BEGIN needs client protocol 4"),
            (AgentRequest::UploadChunk, "AGENT_UPLOAD_CHUNK needs client protocol 4"),
            (AgentRequest::UploadEnd, "AGENT_UPLOAD_END needs client protocol 4"),
            (AgentRequest::ReadAttachment, "AGENT_READ_ATTACHMENT needs client protocol 4"),
            (AgentRequest::FindFiles, "AGENT_FIND_FILES needs client protocol 4"),
            (AgentRequest::SetTitle, "AGENT_SET_TITLE needs client protocol 4"),
            (AgentRequest::DismissPlan, "AGENT_DISMISS_PLAN needs client protocol 4"),
            (AgentRequest::FindDirs, "FIND_DIRS needs client protocol 4"),
            (AgentRequest::Retry, "AGENT_RETRY needs client protocol 4"),
            (AgentRequest::Clear, "AGENT_CLEAR needs client protocol 4"),
            (AgentRequest::Reply, "AGENT_REPLY needs client protocol 4"),
            (AgentRequest::Usage, "USAGE needs client protocol 4"),
            (AgentRequest::Rewind, "AGENT_REWIND needs client protocol 4"),
            (AgentRequest::Fork, "AGENT_FORK needs client protocol 4"),
            (AgentRequest::Archive, "AGENT_ARCHIVE needs client protocol 4"),
            (AgentRequest::Rename, "AGENT_RENAME needs client protocol 4"),
            (AgentRequest::Watch, "AGENT_WATCH needs client protocol 4"),
            (AgentRequest::StopTask, "AGENT_STOP_TASK needs client protocol 4"),
            (AgentRequest::Goal, "AGENT_GOAL needs client protocol 4"),
            (AgentRequest::QuotaRead, "QUOTA_READ needs client protocol 4"),
            (AgentRequest::GitStatus, "GIT_STATUS needs client protocol 4"),
        ];
        for (request, text) in cases {
            for protocol in 1..AGENT_PROTOCOL {
                let refusal = agent_request_refusal(protocol, request).map(|r| r.to_string());
                assert_eq!(refusal.as_deref(), Some(text), "{protocol}");
            }
            assert_eq!(agent_request_refusal(4, request), None);
        }
    }

    /// `agents-file-mentions` decision 8: a core says it takes file
    /// searches only where they may be sent.
    #[test]
    fn file_searches_are_offered_on_protocol_4_alone() {
        assert_eq!((1..=4).map(offers_file_search).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(offers_dir_lookup).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(offers_git).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(|protocol| offers_usage(protocol, true)).collect::<Vec<_>>(), [false, false, false, true]);
        assert!(!offers_usage(4, false), "a core with no ledger offers none");
        assert_eq!((1..=4).map(offers_clear).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(offers_send_now).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(offers_remote_control).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(offers_rules).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(offers_paced).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(|protocol| offers_small_pictures(protocol, true)).collect::<Vec<_>>(), [false, false, false, true]);
        assert!(!offers_small_pictures(4, false), "a host that can't make them offers none");
        assert_eq!((1..=4).map(offers_manage).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!((1..=4).map(offers_background).collect::<Vec<_>>(), [false, false, false, true]);
    }

    /// `agents-permission-rules` decision 8: a holder's `WELCOME` stays in
    /// one frame whatever rules its sessions have, and one session's long
    /// ones don't cost the others theirs.
    #[test]
    fn a_holder_keeps_rules_as_far_as_there_is_room() {
        assert!(keeps_rules(0, MAX_HOLDER_RULES));
        assert!(keeps_rules(MAX_SESSION_RULES, 0) && !keeps_rules(MAX_SESSION_RULES + 1, 0));
        assert!(keeps_rules(2, MAX_HOLDER_RULES - 2) && !keeps_rules(3, MAX_HOLDER_RULES - 2));
        assert!(!keeps_rules(usize::MAX, usize::MAX));
        const { assert!(MAX_HOLDER_RULES + 256 * 1024 <= MAX_FRAME_PAYLOAD_SIZE) };
        // Both lists at their longest.
        const { assert!(MAX_SESSION_RULES >= 2 * brindle_rules::LIST_TEXT) };
    }

    /// `agents-remote-home-paths` decision 2: a core says its home
    /// directory on protocol 4 alone, in its host's normal form, and never
    /// one it doesn't know or no client would take.
    #[test]
    fn the_home_directory_is_said_on_protocol_4_alone_and_only_a_full_path() {
        let posix = |protocol, home| home_said(protocol, home, PathStyle::Posix);
        assert_eq!((1..=4).map(|protocol| posix(protocol, Some("/home/u"))).collect::<Vec<_>>(), [
            None,
            None,
            None,
            Some("/home/u".to_string())
        ]);
        assert_eq!(posix(4, Some("/home/u/")).as_deref(), Some("/home/u"));
        assert_eq!(home_said(4, Some("c:/Users/u/"), PathStyle::Windows).as_deref(), Some(r"C:\Users\u"));
        let long = format!("/{}", "a".repeat(MAX_DIR_PATH));
        for unsaid in [None, Some(""), Some("home/u"), Some("/home/u\n"), Some("/home/\u{202e}u"), Some(long.as_str())] {
            assert_eq!(posix(4, unsaid), None, "{:?}", unsaid.map(str::len));
        }
    }

    /// `agents-air-background-work`, decision 14: a watch or fetch of a
    /// thread the session doesn't hold says so.
    #[test]
    fn a_thread_the_session_doesnt_hold_is_refused_by_name() {
        assert_eq!(NoThread { session: 9, thread: 2 }.to_string(), "session 9: no subagent thread 2");
    }

    #[test]
    fn every_agent_message_is_gated_with_its_request_and_session() {
        use brindle_remote_protocol::client::{
            self, AgentChoose, AgentFetch, AgentList, AgentLogin, AgentPermission, AgentPrompt,
            AgentSetOption, AgentSetTitle, OptionValue, SessionRef, SpawnAgent,
        };
        let request = client::AgentRequest { req: 5, session: 9 };
        let cases = [
            (
                ToCore::SpawnAgent(SpawnAgent {
                    req: 5,
                    ..SpawnAgent::default()
                }),
                AgentRequest::Spawn,
                Some(5),
                None,
            ),
            (ToCore::AgentPrompt(AgentPrompt::text(5, 9, "hi")), AgentRequest::Prompt, Some(5), Some(9)),
            (
                ToCore::AgentUploadBegin(client::AgentUploadBegin {
                    req: 5,
                    session: 9,
                    upload: 1,
                    kind: client::UploadKind::Png,
                    name: "n".into(),
                    bytes: 8,
                    acks: false,
                }),
                AgentRequest::UploadBegin,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentUploadChunk(client::AgentUploadChunk {
                    session: 9,
                    upload: 1,
                    data: b"t".to_vec(),
                }),
                AgentRequest::UploadChunk,
                None,
                Some(9),
            ),
            (
                ToCore::AgentUploadEnd(client::AgentUploadEnd {
                    req: 5,
                    session: 9,
                    upload: 1,
                }),
                AgentRequest::UploadEnd,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentReadAttachment(client::AgentReadAttachment {
                    req: 5,
                    session: 9,
                    store: client::KeptStore::Sent,
                    id: 1,
                    offset: 0,
                    length: None,
                    within: None,
                }),
                AgentRequest::ReadAttachment,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentFindFiles(client::AgentFindFiles { req: 5, session: 9, query: "ma".into() }),
                AgentRequest::FindFiles,
                Some(5),
                Some(9),
            ),
            (
                ToCore::FindDirs(client::FindDirs { req: 5, check: Vec::new(), complete: Some("/".into()) }),
                AgentRequest::FindDirs,
                Some(5),
                None,
            ),
            (ToCore::Usage(client::Usage { req: 5, ..Default::default() }), AgentRequest::Usage, Some(5), None),
            (
                ToCore::QuotaRead(client::QuotaRead { req: 5, ..Default::default() }),
                AgentRequest::QuotaRead,
                Some(5),
                None,
            ),
            (
                ToCore::GitStatus(client::GitStatus { req: 5, dir: "/srv/app".into(), command: None }),
                AgentRequest::GitStatus,
                Some(5),
                None,
            ),
            (
                ToCore::AgentRewind(client::AgentRewind { req: 5, session: 9, entry: 3 }),
                AgentRequest::Rewind,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentFork(client::AgentFork { req: 5, session: 9, entry: None }),
                AgentRequest::Fork,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentArchive(client::AgentArchive {
                    req: 5,
                    session: 9,
                    conversation: "c".into(),
                    archived: true,
                }),
                AgentRequest::Archive,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentRename(client::AgentRename {
                    req: 5,
                    session: 9,
                    conversation: "c".into(),
                    title: "T".into(),
                }),
                AgentRequest::Rename,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentWatch(client::AgentWatch { req: 5, session: 9, thread: Some(1) }),
                AgentRequest::Watch,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentStopTask(client::AgentStopTask { req: 5, session: 9, task: "b1".into() }),
                AgentRequest::StopTask,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentGoal(client::AgentGoal { req: 5, session: 9, action: client::GoalAction::Clear }),
                AgentRequest::Goal,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentCancel(SessionRef { session: 9 }),
                AgentRequest::Cancel,
                None,
                Some(9),
            ),
            (
                ToCore::AgentPermission(AgentPermission {
                    req: 5,
                    session: 9,
                    entry: 3,
                    option: None,
                    thread: None,
                }),
                AgentRequest::Permission,
                Some(5),
                Some(9),
            ),
            (ToCore::AgentUnqueue(request.clone()), AgentRequest::Unqueue, Some(5), Some(9)),
            (ToCore::AgentResend(request.clone()), AgentRequest::Resend, Some(5), Some(9)),
            (ToCore::AgentSendNow(request), AgentRequest::SendNow, Some(5), Some(9)),
            (
                ToCore::AgentRemote(client::AgentRemote { req: 5, session: 9, on: true }),
                AgentRequest::RemoteControl,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentRulesPause(client::AgentRulesPause { req: 5, session: 9, paused: true }),
                AgentRequest::RulesPause,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentRuleTry(client::AgentRuleTry { req: 5, session: 9, entry: 1, thread: None, when: None }),
                AgentRequest::RuleTry,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentRestart(AgentRestart {
                    req: 5,
                    session: 9,
                    ..AgentRestart::default()
                }),
                AgentRequest::Restart,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentLogin(AgentLogin {
                    req: 5,
                    session: 9,
                    method: "m".into(),
                }),
                AgentRequest::Login,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentFetch(AgentFetch {
                    req: 5,
                    session: 9,
                    before: 1,
                    max_bytes: 0,
                    thread: None,
                }),
                AgentRequest::Fetch,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentList(AgentList {
                    req: 5,
                    session: 9,
                    cursor: None,
                    archived: false,
                }),
                AgentRequest::List,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentChoose(AgentChoose {
                    req: 5,
                    session: 9,
                    conversation: None,
                    suggestions: Default::default(),
                    kept: Vec::new(),
                }),
                AgentRequest::Choose,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentSetOption(AgentSetOption {
                    req: 5,
                    session: 9,
                    option: "mode".into(),
                    value: OptionValue::Toggle { on: true },
                }),
                AgentRequest::SetOption,
                Some(5),
                Some(9),
            ),
            (
                ToCore::AgentSetTitle(AgentSetTitle {
                    req: 6,
                    session: 9,
                    title: "Build".into(),
                }),
                AgentRequest::SetTitle,
                Some(6),
                Some(9),
            ),
            (
                ToCore::AgentDismissPlan(client::AgentDismissPlan {
                    req: 7,
                    session: 9,
                    plan: None,
                }),
                AgentRequest::DismissPlan,
                Some(7),
                Some(9),
            ),
            (
                ToCore::AgentRetry(client::AgentRetry {
                    req: 8,
                    session: 9,
                    entry: 4,
                }),
                AgentRequest::Retry,
                Some(8),
                Some(9),
            ),
            (
                ToCore::AgentReply(client::AgentReply {
                    req: 10,
                    session: 9,
                    entry: 6,
                    reply: client::Reply::Skip,
                }),
                AgentRequest::Reply,
                Some(10),
                Some(9),
            ),
        ];
        for (message, request, req, session) in cases {
            assert_eq!(
                agent_request(&message),
                Some(Gated {
                    request,
                    req,
                    session
                }),
                "{message:?}"
            );
        }
    }

    #[test]
    fn no_terminal_message_is_gated() {
        use brindle_remote_protocol::client::{
            Attach, Data, Detach, Kill, KillTarget, Reparent, Request, Resize, SessionRef,
            SetLayout,
        };
        let terminal = match spawn() {
            SpawnRequest::Terminal(spawn) => spawn,
            SpawnRequest::Agent { .. } => unreachable!("a terminal's spawn"),
        };
        let messages = [
            ToCore::Hello(Hello::default()),
            ToCore::Spawn(terminal),
            ToCore::Data(Data {
                session: 9,
                bytes: b"x".to_vec(),
            }),
            ToCore::Resize(Resize {
                session: 9,
                cols: 80,
                rows: 24,
                cell_w: 0,
                cell_h: 0,
            }),
            ToCore::Close(SessionRef { session: 9 }),
            ToCore::Attach(Attach {
                req: 5,
                session: 9,
                cols: 80,
                rows: 24,
                page: None,
            }),
            ToCore::Detach(Detach::default()),
            ToCore::List(Request { req: 5 }),
            ToCore::Kill(Kill {
                req: 5,
                target: KillTarget::All,
            }),
            ToCore::Status(Request { req: 5 }),
            ToCore::Stop(Request { req: 5 }),
            ToCore::StepDown(Request { req: 5 }),
            ToCore::Reparent(Reparent {
                session: 9,
                hwnd: 0,
            }),
            ToCore::SetLayout(SetLayout::default()),
        ];
        for message in messages {
            assert_eq!(agent_request(&message), None, "{message:?}");
        }
    }

    #[test]
    fn an_agent_spawn_needs_a_command() {
        for command in ["", "  ", "\t"] {
            assert_eq!(agent_spawn_refusal(command, &[], &[]), Some("an agent session needs a command"));
        }
        assert_eq!(agent_spawn_refusal("fake-agent", &[], &[]), None);
    }

    /// `agents-option-restore-fresh` decision 7: a continue's brought
    /// values keep the protocol's bounds (each bound is the reducer's
    /// `brought_refusal`'s, tested there), after the command.
    #[test]
    fn an_agent_spawns_brought_values_keep_the_protocols_bounds() {
        let model = |id: &str| KeptValue {
            id: id.into(),
            name: "Model".into(),
            value: brindle_remote_protocol::client::OptionValue::Choice { value: "sonnet".into() },
            shown: "Sonnet".into(),
        };
        assert_eq!(agent_spawn_refusal("agent", &[], &[model("model")]), None);
        let many: Vec<KeptValue> = (0..=MAX_STARTING_OPTIONS).map(|n| model(&format!("o{n}"))).collect();
        assert_eq!(agent_spawn_refusal("agent", &[], &many[1..]), None);
        assert_eq!(agent_spawn_refusal("agent", &[], &many), Some("a conversation brings at most 32 values"));
        assert_eq!(agent_spawn_refusal("agent", &[], &[model("")]), Some("a brought value needs an option id"));
        assert_eq!(
            agent_spawn_refusal("agent", &[], &[model("mo\u{1b}del")]),
            Some("a brought value holds a control character")
        );
        assert_eq!(agent_spawn_refusal("", &[], &[model("")]), Some("an agent session needs a command"));
    }

    #[test]
    fn an_agent_spawns_starting_values_keep_the_protocols_bounds() {
        let text = |option: &str, text: &str| StartingOption {
            option: option.into(),
            value: StartingValue::Text { text: text.into() },
        };
        let flag = |option: &str| StartingOption {
            option: option.into(),
            value: StartingValue::Flag { on: true },
        };
        let ok = [text("mode", "plan"), flag("fast"), text(&"m".repeat(MAX_STARTING_TEXT), "é")];
        assert_eq!(agent_spawn_refusal("agent", &ok, &[]), None);
        let many: Vec<StartingOption> = (0..=MAX_STARTING_OPTIONS).map(|n| flag(&format!("o{n}"))).collect();
        assert_eq!(agent_spawn_refusal("agent", &many[1..], &[]), None);
        let cases = [
            (many, "a session takes at most 32 starting values"),
            (vec![flag("")], "a starting value needs an option"),
            (vec![text("", "plan")], "a starting value needs an option"),
            (vec![text(&"m".repeat(MAX_STARTING_TEXT + 1), "x")], "a starting value's option or text is over 1 KiB"),
            (vec![text("mode", &"p".repeat(MAX_STARTING_TEXT + 1))], "a starting value's option or text is over 1 KiB"),
            (vec![text("mo\nde", "plan")], "a starting value's option or text holds a control character"),
            (vec![text("mode", "pl\u{1b}an")], "a starting value's option or text holds a control character"),
            (vec![flag("fa\u{7f}st")], "a starting value's option or text holds a control character"),
        ];
        for (options, why) in cases {
            assert_eq!(agent_spawn_refusal("agent", &options, &[]), Some(why), "{options:?}");
        }
        // The command comes first.
        assert_eq!(agent_spawn_refusal("", &[flag("")], &[]), Some("an agent session needs a command"));
    }

    /// A required directory that isn't one is named as the client sent it,
    /// without control characters and at most 200 characters, and none is
    /// an empty name (`profiles-ask-directory`, decision 4).
    #[test]
    fn a_missing_required_directory_is_named_as_sent() {
        assert_eq!(not_a_directory(Some("/srv/app")), "/srv/app isn't a directory here");
        assert_eq!(not_a_directory(Some("/srv/\u{1b}[31mapp\n")), "/srv/[31mapp isn't a directory here");
        let long = format!("/{}", "a".repeat(300));
        assert_eq!(not_a_directory(Some(&long)), format!("{} isn't a directory here", &long[..200]));
        assert_eq!(not_a_directory(None), " isn't a directory here");
    }

    // agents-sessions 4.6: agent checkpoints.

    #[test]
    fn an_agent_session_is_checkpointed_at_every_moment_the_reducer_names() {
        let moments = [
            Moment::Started,
            Moment::BeforeRequest,
            Moment::TurnEnded,
            Moment::QueueChanged,
            Moment::Permission,
            Moment::Question,
            Moment::AgentTurn,
            Moment::Stopped,
            Moment::Login,
            Moment::Answered,
            Moment::Dismissed,
            Moment::Read,
            Moment::Rewound,
            Moment::Tools,
            Moment::RemoteControl,
            Moment::Rules,
        ];
        for moment in moments {
            assert!(agent_checkpoint_due(AgentCheckpoint::Stepped(Some(moment)), 0), "{moment:?}");
        }
    }

    #[test]
    fn an_agent_session_is_checkpointed_before_a_step_down_and_on_a_detach() {
        assert!(agent_checkpoint_due(AgentCheckpoint::StepDown, 0));
        assert!(agent_checkpoint_due(AgentCheckpoint::Detach, 0));
    }

    #[test]
    fn otherwise_an_agent_session_is_checkpointed_past_512_kib_of_stdout() {
        let quiet = AgentCheckpoint::Stepped(None);
        assert_eq!(CHECKPOINT_AFTER, 512 * 1024);
        assert!(!agent_checkpoint_due(quiet, 0));
        assert!(!agent_checkpoint_due(quiet, CHECKPOINT_AFTER));
        assert!(agent_checkpoint_due(quiet, CHECKPOINT_AFTER + 1));
    }

    #[test]
    fn a_returning_owner_gets_its_sessions_that_have_no_client() {
        let t0 = Instant::now();
        let token = ClientToken::from_wire("tok").unwrap();
        let other = ClientToken::from_wire("other").unwrap();
        let running = Life::Running { pid: pid(9) };
        let exited = Life::ExitedAwaitingOwner { end: ProgramEnd::Exited { code: None }, pid: Some(pid(9)) };
        let hung_up = Life::HungUp { pid: pid(9) };
        let starting = Life::Starting { spawn: spawn(), hung_up: false };
        let ended = Life::AgentEnded { code: Some(1) };
        let awaiting = Ownership::AwaitingOwner { since: t0 };
        let lingering = Ownership::Lingering { until: t0, since: t0 };
        let detached = Ownership::Detached { since: t0 };
        let attached = Ownership::Attached(3);
        let view = |life, ownership, owner| SessionView {
            life,
            ownership,
            owner,
            kind: SessionKind::Terminal,
        };
        let sessions = [
            (1, view(&running, &awaiting, Some(&token))),
            (2, view(&running, &lingering, Some(&token))),
            (3, view(&exited, &detached, Some(&token))),
            (4, view(&running, &attached, Some(&token))),
            (5, view(&hung_up, &detached, Some(&token))),
            (6, view(&starting, &detached, Some(&token))),
            (7, view(&running, &detached, Some(&other))),
            (8, view(&running, &detached, None)),
            // An ended agent kept for its owner is given back, for its
            // replay.
            (9, view(&ended, &lingering, Some(&token))),
        ];
        for protocol in 1..=AGENT_PROTOCOL {
            assert_eq!(returning(&sessions, &token, protocol), [1, 2, 3, 9]);
            assert_eq!(returning(&sessions, &other, protocol), [7]);
        }
    }

    // 3.2: process info.

    #[test]
    fn a_look_reads_flagged_sessions_and_keeps_the_unsettled_flagged() {
        let t0 = Instant::now();
        let cases = [
            (false, t0, t0 + secs(5), Look::Skip),
            (true, t0, t0, Look::Keep),
            (true, t0, t0 + ACTIVITY_SETTLE - Duration::from_millis(1), Look::Keep),
            (true, t0, t0 + ACTIVITY_SETTLE, Look::Read),
            (true, t0, t0 + secs(5), Look::Read),
            // Activity after the look (a clock read before it) is recent.
            (true, t0 + secs(1), t0, Look::Keep),
        ];
        for (active, active_at, now, expected) in cases {
            assert_eq!(look(active, active_at, now), expected, "{active} {:?}", now - t0);
        }
    }

    #[test]
    fn a_client_is_told_of_a_foreground_program_only_when_it_changed() {
        let vim = Foreground { name: Some("vim".into()), cwd: Some("/src".into()) };
        let moved = Foreground { cwd: Some("/tmp".into()), ..vim.clone() };
        assert!(foreground_changed(None, &vim));
        assert!(!foreground_changed(Some(&vim), &vim));
        assert!(foreground_changed(Some(&vim), &moved));
        assert!(foreground_changed(None, &Foreground::default()));
    }

    // agents-log-paging 2.3: how a checkpoint is written, pages, fetches.

    /// A base of 1000 bytes and 400 of segments, the last numbered 3; what
    /// they left doesn't matter here.
    fn known() -> Stored {
        Stored::Known {
            base: 1000,
            appended: 400,
            live: 0,
            seq: 3,
            written: Written::default(),
        }
    }
    const STEPPED: AgentCheckpoint = AgentCheckpoint::Stepped(None);
    const TAKES: HolderAppends = HolderAppends::Takes;

    /// A segment of `len` bytes holding no partial line: events only.
    fn events(len: u64) -> Option<SegmentSize> {
        Some(SegmentSize {
            len,
            line: LineWritten::None,
        })
    }

    #[test]
    fn a_checkpoint_is_appended_to_a_known_base_by_a_holder_that_takes_appends() {
        assert_eq!(agent_checkpoint_form(&known(), STEPPED, events(100), false, TAKES), CheckpointForm::Append);
        assert_eq!(
            agent_checkpoint_form(&known(), AgentCheckpoint::Detach, events(600), false, TAKES),
            CheckpointForm::Append,
            "segments as large as the base still append"
        );
        assert_eq!(known().next_seq(), 4);
        let session = crate::acp::reduce::AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        let segment =
            crate::acp::checkpoint::encode_segment(&session, Vec::new(), Vec::new(), 4, &Written::default())
                .expect("it fits");
        let encoded = crate::acp::checkpoint::encode(&session).expect("it fits");
        assert_eq!(
            known().appended(events(100).expect("a size"), segment.changes.clone()),
            Stored::Known {
                base: 1000,
                appended: 500,
                live: 0,
                seq: 4,
                written: encoded.written.clone(),
            },
            "what the segment wrote is what the stored records leave"
        );
        assert_eq!(
            Stored::whole(77, encoded.written.clone()),
            Stored::Known {
                base: 77,
                appended: 0,
                live: 0,
                seq: 0,
                written: encoded.written,
            }
        );
        assert_eq!(Stored::Unknown.next_seq(), 1);
        assert_eq!(Stored::Unknown.appended(events(5).expect("a size"), segment.changes), Stored::Unknown);
    }

    #[test]
    fn each_reason_to_write_a_checkpoint_whole() {
        let whole = |stored: &Stored,
                     at: AgentCheckpoint,
                     segment: Option<SegmentSize>,
                     trimmed: bool,
                     holder: HolderAppends| {
            assert_eq!(
                agent_checkpoint_form(stored, at, segment, trimmed, holder),
                CheckpointForm::Whole,
                "{stored:?} {at:?} {segment:?} {trimmed} {holder:?}"
            );
        };
        // Unknown: new, adopted, restarted, or after a holder's ERROR.
        whole(&Stored::Unknown, STEPPED, events(1), false, TAKES);
        // A step-down: the next core adopts one compact base.
        whole(&known(), AgentCheckpoint::StepDown, events(1), false, TAKES);
        // A trim since the last checkpoint compacts it.
        whole(&known(), STEPPED, events(1), true, TAKES);
        // The segments would outgrow the base.
        whole(&known(), STEPPED, events(601), false, TAKES);
        // The blob would pass 96 MiB.
        let big = Stored::Known {
            base: MAX_CHECKPOINT_LEN / 2,
            appended: MAX_CHECKPOINT_LEN / 2 - 10,
            live: 0,
            seq: 9,
            written: Written::default(),
        };
        whole(&big, STEPPED, events(11), false, TAKES);
        assert_eq!(
            agent_checkpoint_form(&big, STEPPED, events(10), false, TAKES),
            CheckpointForm::Append,
            "exactly 96 MiB still appends"
        );
        // A segment too large to encode, or none encoded.
        whole(&known(), STEPPED, None, false, TAKES);
        // A holder that hasn't welcomed the core, or negotiated below H1 3.
        whole(&known(), STEPPED, events(1), false, HolderAppends::WholeOnly);
        assert!(!agent_appendable(&known(), STEPPED, false, HolderAppends::WholeOnly));
        assert!(agent_appendable(&known(), STEPPED, false, TAKES));
    }

    /// `agents-checkpoint-partial-line` decision 2: the line still arriving
    /// counts beside the base, and its bytes count as overhead once a
    /// segment no longer continues it.
    #[test]
    fn a_line_still_arriving_counts_beside_the_base() {
        const KIB: u64 = 1024;
        const MIB: u64 = 1024 * KIB;
        let form = |base: u64, appended: u64, live: u64, segment: SegmentSize| {
            let stored = Stored::Known {
                base,
                appended,
                live,
                seq: 7,
                written: Written::default(),
            };
            agent_checkpoint_form(&stored, STEPPED, Some(segment), false, TAKES)
        };
        let step = 512 * KIB;
        // A line continued to 4 MiB under a 4 KiB base, about 1 KiB of
        // other fields a record: appended.
        let continued = SegmentSize {
            len: step + KIB,
            line: LineWritten::Continued { added: step },
        };
        assert_eq!(form(4 * KIB, 4 * MIB - step + 7 * KIB, 4 * MIB - step, continued), CheckpointForm::Append);
        // The same bytes as events: whole.
        let as_events = SegmentSize {
            len: step + KIB,
            line: LineWritten::None,
        };
        assert_eq!(form(4 * KIB, 4 * MIB - step + 7 * KIB, 0, as_events), CheckpointForm::Whole);
        // The line ended after 8 MiB held in segments: its bytes are
        // overhead now, and the next checkpoint is whole.
        let small = SegmentSize {
            len: KIB,
            line: LineWritten::None,
        };
        assert_eq!(form(4 * KIB, 8 * MIB + 16 * KIB, 8 * MIB, small), CheckpointForm::Whole);
        // A new line started: the old line's bytes are overhead, the new
        // line's live.
        let new_line = SegmentSize {
            len: KIB + 100,
            line: LineWritten::Whole { len: 100 },
        };
        assert_eq!(form(4 * KIB, 2 * MIB + 4 * KIB, 2 * MIB, new_line), CheckpointForm::Whole);
        assert_eq!(
            form(4 * MIB, 2 * MIB + 4 * KIB, 2 * MIB, new_line),
            CheckpointForm::Append,
            "under a base larger than the dead bytes it still appends"
        );
        // A long new line, written whole by its first segment, is live.
        let long_new = SegmentSize {
            len: 3 * MIB + KIB,
            line: LineWritten::Whole { len: 3 * MIB },
        };
        assert_eq!(form(4 * KIB, 2 * KIB, 0, long_new), CheckpointForm::Append);
        // The 96 MiB check still binds, however much of it is live.
        let half = MAX_CHECKPOINT_LEN / 2;
        let tail = |len: u64| SegmentSize {
            len,
            line: LineWritten::Continued { added: len },
        };
        assert_eq!(form(half, half - 10, half - 20, tail(11)), CheckpointForm::Whole);
        assert_eq!(form(half, half - 10, half - 20, tail(10)), CheckpointForm::Append);
        // What is live after each kind of segment.
        assert_eq!(live_after(500, LineWritten::None), 0);
        assert_eq!(live_after(500, LineWritten::Whole { len: 30 }), 30);
        assert_eq!(live_after(500, LineWritten::Continued { added: 30 }), 530);
        assert_eq!(live_after(u64::MAX, LineWritten::Continued { added: 30 }), u64::MAX);
        // `Stored::appended` carries it, and never past the segments' bytes.
        let stored = |appended, live| Stored::Known {
            base: 4 * KIB,
            appended,
            live,
            seq: 1,
            written: Written::default(),
        };
        let session = crate::acp::reduce::AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        let changes = crate::acp::checkpoint::encode_segment(&session, Vec::new(), Vec::new(), 2, &Written::default())
            .expect("it fits")
            .changes;
        let live_of = |stored: Stored| match stored {
            Stored::Known { live, appended, .. } => (live, appended),
            Stored::Unknown => panic!("known"),
        };
        assert_eq!(live_of(stored(KIB, 0).appended(continued, changes.clone())), (step, 2 * KIB + step));
        assert_eq!(live_of(stored(KIB + step, step).appended(continued, changes.clone())), (2 * step, 2 * KIB + 2 * step));
        assert_eq!(live_of(stored(KIB + step, step).appended(small, changes.clone())), (0, 2 * KIB + step));
        assert_eq!(live_of(stored(0, 0).appended(tail(10), changes)), (10, 10));
    }

    /// `agents-checkpoint-partial-line` decision 3: appends go to any
    /// holder that negotiated H1 3, its build aside.
    #[test]
    fn a_holder_that_negotiated_h1_3_takes_appends_whatever_its_build() {
        assert_eq!(APPEND_PROTOCOL, 3);
        assert_eq!(holder_appends(None), HolderAppends::WholeOnly, "not welcomed yet");
        assert_eq!(holder_appends(Some(1)), HolderAppends::WholeOnly);
        assert_eq!(holder_appends(Some(2)), HolderAppends::WholeOnly);
        assert_eq!(holder_appends(Some(3)), HolderAppends::Takes);
        assert_eq!(holder_appends(Some(4)), HolderAppends::Takes);
        // A draining holder of another build that negotiated H1 3 appends,
        // as one of the core's build does.
        assert_eq!(adoption("b0", "b1"), Adoption::Drain);
        assert_eq!(
            agent_checkpoint_form(&known(), STEPPED, events(100), false, holder_appends(Some(3))),
            CheckpointForm::Append
        );
    }

    #[test]
    fn a_page_is_at_most_256_kib_and_that_when_unasked() {
        assert_eq!(PAGE_BYTES, 256 * 1024);
        assert_eq!(page_budget(None), PAGE_BYTES);
        assert_eq!(page_budget(Some(16_384)), 16_384);
        assert_eq!(page_budget(Some(u32::MAX)), PAGE_BYTES);
        assert_eq!(page_budget(Some(0)), 0);
    }

    #[test]
    fn each_fetch_refusal_and_its_text() {
        let view = |kind, attached_here, replay_pending| FetchView {
            kind,
            attached_here,
            replay_pending,
        };
        let refused = |session| agent_fetch_refusal(2, session).map(|r| r.to_string());
        let ready = view(SessionKind::Agent, true, false);
        assert_eq!(refused(Some(ready)), None);
        assert_eq!(refused(None).as_deref(), Some("no session 2"));
        assert_eq!(
            refused(Some(view(SessionKind::Terminal, true, false))).as_deref(),
            Some("session 2 isn't an agent session")
        );
        assert_eq!(
            refused(Some(view(SessionKind::Agent, false, false))).as_deref(),
            Some("session 2 isn't attached to this client")
        );
        assert_eq!(
            refused(Some(view(SessionKind::Agent, true, true))).as_deref(),
            Some("session 2's replay hasn't ended")
        );
    }

    /// What a segment may hold beyond its events and the partial line's
    /// new bytes (`agents-checkpoint-deltas` decision 7): the record's
    /// header and the fields written whole in every record (decision 4),
    /// at the sizes of these tests' conversations.
    const RECORD_ALLOWANCE: u64 = 1024;

    /// Drives a reducer session the way the core does: checkpoints when
    /// [`agent_checkpoint_due`] says, written as [`agent_checkpoint_form`]
    /// says, counting the bytes the holder is sent and the records, and
    /// keeping what the holder stores. Every appended segment is checked
    /// against [`RECORD_ALLOWANCE`] (decision 7's first assertion).
    struct Checkpointing {
        session: crate::acp::reduce::AgentSession,
        stored: Stored,
        /// Whether the holder takes appends (`agents-checkpoint-partial-line`
        /// decision 3): a holder of another build that negotiated H1 3 does.
        holder: HolderAppends,
        unsaved: Vec<brindle_transcript::Event>,
        threads: Vec<(brindle_transcript::ThreadId, brindle_transcript::Event)>,
        since: u64,
        written: u64,
        records: u64,
        /// The whole checkpoints written, and the segments.
        wholes: u64,
        wholes_after_trims: u64,
        /// The encoded length of every event the session applied.
        added: u64,
        /// The encoded length of the events the appended segments carried,
        /// before a segment merges them (so at least what they hold).
        events: u64,
        /// The form and length of the last checkpoint written.
        last: Option<(CheckpointForm, u64)>,
        /// What the holder stores: the last base and its segments.
        blob: Vec<u8>,
        now: Instant,
    }

    impl Checkpointing {
        fn new(session: crate::acp::reduce::AgentSession) -> Self {
            Self {
                session,
                stored: Stored::Unknown,
                holder: HolderAppends::Takes,
                unsaved: Vec::new(),
                threads: Vec::new(),
                since: 0,
                written: 0,
                records: 0,
                wholes: 0,
                wholes_after_trims: 0,
                added: 0,
                events: 0,
                last: None,
                blob: Vec::new(),
                now: Instant::now(),
            }
        }

        fn step(&mut self, input: crate::acp::reduce::Input<'_>) -> crate::acp::reduce::Output {
            let fed = match &input {
                crate::acp::reduce::Input::Stdout(bytes) => bytes.len() as u64,
                _ => 0,
            };
            let out = crate::acp::reduce::step(&mut self.session, input, self.now);
            self.since += fed;
            self.added += out.events.iter().map(|event| event.encoded_len() as u64).sum::<u64>();
            self.unsaved.extend(out.events.iter().cloned());
            self.threads.extend(out.threads.iter().cloned());
            let at = AgentCheckpoint::Stepped(out.checkpoint);
            if agent_checkpoint_due(at, self.since) {
                self.checkpoint(at);
            }
            out
        }

        /// The bytes the partial line gained since the last checkpoint: at
        /// most what was fed since.
        fn partial_gain(&self) -> u64 {
            match self.session.lines().partial() {
                crate::acp::lines::Partial::Collecting(bytes) => (bytes.len() as u64).min(self.since),
                crate::acp::lines::Partial::TooLong { .. }
                | crate::acp::lines::Partial::Resyncing { .. } => 0,
            }
        }

        fn checkpoint(&mut self, at: AgentCheckpoint) {
            use crate::acp::checkpoint::{encode, encode_segment};
            let threads = std::mem::take(&mut self.threads);
            let trimmed = trims_main(&self.unsaved);
            let events_len: u64 = self
                .unsaved
                .iter()
                .map(|event| event.encoded_len() as u64 + 1)
                .chain(threads.iter().map(|(_, event)| event.encoded_len() as u64 + 14))
                .sum();
            let gain = self.partial_gain();
            let unsaved = std::mem::take(&mut self.unsaved);
            let segment = match &self.stored {
                Stored::Known { written, .. } if agent_appendable(&self.stored, at, trimmed, self.holder) => {
                    encode_segment(&self.session, unsaved, threads, self.stored.next_seq(), written).ok()
                }
                Stored::Known { .. } | Stored::Unknown => None,
            };
            let size = segment.as_ref().map(|segment| SegmentSize {
                len: segment.bytes.len() as u64,
                line: segment.line,
            });
            self.records += 1;
            let form = agent_checkpoint_form(&self.stored, at, size, trimmed, self.holder);
            match (form, segment) {
                (CheckpointForm::Whole, _) | (CheckpointForm::Append, None) => {
                    let encoded = encode(&self.session).expect("it fits");
                    let len = encoded.bytes.len() as u64;
                    self.written += len;
                    self.wholes += 1;
                    self.last = Some((CheckpointForm::Whole, len));
                    self.stored = Stored::whole(len, encoded.written);
                    self.blob = encoded.bytes;
                    if trimmed {
                        self.wholes_after_trims += 1;
                    }
                }
                (CheckpointForm::Append, Some(segment)) => {
                    let size = SegmentSize {
                        len: segment.bytes.len() as u64,
                        line: segment.line,
                    };
                    let len = size.len;
                    // Each subagent's place, whole in every record.
                    let children = 256 * self.session.transcript().children().len() as u64;
                    assert!(
                        len <= events_len + gain + RECORD_ALLOWANCE + children,
                        "segment {} is {len} bytes for {events_len} of events and {gain} of \
                         the partial line",
                        self.stored.next_seq()
                    );
                    self.written += len;
                    self.events += events_len;
                    self.last = Some((CheckpointForm::Append, len));
                    let stored = std::mem::replace(&mut self.stored, Stored::Unknown);
                    self.stored = stored.appended(size, segment.changes);
                    self.blob.extend_from_slice(&segment.bytes);
                }
            }
            self.since = 0;
        }

        /// What is stored, as `(base, appended, live)`.
        fn known(&self) -> (u64, u64, u64) {
            match self.stored {
                Stored::Known { base, appended, live, .. } => (base, appended, live),
                Stored::Unknown => panic!("nothing stored is known"),
            }
        }

        /// Whether the holder's blob decodes to the live session.
        fn decodes(&self) -> bool {
            crate::acp::checkpoint::decode(&self.blob, self.now).is_ok_and(|decoded| decoded == self.session)
        }
    }

    fn json_line(value: brindle_remote_protocol::serde_json::Value) -> Vec<u8> {
        let mut line = value.to_string().into_bytes();
        line.push(b'\n');
        line
    }

    /// Decision 9's cost: through a 64 MiB conversation, appending writes
    /// under 4x the log bytes added, plus one base per trim, where writing
    /// whole at every moment would copy the log again each time.
    #[test]
    fn checkpoints_of_a_64_mib_conversation_write_a_small_multiple_of_what_it_added() {
        use brindle_remote_protocol::serde_json::json;
        use crate::acp::limits::LOG_LIMIT;
        use crate::acp::reduce::{AgentSession, Command, Input};
        let mut session = AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        crate::acp::reduce::greeted(&mut session, json!({"protocolVersion": 1}), Instant::now());
        let mut core = Checkpointing::new(session);
        core.step(Input::Stdout(&json_line(json!({"jsonrpc": "2.0", "id": 2,
            "result": {"sessionId": "s1"}}))));
        let text = "x".repeat(64 * 1024);
        let chunk = json_line(json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": "s1", "update": {"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}}}));
        let mut added: u64 = 0;
        for _ in 0..64 {
            let out = core.step(Input::Command(Command::prompt("go on")));
            assert_eq!(out.reply, Some(Ok(())));
            let sent: brindle_remote_protocol::serde_json::Value =
                brindle_remote_protocol::serde_json::from_slice(
                    out.stdin.split(|b| *b == b'\n').next().expect("a line"),
                )
                .expect("JSON");
            let id = sent["id"].as_u64().expect("the prompt's id");
            for _ in 0..16 {
                core.step(Input::Stdout(&chunk));
                added += text.len() as u64;
            }
            core.step(Input::Stdout(&json_line(json!({"jsonrpc": "2.0", "id": id,
                "result": {"stopReason": "end_turn"}}))));
        }
        assert!(added >= 64 * 1024 * 1024);
        assert!(core.session.transcript().dropped() > 0, "the log was trimmed");
        assert!(core.wholes_after_trims > 0);
        let bound = 4 * added + core.wholes_after_trims * LOG_LIMIT as u64;
        eprintln!(
            "64 MiB conversation: written={} added={added} records={} wholes_after_trims={}",
            core.written, core.records, core.wholes_after_trims
        );
        assert!(
            core.written < bound,
            "{} bytes written for {added} added and {} trims (bound {bound})",
            core.written,
            core.wholes_after_trims
        );
    }

    /// `agents-breadcrumb-menus` decision 6: with 64 subagents streaming,
    /// one short log or another trimmed between nearly every two
    /// checkpoints, those append, and what is written stays a small
    /// multiple of what the subagents said, not of what the 64 logs hold.
    /// What is stored reads back as the session, and only a trim of the
    /// main log makes a checkpoint whole.
    #[test]
    fn checkpoints_of_64_streaming_subagents_append_their_trims() {
        use brindle_remote_protocol::serde_json::{Value, json};
        use brindle_transcript::Event;
        use crate::acp::limits::MAX_CHILDREN;
        use crate::acp::reduce::{AgentSession, Input};
        let mut session = AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        crate::acp::reduce::greeted(&mut session, json!({"protocolVersion": 1}), Instant::now());
        let mut core = Checkpointing::new(session);
        core.step(Input::Stdout(&json_line(json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s1"}}))));
        let on = |session: &str, update: Value| json_line(json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": session, "update": update}}));
        for n in 0..MAX_CHILDREN {
            core.step(Input::Stdout(&on("s1", json!({"sessionUpdate": "subagent_spawned",
                "subagentSessionId": format!("c{n}"), "name": "Worker", "task": "look"}))));
        }
        let text = "x".repeat(8 * 1024);
        let (mut added, mut trims) = (0u64, 0u64);
        for round in 0..40 {
            for n in 0..MAX_CHILDREN {
                let out = core.step(Input::Stdout(&on(&format!("c{n}"), json!({"sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": text}}))));
                added += text.len() as u64;
                trims += out.threads.iter().filter(|(_, event)| matches!(event, Event::Trimmed { .. })).count() as u64;
            }
            if round % 10 == 9 {
                core.checkpoint(AgentCheckpoint::Detach);
                assert!(core.decodes(), "round {round}");
            }
        }
        eprintln!(
            "64 subagents: written={} added={added} trims={trims} records={} wholes={}",
            core.written, core.records, core.wholes
        );
        assert!(trims > 500, "{trims}");
        assert_eq!(core.wholes_after_trims, 0, "the main log was never trimmed");
        assert!(core.wholes < core.records / 2, "{} of {} whole", core.wholes, core.records);
        assert!(core.written < 4 * added, "{} bytes written for {added} added", core.written);
        assert!(!trims_main(&[Event::AskSettled {
            thread: brindle_transcript::ThreadId(1),
            entry: brindle_transcript::EntryId(1),
        }]));
        assert!(trims_main(&[Event::Trimmed { through: brindle_transcript::EntryId(1), dropped: 1 }]));
    }

    /// `agents-checkpoint-deltas` decision 7: through 5,000 permission-gated
    /// tool calls and one 8 MiB line arriving in 64 KiB reads, no segment
    /// grows with the conversation (checked on every append), the bytes
    /// written stay within 4x what the session added plus a fixed amount
    /// per record and one base per trim, and what the holder stores
    /// decodes to the live session.
    #[test]
    fn checkpoints_of_a_tool_heavy_conversation_and_a_long_line_write_a_small_multiple_of_what_they_added() {
        use brindle_remote_protocol::serde_json::{Value, json};
        use brindle_transcript::{Entry, Event};
        use crate::acp::lines::MAX_LINE;
        use crate::acp::limits::LOG_LIMIT;
        use crate::acp::reduce::{AgentSession, Command, Input};
        let update = |update: Value| {
            json_line(json!({"jsonrpc": "2.0", "method": "session/update",
                "params": {"sessionId": "s1", "update": update}}))
        };
        let mut session = AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        crate::acp::reduce::greeted(&mut session, json!({"protocolVersion": 1}), Instant::now());
        let mut core = Checkpointing::new(session);
        core.step(Input::Stdout(&json_line(json!({"jsonrpc": "2.0", "id": 2,
            "result": {"sessionId": "s1"}}))));
        let text = "y".repeat(200);
        let mut call = 0u64;
        for _ in 0..500 {
            let out = core.step(Input::Command(Command::prompt("go on")));
            assert_eq!(out.reply, Some(Ok(())));
            let sent: Value = brindle_remote_protocol::serde_json::from_slice(
                out.stdin.split(|b| *b == b'\n').next().expect("a line"),
            )
            .expect("JSON");
            let prompt = sent["id"].as_u64().expect("the prompt's id");
            for _ in 0..10 {
                call += 1;
                // 30 characters, as Claude's are.
                let id = format!("toolu_{call:024x}");
                core.step(Input::Stdout(&update(json!({"sessionUpdate": "tool_call",
                    "toolCallId": id, "title": "Run", "kind": "execute",
                    "status": "pending"}))));
                let out = core.step(Input::Stdout(&json_line(json!({"jsonrpc": "2.0",
                    "id": format!("perm-{call}"), "method": "session/request_permission",
                    "params": {"sessionId": "s1", "toolCall": {"toolCallId": id},
                        "options": [
                            {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                            {"optionId": "always", "name": "Always", "kind": "allow_always"},
                            {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}}))));
                let entry = out
                    .events
                    .iter()
                    .find_map(|event| match event {
                        Event::Added { id, entry: Entry::Permission { .. } } => Some(*id),
                        _ => None,
                    })
                    .expect("the request's entry");
                let out = core.step(Input::Command(Command::Answer {
                    entry,
                    option: Some("allow".into()),
                }));
                assert_eq!(out.reply, Some(Ok(())));
                core.step(Input::Stdout(&update(json!({"sessionUpdate": "tool_call_update",
                    "toolCallId": id, "status": "completed",
                    "content": [{"type": "content", "content": {"type": "text", "text": text}}]}))));
            }
            core.step(Input::Stdout(&json_line(json!({"jsonrpc": "2.0", "id": prompt,
                "result": {"stopReason": "end_turn"}}))));
        }
        assert_eq!(call, 5_000);
        // One line of 8 MiB, a diff whose new text fills it, in 64 KiB reads.
        let envelope = update(json!({"sessionUpdate": "tool_call_update",
            "toolCallId": "toolu_big", "status": "completed",
            "content": [{"type": "diff", "path": "/w/big.txt", "oldText": null, "newText": ""}]}));
        let fill = MAX_LINE - (envelope.len() - 1);
        let mut line = update(json!({"sessionUpdate": "tool_call_update",
            "toolCallId": "toolu_big", "status": "completed",
            "content": [{"type": "diff", "path": "/w/big.txt", "oldText": null,
                "newText": "z".repeat(fill)}]}));
        assert_eq!(line.pop(), Some(b'\n'));
        assert_eq!(line.len(), MAX_LINE);
        for piece in line.chunks(64 * 1024) {
            core.step(Input::Stdout(piece));
        }
        core.step(Input::Stdout(b"\n"));
        core.checkpoint(AgentCheckpoint::Detach);
        let added = core.added + MAX_LINE as u64;
        let bound = 4 * added
            + RECORD_ALLOWANCE * core.records
            + core.wholes_after_trims * LOG_LIMIT as u64;
        assert!(
            core.written < bound,
            "{} bytes written for {added} added in {} records and {} trims (bound {bound})",
            core.written,
            core.records,
            core.wholes_after_trims
        );
        let decoded = crate::acp::checkpoint::decode(&core.blob, core.now).expect("it reads");
        assert!(decoded == core.session, "what the holder stores decodes to the live session");
        eprintln!(
            "written={} added={added} records={} wholes_after_trims={}",
            core.written, core.records, core.wholes_after_trims
        );
    }

    // agents-checkpoint-partial-line 2.3–2.5: a line still arriving.

    const KIB: usize = 1024;
    const MIB: usize = 1024 * KIB;

    /// A session greeted and given its ACP session (`s1`), checkpointed
    /// the way the core does.
    fn ready_core() -> Checkpointing {
        use brindle_remote_protocol::serde_json::json;
        use crate::acp::reduce::{AgentSession, Input};
        let mut session = AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        crate::acp::reduce::greeted(&mut session, json!({"protocolVersion": 1}), Instant::now());
        let mut core = Checkpointing::new(session);
        core.step(Input::Stdout(&json_line(json!({"jsonrpc": "2.0", "id": 2,
            "result": {"sessionId": "s1"}}))));
        core
    }

    /// Sends a prompt and returns its JSON-RPC id.
    fn prompt(core: &mut Checkpointing) -> u64 {
        use crate::acp::reduce::{Command, Input};
        let out = core.step(Input::Command(Command::prompt("go on")));
        assert_eq!(out.reply, Some(Ok(())));
        let sent: brindle_remote_protocol::serde_json::Value =
            brindle_remote_protocol::serde_json::from_slice(out.stdin.split(|b| *b == b'\n').next().expect("a line"))
                .expect("JSON");
        sent["id"].as_u64().expect("the prompt's id")
    }

    fn end_turn(core: &mut Checkpointing, id: u64) {
        use brindle_remote_protocol::serde_json::json;
        core.step(crate::acp::reduce::Input::Stdout(&json_line(
            json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn"}}),
        )));
    }

    fn message(text: &str) -> Vec<u8> {
        use brindle_remote_protocol::serde_json::json;
        json_line(json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": "s1", "update": {"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}}}))
    }

    /// A `tool_call_update` line of `len` bytes, a text its content, with
    /// its newline left off.
    fn long_line(len: usize) -> Vec<u8> {
        use brindle_remote_protocol::serde_json::json;
        let line = |text: String| {
            json_line(json!({"jsonrpc": "2.0", "method": "session/update",
                "params": {"sessionId": "s1", "update": {"sessionUpdate": "tool_call_update",
                "toolCallId": "toolu_long", "status": "completed",
                "content": [{"type": "content", "content": {"type": "text", "text": text}}]}}}))
        };
        let envelope = line(String::new()).len() - 1;
        let mut line = line("z".repeat(len - envelope));
        assert_eq!(line.pop(), Some(b'\n'));
        assert_eq!(line.len(), len);
        line
    }

    /// Spec "A long line in a new session": an 8 MiB line in 64 KiB reads
    /// under a base of a few KiB is checkpointed by appends alone, each of
    /// its bytes sent once, and the holder's blob decodes to the session.
    #[test]
    fn checkpoints_of_a_long_line_in_a_new_session_carry_it_once() {
        use crate::acp::lines::MAX_LINE;
        use crate::acp::reduce::Input;
        let mut core = ready_core();
        prompt(&mut core);
        let (base, ..) = core.known();
        assert!(base < 16 * KIB as u64, "a base of a few KiB: {base}");
        let (written, records, wholes, events) = (core.written, core.records, core.wholes, core.events);
        for piece in long_line(MAX_LINE).chunks(64 * KIB) {
            core.step(Input::Stdout(piece));
        }
        let sent = core.written - written;
        let records = core.records - records;
        let events = core.events - events;
        let bound = MAX_LINE as u64 + RECORD_ALLOWANCE * records + events;
        eprintln!("long line in a new session: written={sent} records={records} events={events} bound={bound}");
        assert_eq!(core.wholes, wholes, "no whole checkpoint while the line arrives");
        assert!(records >= 14, "{records} checkpoints");
        assert!(
            sent <= bound,
            "{sent} bytes written for a line of {MAX_LINE} in {records} records and {events} of events \
             (bound {bound})"
        );
        core.step(Input::Stdout(b"\n"));
        core.checkpoint(AgentCheckpoint::Detach);
        assert!(core.decodes(), "what the holder stores decodes to the live session");
    }

    /// Spec "The line ends": once a long line held in segments ends, its
    /// bytes count as overhead, so the whole checkpoint comes once they and
    /// the events after them outgrow the base. Were they still counted as
    /// live, the segments would pass the base by them before it came.
    #[test]
    fn a_long_line_that_ended_counts_as_overhead_until_a_whole_checkpoint_drops_it() {
        use crate::acp::reduce::Input;
        let mut core = ready_core();
        // A log of about 6 MiB, then a base of it, as after an adoption.
        let text = "x".repeat(64 * KIB);
        for _ in 0..6 {
            let id = prompt(&mut core);
            for _ in 0..16 {
                core.step(Input::Stdout(&message(&text)));
            }
            end_turn(&mut core, id);
        }
        core.stored = Stored::Unknown;
        let id = prompt(&mut core);
        let (base, ..) = core.known();
        assert!(base > 6 * MIB as u64, "a base of {base}");
        let wholes = core.wholes;
        for piece in long_line(3 * MIB / 2).chunks(64 * KIB) {
            core.step(Input::Stdout(piece));
        }
        assert_eq!(core.wholes, wholes, "appended while it arrives");
        let (_, _, dead) = core.known();
        assert!(dead > MIB as u64, "{dead} bytes of the line in segments");
        core.step(Input::Stdout(b"\n"));
        end_turn(&mut core, id);
        assert_eq!(core.wholes, wholes, "still appended under the large base");
        let (_, appended, live) = core.known();
        assert_eq!(live, 0, "the line ended");
        assert!(appended > dead);
        // Turns of one 64 KiB message each until the whole checkpoint: the
        // segments, the line's bytes among them, never pass the base.
        let mut after = 0;
        while core.wholes == wholes {
            let (base_now, appended, live) = core.known();
            assert_eq!((base_now, live), (base, 0));
            assert!(appended <= base, "{appended} appended under a base of {base}, {dead} of a line that ended");
            let id = prompt(&mut core);
            core.step(Input::Stdout(&message(&text)));
            end_turn(&mut core, id);
            after += text.len();
            assert!(after < 2 * base as usize, "no whole checkpoint after {after} bytes of events");
        }
        assert!(after > 0);
        assert!(core.decodes());
    }

    /// Spec "The line passes its bound": past `MAX_LINE` nothing of it is
    /// live, its stored bytes are overhead, and the next whole checkpoint
    /// holds only the scan, so it is small.
    #[test]
    fn a_line_past_its_bound_leaves_nothing_live_and_the_next_whole_checkpoint_is_small() {
        use crate::acp::lines::MAX_LINE;
        use crate::acp::reduce::Input;
        let mut core = ready_core();
        prompt(&mut core);
        let wholes = core.wholes;
        for piece in long_line(MAX_LINE).chunks(64 * KIB) {
            core.step(Input::Stdout(piece));
        }
        assert_eq!(core.wholes, wholes);
        let (_, _, live) = core.known();
        assert!(live > 7 * MIB as u64, "{live} live");
        let more = vec![b'z'; 64 * KIB];
        for _ in 0..12 {
            let before = core.wholes;
            core.step(Input::Stdout(&more));
            if core.wholes > before {
                let Some((CheckpointForm::Whole, len)) = core.last else {
                    panic!("a whole checkpoint");
                };
                assert!(len < 64 * KIB as u64, "a whole checkpoint of {len} bytes past the bound");
            }
        }
        assert_eq!(core.wholes, wholes + 1, "one whole checkpoint, then appends");
        let (_, _, live) = core.known();
        assert_eq!(live, 0);
        core.step(Input::Stdout(b"\n"));
        core.checkpoint(AgentCheckpoint::Detach);
        assert!(core.decodes());
    }

    /// Spec "A whole checkpoint for another reason": a trim among the
    /// unsaved events while a line arrives makes one checkpoint whole,
    /// holding the line so far, and the ones after it append.
    #[test]
    fn a_trim_while_a_line_arrives_writes_one_whole_checkpoint_then_appends() {
        use crate::acp::lines::MAX_LINE;
        use crate::acp::reduce::Input;
        let mut core = ready_core();
        prompt(&mut core);
        let wholes = core.wholes;
        let line = long_line(MAX_LINE);
        let (first, rest) = line.split_at(3 * MIB);
        for piece in first.chunks(64 * KIB) {
            core.step(Input::Stdout(piece));
        }
        assert_eq!(core.wholes, wholes);
        // As the core sees a trim of the log among the events since the
        // last checkpoint.
        core.unsaved.push(brindle_transcript::Event::Trimmed {
            through: brindle_transcript::EntryId(1),
            dropped: 0,
        });
        let mut whole_len = None;
        for piece in rest.chunks(64 * KIB) {
            let before = core.wholes;
            core.step(Input::Stdout(piece));
            if core.wholes > before {
                let Some((CheckpointForm::Whole, len)) = core.last else {
                    panic!("a whole checkpoint");
                };
                whole_len.get_or_insert(len);
            }
        }
        assert_eq!(core.wholes, wholes + 1, "one whole checkpoint, then appends");
        assert_eq!(core.wholes_after_trims, 1);
        let whole_len = whole_len.expect("the trim's whole checkpoint");
        assert!(whole_len > 3 * MIB as u64, "it holds the line so far: {whole_len}");
        core.step(Input::Stdout(b"\n"));
        core.checkpoint(AgentCheckpoint::Detach);
        assert!(core.decodes());
    }

    /// Decision 3: a holder of another build that negotiated H1 3 gets the
    /// records one of the core's build gets; one that takes no appends gets
    /// only whole checkpoints.
    #[test]
    fn a_holder_of_another_build_that_negotiated_h1_3_gets_the_same_checkpoints() {
        use crate::acp::reduce::Input;
        let run = |holder: HolderAppends| {
            let mut core = ready_core();
            core.holder = holder;
            let id = prompt(&mut core);
            for piece in long_line(2 * MIB).chunks(64 * KIB) {
                core.step(Input::Stdout(piece));
            }
            core.step(Input::Stdout(b"\n"));
            end_turn(&mut core, id);
            assert!(core.decodes());
            (core.written, core.records, core.wholes)
        };
        // The holder's build reaches the policy only as whether it drains.
        assert_eq!(adoption("b1", "b1"), Adoption::Keep);
        assert_eq!(adoption("b0", "b1"), Adoption::Drain);
        let own = run(holder_appends(Some(PIPES_PROTOCOL)));
        let other = run(holder_appends(Some(3)));
        assert_eq!(own, other);
        // The first, and the one compacting the line once it ended under a
        // base of a few KiB.
        assert_eq!(own.2, 2, "{own:?}");
        let (_, records, wholes) = run(HolderAppends::WholeOnly);
        assert_eq!(wholes, records);
    }

    /// A fixed-seed xorshift, so the property run is the same every time.
    struct XorShift(u64);

    impl XorShift {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    /// Decision 2's bounds over random long lines, reads, prompts, answers,
    /// messages, line ends and adoptions: after every checkpoint the holder's
    /// blob decodes to the session, `live <= appended`, an appended chain
    /// stays within twice the base and the live line (plus the last
    /// segment), and while a line that started after the last whole
    /// checkpoint arrives, the segments hold its bytes so far (`live`, which
    /// `LineWritten` reports and the checkpoint tests match to the bytes the
    /// records carry).
    #[test]
    fn random_long_lines_keep_the_stored_chain_within_twice_a_whole_checkpoint() {
        use crate::acp::lines::Partial;
        use crate::acp::reduce::Input;
        let mut rng = XorShift(0x5eed_9a27_1a1e_0001);
        let (mut checkpoints, mut appends, mut held) = (0u64, 0u64, 0u64);
        for _ in 0..10 {
            let mut core = ready_core();
            let mut prompt_id: Option<u64> = None;
            // The line arriving, how much of it is fed, and the whole
            // checkpoints written when it started.
            let mut line: Option<(Vec<u8>, usize, u64)> = None;
            for _ in 0..80 {
                // Checks the checkpoint a step wrote, if it wrote one.
                let mut checked = |core: &mut Checkpointing, records: u64, line: Option<u64>| {
                    if core.records == records {
                        return;
                    }
                    checkpoints += 1;
                    assert!(core.decodes(), "what the holder stores decodes to the live session");
                    let (base, appended, live) = core.known();
                    assert!(live <= appended, "{live} live of {appended} appended");
                    match core.last {
                        Some((CheckpointForm::Append, len)) => {
                            appends += 1;
                            assert!(
                                base + appended <= 2 * (base + live) + len,
                                "a chain of {base} + {appended}, {live} of it live"
                            );
                        }
                        Some((CheckpointForm::Whole, _)) | None => {}
                    }
                    if line == Some(core.wholes) {
                        let Partial::Collecting(bytes) = core.session.lines().partial() else {
                            panic!("the line is collected");
                        };
                        assert_eq!(live, bytes.len() as u64, "the segments hold the line so far");
                        held += 1;
                    }
                };
                let records = core.records;
                let started = line.as_ref().map(|(_, _, started)| *started);
                match rng.below(16) {
                    0 => {
                        if prompt_id.is_none() {
                            prompt_id = Some(prompt(&mut core));
                            checked(&mut core, records, started);
                        }
                    }
                    1 => {
                        if line.is_none()
                            && let Some(id) = prompt_id.take()
                        {
                            end_turn(&mut core, id);
                            checked(&mut core, records, None);
                        }
                    }
                    2 => {
                        // An adoption: nothing stored is known, nothing unsaved.
                        core.stored = Stored::Unknown;
                        core.unsaved.clear();
                        core.threads.clear();
                    }
                    3 => {
                        if line.is_none() {
                            let text = "m".repeat(1 + rng.below(32 * KIB));
                            core.step(Input::Stdout(&message(&text)));
                            checked(&mut core, records, None);
                        }
                    }
                    _ => {
                        let wholes = core.wholes;
                        let (bytes, fed, started) = line.get_or_insert_with(|| {
                            (long_line(512 + rng.below(3 * MIB)), 0, wholes)
                        });
                        let started = *started;
                        let to = (*fed + 1 + rng.below(256 * KIB)).min(bytes.len());
                        let piece = bytes[*fed..to].to_vec();
                        *fed = to;
                        let done = to == bytes.len();
                        core.step(Input::Stdout(&piece));
                        checked(&mut core, records, Some(started));
                        if done {
                            line = None;
                            let records = core.records;
                            core.step(Input::Stdout(b"\n"));
                            checked(&mut core, records, None);
                        }
                    }
                }
            }
        }
        eprintln!("random long lines: checkpoints={checkpoints} appends={appends} held={held}");
        // The run reaches each case it checks.
        assert!(appends > checkpoints / 3, "{appends} of {checkpoints} appended");
        assert!(held > appends / 4, "a line's bytes checked held {held} times");
    }
}
