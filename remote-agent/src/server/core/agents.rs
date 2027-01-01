//! The core's agent sessions (OpenSpec change `agents-sessions`, design
//! decisions 4, 9, 10, 11, 13 and 15): an ACP agent run by a holder on
//! plain pipes, whose ACP client the core is. The session's state is an
//! [`AgentSession`] from `acp::reduce`; this shell only gathers what
//! happens to it, calls [`reduce::step`] and applies the [`Output`]
//! (`fcis R1`, `R9`). Everything else (ownership, close policies,
//! hang-ups, layouts, replays' ordering) is the terminal sessions' code in
//! `sessions.rs`, which this module's [`Agent`] sits in as the session's
//! [`Content::Agent`](super::sessions::Content).
//!
//! - **Starting:** `SPAWN_AGENT` (client protocol 4 only) is refused with
//!   an empty command; its directory is resolved to the absolute one the
//!   agent's `session/new` gets ([`platform::agent_directory`]), which is
//!   the spawn's and the listed `cwd`; it goes to a holder that speaks H1
//!   3 as `SPAWN_PIPES`. Its `SPAWNED` reaches the client before any of
//!   its events; then the session joins its process's connection
//!   (`acp::share`, one member alone until the core shares processes)
//!   under slot 1, the connection's `initialize` goes out, and its answer
//!   steps [`Input::Joined`] (`agent_greet`, `agent_output`).
//! - **Stepping:** the agent's stdout, the holder's exit and stderr tail,
//!   the attached client's commands and the reducer's own wake-ups
//!   ([`Output::wake`]) each step the reducer, under `catch_unwind`: a
//!   panic is that session's ACP handling failing ([`Input::Fault`]), and
//!   the agent runs on until the session is closed (`process R3`).
//!   `BRINDLE_TEST_ACP_PANIC` (debug builds) injects one.
//! - **Applying:** the events go to the attached client as `TRANSCRIPT`
//!   (unless it waits for its replay, which has them), then a checkpoint
//!   when [`policy::agent_checkpoint_due`] says so, then the bytes for the
//!   agent's stdin as `INPUT`, then the hang-up: so a prompt's checkpoint
//!   is in the holder's connection before its bytes. Each event is
//!   encoded once ([`encoded_events`]) and packed as those bytes
//!   ([`client::transcript_frames`]), then moved into `unsaved`.
//! - **Checkpoints** are `acp::checkpoint`'s encoding; `covers` is 0, a
//!   member's record having no tail (its process's connection checkpoint
//!   covers the process's, `processes.rs`).
//!   With change `agents-log-paging` (decision 9) each [`Agent`] keeps
//!   what its holder stores ([`Stored`]) and the events applied since its
//!   last checkpoint (`unsaved`), and [`policy::agent_checkpoint_form`]
//!   says whether the next is whole (`CHECKPOINT_BEGIN`) or a segment
//!   appended to what is stored (`CHECKPOINT_APPEND`). A segment carries
//!   deltas (change `agents-checkpoint-deltas`): those events, the partial
//!   line's bytes since the last record, and the login methods and open
//!   outputs only where they changed, against the `Written` that
//!   [`Stored`] keeps. Either is encoded into one buffer and queued to
//!   the holder from slices of it ([`h1::checkpoint_frames`]). What is
//!   stored starts again as unknown, so the next is whole, on an
//!   adoption, a restart and any holder `ERROR` naming the session. With
//!   change `agents-checkpoint-partial-line`, a line still arriving counts
//!   beside the base in the size rule ([`policy::SegmentSize`]), and any
//!   holder that negotiated H1 3 is appended to, a draining one of another
//!   build too ([`policy::holder_appends`]); a checkpoint holding part of a
//!   line is logged with its form and length.
//! - **Pages** (decision 5): a replay sends the newest page of the log
//!   ([`Agent::replay`]), and the attached client's `AGENT_FETCH`es get
//!   the entries before it as `AGENT_PAGE` frames
//!   ([`Core::client_agent_fetch`]), refused as
//!   [`policy::agent_fetch_refusal`] says. A fetch reads the core's log,
//!   so it is answered whatever the agent's phase.
//! - **Subagent threads** (OpenSpec change `agents-air-background-work`,
//!   decision 14): the attached client's `AGENT_WATCH` of a thread is
//!   answered with that thread's newest page ([`Core::client_agent_watch`]),
//!   after which a step's events of the thread ([`Output::threads`]) go to
//!   that connection alone, before the step's main events; the watch is the
//!   connection's, memory only, and ends at its detach or the session's next
//!   replay. A thread's fetch reads its own log.
//! - **Adopting:** the holder's checkpoint is kept until its tail comes;
//!   then [`checkpoint::adopt_with`] rebuilds the session and the tail is fed
//!   as stdout. A session that exited while no core ran gets its exit once
//!   its stderr tail follows the tail.
//! - **Ending** (change `agents-session-recovery`, decisions 5 and 6): an
//!   agent that exits, or whose holder is lost, steps `Input::Exited` or
//!   `Input::Lost`; when it can continue its conversation
//!   ([`Agent::continuable`]) and a client has the session or may return,
//!   [`policy::end_fate`] keeps it as `Life::AgentEnded`, in this core's
//!   memory only (no program, no holder, no `EXIT`). A `DETACH`, `CLOSE`,
//!   `KILL` or `STOP` ends it (`EXIT { code, lost: None }`), as does its
//!   client's leaving unless it lingers ([`policy::ended_gone_fate`]).
//! - **Continuing:** `AGENT_RESTART` from the attached client
//!   ([`Core::client_agent_restart`]), refused as
//!   [`policy::restart_refusal`] says or while the core stops, steps
//!   `Input::Restart`, updates the listed command and makes the session
//!   `Life::Restarting` (change `agents-process-lifecycle`, decision 4):
//!   waiting for a holder, then placed with a `SPAWN_PIPES` under the same
//!   session id in the conversation's `cwd`, on any H1 3 holder of the
//!   core's build, answered `OK` at once and never `SPAWNED`. A
//!   `SPAWN_FAILED` steps `Exited { None, message }` and returns it to
//!   ended; a restart still waiting abandoned by a hang-up (`CLOSE`,
//!   `KILL`, `STOP`, a takeover, a gone `kill` client) ends the session.
//!   A holder lost before its `SPAWNED` places it again while its client
//!   has it ([`policy::lost_fate`]). A `SPAWN_AGENT` naming a
//!   `conversation` starts as [`Agent::continuing`] in its `cwd`. Either
//!   is checkpointed right after its `SPAWN_PIPES`, so a core killed
//!   before `SPAWNED` still continues it. The reducer chooses resume or
//!   load and mutes or shows the replay.
//! - **Logging in** (change `agents-login`): `AGENT_LOGIN` steps
//!   `Command::Login`, and `AGENT_CANCEL` cancels a running login as the
//!   reducer says. An `AGENT_RESTART` is also taken while the running
//!   agent needs a login (after a terminal login, decision 8): the reducer
//!   hangs it up (`Phase::Restarting`), the restart is kept on the
//!   [`Agent`] until the holder's `EXITED`, and that exit steps
//!   `Input::Restart` again and queues the restart as an ended agent's,
//!   with no `Exited` in the log and no `EXIT`
//!   ([`Core::restart_after_login`]). Any other hang-up (`CLOSE`, `KILL`,
//!   `STOP`, a gone `kill` client) drops the kept restart, as does an exit
//!   with no client attached, and the exit then ends the agent as any.
//! - **Listing:** [`Agent::info`] maps the log's [`Activity`] onto the
//!   wire's [`AgentActivity`] with an exhaustive `match` ([`activity`]).
//! - **Choosing** (change `agents-session-list`): a `SPAWN_AGENT` with
//!   `start: "choose"` starts as [`Agent::choosing`], whose agent waits
//!   after `initialize`. `AGENT_LIST` steps `Command::List`: nothing is
//!   sent at once, and the step whose [`Output::listed`] answers it sends
//!   `AGENT_CONVERSATIONS` or the `ERROR` to the attached client.
//!   `AGENT_CHOOSE` steps `Command::Choose`, answered `OK` or `ERROR` as
//!   any command, and so does `AGENT_SET_OPTION`'s `Command::SetOption`
//!   (OpenSpec change `agents-commands`): `OK` means the set was sent (or
//!   asked for the current value), and the agent's answer reaches every
//!   attached client as an `Options` event or a notice.

use std::collections::BTreeMap;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::sync::OnceLock;
use std::time::Instant;

use brindle_remote_protocol::client::{self, AgentActivity, AgentInfo, Exit, JsonObject, ToClient};
use brindle_remote_protocol::holder as h1;
use brindle_remote_protocol::serde_json;
use brindle_remote_protocol::tools::ToolToken;
use brindle_remote_protocol::{RequestId, SessionId};
use brindle_term_core::directory::normal_dir;
use brindle_transcript::{
    Activity, AgentState, Continuation, Conversation, EntryId, Event, Fetched, GoalAction, ThreadId,
};

use super::agent_files::{Reads, files_homes};
use super::agent_log;
use super::clients::error;
use super::git;
use super::policy::{self, AgentCheckpoint, CheckpointForm, FetchView, Stored};
use super::sessions::{Life, PendingReplay, Restart, RestartStage, SpawnRequest, command_line};
use super::tools::{self, Begin, Calls};
use super::{Core, log};
use crate::acp::checkpoint;
use crate::acp::quota::QuotaMark;
use crate::acp::lines::Partial;
use crate::acp::reduce::{
    self, AgentSession, Command, Input, ListAnswer, Managed, Output, Refused, Release, Settled, Store,
};
use super::policy::processes::{self as plan, ProcessId, StartAgain};
use super::processes::{Answers, Start};
use crate::server::event_loop::{EventLoop, Token};
use crate::server::fault;
use crate::server::platform;

/// The version an agent's `initialize` names as the client's: the core's.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A due agent checkpoint, encoded as the holder is to store it.
enum ToStore {
    /// Replacing what is stored.
    Whole(checkpoint::Encoded),
    /// Appended to it.
    Append(checkpoint::Segment),
}

/// Where an agent session's ACP state is.
enum Acp {
    /// Adopted from a holder, whose checkpoint came (`checkpoint`, empty
    /// when the core never stored one) and whose tail hasn't yet.
    Adopting { checkpoint: Vec<u8> },
    /// The conversation, stepped by [`reduce::step`].
    Running(Box<AgentSession>),
}

/// An agent session's state in the core.
pub(super) struct Agent {
    acp: Acp,
    /// The session's [`AgentSession::stream`] at its last checkpoint: its
    /// process's tail must be kept from there (OpenSpec change
    /// `agents-shared-process`, decision 11).
    pub(super) checkpointed: u64,
    /// Its process's `STDERR_TAIL`, set when the process exits.
    pub(super) stderr: Option<Vec<u8>>,
    /// The agent process it is a member of (`agents-shared-process`): none
    /// while it waits for a holder, after it left, or once its process
    /// ended.
    pub(super) process: Option<ProcessId>,
    /// The holders whose `EXITED` for its record the core ignores: a
    /// record it left behind when its process ended or it moved.
    pub(super) forgotten: Vec<Token>,
    /// What its process's end adds to its exit notice (decision 6), set
    /// with [`Agent::stderr`] when the process ends.
    pub(super) shared_end: Option<String>,
    /// It let its process go for a restart (a login's, or a clear's
    /// fallback): [`Core::start_released`] starts it.
    released: bool,
    /// How its agent was last started (its spawn's or restart's command,
    /// and the directory): what a refused joiner is started alone with
    /// (`agents-shared-process`, decision 10). Memory only.
    pub(super) start: Option<LoginRestart>,
    /// When the reducer asked to be stepped with [`Input::Tick`].
    wake: Option<Instant>,
    /// Its checkpoint came out too large to store, so its handling failed
    /// and it isn't checkpointed again. `acp::limits`' I2 makes this
    /// unreachable: a whole checkpoint is at most `LARGEST_CHECKPOINT`,
    /// under `MAX_CHECKPOINT_LEN`, which its const assertions and
    /// `the_frame_and_checkpoint_bounds_follow_from_the_constants` check.
    unstorable: bool,
    /// What its holder stores of its checkpoint (`agents-log-paging`
    /// decision 9).
    stored: Stored,
    /// The events applied since its last checkpoint, which a segment
    /// carries; none kept for an `unstorable` session.
    unsaved: Vec<Event>,
    /// The subagents' events since its last checkpoint, by thread, which
    /// a segment carries as `unsaved` (`agents-air-background-work`,
    /// decision 14).
    unsaved_threads: Vec<(ThreadId, Event)>,
    /// An `AGENT_RESTART` taken while its agent needed a login
    /// (`agents-login` decision 8): the agent is hung up, and its exit
    /// starts this restart. Any other hang-up drops it, and so does an exit
    /// with no client to start it for.
    pub(super) login_restart: Option<LoginRestart>,
    /// The restart the last `AGENT_CLEAR` carried (OpenSpec change
    /// `agents-clear-rename`, decision 3): should the agent refuse a second
    /// conversation, the reducer hangs it up for a restart, and this
    /// becomes its [`Self::login_restart`]. Kept in memory only: after a
    /// core restart such an exit ends the agent, its conversation
    /// continuable.
    pub(super) clear_restart: Option<LoginRestart>,
    /// The reads of its agent's own files (OpenSpec change
    /// `agents-usage-codex`): memory only, so a new core walks again.
    pub(super) reads: Reads,
    /// The client connection each rewind, fork, archive or rename out was
    /// asked on, by its request (OpenSpec change
    /// `agents-air-session-management`, decisions 4–7): its answer goes to
    /// that connection alone. Memory only, as a client's request ids are its
    /// connection's: after a core restart the asking connection is gone.
    asked: Vec<(RequestId, Token)>,
    /// The subagent thread the attached connection watches, and that
    /// connection (OpenSpec change `agents-air-background-work`, decision
    /// 14): the thread's live events go to it alone, and only while it
    /// still has the session. Memory only, as a watch is its connection's:
    /// a core restart or a reattach drops it, and the client watches again.
    watch: Option<(Token, ThreadId)>,
    /// Its process's quota mark when its latest turn began (OpenSpec change
    /// `agents-quota-status`, decision 4): the watch asks after a turn only
    /// when no snapshot came since. Memory only: a turn adopted by a new
    /// core counts as begun at its end.
    turn_began: Option<QuotaMark>,
    /// When its calls of Brindle's own tool were taken (OpenSpec change
    /// `agents-mcp-server`, decision 11), whichever start they were of.
    /// Memory only: a new core counts from none.
    tool_calls: Calls,
    /// How often its agent started and ended turns of its own, for the log
    /// (OpenSpec change `agents-stop-own-turn`, decision 5).
    flips: agent_log::Flips,
}

/// An `AGENT_RESTART` waiting for its agent's exit, and the directory the
/// new agent works in.
#[derive(Clone)]
pub(super) struct LoginRestart {
    pub(super) restart: client::AgentRestart,
    pub(super) cwd: String,
}

impl Agent {
    /// A new agent session working in `cwd` (absolute), its new
    /// conversation started with the `starting` values
    /// (`agents-option-defaults`).
    pub(super) fn new(cwd: String, starting: Vec<client::StartingOption>) -> Self {
        let session = AgentSession::new(cwd, VERSION.to_owned(), platform::DIRECTORY_STYLE).with_starting(starting);
        Self::with(Acp::Running(Box::new(session)))
    }

    /// A new agent session in `cwd` whose agent waits for a client to
    /// choose a conversation (`agents-session-list` decision 1); a new
    /// one chosen starts with the `starting` values.
    pub(super) fn choosing(cwd: String, starting: Vec<client::StartingOption>) -> Self {
        let session =
            AgentSession::choosing(cwd, VERSION.to_owned(), platform::DIRECTORY_STYLE).with_starting(starting);
        Self::with(Acp::Running(Box::new(session)))
    }

    /// A new agent session continuing `conversation` (a `SPAWN_AGENT` that
    /// names one), into a fresh log, in the conversation's directory, with
    /// the values the client brought for it, set back once the agent
    /// answers the continue (`agents-option-restore-fresh`, decision 4).
    pub(super) fn continuing(conversation: &client::AgentConversation) -> Self {
        let kept = conversation.kept.clone();
        let conversation = Conversation {
            id: conversation.id.clone(),
            cwd: conversation.cwd.clone(),
            // What the new agent offers decides; the reducer reads that.
            continuation: Continuation::Neither,
            // A new server session starts untitled (`agents-session-title`
            // decision 3); the agent names it again, and says its usage
            // again (`agents-session-info` decision 3).
            title: None,
            usage: None,
            retitle: false,
            fork: false,
            details: Default::default(),
        };
        let id = conversation.id.clone();
        let session =
            AgentSession::continuing(conversation, VERSION.to_owned(), platform::DIRECTORY_STYLE).bringing(&id, kept);
        Self::with(Acp::Running(Box::new(session)))
    }

    /// Its agent is started again ([`Input::Restart`]): the new holder
    /// session's stdout counts from 0, and no stderr tail is kept.
    /// The new holder session stores nothing yet, so its first checkpoint
    /// is whole.
    pub(super) fn restarted(&mut self) {
        self.checkpointed = 0;
        self.stderr = None;
        self.shared_end = None;
        self.released = false;
        self.process = None;
        self.wake = None;
        self.login_restart = None;
        self.forget_stored();
    }

    /// Its conversation, once it isn't being adopted, to read.
    pub(super) fn acp(&self) -> Option<&AgentSession> {
        match &self.acp {
            Acp::Adopting { .. } => None,
            Acp::Running(acp) => Some(acp),
        }
    }

    /// What its holder stores is no longer known (a holder `ERROR` naming
    /// the session, or a restart): the next checkpoint is whole.
    pub(super) fn forget_stored(&mut self) {
        self.stored = Stored::Unknown;
        self.unsaved.clear();
        self.unsaved_threads.clear();
    }

    /// Whether its agent ended and its conversation can be continued
    /// ([`AgentSession::continuable`]).
    pub(super) fn continuable(&self) -> bool {
        match &self.acp {
            Acp::Adopting { .. } => false,
            Acp::Running(acp) => acp.continuable(),
        }
    }

    /// Whether its agent's end has been stepped
    /// ([`AgentSession::has_ended`]); not while it is adopted.
    pub(super) fn has_ended(&self) -> bool {
        match &self.acp {
            Acp::Adopting { .. } => false,
            Acp::Running(acp) => acp.has_ended(),
        }
    }

    /// Whether its agent runs and waits for a login
    /// ([`AgentSession::needs_login`]).
    pub(super) fn needs_login(&self) -> bool {
        match &self.acp {
            Acp::Adopting { .. } => false,
            Acp::Running(acp) => acp.needs_login(),
        }
    }

    /// An agent session adopted from a holder, waiting for its checkpoint
    /// and tail.
    pub(super) fn adopting() -> Self {
        Self::with(Acp::Adopting {
            checkpoint: Vec::new(),
        })
    }

    fn with(acp: Acp) -> Self {
        Self {
            acp,
            checkpointed: 0,
            stderr: None,
            wake: None,
            unstorable: false,
            stored: Stored::Unknown,
            unsaved: Vec::new(),
            unsaved_threads: Vec::new(),
            login_restart: None,
            clear_restart: None,
            reads: Reads::default(),
            asked: Vec::new(),
            watch: None,
            process: None,
            forgotten: Vec::new(),
            shared_end: None,
            released: false,
            start: None,
            turn_began: None,
            tool_calls: Calls::default(),
            flips: agent_log::Flips::default(),
        }
    }

    /// Whether call `call` of the start `token` names is looked at at `now`,
    /// `running` being those that are ([`tools::begin`]). None while it is
    /// adopted.
    pub(super) fn begin_call(&mut self, token: &ToolToken, call: u64, running: &[u64], now: Instant) -> Option<Begin> {
        match &self.acp {
            Acp::Adopting { .. } => None,
            Acp::Running(acp) => Some(tools::begin(acp.tools(), token, call, running, &mut self.tool_calls, now)),
        }
    }

    /// Drops the attached connection's watch (`agents-air-background-work`,
    /// decision 14): its client left, or another connection took the
    /// session.
    pub(super) fn unwatch(&mut self) {
        self.watch = None;
    }

    /// This agent's own files read from where its environment `env` says
    /// (OpenSpec change `agents-usage-codex`, decision 7): set at its spawn
    /// and each restart.
    pub(super) fn reading(mut self, env: &BTreeMap<String, String>) -> Self {
        self.read_from(env);
        self
    }

    /// Sets what [`Agent::reading`] sets, as a restart's environment says.
    pub(super) fn read_from(&mut self, env: &BTreeMap<String, String>) {
        if let Some(acp) = self.running() {
            acp.set_files_home(files_homes(env));
        }
    }

    /// Whether its agent is hung up after its start for a clear failed:
    /// the reducer's [`AgentSession::failed_clear`].
    fn failed_clear(&self) -> bool {
        match &self.acp {
            Acp::Adopting { .. } => false,
            Acp::Running(acp) => acp.failed_clear(),
        }
    }

    /// Its conversation, once it isn't being adopted.
    pub(super) fn running(&mut self) -> Option<&mut AgentSession> {
        match &mut self.acp {
            Acp::Adopting { .. } => None,
            Acp::Running(acp) => Some(acp),
        }
    }

    /// This agent keeping attached text in `store` (OpenSpec change
    /// `agents-prompt-context`): set at its spawn.
    pub(super) fn keeping(mut self, store: Store) -> Self {
        if let Some(acp) = self.running() {
            *acp.store_mut() = store;
        }
        self
    }

    /// This agent offered the terminal methods, its commands starting from
    /// `env`, or none (OpenSpec change `agents-client-terminals`): set at
    /// its spawn and each restart.
    pub(super) fn offering(mut self, env: Option<&BTreeMap<String, String>>) -> Self {
        self.offer_terminals(env);
        self
    }

    /// Whether this agent's predicted next prompt is asked for and kept
    /// (`SPAWN_AGENT`'s `suggestions`; OpenSpec change
    /// `agents-air-extensions`, decision 8).
    pub(super) fn suggesting(mut self, suggestions: client::Suggestions) -> Self {
        self.set_suggestions(suggestions);
        self
    }

    /// Sets what [`Agent::suggesting`] sets, as a restart says.
    pub(super) fn set_suggestions(&mut self, suggestions: client::Suggestions) {
        if let Some(acp) = self.running() {
            acp.set_suggestions(suggestions);
        }
    }

    /// This agent paid for as its profile says (`SPAWN_AGENT`'s `billing`;
    /// OpenSpec change `agents-billing-plan`, decision 2).
    pub(super) fn billed(mut self, billing: client::BillingSetting) -> Self {
        self.set_billing(billing);
        self
    }

    /// Sets what [`Agent::billed`] sets, as a restart says.
    pub(super) fn set_billing(&mut self, billing: client::BillingSetting) {
        if let Some(acp) = self.running() {
            acp.set_billing(billing);
        }
    }

    /// This agent given Brindle's own MCP server, or not, as its profile
    /// says (`SPAWN_AGENT`'s `tools`; OpenSpec change `agents-mcp-server`,
    /// decision 7).
    pub(super) fn with_tools(mut self, tools: bool) -> Self {
        self.set_tools(tools);
        self
    }

    /// Sets what [`Agent::with_tools`] sets, as a restart says.
    pub(super) fn set_tools(&mut self, tools: bool) {
        if let Some(acp) = self.running() {
            acp.set_tools(tools);
        }
    }

    /// Sets what [`Agent::offering`] sets; logged when an environment too
    /// large to keep withholds them.
    pub(super) fn offer_terminals(&mut self, env: Option<&BTreeMap<String, String>>) {
        if let Some(acp) = self.running()
            && !acp.offer_terminals(env)
            && env.is_some()
        {
            log!("its agent's environment is over 256 KiB, so it isn't offered terminals");
        }
    }

    /// The holder's stored checkpoint, while adopting.
    pub(super) fn checkpoint_read(&mut self, bytes: &[u8]) {
        if let Acp::Adopting { checkpoint } = &mut self.acp {
            *checkpoint = bytes.to_vec();
        }
    }

    /// What `LIST` says of it: its activity, the name its agent gave in
    /// `initialize` while it is ready, and its conversation's title in any
    /// state (`agents-session-info` decision 7). One still being adopted is
    /// `working`, as a starting agent is.
    pub(super) fn info(&self) -> AgentInfo {
        match &self.acp {
            Acp::Adopting { .. } => AgentInfo {
                activity: AgentActivity::Working,
                name: None,
                title: None,
                updated_at: None,
            },
            Acp::Running(acp) => {
                let transcript = acp.transcript();
                let name = match transcript.agent() {
                    AgentState::Ready { name, .. } => name.clone(),
                    AgentState::Starting { .. }
                    | AgentState::LoginRequired { .. }
                    | AgentState::LoggingIn { .. }
                    | AgentState::Failed { .. }
                    | AgentState::Exited { .. }
                    | AgentState::Lost { .. }
                    | AgentState::Choosing { .. } => None,
                };
                let conversation = transcript.conversation();
                AgentInfo {
                    activity: activity(transcript.activity()),
                    name,
                    title: conversation.and_then(|conversation| conversation.title.clone()),
                    updated_at: conversation
                        .and_then(|conversation| conversation.details.updated_at.clone()),
                }
            }
        }
    }

    /// The events that rebuild the newest page of its log within `budget`
    /// bytes of entries ([`brindle_transcript::Transcript::page`]), then the
    /// subagents' requests still waiting (`agents-breadcrumb-menus`,
    /// decision 4), encoded once for `TRANSCRIPT`.
    pub(super) fn replay(&self, budget: usize) -> io::Result<Vec<JsonObject>> {
        match &self.acp {
            Acp::Adopting { .. } => Ok(Vec::new()),
            Acp::Running(acp) => {
                let mut events = acp.transcript().page(budget);
                events.extend(acp.asks());
                encoded_events(&events)
            }
        }
    }

    /// The whole entries before `before` within `budget` bytes, as they
    /// stand now ([`brindle_transcript::Transcript::fetch`]). One still
    /// being adopted has none yet (its client waits for its replay). A
    /// subagent `thread`'s are its own log's (`agents-air-background-work`,
    /// decision 14); `None` for one the session doesn't hold.
    fn fetch(&self, thread: Option<ThreadId>, before: EntryId, budget: usize) -> Option<Fetched> {
        match (&self.acp, thread) {
            (Acp::Adopting { .. }, None) => Some(Fetched {
                events: Vec::new(),
                more: false,
            }),
            (Acp::Adopting { .. }, Some(_)) => None,
            (Acp::Running(acp), None) => Some(acp.transcript().fetch(before, budget)),
            (Acp::Running(acp), Some(thread)) => acp.thread_log(thread).map(|log| log.fetch(before, budget)),
        }
    }

    /// The events that rebuild the newest page of subagent `thread`'s log
    /// within `budget` bytes of entries, as [`Agent::replay`] gives the
    /// main log's, and whether kept entries precede it: a watch's answer
    /// (`agents-air-background-work`, decision 14); `None` for one the
    /// session doesn't hold. One still being adopted knows no thread yet.
    fn thread_page(&self, thread: ThreadId, budget: usize) -> Option<(Vec<Event>, bool)> {
        match &self.acp {
            Acp::Adopting { .. } => None,
            Acp::Running(acp) => {
                let log = acp.thread_log(thread)?;
                let events = log.page(budget);
                let more = events.iter().any(|event| matches!(event, Event::Window { .. }));
                Some((events, more))
            }
        }
    }

    /// The thread the attached connection `client` watches, if any.
    fn watched_by(&self, client: Token) -> Option<ThreadId> {
        self.watch.filter(|&(watcher, _)| watcher == client).map(|(_, thread)| thread)
    }
}

/// Each of `events` encoded once, as `TRANSCRIPT` and `AGENT_PAGE` carry
/// it (OpenSpec change `agents-checkpoint-deltas`, decision 9): the bytes
/// [`Event::encoded_len`] counts.
pub(super) fn encoded_events<'a>(events: impl IntoIterator<Item = &'a Event>) -> io::Result<Vec<JsonObject>> {
    events
        .into_iter()
        .map(|event| {
            let bytes = serde_json::to_vec(event)?;
            JsonObject::new(bytes).map_err(|refused| io::Error::new(io::ErrorKind::InvalidData, refused.to_string()))
        })
        .collect()
}

/// The listing's activity for the log's (decision 15): the same five
/// names, one to one.
pub(super) fn activity(activity: Activity) -> AgentActivity {
    match activity {
        Activity::Idle => AgentActivity::Idle,
        Activity::Working => AgentActivity::Working,
        Activity::Blocked => AgentActivity::Blocked,
        Activity::Done => AgentActivity::Done,
        Activity::Error => AgentActivity::Error,
    }
}

/// Which kind of step [`guarded_step`] ran (OpenSpec change
/// `agents-process-lifecycle`, decision 6).
enum Stepped {
    Clean(Output),
    /// The step panicked; this is the [`Input::Fault`] step's output (or
    /// an empty one if that panicked too). The session's log may hold
    /// events that no client and no checkpoint has.
    Faulted(Output),
}

/// How a step's events reach the session's attached client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delivery {
    /// As `TRANSCRIPT` frames, and into the next checkpoint's segment.
    Events,
    /// Not at all: a fresh replay follows, and the next checkpoint is
    /// whole.
    Replay,
}

/// [`reduce::step`] under `catch_unwind`: a panic fails only this
/// session's ACP handling, as [`Input::Fault`] with the panic's text. A
/// panic while failing it too leaves the session as it is, logged.
fn guarded_step(id: SessionId, acp: &mut AgentSession, input: Input<'_>, now: Instant) -> Stepped {
    let stepped = panic::catch_unwind(AssertUnwindSafe(|| {
        inject_fault(&input);
        let late = late_fault(&input);
        let output = reduce::step(acp, input, now);
        inject_late(late, &output);
        output
    }));
    let reason = match stepped {
        Ok(output) => return Stepped::Clean(output),
        Err(payload) => fault::describe(&*payload),
    };
    log!("session {id}: ACP handling panicked ({reason}); its agent runs on, refusing prompts");
    let failed = panic::catch_unwind(AssertUnwindSafe(|| {
        reduce::step(acp, Input::Fault { reason }, now)
    }));
    Stepped::Faulted(failed.unwrap_or_else(|payload| {
        log!(
            "session {id}: failing its ACP handling panicked too ({})",
            fault::describe(&*payload)
        );
        Output::default()
    }))
}

/// Whether a step may have changed what the ledger counts for its
/// conversation, or which conversation that is (OpenSpec change
/// `agents-billing-plan`, decision 6).
fn recounts(output: &Output) -> bool {
    !output.usage.is_empty() || output.events.iter().any(|event| matches!(event, Event::Conversation { .. }))
}

/// Panics when the agent's stdout or a prompt holds
/// `BRINDLE_TEST_ACP_PANIC`'s marker (debug builds only).
fn inject_fault(input: &Input<'_>) {
    static MARKER: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    if marked(input, fault::marker(fault::ACP_PANIC, &MARKER)) {
        panic!("{} matched", fault::ACP_PANIC);
    }
}

/// Whether the agent's stdout or a prompt holds
/// `BRINDLE_TEST_ACP_PANIC_LATE`'s marker (debug builds only), read before
/// the step takes the input.
fn late_fault(input: &Input<'_>) -> bool {
    static MARKER: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    marked(input, fault::marker(fault::ACP_PANIC_LATE, &MARKER))
}

/// Panics after a step whose input held the late switch's marker applied
/// events: the session's log then has events its `Output` takes with it.
fn inject_late(late: bool, output: &Output) {
    if late && !output.events.is_empty() {
        panic!("{} matched", fault::ACP_PANIC_LATE);
    }
}

/// Whether `input`'s bytes a fault switch looks at (the agent's stdout, a
/// prompt's text) hold `marker`; never without one.
fn marked(input: &Input<'_>, marker: Option<&[u8]>) -> bool {
    let Some(marker) = marker else {
        return false;
    };
    let bytes: &[u8] = match input {
        Input::Stdout(bytes) => bytes,
        Input::Command(Command::Prompt { text, .. }) => text.as_bytes(),
        Input::Joined { .. }
        | Input::TooLong { .. }
        | Input::Authenticated
        | Input::OutputLost
        | Input::Exited { .. }
        | Input::SharedEnd { .. }
        | Input::Lost { .. }
        | Input::Restart
        | Input::Command(
            Command::Unqueue
            | Command::Resend
            | Command::SendNow
            | Command::Cancel
            | Command::Answer { .. }
            | Command::AnswerSubagent { .. }
            | Command::Login { .. }
            | Command::List { .. }
            | Command::Choose { .. }
            | Command::SetOption { .. }
            | Command::SetTitle { .. }
            | Command::DismissPlan { .. }
            | Command::Rewind { .. }
            | Command::Fork { .. }
            | Command::Archive { .. }
            | Command::Rename { .. }
            | Command::StopTask { .. }
            | Command::Goal { .. }
            | Command::RemoteControl { .. }
            | Command::Retry { .. }
            | Command::Clear
            | Command::Reply { .. },
        )
        | Input::Fault { .. }
        | Input::Terminal { .. }
        | Input::TerminalsLost
        | Input::CutUnanswered(_)
        | Input::Login(_)
        | Input::Spent(_)
        | Input::Tick
        | Input::Files { .. }
        | Input::Quota(_)
        | Input::ToolSeen { .. }
        | Input::ToolSent(_)
        | Input::ToolLooked { .. }
        | Input::Rules(_)
        | Input::Worktrees(_) => return false,
    };
    fault::holds(bytes, marker)
}

/// A protocol 4 client's command for an agent session.
pub(super) struct AgentCommand {
    /// The request its `OK` or `ERROR` answers; `None` for `AGENT_CANCEL`.
    pub(super) req: Option<RequestId>,
    pub(super) session: SessionId,
    pub(super) command: Command,
}

impl AgentCommand {
    pub(super) fn cancel(target: client::SessionRef) -> Self {
        Self {
            req: None,
            session: target.session,
            command: Command::Cancel,
        }
    }

    /// `AGENT_PERMISSION`: an answer to a request in the main log, or with
    /// a `thread` in that subagent's log, whose entry ids are its own
    /// (OpenSpec change `agents-air-background-work`, decision 3).
    pub(super) fn answer(answer: client::AgentPermission) -> Self {
        let entry = EntryId(answer.entry);
        let option = answer.option;
        Self {
            req: Some(answer.req),
            session: answer.session,
            command: match answer.thread {
                None => Command::Answer { entry, option },
                Some(thread) => Command::AnswerSubagent { thread: ThreadId(thread), entry, option },
            },
        }
    }

    /// `AGENT_STOP_TASK` (`agents-air-background-work`, decision 8):
    /// answered once the agent answers.
    pub(super) fn stop_task(stop: client::AgentStopTask) -> Self {
        Self {
            req: Some(stop.req),
            session: stop.session,
            command: Command::StopTask { req: stop.req, task: stop.task },
        }
    }

    /// `AGENT_GOAL` (decision 12): answered once the agent answers.
    pub(super) fn goal(goal: client::AgentGoal) -> Self {
        let action = match goal.action {
            client::GoalAction::Pause => GoalAction::Pause,
            client::GoalAction::Resume => GoalAction::Resume,
            client::GoalAction::Clear => GoalAction::Clear,
        };
        Self {
            req: Some(goal.req),
            session: goal.session,
            command: Command::Goal { req: goal.req, action },
        }
    }

    /// `AGENT_REPLY`: answer a waiting question (OpenSpec change
    /// `agents-form-elicitation`, decision 5).
    pub(super) fn reply(reply: client::AgentReply) -> Self {
        Self {
            req: Some(reply.req),
            session: reply.session,
            command: Command::Reply {
                entry: EntryId(reply.entry),
                reply: reply.reply,
            },
        }
    }

    /// `AGENT_CLEAR` (OpenSpec change `agents-clear-rename`).
    pub(super) fn clear(clear: client::AgentClear) -> Self {
        Self {
            req: Some(clear.req),
            session: clear.session,
            command: Command::Clear,
        }
    }

    pub(super) fn unqueue(request: client::AgentRequest) -> Self {
        Self {
            req: Some(request.req),
            session: request.session,
            command: Command::Unqueue,
        }
    }

    pub(super) fn resend(request: client::AgentRequest) -> Self {
        Self {
            req: Some(request.req),
            session: request.session,
            command: Command::Resend,
        }
    }

    /// `AGENT_SEND_NOW` (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`): `OK` once the slot has moved.
    pub(super) fn send_now(request: client::AgentRequest) -> Self {
        Self {
            req: Some(request.req),
            session: request.session,
            command: Command::SendNow,
        }
    }

    /// `AGENT_REMOTE` (OpenSpec change `agents-remote-control`): `OK` once
    /// the agent was asked.
    pub(super) fn remote_control(remote: client::AgentRemote) -> Self {
        Self {
            req: Some(remote.req),
            session: remote.session,
            command: Command::RemoteControl { on: remote.on },
        }
    }

    /// `AGENT_LOGIN` (OpenSpec change `agents-login`).
    pub(super) fn login(login: client::AgentLogin) -> Self {
        Self {
            req: Some(login.req),
            session: login.session,
            command: Command::Login {
                method: login.method,
            },
        }
    }

    /// `AGENT_LIST` (OpenSpec change `agents-session-list`): answered by
    /// `AGENT_CONVERSATIONS` once the agent answers, not by `OK`.
    pub(super) fn list(list: client::AgentList) -> Self {
        Self {
            req: Some(list.req),
            session: list.session,
            command: Command::List {
                req: list.req,
                cursor: list.cursor,
                archived: list.archived,
            },
        }
    }

    /// `AGENT_CHOOSE` (`agents-session-list`).
    pub(super) fn choose(choose: client::AgentChoose) -> Self {
        Self {
            req: Some(choose.req),
            session: choose.session,
            command: Command::Choose {
                conversation: choose.conversation,
                suggestions: choose.suggestions,
                kept: choose.kept,
            },
        }
    }

    /// `AGENT_SET_OPTION` (OpenSpec change `agents-commands`).
    pub(super) fn set_option(set: client::AgentSetOption) -> Self {
        Self {
            req: Some(set.req),
            session: set.session,
            command: Command::SetOption {
                option: set.option,
                value: set.value,
            },
        }
    }

    /// `AGENT_SET_TITLE` (OpenSpec change `agents-session-info`).
    pub(super) fn set_title(set: client::AgentSetTitle) -> Self {
        Self {
            req: Some(set.req),
            session: set.session,
            command: Command::SetTitle { title: set.title },
        }
    }

    /// `AGENT_DISMISS_PLAN` (OpenSpec change `agents-plans`).
    pub(super) fn dismiss_plan(dismiss: client::AgentDismissPlan) -> Self {
        Self {
            req: Some(dismiss.req),
            session: dismiss.session,
            command: Command::DismissPlan { plan: dismiss.plan },
        }
    }

    /// `AGENT_RETRY`: send user entry `entry` again (OpenSpec change
    /// `agents-air-extensions`, decision 13).
    pub(super) fn retry(retry: client::AgentRetry) -> Self {
        Self {
            req: Some(retry.req),
            session: retry.session,
            command: Command::Retry {
                entry: EntryId(retry.entry),
            },
        }
    }

    /// `AGENT_REWIND` (OpenSpec change `agents-air-session-management`,
    /// decision 4): answered by `OK` or `ERROR` once the agent answers.
    pub(super) fn rewind(rewind: client::AgentRewind) -> Self {
        Self {
            req: Some(rewind.req),
            session: rewind.session,
            command: Command::Rewind {
                req: rewind.req,
                entry: EntryId(rewind.entry),
            },
        }
    }

    /// `AGENT_FORK` (decision 5): answered by `AGENT_FORKED` or `ERROR`
    /// once the agent answers.
    pub(super) fn fork(fork: client::AgentFork) -> Self {
        Self {
            req: Some(fork.req),
            session: fork.session,
            command: Command::Fork {
                req: fork.req,
                entry: fork.entry.map(EntryId),
            },
        }
    }

    /// `AGENT_ARCHIVE` (decision 6): answered once the agent answers.
    pub(super) fn archive(archive: client::AgentArchive) -> Self {
        Self {
            req: Some(archive.req),
            session: archive.session,
            command: Command::Archive {
                req: archive.req,
                conversation: archive.conversation,
                archived: archive.archived,
            },
        }
    }

    /// `AGENT_RENAME` (decision 7): answered once the agent answers.
    pub(super) fn rename(rename: client::AgentRename) -> Self {
        Self {
            req: Some(rename.req),
            session: rename.session,
            command: Command::Rename {
                req: rename.req,
                conversation: rename.conversation,
                title: rename.title,
            },
        }
    }
}

/// The answer to a client's rewind, fork, archive or rename of session `id`
/// (OpenSpec change `agents-air-session-management`, decisions 4–7): `OK`,
/// `AGENT_FORKED` naming the new conversation, or the `ERROR` naming the
/// session with the reducer's words.
fn managed_answer(id: SessionId, managed: Managed) -> ToClient {
    let Managed { req, result } = managed;
    match result {
        Ok(Settled::Done) => ToClient::Ok(client::Request { req }),
        Ok(Settled::Forked { id: conversation, cwd }) => ToClient::AgentForked(client::AgentForked {
            req,
            session: id,
            conversation: client::AgentConversation { id: conversation, cwd, kept: Vec::new() },
        }),
        Err(message) => error(Some(req), Some(id), format!("session {id}: {message}")),
    }
}

impl<L: EventLoop> Core<L> {
    /// `SPAWN_AGENT` (which `handle_client` refuses below protocol 4):
    /// refused with no command or starting values past their bounds; else
    /// queued for a holder that runs pipe sessions, in the absolute
    /// directory its agent will work in. One that continues a conversation
    /// works in the conversation's directory, which ACP ties it to.
    ///
    /// A continued conversation's directory is written in this host's
    /// normal form first (OpenSpec change `directory-normalization`,
    /// decision 4), so the session, its listing, `session/load` or
    /// `session/resume` and the transcript all hold one text, whatever
    /// spelling the client sent.
    pub(super) fn client_spawn_agent(&mut self, client: Token, mut spawn: client::SpawnAgent) {
        if let Some(conversation) = spawn.conversation.as_mut() {
            conversation.cwd = normal_dir(&conversation.cwd, platform::DIRECTORY_STYLE);
        }
        let kept = spawn.conversation.as_ref().map_or(&[][..], |conversation| &conversation.kept[..]);
        let refusal = policy::agent_spawn_refusal(&spawn.command, &spawn.options, kept)
            .map(str::to_owned)
            .or_else(|| {
                (spawn.conversation.is_some() && spawn.start.is_some())
                    .then(|| "SPAWN_AGENT can't both continue a conversation and choose one".to_owned())
            });
        if let Some(refusal) = refusal {
            return self.send_client(client, error(Some(spawn.req), None, refusal));
        }
        let cwd = match &spawn.conversation {
            Some(conversation) => conversation.cwd.clone(),
            // A directory a person chose (`cwd_required`) is never swapped
            // for the home directory (`agents-directory-picker`).
            None if spawn.cwd_required => {
                match platform::required_directory(spawn.cwd.as_deref(), &spawn.env) {
                    Some(cwd) => cwd,
                    None => {
                        let message = policy::not_a_directory(spawn.cwd.as_deref());
                        return self.send_client(client, error(Some(spawn.req), None, message));
                    }
                }
            }
            None => platform::agent_directory(spawn.cwd.as_deref(), &spawn.env),
        };
        self.queue_spawn(client, SpawnRequest::Agent { spawn, cwd });
    }

    /// `AGENT_RESTART` (change `agents-session-recovery`, decision 5): an
    /// ended agent session the client has attached is started again with
    /// the command given, in its conversation's directory, under its own
    /// id, key and meta (the command updated), on any holder of the
    /// core's build. Refused (below protocol 4 by `handle_client`) for a
    /// session the client hasn't attached, while the core stops or steps down, and as
    /// [`policy::restart_refusal`] says; the reducer's own refusal
    /// ([`Input::Restart`]) comes last. `OK` once the spawn is queued; what
    /// follows comes as transcript events.
    ///
    /// An agent that runs and needs a login (`agents-login` decision 8) is
    /// hung up instead, the restart kept ([`Agent::login_restart`]) until
    /// its exit starts it ([`Core::restart_after_login`]); `OK` at once. It
    /// works in its conversation's directory, or its session's when it has
    /// none yet.
    pub(super) fn client_agent_restart(&mut self, client: Token, restart: client::AgentRestart) {
        let (req, id) = (restart.req, restart.session);
        let stopping = self.stopping.is_some() || self.stepping_down.is_some();
        let Some(session) = self.attached_session(client, id, Some(req)) else {
            return;
        };
        let life = session.life.clone();
        let session_cwd = session.meta.cwd.clone();
        let Some(agent) = session.agent() else {
            let message = format!("session {id} isn't an agent session");
            return self.send_client(client, error(Some(req), Some(id), message));
        };
        let continuable = agent.continuable();
        let needs_login = agent.needs_login();
        let cwd = match &agent.acp {
            Acp::Running(acp) => acp.transcript().conversation().map(|c| c.cwd.clone()),
            Acp::Adopting { .. } => None,
        };
        let cwd = if needs_login { cwd.or(session_cwd) } else { cwd };
        let refusal = if stopping {
            Some("the server is stopping; try again".to_owned())
        } else {
            policy::restart_refusal(&life, continuable, needs_login, &restart.command)
                .map(|r| r.to_string())
        };
        if let Some(refusal) = refusal {
            let message = format!("session {id}: {refusal}");
            return self.send_client(client, error(Some(req), Some(id), message));
        }
        let Some(cwd) = cwd else {
            let message = format!("session {id}: {}", Refused::CannotContinue);
            return self.send_client(client, error(Some(req), Some(id), message));
        };
        // The members of its process still waiting for a login move with it
        // (`agents-shared-process`, decision 9): read before it leaves.
        let waiting = if needs_login { self.waiting_for_login(id) } else { Vec::new() };
        match self.agent_step(id, Input::Restart) {
            Some(Ok(())) => {}
            Some(Err(refused)) => {
                let message = format!("session {id}: {refused}");
                return self.send_client(client, error(Some(req), Some(id), message));
            }
            None => {
                let message = format!("session {id}: the terminal server's ACP handling failed");
                return self.send_client(client, error(Some(req), Some(id), message));
            }
        }
        if needs_login {
            // It let its process go with the step: the restart starts now.
            log!(
                "session {id}: its agent is hung up to start again after its login ({:?})",
                restart.command
            );
            if let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) {
                agent.login_restart = Some(LoginRestart { restart: restart.clone(), cwd });
            }
            self.send_client(client, ToClient::Ok(client::Request { req }));
            self.start_released(id);
            for member in waiting {
                self.move_with_login(member, &restart);
            }
            return;
        }
        log!(
            "session {id}: its agent starts again to continue its conversation ({:?})",
            restart.command
        );
        let command = (restart.command.clone(), restart.args.clone());
        self.start_again(id, &command.0, &command.1, Restart { restart, cwd });
        self.send_client(client, ToClient::Ok(client::Request { req }));
        self.place_waiting();
    }

    /// The restart agent session `id`'s exit starts, if any: one taken
    /// while its agent needed a login, with a client attached to start it
    /// for, while the core isn't stopping or stepping down. The restart is
    /// dropped either way.
    pub(super) fn login_restart_due(&mut self, id: SessionId) -> Option<LoginRestart> {
        let stopping = self.stopping.is_some() || self.stepping_down.is_some();
        let session = self.sessions.get_mut(&id)?;
        let client = session.ownership.client();
        let agent = session.agent()?;
        let restart = agent.login_restart.take()?;
        let why = agent_log::restart_words(agent.acp().and_then(AgentSession::restarting));
        match client {
            Some(_) if !stopping => Some(restart),
            Some(_) | None => {
                log!("session {id}: its agent isn't started again {why}: no client to start it for");
                None
            }
        }
    }

    /// The other members of agent session `id`'s process that wait for a
    /// login (OpenSpec change `agents-shared-process`, decision 9).
    pub(super) fn waiting_for_login(&self, id: SessionId) -> Vec<SessionId> {
        let Some(process) = self.process_of(id) else {
            return Vec::new();
        };
        self.sessions
            .iter()
            .filter(|&(&member, _)| member != id)
            .filter(|(_, session)| session.life.is_live())
            .filter_map(|(&member, session)| {
                let agent = session.agent_ref()?;
                let waits = agent.process == Some(process) && agent.acp().is_some_and(AgentSession::needs_login);
                waits.then_some(member)
            })
            .collect()
    }

    /// Member `id`, waiting for a login on a process another member's
    /// terminal login retired, moves to a new process with the same
    /// `restart`, working where its conversation does (decision 9).
    fn move_with_login(&mut self, id: SessionId, restart: &client::AgentRestart) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let session_cwd = session.meta.cwd.clone();
        let Some(agent) = session.agent() else {
            return;
        };
        let cwd = agent.acp().and_then(|acp| acp.transcript().conversation().map(|c| c.cwd.clone()));
        let Some(cwd) = cwd.or(session_cwd) else {
            return;
        };
        agent.login_restart = Some(LoginRestart { restart: restart.clone(), cwd });
        match self.agent_step(id, Input::Restart) {
            Some(Ok(())) => {
                log!("session {id}: moves with a login to a new agent process");
                self.start_released(id);
            }
            Some(Err(refused)) => {
                log!("session {id}: couldn't move with a login ({refused})");
                if let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) {
                    agent.login_restart = None;
                }
            }
            None => {}
        }
    }

    /// Agent session `id` let its process go for a restart (OpenSpec change
    /// `agents-shared-process`, decision 9): the restart it keeps starts,
    /// as one waiting for an exit did; with none (no client to start it
    /// for), its agent ends as an exit with no code would end it.
    pub(super) fn start_released(&mut self, id: SessionId) {
        let released = self
            .sessions
            .get_mut(&id)
            .and_then(|session| session.agent())
            .is_some_and(|agent| std::mem::take(&mut agent.released));
        if !released {
            return;
        }
        match self.login_restart_due(id) {
            Some(restart) => self.restart_after_login(id, None, restart),
            None => {
                self.agent_exited(id, None);
                self.ended(id, None);
            }
        }
    }

    /// Agent session `id`'s agent, hung up for a restart after a login,
    /// exited: the reducer spawns it anew ([`Input::Restart`] in
    /// `Phase::Restarting`), and the restart is queued as an ended agent's
    /// is, under the same id. Should the reducer refuse (it can't: only
    /// `Restarting` keeps a restart), the exit is stepped instead.
    pub(super) fn restart_after_login(
        &mut self,
        id: SessionId,
        code: Option<i32>,
        pending: LoginRestart,
    ) {
        // Read before the step, which forgets it: a login, a clear, or a
        // start that its shared process refused.
        let agent = self.sessions.get(&id).and_then(|session| session.agent_ref());
        let why = agent_log::restart_words(agent.and_then(Agent::acp).and_then(AgentSession::restarting));
        match self.agent_step(id, Input::Restart) {
            Some(Ok(())) => {}
            Some(Err(refused)) => {
                log!("session {id}: its agent isn't started again {why} ({refused})");
                self.agent_exited(id, code);
                return self.ended(id, code);
            }
            // The step panicked: its handling failed, and the exit ends it.
            None => {
                self.agent_exited(id, code);
                return self.ended(id, code);
            }
        }
        let LoginRestart { restart, cwd } = pending;
        log!(
            "session {id}: its agent starts again {why} ({:?})",
            restart.command
        );
        let command = (restart.command.clone(), restart.args.clone());
        self.start_again(id, &command.0, &command.1, Restart { restart, cwd });
        self.place_waiting();
    }

    /// A protocol 4 client's command for an agent session it has attached:
    /// stepped, its events sent, then its reply (`OK` or an `ERROR` naming
    /// the session; none for a cancel the reducer took).
    /// `AGENT_CLEAR` (OpenSpec change `agents-clear-rename`): from the
    /// client that has the session attached, the restart it carries is
    /// kept for the reducer's fallback (an agent that refuses a second
    /// conversation), working in the conversation's directory, then the
    /// clear is stepped as any command: `OK` once under way, else the
    /// reducer's refusal as `ERROR`. A clear with no command keeps none, and
    /// its fallback then ends the agent.
    pub(super) fn client_agent_clear(&mut self, client: Token, clear: client::AgentClear) {
        let (req, id) = (clear.req, clear.session);
        let Some(session) = self.attached_session(client, id, Some(req)) else {
            return;
        };
        let session_cwd = session.meta.cwd.clone();
        if let Some(agent) = session.agent() {
            let (cwd, billing, tools) = match &agent.acp {
                Acp::Running(acp) => (
                    acp.transcript().conversation().map(|c| c.cwd.clone()),
                    acp.billing(),
                    acp.tools().is_on(),
                ),
                Acp::Adopting { .. } => (None, client::BillingSetting::Auto, false),
            };
            agent.clear_restart = cwd
                .or(session_cwd)
                .filter(|_| !clear.command.is_empty())
                .map(|cwd| LoginRestart {
                    restart: clear.restart(billing, tools),
                    cwd,
                });
        }
        self.client_agent_command(client, AgentCommand::clear(clear));
    }

    pub(super) fn client_agent_command(&mut self, client: Token, command: AgentCommand) {
        let AgentCommand {
            req,
            session: id,
            command,
        } = command;
        let Some(session) = self.attached_session(client, id, req) else {
            return;
        };
        let running = match session.agent().map(|agent| &agent.acp) {
            None => Err(format!("session {id} isn't an agent session")),
            Some(Acp::Adopting { .. }) => Err(format!("session {id}: {}", Refused::NotReady)),
            Some(Acp::Running(_)) => Ok(()),
        };
        if let Err(message) = running {
            return self.send_client(client, error(req, Some(id), message));
        }
        // A rewind, fork, archive or rename taken is answered from the
        // step's `managed` (`agents-air-session-management`), on this
        // connection: it is noted before the step, which may answer it at
        // once, and forgotten again when the step doesn't take it.
        let managed = match &command {
            Command::Rewind { req, .. }
            | Command::Fork { req, .. }
            | Command::Archive { req, .. }
            | Command::Rename { req, .. }
            | Command::StopTask { req, .. }
            | Command::Goal { req, .. } => Some(*req),
            Command::Prompt { .. }
            | Command::Cancel
            | Command::Answer { .. }
            | Command::AnswerSubagent { .. }
            | Command::Unqueue
            | Command::Resend
            | Command::SendNow
            | Command::RemoteControl { .. }
            | Command::Login { .. }
            | Command::List { .. }
            | Command::Choose { .. }
            | Command::SetOption { .. }
            | Command::SetTitle { .. }
            | Command::DismissPlan { .. }
            | Command::Retry { .. }
            | Command::Clear
            | Command::Reply { .. } => None,
        };
        if let Some(asked) = managed
            && let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent())
        {
            agent.asked.push((asked, client));
        }
        // A list taken is answered by `AGENT_CONVERSATIONS` later.
        let answered_later = matches!(command, Command::List { .. }) || managed.is_some();
        // The reducer gives a cancel no reply, taken or not (`AGENT_CANCEL`
        // has no request to answer), so its `None` is no failure; a step
        // that panics on one fails the agent, which its log and state say.
        let unanswered = matches!(command, Command::Cancel);
        let reply = self.agent_step(id, Input::Command(command));
        if let Some(asked) = managed
            && !matches!(reply, Some(Ok(())))
            && let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent())
        {
            agent.asked.retain(|&noted| noted != (asked, client));
        }
        match reply {
            Some(Ok(())) if answered_later => {}
            None if unanswered => {}
            Some(Ok(())) => {
                if let Some(req) = req {
                    self.send_client(client, ToClient::Ok(client::Request { req }));
                }
            }
            Some(Err(refused)) => {
                self.send_client(client, error(req, Some(id), format!("session {id}: {refused}")));
            }
            // The step panicked: the command wasn't taken, and the log
            // says the handling failed.
            None => {
                let message = format!("session {id}: the terminal server's ACP handling failed");
                self.send_client(client, error(req, Some(id), message));
            }
        }
    }

    /// `AGENT_FETCH` from `client` (decision 5): the whole entries before
    /// `before` within the clamped budget, as `AGENT_PAGE` frames, the last
    /// saying whether more are earlier; or the `ERROR`
    /// [`policy::agent_fetch_refusal`] gives. It reads the core's log only,
    /// so nothing is stepped, checkpointed or sent to the holder.
    pub(super) fn client_agent_fetch(&mut self, client: Token, fetch: client::AgentFetch) {
        let client::AgentFetch {
            req,
            session: id,
            before,
            max_bytes,
            thread,
        } = fetch;
        if !self.fetchable(client, id, req) {
            return;
        }
        let budget = policy::page_budget(Some(max_bytes));
        // A thread's entries are its own log's (`agents-air-background-work`,
        // decision 14).
        let Some(fetched) = self
            .sessions
            .get_mut(&id)
            .and_then(|session| session.agent())
            .map(|agent| agent.fetch(thread.map(ThreadId), EntryId(before), budget))
        else {
            return;
        };
        match fetched {
            Some(Fetched { events, more }) => self.send_page(client, id, req, thread, &events, more),
            None => {
                let refusal = policy::NoThread { session: id, thread: thread.unwrap_or_default() };
                self.send_client(client, error(Some(req), Some(id), refusal.to_string()));
            }
        }
    }

    /// Whether `client` may fetch from or watch session `id`, as
    /// [`policy::agent_fetch_refusal`] says; the `ERROR` for `req` sent
    /// when it may not.
    fn fetchable(&mut self, client: Token, id: SessionId, req: RequestId) -> bool {
        let view = self.sessions.get(&id).map(|session| FetchView {
            kind: session.kind(),
            attached_here: session.ownership.client() == Some(client),
            replay_pending: session.pending_replay.is_some(),
        });
        match policy::agent_fetch_refusal(id, view) {
            None => true,
            Some(refusal) => {
                self.send_client(client, error(Some(req), Some(id), refusal.to_string()));
                false
            }
        }
    }

    /// Sends `events` of session `id`'s `thread` (or main) to `client` as
    /// the `AGENT_PAGE` frames answering `req`, the last saying `more`.
    fn send_page(
        &mut self,
        client: Token,
        id: SessionId,
        req: RequestId,
        thread: Option<u32>,
        events: &[Event],
        more: bool,
    ) {
        let frames = encoded_events(events).and_then(|events| client::page_frames(req, id, thread, &events, more));
        match frames {
            Ok(frames) => {
                for frame in &frames {
                    self.send_client_frame(client, frame);
                }
            }
            Err(failure) => {
                log!("session {id}: can't send a page of its log: {failure}");
                let message = format!("the terminal server couldn't send the page: {failure}");
                self.send_client(client, error(Some(req), Some(id), message));
            }
        }
    }

    /// `AGENT_WATCH` from `client` (OpenSpec change
    /// `agents-air-background-work`, decision 14): with a `thread`, its
    /// newest page as `AGENT_PAGE` frames, after which the thread's live
    /// events go to this connection as `TRANSCRIPT`s with the thread,
    /// replacing the watch it had; with none, the watch ends and `OK`
    /// answers. Refused as a fetch is ([`policy::agent_fetch_refusal`]),
    /// and for a thread the session doesn't hold ([`policy::NoThread`]),
    /// which leaves the watch it had. Nothing is stepped: a watch reads the
    /// core's logs.
    pub(super) fn client_agent_watch(&mut self, client: Token, watch: client::AgentWatch) {
        let client::AgentWatch { req, session: id, thread } = watch;
        if !self.fetchable(client, id, req) {
            return;
        }
        let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) else {
            return;
        };
        let Some(thread) = thread else {
            agent.unwatch();
            return self.send_client(client, ToClient::Ok(client::Request { req }));
        };
        match agent.thread_page(ThreadId(thread), policy::page_budget(None)) {
            Some((events, more)) => {
                agent.watch = Some((client, ThreadId(thread)));
                self.send_page(client, id, req, Some(thread), &events, more);
            }
            None => {
                let refusal = policy::NoThread { session: id, thread };
                self.send_client(client, error(Some(req), Some(id), refusal.to_string()));
            }
        }
    }

    /// The answer to a list of session `id`'s conversations, to the client
    /// attached now (`agents-session-list` decision 2): `AGENT_CONVERSATIONS`
    /// in one frame, or the `ERROR` naming the session. Dropped with no
    /// client attached, which asked on a link since gone.
    fn send_listed(&mut self, id: SessionId, answer: ListAnswer) {
        let ListAnswer { req, result } = answer;
        let Some(client) = self.sessions.get(&id).and_then(|session| session.ownership.client()) else {
            return log!("session {id}: a list of its conversations answered no client");
        };
        match result {
            Ok(page) => {
                if page.unreadable > 0 {
                    log!(
                        "session {id}: {} of its agent's listed conversations couldn't be read",
                        page.unreadable
                    );
                }
                let listed = client::AgentConversations {
                    req,
                    session: id,
                    conversations: page.conversations,
                    next: page.next.as_ref().map(reduce::ListCursor::encode),
                    index: page.index,
                };
                self.send_client(client, ToClient::AgentConversations(listed));
            }
            Err(message) => {
                self.send_client(client, error(Some(req), Some(id), format!("session {id}: {message}")));
            }
        }
    }

    /// The answer to a rewind, fork, archive or rename of session `id`
    /// (`agents-air-session-management`, decisions 4–7), to the connection
    /// that asked ([`managed_answer`]). Dropped when that connection is
    /// gone, or the core never saw it ask.
    fn send_managed(&mut self, id: SessionId, answer: Managed) {
        let asker = self.sessions.get_mut(&id).and_then(|session| session.agent()).and_then(|agent| {
            let at = agent.asked.iter().position(|&(req, _)| req == answer.req)?;
            Some(agent.asked.remove(at).1)
        });
        match asker {
            Some(client) => self.send_client(client, managed_answer(id, answer)),
            None => log!("session {id}: the answer to request {} reached no client", answer.req),
        }
    }

    /// Steps agent session `id` with `input` and applies what it says;
    /// gives the reply to a client's command. Nothing for a session that
    /// isn't a running agent's.
    pub(super) fn agent_step(
        &mut self,
        id: SessionId,
        input: Input<'_>,
    ) -> Option<Result<(), Refused>> {
        self.agent_step_answering(id, input, Answers::Write)
    }

    /// [`Core::agent_step`], whose stdin is written or dropped as `answers`
    /// says (a line every member of its process counts is answered by one).
    /// The step is given its process's room (OpenSpec change
    /// `agents-shared-process`, decision 12).
    pub(super) fn agent_step_answering(
        &mut self,
        id: SessionId,
        input: Input<'_>,
        answers: Answers,
    ) -> Option<Result<(), Refused>> {
        let now = Instant::now();
        let room = self.room_of(id);
        let others = self.shares_process(id);
        let quota_offered = self.quota_offered(id);
        let agent = self.sessions.get_mut(&id)?.agent()?;
        let Acp::Running(acp) = &mut agent.acp else {
            return None;
        };
        if let Some(room) = room {
            acp.room = room;
        }
        acp.others = others;
        acp.quota_offered = quota_offered;
        // What a start this step writes names (`agents-mcp-server`, decision
        // 4), its token used once. Giving it looks at the disk, so only a
        // step that may write one has it, and it is kept while the next
        // still may (a clear waiting for its turn's end): one look a start,
        // however much the agent says.
        if acp.tools().is_on() && acp.may_start(&input) {
            if acp.tool_supply.is_none() {
                acp.tool_supply = self.offer.supply(now);
            }
        } else {
            acp.tool_supply = None;
        }
        let logging_in = acp.logging_in();
        // A step that only carries the total the ledger already has is never
        // recounted: its events would give the ledger that session's title,
        // which may be older than the newest's.
        let stepped_with_total = matches!(input, Input::Spent(_));
        let before = agent_log::Before::of(acp, &input);
        let stepped = guarded_step(id, acp, input, now);
        let (Stepped::Clean(output) | Stepped::Faulted(output)) = &stepped;
        for line in agent_log::step_lines(id, before, output, &mut agent.flips, now) {
            log!("{line}");
        }
        let (reply, counted) = match stepped {
            Stepped::Clean(output) => {
                let counted = !stepped_with_total && recounts(&output);
                (self.agent_apply(id, output, Delivery::Events, answers), counted)
            }
            Stepped::Faulted(output) => (self.agent_faulted(id, output, answers), false),
        };
        if counted {
            self.recount_spent(id);
        }
        // Its login succeeded: one account serves its process, so the other
        // members waiting for a login go on (`agents-shared-process`,
        // decision 9).
        let logged_in = logging_in
            && self
                .sessions
                .get(&id)
                .and_then(|session| session.agent_ref())
                .and_then(Agent::acp)
                .is_some_and(|acp| !acp.logging_in() && !acp.needs_login() && !acp.has_ended());
        if logged_in {
            for member in self.waiting_for_login(id) {
                self.agent_step(member, Input::Authenticated);
            }
        }
        reply
    }

    /// Agent session `id`'s agent process started (its `SPAWNED`, after its
    /// client has it): a new run of its conversation for the usage ledger
    /// (`agents-usage-ledger`, decision 4: a spawn, a restart and a clear's
    /// new agent each start one), then it joins the process's greeting
    /// once there is one (OpenSpec change `agents-shared-process`).
    pub(super) fn agent_spawned(&mut self, id: SessionId) {
        self.mint_usage_run(id);
        // Before anything the agent says (`agents-permission-rules`,
        // decision 8).
        self.start_rules(id);
        self.join_greeted(id);
    }

    /// A step of agent session `id` panicked, and `output` is its fault
    /// step's (decision 6): what the holder stores no longer matches the
    /// log, so the next checkpoint is whole; the output is applied without
    /// its events, and an attached client not waiting for a replay is sent
    /// a fresh one, the log as the server holds it.
    fn agent_faulted(&mut self, id: SessionId, output: Output, answers: Answers) -> Option<Result<(), Refused>> {
        if let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) {
            agent.forget_stored();
        }
        let reply = self.agent_apply(id, output, Delivery::Replay, answers);
        let client = self
            .sessions
            .get(&id)
            .filter(|session| session.pending_replay.is_none())
            .and_then(|session| session.ownership.client());
        if let Some(client) = client {
            log!("session {id}: its client is sent the log again after the fault");
            self.replay(client, id, PendingReplay::reconnect());
        }
        reply
    }

    /// Applies a step's output, in its order: the events to the attached
    /// client (unless a replay it waits for has them, or `delivery` says a
    /// replay follows), a checkpoint when due, the agent's stdin, the
    /// hang-up. Returns the reply.
    fn agent_apply(
        &mut self,
        id: SessionId,
        output: Output,
        delivery: Delivery,
        answers: Answers,
    ) -> Option<Result<(), Refused>> {
        let Output {
            events,
            // A subagent's events go only to the connection that watches
            // its thread (`agents-air-background-work`, decision 14), and
            // the checkpoint keeps them all.
            threads,
            // The subagents' requests the main conversation is told of
            // (`agents-breadcrumb-menus`, decision 4): the client's alone,
            // never a checkpoint's.
            asks,
            stdin,
            reply,
            checkpoint,
            release,
            wake,
            listed,
            terminals,
            read,
            usage,
            managed,
            turn_began,
            turn_ended,
            // The answer to a call of Brindle's own tool
            // (`agents-mcp-server`, decision 5).
            tool,
            // The files of replayed calls of it (decision 9).
            look,
            instructions,
            // Logged by the step (`agents-stop-own-turn`, decision 5).
            stop: _,
            // And this (`agents-permission-rules`, decision 5).
            calls_in_doubt: _,
        } = output;
        // So that a person can find out what the agent is told, and why it
        // refused (`agents-brindle-instructions`, decision 5).
        if let Some(line) = instructions {
            log!("session {id}: its agent {line}");
        }
        // What the agent reported for the usage ledger (`agents-usage-ledger`).
        self.fold_usage(id, usage);
        // A finished tool call, in any thread, or a turn's end reads the
        // session's directory's git state again (`agents-git-status`,
        // decision 5).
        if turn_ended || git::ends_work(events.iter().chain(threads.iter().map(|(_, event)| event))) {
            self.git_work_ended(id);
            // It may have made a worktree, or removed one
            // (`agents-rules-joined-commands`, decision 7).
            self.worktrees_may_change(id);
        }
        // A turn's end may ask its process for its quota, with when the
        // turn began by this clock (`agents-quota-status`, decision 4); a
        // turn that began in the same step began after it.
        self.note_turn(id, turn_began, turn_ended);
        if let Some(answer) = listed {
            self.send_listed(id, answer);
        }
        // What the session references may have changed: a prompt queued,
        // sent or discarded, entries trimmed (`agents-prompt-context`).
        let references = events
            .iter()
            .any(|event| matches!(event, Event::Queue { .. } | Event::Trimmed { .. } | Event::Cleared { .. }));
        // So may the copies of the files its agent sent, which subagents'
        // logs name too, and a rewind cuts (`agents-sent-files`).
        let named = events
            .iter()
            .chain(threads.iter().map(|(_, event)| event))
            .any(|event| matches!(event, Event::Trimmed { .. } | Event::Cleared { .. } | Event::Rewound { .. }));
        if let Some(line) = failure_line(id, &events) {
            log!("{line}");
        }
        let session = self.sessions.get_mut(&id)?;
        let delivered = match delivery {
            Delivery::Events => true,
            Delivery::Replay => false,
        };
        let client = session
            .ownership
            .client()
            .filter(|_| session.pending_replay.is_none() && delivered);
        let live = session.life.is_live();
        let agent = session.agent()?;
        agent.wake = wake;
        // Each event is encoded once, for the client, then moved into what
        // the next checkpoint holds.
        let sent = client
            .filter(|_| !events.is_empty() || !asks.is_empty())
            .map(|client| (client, encoded_events(events.iter().chain(&asks))));
        // The watched thread's events, to its watcher while it has the
        // session; a watch whose thread a clear took ends, as its client
        // goes back to main.
        if let Some((_, thread)) = agent.watch
            && let Acp::Running(acp) = &agent.acp
            && acp.thread_log(thread).is_none()
        {
            agent.unwatch();
        }
        let thread_sent = client.and_then(|client| {
            let thread = agent.watched_by(client)?;
            let watched: Vec<Event> =
                threads.iter().filter(|(of, _)| *of == thread).map(|(_, event)| event.clone()).collect();
            (!watched.is_empty()).then(|| (client, thread, encoded_events(&watched)))
        });
        if !agent.unstorable && delivered {
            agent.unsaved.extend(events);
            agent.unsaved_threads.extend(threads);
        }
        let since = match &agent.acp {
            Acp::Running(acp) => acp.stream().saturating_sub(agent.checkpointed),
            Acp::Adopting { .. } => 0,
        };
        // A step's thread events before its main ones, so a subagent's
        // record (its end, say) follows what it said in the same step.
        if let Some((client, thread, events)) = thread_sent {
            self.send_thread_transcript(client, id, thread, events);
        }
        if let Some((client, events)) = sent {
            self.send_transcript(client, id, events);
        }
        // After the events, so a rewind's `OK` follows its cut. A fork is
        // recorded by the member's process, so a zone continuing it joins
        // the process that made it (`agents-shared-process`, decision 8).
        for answer in managed {
            if let Ok(Settled::Forked { id: conversation, cwd }) = &answer.result {
                self.record_fork(id, conversation, cwd);
                self.note_fork(id, conversation);
            }
            self.send_managed(id, answer);
        }
        let at = AgentCheckpoint::Stepped(checkpoint);
        if policy::agent_checkpoint_due(at, since) {
            self.checkpoint_agent(id, at);
        }
        // With where the checkpoint that has it ends, which its connection
        // waits for (`tool_conns.rs`).
        if let Some(answer) = tool {
            let holder = self.sessions.get(&id).map(|session| session.holder);
            let stored = holder.and_then(|holder| Some((holder, self.holder_queue_end(holder)?)));
            self.tool_told = Some((answer, stored));
        }
        // Nothing reaches an agent being hung up, or gone. A line longer
        // than a frame (a prompt with its images) goes in pieces, to the
        // member's process (`agents-shared-process`).
        if live && answers == Answers::Write {
            self.member_wrote(id, stdin);
        }
        match release {
            None => {}
            // A refused start lets the process go: the member leaves it.
            // One whose start for a clear failed ends as its own exit
            // would: kept for its conversation to be continued.
            Some(Release::End) => {
                let keeping = self
                    .sessions
                    .get_mut(&id)
                    .and_then(|session| session.agent())
                    .is_some_and(|agent| agent.failed_clear());
                if keeping {
                    self.end_agent_keeping(id);
                } else {
                    self.hang_up(id);
                }
            }
            // A login's restart, or a clear's fallback (`agents-clear-rename`,
            // decision 3): the member moves to a new process (decision 9).
            // A login's restart retires its process; a clear's fallback
            // starts its agent on its own, since the agent refused a second
            // conversation.
            // A joiner the agent refused (decision 10): it leaves the process,
            // which serves the others on, and starts alone with its start's
            // command.
            Some(Release::Restart(why)) => {
                let plan = plan::restart_plan(why);
                let restart = self.sessions.get_mut(&id).and_then(|session| session.agent()).and_then(|agent| match plan.start {
                    StartAgain::AfterExit => None,
                    StartAgain::NowWithClear => agent.clear_restart.take(),
                    StartAgain::NowWithOwnStart => agent.start.clone(),
                });
                self.release_for_restart(id, plan.retire);
                if let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) {
                    agent.released = true;
                    if let Some(mut restart) = restart {
                        restart.restart.alone = true;
                        agent.login_restart = Some(restart);
                    }
                }
                match plan.start {
                    StartAgain::AfterExit => {}
                    StartAgain::NowWithClear | StartAgain::NowWithOwnStart => self.start_released(id),
                }
            }
        }
        // After the checkpoint that keeps their requests (`agents-client-
        // terminals` decision 8), and after the stdin.
        if !terminals.is_empty() {
            self.apply_terminal_ops(id, terminals);
        }
        if references {
            self.store_changed(id);
        }
        if named {
            self.sent_changed(id);
        }
        // A read of the agent's own files (`agents-usage-codex`), on a
        // worker; what it finds is stepped when it returns.
        if let Some(request) = read {
            self.request_read(id, request);
        }
        if !look.is_empty() {
            self.look_at_entries(id, look, Instant::now());
        }
        reply
    }

    /// Agent session `id`'s step began a turn, ended one, or both (the end
    /// first): the end steps its process's quota watch with its mark when
    /// the turn began (a turn this core didn't see begin counts from now,
    /// so only a snapshot received since holds the ask back), and a
    /// beginning notes the mark.
    fn note_turn(&mut self, id: SessionId, began: bool, ended: bool) {
        if !began && !ended {
            return;
        }
        let now = self.quota_mark(id);
        let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) else {
            return;
        };
        let began_at = agent.turn_began.take().unwrap_or(now);
        if began {
            agent.turn_began = Some(now);
        }
        if ended {
            self.quota_turn_ended(id, began_at);
        }
    }

    /// Sends `events` of session `id` to `client` as `TRANSCRIPT` frames of
    /// whole events. One that can't fit a frame is reported to the client
    /// and logged; `acp::limits`' I1 rules it out, since every event the
    /// reducer emits, replays or pages encodes within `MAX_EVENT`, which
    /// leaves `TRANSCRIPT_ENVELOPE` of the frame for the batch. The events
    /// come encoded once ([`encoded_events`]), and are packed as they are.
    pub(super) fn send_transcript(&mut self, client: Token, id: SessionId, events: io::Result<Vec<JsonObject>>) {
        self.send_frames_of(client, id, None, events);
    }

    /// [`Core::send_transcript`] for subagent `thread`'s events, each
    /// frame carrying the thread (`agents-air-background-work`, decision
    /// 14).
    fn send_thread_transcript(
        &mut self,
        client: Token,
        id: SessionId,
        thread: ThreadId,
        events: io::Result<Vec<JsonObject>>,
    ) {
        self.send_frames_of(client, id, Some(thread.0), events);
    }

    fn send_frames_of(
        &mut self,
        client: Token,
        id: SessionId,
        thread: Option<u32>,
        events: io::Result<Vec<JsonObject>>,
    ) {
        match events.and_then(|events| client::transcript_frames(id, thread, &events)) {
            Ok(frames) => {
                for frame in &frames {
                    self.send_client_frame(client, frame);
                }
            }
            Err(failure) => {
                log!("session {id}: can't send its transcript: {failure}");
                let message = format!("the terminal server couldn't send its transcript: {failure}");
                self.send_client(client, error(None, Some(id), message));
            }
        }
    }

    /// Checkpoints agent session `id`, due `at`, when it is
    /// [`checkpointable`](Core::checkpointable), as
    /// [`write_agent_checkpoint`](Core::write_agent_checkpoint) writes it.
    pub(super) fn checkpoint_agent(&mut self, id: SessionId, at: AgentCheckpoint) {
        if self.checkpointable(id) {
            self.write_agent_checkpoint(id, at);
        }
    }

    /// Checkpoints agent session `id` (its liveness checked by
    /// [`Core::checkpoint_agent`], or by a spawn or restart just sent),
    /// due `at`: its encoded state whole, or a segment of the events since
    /// the last one appended to what its holder stores
    /// ([`policy::agent_checkpoint_form`]), covering the stdout fed since
    /// the last one. A state too large to store fails its handling, which
    /// `acp::limits`' I2 makes unreachable for a whole checkpoint; a
    /// segment too large is written whole instead.
    pub(super) fn write_agent_checkpoint(&mut self, id: SessionId, at: AgentCheckpoint) {
        let Some(holder) = self.sessions.get(&id).map(|session| session.holder) else {
            return;
        };
        let appends = policy::holder_appends(self.holders.get(&holder).and_then(|holder| holder.protocol()));
        let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) else {
            return;
        };
        let Acp::Running(acp) = &agent.acp else {
            return;
        };
        if agent.unstorable {
            return;
        }
        let trimmed = policy::trims_main(&agent.unsaved);
        // The events since the last checkpoint are the segment's, moved;
        // a whole checkpoint has them in its log.
        let unsaved = std::mem::take(&mut agent.unsaved);
        let threads = std::mem::take(&mut agent.unsaved_threads);
        let segment = match &agent.stored {
            Stored::Known { written, .. }
                if policy::agent_appendable(&agent.stored, at, trimmed, appends) =>
            {
                checkpoint::encode_segment(acp, unsaved, threads, agent.stored.next_seq(), written).ok()
            }
            Stored::Known { .. } | Stored::Unknown => None,
        };
        let size = segment.as_ref().map(|segment| policy::SegmentSize {
            len: segment.bytes.len() as u64,
            line: segment.line,
        });
        let form = policy::agent_checkpoint_form(&agent.stored, at, size, trimmed, appends);
        let encoded = match (form, segment) {
            (CheckpointForm::Append, Some(segment)) => Ok(ToStore::Append(segment)),
            (CheckpointForm::Append, None) | (CheckpointForm::Whole, _) => {
                checkpoint::encode(acp).map(ToStore::Whole)
            }
        };
        match encoded {
            Ok(to_store) => {
                // A member's record holds no output: its checkpoint covers
                // none, and the stream it holds lets its process's tail go
                // up to there (`agents-shared-process`, decision 11).
                agent.checkpointed = acp.stream();
                let process = agent.process;
                // Only a line longer than a checkpoint's spacing, or a
                // moment met while one arrives, is held: rare enough to say.
                let (held, over) = match acp.lines().partial() {
                    Partial::Collecting(line) => (line.len(), None),
                    Partial::TooLong { len, .. } => (0, Some(*len)),
                    Partial::Resyncing { .. } => (0, None),
                };
                let stored = std::mem::replace(&mut agent.stored, Stored::Unknown);
                let (bytes, form) = match to_store {
                    ToStore::Whole(encoded) => {
                        agent.stored = Stored::whole(encoded.bytes.len() as u64, encoded.written);
                        (encoded.bytes, h1::BlobForm::Whole)
                    }
                    ToStore::Append(segment) => {
                        let size = policy::SegmentSize {
                            len: segment.bytes.len() as u64,
                            line: segment.line,
                        };
                        agent.stored = stored.appended(size, segment.changes);
                        (segment.bytes, h1::BlobForm::Append)
                    }
                };
                // With the record's form and length, so the real-role tests
                // can sum what a line cost (`agents-checkpoint-partial-line`,
                // decision 7).
                let written = match form {
                    h1::BlobForm::Whole => "whole",
                    h1::BlobForm::Append => "appended",
                };
                let sent = bytes.len();
                if held > 0 {
                    log!("session {id}: checkpointed with {held} bytes of a line still arriving: {written} of {sent} bytes");
                }
                // An over-long line's scan is checkpointed in its place
                // (`agents-bounds-no-silent-loss`, decision 9).
                if let Some(len) = over {
                    log!(
                        "session {id}: checkpointed past {len} bytes of an over-long line still arriving: \
                         {written} of {sent} bytes"
                    );
                }
                // Queued from slices of the one buffer it was encoded into.
                self.send_holder_sliced(holder, h1::checkpoint_frames(id, &bytes, 0, form));
                if let Some(process) = process {
                    self.checkpoint_process(process);
                }
            }
            Err(too_large) => {
                log!("session {id}: {too_large}; failing its ACP handling");
                agent.unstorable = true;
                agent.unsaved = Vec::new();
                agent.unsaved_threads = Vec::new();
                self.agent_step(
                    id,
                    Input::Fault {
                        reason: too_large.to_string(),
                    },
                );
            }
        }
    }

    /// The holder's `STDERR_TAIL`: kept for the `EXITED` that follows; a
    /// session adopted as exited (it ended while no core ran) has its exit
    /// stepped now, since its tail is all that was still to come.
    pub(super) fn agent_stderr(&mut self, holder: Token, id: SessionId, bytes: Vec<u8>) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return log!("holder {holder}: a stderr tail for session {id}, which it doesn't have");
        };
        if session.holder != holder {
            return log!("holder {holder} reported session {id}, which isn't its");
        }
        let exited = match session.life {
            Life::ExitedAwaitingOwner { end, .. } => Some(end.code()),
            Life::Starting { .. }
            | Life::Restarting { .. }
            | Life::Running { .. }
            | Life::HungUp { .. }
            | Life::AgentEnded { .. } => None,
        };
        let Some(agent) = session.agent() else {
            return log!("holder {holder}: a stderr tail for terminal session {id}; ignored");
        };
        agent.stderr = Some(bytes);
        if let Some(code) = exited {
            self.agent_exited(id, code);
            // A returning owner's replay waited for the exit (decision 7).
            self.send_pending_replay(id);
        }
    }

    /// Agent session `id`'s program exited (or was lost with its holder):
    /// its exit is stepped with the stderr tail that came before, so the
    /// log has it before the session's `EXIT`. Nothing for a terminal.
    pub(super) fn agent_exited(&mut self, id: SessionId, code: Option<i32>) {
        let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) else {
            return;
        };
        let stderr = agent.stderr.take().unwrap_or_default();
        let shared = agent.shared_end.take();
        self.agent_step(
            id,
            Input::Exited {
                code,
                stderr: &stderr,
            },
        );
        // The other zones that stopped with its process (`agents-shared-process`,
        // decision 6), after the exit.
        if let Some(message) = shared {
            self.agent_step(id, Input::SharedEnd { message: &message });
        }
    }

    /// An adopted agent session's tail came after its checkpoint: the
    /// session is rebuilt ([`checkpoint::adopt_with`], under `catch_unwind`),
    /// what that did is applied, and the tail is fed as stdout.
    pub(super) fn agent_adopted(&mut self, id: SessionId, truncated: bool, tail: &[u8]) {
        let now = Instant::now();
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let cwd = session.meta.cwd.clone().unwrap_or_default();
        let Some(agent) = session.agent() else {
            return;
        };
        let Acp::Adopting { checkpoint: stored } = &agent.acp else {
            return;
        };
        let adopted = panic::catch_unwind(AssertUnwindSafe(|| {
            checkpoint::adopt_with(stored, truncated, &cwd, VERSION, platform::DIRECTORY_STYLE, now, || self.offer.supply(now))
        }));
        let (acp, stepped) = match adopted {
            Ok(adopted) => {
                if let Err(why) = &adopted.restored {
                    log!("session {id}: {}: {why}", checkpoint::NOT_RESTORED);
                }
                if !adopted.cut.is_empty() {
                    let entries: Vec<String> = adopted.cut.iter().map(EntryId::to_string).collect();
                    log!(
                        "session {id}: its checkpoint still awaited requests that a clear or a rewind had cut from its log \
                         (entries {}); restored without them, each answered cancelled",
                        entries.join(", ")
                    );
                }
                (adopted.session, Stepped::Clean(adopted.output))
            }
            // A fresh log, which isn't what the holder stores: handled as
            // a faulted step (decision 6).
            Err(payload) => {
                let reason = fault::describe(&*payload);
                log!("session {id}: adopting its conversation panicked ({reason})");
                let mut acp = AgentSession::new(cwd, VERSION.to_owned(), platform::DIRECTORY_STYLE);
                let output = match guarded_step(id, &mut acp, Input::Fault { reason }, now) {
                    Stepped::Clean(output) | Stepped::Faulted(output) => output,
                };
                (acp, Stepped::Faulted(output))
            }
        };
        if truncated {
            log!(
                "session {id}: its stdout was truncated; adopted from its checkpoint and the last {} bytes",
                tail.len()
            );
        }
        agent.checkpointed = acp.stream();
        agent.acp = Acp::Running(Box::new(acp));
        // Its run for the usage ledger, kept or minted (`agents-usage-ledger`).
        self.adopt_usage_run(id);
        // Its store is known again, and its queued prompt's texts read,
        // before the tail can send that prompt (`agents-prompt-context`).
        self.store_adopted(id);
        match stepped {
            Stepped::Clean(output) => self.agent_apply(id, output, Delivery::Events, Answers::Write),
            Stepped::Faulted(output) => self.agent_faulted(id, output, Answers::Write),
        };
        // Its rules, before its process's tail (`agents-permission-rules`,
        // decision 8): a request there is decided by them.
        self.adopt_rules(id);
        // The files its log shows as still to be looked at
        // (`agents-mcp-server`, decision 9).
        self.look_again(id, now);
        // A member's record holds no output: its process's tail is fed once
        // the holder's records are all in (`agents-shared-process`,
        // decision 14), and one stored before its agent was greeted joins
        // the process's greeting then.
        if !tail.is_empty() {
            log!("session {id}: its record had {} bytes of output; ignored", tail.len());
        }
    }

    /// Steps every agent session whose wake-up is due at `now`.
    pub(super) fn tick_agents(&mut self, now: Instant) {
        let due: Vec<SessionId> = self
            .sessions
            .iter_mut()
            .filter_map(|(&id, session)| {
                let agent = session.agent()?;
                agent.wake.is_some_and(|wake| wake <= now).then_some(id)
            })
            .collect();
        for id in due {
            self.agent_step(id, Input::Tick);
        }
    }

    /// Places a waiting `AGENT_RESTART` on `holder`: the ended session runs
    /// its new agent there under its own id, with its meta (the new command
    /// in it) in the `SPAWN_PIPES`. Its state is stored right after, so a
    /// core that adopts the agent before its `SPAWNED` continues the
    /// conversation ([`checkpoint::adopt_with`](crate::acp::checkpoint::adopt_with)).
    /// Nothing for a session that isn't a waiting restart.
    pub(super) fn send_restart(&mut self, holder: Token, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let Life::Restarting {
            restart,
            stage: stage @ RestartStage::Waiting,
        } = &mut session.life
        else {
            return log!("session {id}: isn't a restart waiting for a holder");
        };
        *stage = RestartStage::Placed { hung_up: false };
        let Restart { restart, cwd } = restart.clone();
        session.holder = holder;
        session.paused = false;
        let profile = session.meta.profile.clone();
        // Its agent runs in a process its restart joins or starts
        // (`agents-shared-process`, decision 2), under the same id.
        let start = Start::restart(&restart, &cwd, profile.as_deref());
        let running = self.admit(holder, id, &start);
        if let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) {
            agent.start = Some(LoginRestart { restart: restart.clone(), cwd: cwd.clone() });
        }
        self.write_agent_checkpoint(id, AgentCheckpoint::Stepped(None)); // whole: restarted
        if let Some(pid) = running {
            let holder = self.sessions.get(&id).map_or(holder, |session| session.holder);
            self.session_spawned(holder, id, pid);
        }
    }

    /// An ended agent session starts again from `restart` (an
    /// `AGENT_RESTART`'s): waiting for a holder, listed with its new
    /// `command` and `args`, which its holder gets in the spawn's meta.
    pub(super) fn start_again(
        &mut self,
        id: SessionId,
        command: &str,
        args: &[String],
        restart: Restart,
    ) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        session.meta.command = command_line(Some(command), args);
        session.paused = false;
        // The new agent is offered terminals as the restart says, from its
        // own environment (`agents-client-terminals` decision 1).
        let offer = restart.restart.terminals.then(|| restart.restart.env.clone());
        let suggestions = restart.restart.suggestions;
        let billing = restart.restart.billing;
        let tools = restart.restart.tools;
        // Its own files are read from where its new environment says
        // (`agents-usage-codex`, decision 7).
        let env = restart.restart.env.clone();
        session.life = Life::Restarting {
            restart,
            stage: RestartStage::Waiting,
        };
        if let Some(agent) = session.agent() {
            agent.restarted();
            agent.read_from(&env);
            agent.offer_terminals(offer.as_ref());
            agent.set_suggestions(suggestions);
            agent.set_billing(billing);
            agent.set_tools(tools);
        }
    }

    /// A restart that couldn't start (`SPAWN_FAILED`, or no holder for it):
    /// its agent ends as an exit with no code whose standard error is
    /// `message`, which keeps the session ended for another try.
    pub(super) fn restart_failed(&mut self, id: SessionId, message: &str) {
        self.agent_ended(
            id,
            None,
            Input::Exited {
                code: None,
                stderr: message.as_bytes(),
            },
        );
    }

    /// A restart still waiting for a holder is hung up (`CLOSE`, `KILL`,
    /// `STOP`, its client gone): it never starts, and the session ends, as
    /// a hung-up session's end does, whoever wanted it kept.
    pub(super) fn abandon_restart(&mut self, id: SessionId) {
        log!("session {id}: its restart ends before it was placed");
        self.agent_step(
            id,
            Input::Exited {
                code: None,
                stderr: b"",
            },
        );
        self.end_reported(id, None);
    }

    /// An agent session's agent ended as `input` says (an exit with no
    /// code, or a loss), outside of its holder's `EXITED`: stepped, then
    /// kept or ended as [`policy::end_fate`] says.
    pub(super) fn agent_ended(&mut self, id: SessionId, code: Option<i32>, input: Input<'_>) {
        self.agent_step(id, input);
        self.ended(id, code);
    }

    /// Ends an ended agent session: it is gone, and a client that has it
    /// gets its `EXIT` (after a replay it still waits for).
    pub(super) fn end_ended(&mut self, id: SessionId, code: Option<i32>) {
        log!("session {id}: its ended agent's session ends");
        self.send_waiting_replay(id);
        let Some(session) = self.sessions.remove(&id) else {
            return;
        };
        if let Some(client) = session.ownership.client() {
            self.send_client(client, ToClient::Exit(Exit { session: id, code, lost: None }));
        }
    }
}

/// The line the core logs for a step whose events fail session `id`'s
/// agent: its message, which names a fold error or an event too large to
/// send (`agents-event-bounds` decision 4), so the cause isn't only in the
/// client's view.
fn failure_line(id: SessionId, events: &[Event]) -> Option<String> {
    events.iter().rev().find_map(|event| {
        if let Event::Agent {
            state: AgentState::Failed { message },
        } = event
        {
            Some(format!("session {id}: {message}"))
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use brindle_term_core::shell_integration::PathStyle;

    /// A rewind, fork, archive or rename is answered by `OK`, a fork by
    /// `AGENT_FORKED` naming its conversation, and a refusal by the `ERROR`
    /// naming the session (`agents-air-session-management`, decisions 4–7).
    #[test]
    fn each_managed_answer_becomes_its_message() {
        let done = Managed { req: 3, result: Ok(Settled::Done) };
        assert_eq!(managed_answer(7, done), ToClient::Ok(client::Request { req: 3 }));
        let forked = Managed {
            req: 4,
            result: Ok(Settled::Forked { id: "f1".into(), cwd: "/w".into() }),
        };
        assert_eq!(
            managed_answer(7, forked),
            ToClient::AgentForked(client::AgentForked {
                req: 4,
                session: 7,
                conversation: client::AgentConversation { id: "f1".into(), cwd: "/w".into(), kept: Vec::new() },
            })
        );
        let refused = Managed { req: 5, result: Err("stop the agent's turn first".into()) };
        assert_eq!(
            managed_answer(7, refused),
            error(Some(5), Some(7), "session 7: stop the agent's turn first")
        );
    }

    /// A step whose events fail the agent, a fold error or an event too
    /// large to send among them, logs why, naming the session
    /// (`agents-event-bounds` task 4.5); one that doesn't logs nothing.
    #[test]
    fn a_failure_in_a_steps_events_reaches_the_log() {
        let message = "ACP handling failed: an added (tool) event for entry 2 is 2000000 bytes; one transcript event may be at most 1047552";
        let events = [
            Event::Turn {
                state: brindle_transcript::TurnState::failed("ACP handling failed"),
            },
            Event::Agent {
                state: AgentState::Failed {
                    message: message.into(),
                },
            },
        ];
        assert_eq!(failure_line(7, &events), Some(format!("session 7: {message}")));
        assert_eq!(failure_line(7, &events[..1]), None);
        let mut session = AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        let output = reduce::step(
            &mut session,
            Input::Fault {
                reason: "has no text to append to".into(),
            },
            Instant::now(),
        );
        assert!(
            failure_line(3, &output.events).is_some_and(|line| line.starts_with("session 3: ACP handling failed: ")
                && line.contains("has no text to append to")),
            "{:?}",
            output.events
        );
    }

    #[test]
    fn each_activity_is_listed_by_its_own_name() {
        let pairs = [
            (Activity::Idle, AgentActivity::Idle),
            (Activity::Working, AgentActivity::Working),
            (Activity::Blocked, AgentActivity::Blocked),
            (Activity::Done, AgentActivity::Done),
            (Activity::Error, AgentActivity::Error),
        ];
        for (log, listed) in pairs {
            assert_eq!(activity(log), listed);
        }
    }

    #[test]
    fn a_new_agent_is_listed_working_and_replays_its_starting_state() {
        let agent = Agent::new("/home/u".into(), Vec::new());
        assert_eq!(
            agent.info(),
            AgentInfo {
                activity: AgentActivity::Working,
                name: None,
                title: None,
                updated_at: None,
            }
        );
        let events: Vec<Event> = agent
            .replay(brindle_transcript::PAGE_BYTES)
            .unwrap()
            .iter()
            .map(|object| Event::from_value(&serde_json::from_slice(object.as_bytes()).unwrap()).unwrap())
            .collect();
        assert!(
            events.iter().any(|event| matches!(event, Event::Agent { state: AgentState::Starting { .. } })),
            "{events:?}"
        );

        let adopting = Agent::adopting();
        assert_eq!(adopting.info().activity, AgentActivity::Working);
        assert!(adopting.replay(brindle_transcript::PAGE_BYTES).unwrap().is_empty());
    }

    /// `agents-session-info` decision 7: the conversation's title is
    /// listed, whatever the agent's state.
    #[test]
    fn a_listed_agent_carries_its_conversations_title_after_it_stops() {
        let mut acp = AgentSession::new("/home/u".into(), "test".into(), PathStyle::Posix);
        let now = Instant::now();
        let lines = [
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"session_info_update","title":"Hello.txt file creation","updatedAt":"2026-11-28T19:05:19.463Z"}}}"#,
        ];
        reduce::greeted(&mut acp, serde_json::json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1"}}), now);
        for line in lines {
            reduce::step(&mut acp, Input::Stdout(format!("{line}\n").as_bytes()), now);
        }
        let mut agent = Agent::with(Acp::Running(Box::new(acp)));
        let title = Some("Hello.txt file creation".to_owned());
        assert_eq!(
            agent.info(),
            AgentInfo {
                activity: AgentActivity::Idle,
                name: Some("fake".into()),
                title: title.clone(),
                updated_at: Some("2026-11-28T19:05:19.463Z".into()),
            }
        );
        let Acp::Running(acp) = &mut agent.acp else {
            panic!("running");
        };
        reduce::step(acp, Input::Exited { code: Some(0), stderr: b"" }, now);
        let info = agent.info();
        assert_eq!((info.name, info.title), (None, title));
    }

    #[test]
    fn a_fault_fails_the_agent_with_its_reason_and_leaves_it_running() {
        let mut acp = AgentSession::new("/home/u".into(), "test".into(), PathStyle::Posix);
        let now = Instant::now();
        let Stepped::Clean(_) = guarded_step(1, &mut acp, Input::Tick, now) else {
            panic!("a step with no fault faulted");
        };
        // What `guarded_step` steps when the reducer panics: the agent
        // fails with the panic's text.
        let caught = panic::catch_unwind(|| panic!("boom")).unwrap_err();
        let reason = fault::describe(&*caught);
        let output = reduce::step(&mut acp, Input::Fault { reason }, now);
        assert!(matches!(
            acp.transcript().agent(),
            AgentState::Failed { message } if message.contains("boom")
        ));
        assert_eq!(output.release, None, "the agent runs on");

        // What a faulted step does to the core's agent (decision 6): what
        // its holder stores is forgotten, so the checkpoint after the fault
        // is whole, never a segment on a base the log no longer matches.
        let mut agent = Agent::new("/home/u".into(), Vec::new());
        agent.stored = Stored::whole(100, checkpoint::Written::default());
        agent.unsaved.push(Event::Agent { state: AgentState::starting() });
        let at = AgentCheckpoint::Stepped(Some(reduce::Moment::Stopped));
        assert!(policy::agent_appendable(&agent.stored, at, false, policy::HolderAppends::Takes));
        agent.forget_stored();
        assert!(!policy::agent_appendable(&agent.stored, at, false, policy::HolderAppends::Takes));
        assert!(agent.unsaved.is_empty());
    }
}
