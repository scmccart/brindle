//! The core's agent processes (OpenSpec change `agents-shared-process`,
//! decisions 1–14): one running ACP adapter serving the zones' agent
//! sessions that would start it the same way. What a start joins, what a
//! member's leaving does, and when a process ends are decided in
//! `policy::processes`; the connection (the greeting, routing, slots,
//! forks, the room) is `acp::share`'s. This shell gathers, calls, and
//! applies (`fcis R1`, `R9`).
//!
//! - **On the holder** (decision 3): the process is an unlisted pipe
//!   session (`SPAWN_PIPES`) under an id from the core's session space,
//!   its meta saying `share: process`; it keeps the stdout tail, the
//!   stderr ring, and the connection's checkpoint (`BACN`). Each member is
//!   a record (`SPAWN_RECORD`) on the process's holder under the zone's
//!   session id, its meta naming the process's key, holding the member's
//!   own checkpoint.
//! - **Starting and joining** ([`Core::admit`]): a start joins the process
//!   `policy::process_for` names or starts one. A member waits (`Life::
//!   Starting`, or a placed restart) until its process's `SPAWNED`, which
//!   greets the agent once (`initialize` under slot 0, its connection
//!   checkpointed first) and answers each waiting member's request; the
//!   greeting's answer steps every waiting member `Input::Joined`, and a
//!   later joiner is stepped so at once.
//! - **Routing** ([`Core::process_output`]): the process's stdout goes
//!   through `Connection::route`, each whole line to the member that owns
//!   it (`share::target`), with every member's `stream` moved past it; a
//!   line every member counts reaches them all, and only the first one's
//!   answer is written, so the agent gets one. A line naming an ACP
//!   session no member holds is kept by the connection (`Connection::
//!   hold`, bounded in bytes) while a member waits for its `session/new`
//!   answer, and given to the member that then holds it (Copilot sends a
//!   session's `available_commands_update` before the answer). Members write through the connection, which counts what was
//!   written and what the agent showed it read; each step is given the
//!   room, and waiting members are stepped `Tick` when it grows.
//! - **Leaving** ([`Core::leave_process`]): a member's hang-up leaves its
//!   process as `policy::leave` says: `session/close` under slot 0 when
//!   others stay, the process warm for [`policy::processes::WARM`] (or
//!   `BRINDLE_TEST_AGENT_WARM_MS`) after the last member, or hung up. A
//!   member that leaves a process that stays has its record hung up, whose
//!   `EXITED` ends the session; the last member of a process that ends
//!   waits for the process's own exit, which it is told with the code and
//!   stderr, as an agent's own exit is.
//! - **Ending** ([`Core::process_exited`]): every member is stepped the
//!   process's exit with its code and stderr, its record forgotten, and
//!   kept or ended by `end_fate`.
//! - **Checkpoints** (decision 11): a member's checkpoint records its
//!   `stream`; the connection's is written with `base`, the lowest stream
//!   any member's stored checkpoint holds, and covers the tail up to it.
//!   It is a segment appended to what the holder stores where
//!   `policy::processes::connection_checkpoint_form` allows (OpenSpec
//!   change `agents-checkpoint-partial-line`), so a long line's bytes are
//!   sent once, and whole when nothing stored is known (a new or adopted
//!   process, a holder `ERROR` naming it), at a step-down, and when the
//!   segments would outgrow the base and the line still arriving. A
//!   member lagging past `CHECKPOINT_AFTER` is checkpointed so the tail
//!   can go, and a line in progress growing the tail past it puts the line
//!   in the connection's checkpoint (decision 14, amended overnight).
//! - **Adopting** (decision 14): a core rebuilds each process entry's
//!   connection and the records naming its key, feeds the tail by each
//!   member's stream, and retires the process; a process with no records
//!   is hung up, a record with no process is lost, and an agent pipe
//!   session with no `share` (a dev build's) is hung up with a log line.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::num::NonZeroU32;
use std::panic::{self, AssertUnwindSafe};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client;
use brindle_remote_protocol::holder::{self as h1, HeldSession, SessionMeta, Share, ToHolder};

use super::policy::processes::{
    self as plan, Leave, Leaving, Placement, ProcessId, ProcessKey, ProcessLife, ProcessView,
};
use super::policy::{self, AgentCheckpoint, CheckpointForm, Mark};
use super::sessions::{CHECKPOINT_AFTER, command_line, session_key, unix_now};
use super::usage::epoch_seconds;
use super::{Core, log};
use crate::acp::quota::{Ask, QuotaMark};
use crate::acp::checkpoint::connection as bacn;
use crate::acp::lines::Partial;
use crate::acp::reduce::{AgentSession, Input, Moment};
use crate::acp::share::{self, Connection, Delivery, Greeting, RouteKey, Routed, Sharing, Target};
use crate::server::event_loop::{EventLoop, Token};
use crate::server::fault;

/// The version an agent's `initialize` names as the client's: the core's.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a routing fault tells each member (decision 13).
const ROUTING_FAILED: &str = "the terminal server's handling of the shared agent process failed";

/// What each member of an adopted process whose connection checkpoint
/// doesn't read is told: the process is hung up.
const CONNECTION_UNREADABLE: &str = "its agent process's checkpoint couldn't be read, so the process was stopped";

/// Panics while routing stdout holding `BRINDLE_TEST_SHARE_PANIC`'s marker
/// (debug builds only): a test's routing fault (decision 13).
fn inject_share_fault(bytes: &[u8]) {
    static MARKER: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    if let Some(marker) = fault::marker(fault::SHARE_PANIC, &MARKER)
        && fault::holds(bytes, marker)
    {
        panic!("{} matched", fault::SHARE_PANIC);
    }
}

/// How long a shared process stays after its last member: [`plan::WARM`],
/// or `BRINDLE_TEST_AGENT_WARM_MS`'s milliseconds in a debug build.
pub(super) fn warm() -> Duration {
    static MARKER: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    fault::marker(fault::AGENT_WARM_MS, &MARKER)
        .and_then(|bytes| std::str::from_utf8(bytes).ok()?.trim().parse().ok())
        .map_or(plan::WARM, Duration::from_millis)
}

/// What a start asks of its agent process: its key, whether it shares,
/// the forked conversation it continues, and how a new process is spawned.
pub(super) struct Start<'a> {
    pub(super) key: ProcessKey,
    pub(super) sharing: Sharing,
    pub(super) fork: Option<&'a str>,
    pub(super) command: &'a str,
    pub(super) args: &'a [String],
    pub(super) cwd: &'a str,
    pub(super) env: &'a BTreeMap<String, String>,
    pub(super) profile: Option<&'a str>,
    pub(super) terminals: bool,
}

impl<'a> Start<'a> {
    /// A `SPAWN_AGENT`'s, its agent working in `cwd`.
    pub(super) fn spawn(spawn: &'a client::SpawnAgent, cwd: &'a str) -> Self {
        Self {
            key: ProcessKey::new(spawn.profile.as_deref(), &spawn.command, &spawn.args, &spawn.env, spawn.terminals),
            sharing: if spawn.alone { Sharing::Alone } else { Sharing::Shared },
            fork: spawn.conversation.as_ref().map(|conversation| conversation.id.as_str()),
            command: &spawn.command,
            args: &spawn.args,
            cwd,
            env: &spawn.env,
            profile: spawn.profile.as_deref(),
            terminals: spawn.terminals,
        }
    }

    /// An `AGENT_RESTART`'s, for a session of `profile`, in `cwd`.
    pub(super) fn restart(restart: &'a client::AgentRestart, cwd: &'a str, profile: Option<&'a str>) -> Self {
        Self {
            key: ProcessKey::new(profile, &restart.command, &restart.args, &restart.env, restart.terminals),
            sharing: if restart.alone { Sharing::Alone } else { Sharing::Shared },
            fork: None,
            command: &restart.command,
            args: &restart.args,
            cwd,
            env: &restart.env,
            profile,
            terminals: restart.terminals,
        }
    }
}

/// A process entry adopted from a holder, until its tail comes.
struct Adopting {
    checkpoint: Vec<u8>,
    truncated: bool,
}

/// One agent process (decision 3).
pub(super) struct AgentProcess {
    /// The holder it runs under, and its members' records with it.
    pub(super) holder: Token,
    /// What it was started with; `None` once adopted (never stored).
    key: Option<ProcessKey>,
    /// Its meta's key, which its members' records name.
    meta_key: String,
    life: ProcessLife,
    pid: Option<NonZeroU32>,
    connection: Connection,
    /// Its members, by session id: those on its connection, and the last
    /// one of a process being hung up, waiting for its exit.
    members: BTreeSet<SessionId>,
    /// The holder's `STDERR_TAIL`, until its `EXITED`.
    stderr: Option<Vec<u8>>,
    /// Its stdout is paused at its holder (decision 11).
    paused: bool,
    /// It was offered the terminal methods.
    terminals: bool,
    /// Where the tail its holder keeps starts: the base of its stored
    /// connection checkpoint.
    base: u64,
    /// Where the output this core counts H1's `covers` from starts, as a
    /// connection offset: 0 for a process it started, and the adopted
    /// checkpoint's base, where the tail it got starts, for one it adopted.
    origin: u64,
    /// What its holder stores of that checkpoint, as far as the core knows
    /// (`agents-checkpoint-partial-line`): memory only, so a core that
    /// adopts it writes the next whole.
    stored: plan::ConnectionStored,
    adopting: Option<Adopting>,
    /// Adopted as exited while no core ran: its code, stepped once its
    /// stderr tail comes.
    exit: Option<Option<i32>>,
    /// An adopted process's tail, until its holder's records are all in.
    tail: Option<Vec<u8>>,
    /// What its records wrote while it was adopted, written once its
    /// connection is rebuilt.
    early: Vec<u8>,
    /// Routing its output panicked (decision 13): its output is dropped.
    /// Memory only: a core that adopts it routes again.
    faulted: bool,
}

impl AgentProcess {
    /// Whether its program runs and may still take input.
    fn runs(&self) -> bool {
        match self.life {
            ProcessLife::Greeting | ProcessLife::Ready | ProcessLife::Warm { .. } => true,
            ProcessLife::Starting { .. } | ProcessLife::HungUp | ProcessLife::Ended => false,
        }
    }

    /// Whether it is starting (its `SPAWNED` not come yet).
    fn starting(&self) -> bool {
        matches!(self.life, ProcessLife::Starting { .. })
    }

    /// The members on its connection in slot order: who a line reaches.
    fn routed_members(&self) -> Vec<SessionId> {
        self.connection.members().values().copied().collect()
    }
}

pub(super) use crate::acp::share::Answers;

/// How a member leaves its process: hung up (its session ends), or kept
/// for its conversation (a clear's start that failed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hang {
    Up,
    Keep,
}

impl<L: EventLoop> Core<L> {
    /// Whether `id` is one of `holder`'s agent processes.
    pub(super) fn is_process(&self, holder: Token, id: SessionId) -> bool {
        self.processes
            .get(&ProcessId::new(id))
            .is_some_and(|process| process.holder == holder)
    }

    /// The process `id` is a member of, if any.
    pub(super) fn process_of(&self, id: SessionId) -> Option<ProcessId> {
        self.sessions.get(&id).and_then(|session| session.agent_ref()).and_then(|agent| agent.process)
    }

    /// The room member `id`'s process has for its next line (decision 12).
    pub(super) fn room_of(&self, id: SessionId) -> Option<u64> {
        let process = self.process_of(id)?;
        self.processes.get(&process).map(|process| process.connection.room())
    }

    /// Whether other sessions share member `id`'s process (decision 10).
    pub(super) fn shares_process(&self, id: SessionId) -> bool {
        self.process_of(id)
            .and_then(|process| self.processes.get(&process))
            .is_some_and(|entry| entry.members.iter().any(|&member| member != id))
    }

    // --- the agents' quota (OpenSpec change `agents-quota-status`) -------
    //
    // When to ask is the connection's pure `QuotaWatch`, what a snapshot
    // does to a conversation the reducer's `Input::Quota`, and when a
    // client's `QUOTA_READ` is answered the pure `QuotaReads`; this shell
    // reads the wall clock and writes the lines they give.

    /// Whether member `id`'s process offered its quota (decision 6).
    pub(super) fn quota_offered(&self, id: SessionId) -> bool {
        self.process_of(id)
            .and_then(|process| self.processes.get(&process))
            .is_some_and(|entry| entry.connection.offers_quota())
    }

    /// Writes a `quota/status` line the connection gave, if any.
    fn write_quota(&mut self, process: ProcessId, line: Vec<u8>) {
        if !line.is_empty() {
            self.write_process(process, line);
        }
    }

    /// Process `process`'s greeting was answered: it is asked for its
    /// quota when it offered it.
    fn quota_greeted(&mut self, process: ProcessId) {
        let now = epoch_seconds();
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        let line = entry.connection.ask_quota(Ask::Greeted, now);
        self.write_quota(process, line);
    }

    /// A line routed to process `process`'s connection: a quota snapshot
    /// read from it goes to every member, as `Input::Quota`, when it
    /// changed, and so does a login, as `Input::Login` (OpenSpec change
    /// `agents-billing-plan`, decision 1); an ask that fell due meanwhile
    /// is written.
    fn connection_line(&mut self, process: ProcessId, line: &Routed) {
        let now = epoch_seconds();
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        let read = entry.connection.read_connection_line(line, now);
        let members: Vec<SessionId> = entry.members.iter().copied().collect();
        self.write_quota(process, read.write);
        if let Some(login) = read.login {
            for &member in &members {
                self.agent_step(member, Input::Login(&login));
            }
        }
        if let Some(snapshot) = read.quota {
            for member in members {
                self.agent_step(member, Input::Quota(&snapshot));
            }
        }
        self.settle_quota_reads(Instant::now());
    }

    /// Member `id`, just joined, takes its process's quota, if it has one
    /// (spec "A second session joins").
    fn quota_joined(&mut self, id: SessionId) {
        let snapshot = self
            .process_of(id)
            .and_then(|process| self.processes.get(&process))
            .and_then(|entry| entry.connection.quota().cloned());
        if let Some(snapshot) = snapshot {
            self.agent_step(id, Input::Quota(&snapshot));
        }
    }

    /// Member `id`, just joined, takes the login its process reported, if
    /// it has: Claude's comes right behind the greeting's answer, before
    /// any member joined (`agents-billing-plan`, decision 1).
    fn login_joined(&mut self, id: SessionId) {
        let login = self
            .process_of(id)
            .and_then(|process| self.processes.get(&process))
            .and_then(|entry| entry.connection.login().cloned());
        if let Some(login) = login {
            self.agent_step(id, Input::Login(&login));
        }
    }

    /// Member `id`'s process's quota mark now ([`QuotaMark`]), the default
    /// for a session with no process.
    pub(super) fn quota_mark(&self, id: SessionId) -> QuotaMark {
        self.process_of(id)
            .and_then(|process| self.processes.get(&process))
            .map(|entry| entry.connection.quota_mark())
            .unwrap_or_default()
    }

    /// Member `id`'s step ended a turn that began when its process's watch
    /// was at `began`: its process may be asked.
    pub(super) fn quota_turn_ended(&mut self, id: SessionId, began: QuotaMark) {
        let Some(process) = self.process_of(id) else {
            return;
        };
        let now = epoch_seconds();
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        if !entry.runs() {
            return;
        }
        let line = entry.connection.ask_quota(Ask::TurnEnded { began }, now);
        self.write_quota(process, line);
    }

    /// Each turn of the loop: every process's watch at the wall clock's
    /// second (a put-off ask goes, a request out too long is let go), then
    /// the `QUOTA_READ`s that are done answered.
    pub(super) fn tick_quota(&mut self, now: Instant) {
        let epoch = epoch_seconds();
        let due: Vec<ProcessId> = self
            .processes
            .iter()
            .filter(|(_, entry)| entry.connection.quota_due().is_some_and(|due| due <= epoch))
            .map(|(&process, _)| process)
            .collect();
        for process in due {
            let line = match self.processes.get_mut(&process) {
                Some(entry) if entry.runs() => entry.connection.tick_quota(epoch),
                Some(_) | None => Vec::new(),
            };
            self.write_quota(process, line);
        }
        self.settle_quota_reads(now);
    }

    /// `QUOTA_READ` `read` of `client` (decision 7): every running process
    /// that offers quota is asked, or the one of the session it names
    /// (`quota_reads::to_ask`; its watch's floor holds one asked or heard
    /// from in the last minute back), the Antigravity reads it names start
    /// or are joined (OpenSpec change `agents-usage-antigravity`, decision
    /// 4), and the read waits for those with a request out and those
    /// reads, at most `QUOTA_WAIT`.
    pub(super) fn client_quota_read(&mut self, client: Token, read: client::QuotaRead) {
        let req = read.req;
        let reading = self.start_cli_reads(&read);
        let epoch = epoch_seconds();
        let offering: Vec<ProcessId> = self
            .processes
            .iter()
            .filter(|(_, entry)| entry.runs() && !entry.faulted && entry.connection.offers_quota())
            .map(|(&process, _)| process)
            .collect();
        let named = read.session.map(|id| self.process_of(id));
        let mut asked = BTreeSet::new();
        for process in policy::quota_reads::to_ask(offering, named) {
            let Some(entry) = self.processes.get_mut(&process) else {
                continue;
            };
            let line = entry.connection.ask_quota(Ask::ClientAsked, epoch);
            let out = entry.connection.quota_in_flight();
            self.write_quota(process, line);
            if out {
                asked.insert(process);
            }
        }
        for req in self.quota_reads.read(client, req, asked, reading, Instant::now()) {
            let answer = self.quota_answer(req);
            self.send_client(client, answer);
        }
    }

    /// The `QUOTA_READ`s whose processes answered, ended, or let their
    /// request go, or that waited `QUOTA_WAIT`, answered with the ledger's
    /// limits.
    pub(super) fn settle_quota_reads(&mut self, now: Instant) {
        if !self.quota_reads.any() {
            return;
        }
        let processes = &self.processes;
        let readers = &self.readers;
        let done = self.quota_reads.settle(
            now,
            |process| processes.get(&process).is_some_and(|entry| entry.runs() && entry.connection.quota_in_flight()),
            |key| readers.running(key),
        );
        for (client, reqs) in done {
            for req in reqs {
                let answer = self.quota_answer(req);
                self.send_client(client, answer);
            }
        }
    }

    /// What `process_for` reads of each process, oldest first: adopted
    /// ones included, with no key (question 9).
    fn process_views(&self) -> Vec<ProcessView<'_>> {
        self.processes
            .iter()
            .map(|(&id, process)| {
                let draining = self
                    .holders
                    .get(&process.holder)
                    .is_none_or(|holder| holder.adoption() == policy::Adoption::Drain);
                ProcessView {
                    id,
                    key: process.key.as_ref(),
                    sharing: process.connection.sharing(),
                    life: &process.life,
                    retired: process.connection.retired(),
                    draining,
                    forks: process.connection.forks().map(|fork| fork.conversation.as_str()).collect(),
                }
            })
            .collect()
    }

    /// Member session `id`, just placed on `holder` (`Life::Starting`, or
    /// a placed restart), joins the process its `start` names or starts
    /// one there (decision 2): its record is spawned on the process's
    /// holder, and its slot taken. Gives the process's pid when it runs
    /// already, for the caller to report the member started once what it
    /// stores first is in the holder's connection.
    pub(super) fn admit(&mut self, holder: Token, id: SessionId, start: &Start<'_>) -> Option<u32> {
        let mut process = match plan::process_for(&start.key, start.sharing, start.fork, self.process_views()) {
            Placement::Join(process) => process,
            Placement::Start => self.start_process(holder, id, start),
        };
        let mut joined = self.take_slot(process, id, start.fork);
        if joined.is_none() {
            // It gave out every slot, and its connection retired itself:
            // the member starts a process of its own (`railway R1`).
            log!("session {id}: agent process {} gave out every slot; starting another", process.session());
            process = self.start_process(holder, id, start);
            joined = self.take_slot(process, id, start.fork);
        }
        let Some(joined) = joined else {
            // A new process's connection always has a slot to give.
            log!("session {id}: agent process {} gave it no slot", process.session());
            return None;
        };
        let entry = self.processes.get(&process)?;
        let (holder, meta_key, offset) = (entry.holder, entry.meta_key.clone(), entry.connection.offset());
        let running = entry.pid.filter(|_| entry.runs()).map(NonZeroU32::get);
        let session = self.sessions.get_mut(&id)?;
        session.holder = holder;
        session.meta.share = Some(Share::Member { process: meta_key });
        let meta = self.meta_to_store(id, holder)?;
        let session = self.sessions.get_mut(&id)?;
        if let Some(agent) = session.agent() {
            agent.process = Some(process);
            // Lines before it joined are never its own.
            agent.checkpointed = offset;
            if let Some(acp) = agent.running() {
                acp.advance_stream(offset);
                acp.join(joined);
            }
        }
        log!(
            "session {id}: member of agent process {} ({:?})",
            process.session(),
            start.key
        );
        self.send_holder(holder, ToHolder::SpawnRecord(h1::SpawnRecord { session: id, meta }));
        self.checkpoint_process(process);
        running
    }

    /// Member `id` takes a slot of process `process`, which then counts
    /// it among its members (a warm process is ready again), and the
    /// record of the fork it continues goes. None when the process has
    /// none left to give or is gone; it is then left as it was.
    fn take_slot(&mut self, process: ProcessId, id: SessionId, fork: Option<&str>) -> Option<share::Slot> {
        let entry = self.processes.get_mut(&process)?;
        let slot = entry.connection.join(id).ok()?;
        if let Some(fork) = fork {
            entry.connection.take_fork(fork);
        }
        entry.members.insert(id);
        if matches!(entry.life, ProcessLife::Warm { .. }) {
            log!("session {id}: joins warm agent process {}", process.session());
            entry.life = ProcessLife::Ready;
        }
        Some(slot)
    }

    /// A new agent process for `start`, on `holder`, first served to
    /// member `id`: its `SPAWN_PIPES` sent.
    fn start_process(&mut self, holder: Token, id: SessionId, start: &Start<'_>) -> ProcessId {
        let process = ProcessId::new(self.allocate_id());
        let meta = SessionMeta {
            agent: None,
            command: command_line(Some(start.command), start.args),
            cwd: Some(start.cwd.to_owned()),
            key: session_key(),
            layout: None,
            owner: String::new(),
            policy: client::Policy::Detach,
            profile: start.profile.map(str::to_owned),
            rules: None,
            scrollback: 0,
            share: Some(Share::Process),
            started: unix_now(),
        };
        let spawn = h1::SpawnPipes {
            session: process.session(),
            command: start.command.to_owned(),
            args: start.args.to_vec(),
            cwd: Some(start.cwd.to_owned()),
            env: start.env.clone(),
            meta: meta.to_value(),
        };
        log!(
            "agent process {}: starting for session {id} ({:?}, {:?})",
            process.session(),
            meta.command,
            start.sharing
        );
        self.processes.insert(
            process,
            AgentProcess {
                holder,
                key: Some(start.key.clone()),
                meta_key: meta.key,
                life: ProcessLife::Starting { spawn: spawn.clone() },
                pid: None,
                connection: Connection::new(start.sharing),
                members: BTreeSet::new(),
                stderr: None,
                paused: false,
                terminals: start.terminals,
                base: 0,
                origin: 0,
                stored: plan::ConnectionStored::Unknown,
                adopting: None,
                exit: None,
                tail: None,
                early: Vec::new(),
                faulted: false,
            },
        );
        self.send_holder(holder, ToHolder::SpawnPipes(spawn));
        process
    }

    /// The holder reports agent process `id` as `pid`: it is greeted, its
    /// connection checkpointed before the `initialize` goes, and each
    /// member waiting for it starts.
    pub(super) fn process_spawned(&mut self, holder: Token, id: SessionId, pid: u32) {
        let process = ProcessId::new(id);
        let Some(reported) = NonZeroU32::new(pid) else {
            return log!("holder {holder} reported agent process {id} as pid 0; ignored");
        };
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        entry.pid = Some(reported);
        log!("agent process {id}: pid {pid}");
        let hung_up = match entry.life {
            ProcessLife::Starting { .. } => {
                entry.life = ProcessLife::Greeting;
                false
            }
            ProcessLife::HungUp => true,
            ProcessLife::Greeting | ProcessLife::Ready | ProcessLife::Warm { .. } | ProcessLife::Ended => false,
        };
        let line = if hung_up { Vec::new() } else { entry.connection.greet(VERSION, entry.terminals) };
        let members: Vec<SessionId> = entry.members.iter().copied().collect();
        self.checkpoint_process(process);
        if !line.is_empty() {
            self.write_process(process, line);
        }
        for member in members {
            self.session_spawned(holder, member, pid);
        }
    }

    /// The holder couldn't start agent process `id`: each member's start
    /// fails with `message`, as its own spawn's would.
    pub(super) fn process_spawn_failed(&mut self, holder: Token, id: SessionId, message: &str) {
        let Some(entry) = self.processes.remove(&ProcessId::new(id)) else {
            return;
        };
        log!("agent process {id}: {message}");
        for member in entry.members {
            self.forget_record(holder, member);
            self.session_spawn_failed(holder, member, message.to_owned());
        }
    }

    /// Agent process `id`'s stderr tail, kept for its exit; an adopted
    /// process that exited while no core ran ends now.
    pub(super) fn process_stderr(&mut self, id: SessionId, bytes: Vec<u8>) {
        let process = ProcessId::new(id);
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        entry.stderr = Some(bytes);
        if let Some(code) = entry.exit.filter(|_| entry.adopting.is_none()) {
            self.process_exited(id, code);
        }
    }

    /// Agent process `id` ended with `code`: every member is told, with
    /// the same code and stderr (decision 6), its record forgotten, and
    /// kept or ended as an agent's own exit would.
    pub(super) fn process_exited(&mut self, id: SessionId, code: Option<i32>) {
        let process = ProcessId::new(id);
        let Some(entry) = self.processes.remove(&process) else {
            return;
        };
        let others = entry.members.len().saturating_sub(1);
        let notice = plan::process_end(&entry.life, others);
        log!("agent process {id}: exited ({code:?}) with {} member(s)", entry.members.len());
        let stderr = entry.stderr.unwrap_or_default();
        for member in entry.members {
            self.forget_record(entry.holder, member);
            let Some(agent) = self.sessions.get_mut(&member).and_then(|session| session.agent()) else {
                continue;
            };
            agent.process = None;
            agent.stderr = Some(stderr.clone());
            agent.shared_end = notice.clone();
            self.member_ended(member, code);
        }
    }

    /// Member `id`'s process ended with `code`, its stderr on its agent.
    fn member_ended(&mut self, id: SessionId, code: Option<i32>) {
        log!("session {id}: exited ({code:?})");
        if let Some(restart) = self.login_restart_due(id) {
            return self.restart_after_login(id, code, restart);
        }
        self.agent_exited(id, code);
        self.ended(id, code);
    }

    /// Hangs up member `id`'s record, whose `EXITED` the core then ignores:
    /// the member leaves it behind (its process ended, or it moved).
    pub(super) fn forget_record(&mut self, holder: Token, id: SessionId) {
        if let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) {
            agent.forgotten.push(holder);
        }
        self.send_holder(holder, ToHolder::Hangup(h1::SessionRef { session: id }));
    }

    /// Writes `bytes` to process `process`'s stdin, counted by its
    /// connection; nothing once it is hung up.
    fn write_process(&mut self, process: ProcessId, bytes: Vec<u8>) {
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        if bytes.is_empty() || !entry.runs() {
            return;
        }
        entry.connection.wrote(&bytes);
        let holder = entry.holder;
        for message in h1::input_messages(process.session(), bytes) {
            self.send_holder(holder, message);
        }
    }

    /// What member `id`'s step wrote, for its process's stdin. A record
    /// adopted before its process is rebuilt (its adoption's answers, such
    /// as its commands' ends) writes to the process its meta names, kept
    /// until the connection is rebuilt, so its counts hold them.
    pub(super) fn member_wrote(&mut self, id: SessionId, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some(process) = self.process_of(id) {
            return self.write_process(process, bytes);
        }
        let Some(session) = self.sessions.get(&id) else {
            return;
        };
        let Some(Share::Member { process: key }) = &session.meta.share else {
            return;
        };
        let holder = session.holder;
        let adopting = self
            .processes
            .values_mut()
            .find(|entry| entry.holder == holder && entry.meta_key == *key && entry.adopting.is_some());
        if let Some(entry) = adopting {
            entry.early.extend_from_slice(&bytes);
        }
    }

    /// Member `id`, waiting for its process's greeting, is stepped with its
    /// answer once there is one.
    pub(super) fn join_greeted(&mut self, id: SessionId) {
        let Some(process) = self.process_of(id) else {
            return;
        };
        let Some(greeting) = self.processes.get(&process).map(|entry| entry.connection.greeting().clone()) else {
            return;
        };
        let waiting = self.sessions.get_mut(&id).is_some_and(|session| {
            let live = session.life.is_live();
            live && session.agent().and_then(|agent| agent.running()).is_some_and(|acp| acp.joining())
        });
        if !waiting {
            return;
        }
        match &greeting {
            Greeting::Greeted(greeted) => {
                self.agent_step(id, Input::Joined { greeted: Ok(greeted) });
                self.login_joined(id);
                self.quota_joined(id);
            }
            Greeting::Failed { message } => {
                self.agent_step(id, Input::Joined { greeted: Err(message) });
            }
            Greeting::Unsent | Greeting::Sent { .. } => {}
        }
    }

    /// Bytes of agent process `id`'s stdout, routed line by line to its
    /// members (decision 4); a routing fault is every member's (decision
    /// 13). Then members lagging past `CHECKPOINT_AFTER` are checkpointed,
    /// and those waiting for room stepped once there is more.
    pub(super) fn process_output(&mut self, id: SessionId, bytes: &[u8]) {
        let process = ProcessId::new(id);
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        // A process whose routing failed reads nothing more (decision 13).
        if entry.faulted {
            return;
        }
        let room = entry.connection.room();
        let settled = !matches!(entry.connection.greeting(), Greeting::Unsent | Greeting::Sent { .. });
        let Some(routed) = self.guarded_route(process, bytes) else {
            return;
        };
        for line in routed {
            self.deliver(process, line, settled, None);
        }
        self.after_output(process, room);
    }

    /// Process `process`'s stdout `bytes` through its connection, under
    /// `catch_unwind` (`process R3`, decision 13): a panic is the
    /// process's routing fault ([`Self::routing_failed`]), and gives none.
    /// Live output and an adopted tail both come through here, so neither
    /// can take the core down.
    fn guarded_route(&mut self, process: ProcessId, bytes: &[u8]) -> Option<Vec<Routed>> {
        let connection = &mut self.processes.get_mut(&process)?.connection;
        match panic::catch_unwind(AssertUnwindSafe(|| {
            inject_share_fault(bytes);
            connection.route(bytes)
        })) {
            Ok(routed) => Some(routed),
            Err(payload) => {
                self.routing_failed(process, &fault::describe(&*payload));
                None
            }
        }
    }

    /// Routing process `process`'s stdout panicked (decision 13): the fault
    /// is the process's, so every member is stepped [`Input::Fault`] and its
    /// output is dropped from then on; the process runs until its last
    /// member leaves, as a broken agent does.
    fn routing_failed(&mut self, process: ProcessId, why: &str) {
        log!("agent process {}: routing its output panicked: {why}", process.session());
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        entry.faulted = true;
        // Nothing joins it any more.
        entry.connection.retire();
        let members: Vec<SessionId> = entry.members.iter().copied().collect();
        for member in members {
            self.agent_step(member, Input::Fault { reason: ROUTING_FAILED.to_owned() });
        }
    }

    /// What follows a batch of lines: lagging members checkpointed, waiting
    /// members stepped when the room grew.
    fn after_output(&mut self, process: ProcessId, room: u64) {
        let Some(entry) = self.processes.get(&process) else {
            return;
        };
        let grew = entry.connection.room() > room;
        let members: Vec<SessionId> = entry.members.iter().copied().collect();
        // Counted to each member's stream, which stops at a line's end: a
        // long line in progress checkpoints no one until it ends.
        let lagging: Vec<SessionId> = members
            .iter()
            .copied()
            .filter(|member| {
                self.sessions.get(member).and_then(|session| session.agent_ref()).is_some_and(|agent| {
                    let stream = agent.acp().map_or(agent.checkpointed, AgentSession::stream);
                    plan::checkpoint_due(stream, agent.checkpointed, CHECKPOINT_AFTER)
                })
            })
            .collect();
        for member in lagging {
            self.checkpoint_agent(member, AgentCheckpoint::StepDown);
        }
        self.checkpoint_long_line(process);
        if grew {
            for member in members {
                self.agent_step(member, Input::Tick);
            }
        }
    }

    /// A line in progress has grown the tail past `CHECKPOINT_AFTER` since
    /// the connection's last checkpoint (decision 14, amended overnight):
    /// members whose stored stream is short of the line's start are
    /// checkpointed, then the connection with the line, so the tail can
    /// drop its bytes and a line longer than the tail outlives a core kill.
    fn checkpoint_long_line(&mut self, process: ProcessId) {
        let Some(entry) = self.processes.get(&process) else {
            return;
        };
        let stored = entry.members.iter().filter_map(|&member| {
            let agent = self.sessions.get(&member)?.agent_ref()?;
            Some((member, agent.checkpointed))
        });
        let connection = &entry.connection;
        let Some(behind) =
            plan::long_line_checkpoint(connection.offset(), connection.line_start(), entry.base, CHECKPOINT_AFTER, stored)
        else {
            return;
        };
        for member in behind {
            // Each writes the connection's checkpoint after its own, a
            // segment where what its holder stores allows.
            self.checkpoint_agent(member, AgentCheckpoint::Stepped(None));
        }
        if self.processes.get(&process).is_some_and(|entry| entry.base < entry.connection.offset()) {
            self.checkpoint_process(process);
        }
    }

    /// Routes one line of process `process`: to the connection (the
    /// greeting's answer, which steps every waiting member), a member,
    /// every member, or no one. `settled` says whether the greeting was
    /// answered before; `adopted` filters a tail's lines by each member's
    /// stored stream (decision 14).
    fn deliver(&mut self, process: ProcessId, line: Routed, settled: bool, adopted: Option<&BTreeMap<SessionId, u64>>) {
        let Some(entry) = self.processes.get(&process) else {
            return;
        };
        let members = entry.routed_members();
        let target = {
            let sessions = &self.sessions;
            share::target(
                &line.key,
                members.iter().filter_map(|&member| {
                    let acp = sessions.get(&member)?.agent_ref()?.acp()?;
                    Some((member, acp))
                }),
            )
        };
        // Every member has seen past it: none of the lines before it is
        // fed to it again.
        for &member in &members {
            if let Some(acp) = self.sessions.get_mut(&member).and_then(|session| session.agent()).and_then(|agent| agent.running()) {
                acp.advance_stream(line.end);
            }
        }
        let end = line.end;
        let wanted = |member: SessionId| adopted.is_none_or(|streams| streams.get(&member).is_none_or(|&from| end > from));
        match target {
            Target::Connection => {
                let now_settled = self
                    .processes
                    .get(&process)
                    .is_some_and(|entry| !matches!(entry.connection.greeting(), Greeting::Unsent | Greeting::Sent { .. }));
                if now_settled && !settled {
                    self.greeting_settled(process);
                }
                // The agent's quota, pushed or answered (`agents-quota-
                // status`, decision 4), or its login (`agents-billing-
                // plan`, decision 1).
                self.connection_line(process, &line);
            }
            Target::Nobody => {
                let creating = members.iter().any(|member| {
                    self.sessions
                        .get(member)
                        .and_then(|session| session.agent_ref())
                        .and_then(|agent| agent.acp())
                        .is_some_and(|acp| acp.creating())
                });
                if let RouteKey::Session(_) = line.key
                    && creating
                    && let Some(entry) = self.processes.get_mut(&process)
                {
                    let dropped = entry.connection.hold(line);
                    if dropped > 0 {
                        log!(
                            "agent process {}: let {dropped} line(s) for a session no member holds go",
                            process.session()
                        );
                    }
                } else if adopted.is_none_or(|streams| streams.values().all(|&from| end > from)) {
                    // One a member's stored stream is past was answered by
                    // the core before.
                    self.answer_unowned(process, &[line]);
                }
            }
            Target::Everyone => {
                for (member, answers) in share::answering(members.into_iter().filter(|&member| wanted(member))) {
                    self.feed_member(member, &line.delivery, answers);
                }
            }
            Target::Member(member) => {
                if let (RouteKey::Session(_), Some(entry)) = (&line.key, self.processes.get_mut(&process))
                    && let Some(slot) = entry.connection.members().iter().find_map(|(&slot, &id)| (id == member).then_some(slot))
                {
                    entry.connection.updated(slot);
                }
                if wanted(member) {
                    self.feed_member(member, &line.delivery, Answers::Write);
                    self.give_held(process, member);
                }
            }
        }
    }

    /// Feeds one routed line to member `id`.
    fn feed_member(&mut self, id: SessionId, delivery: &Delivery, answers: Answers) {
        match delivery {
            Delivery::Line(bytes) => {
                let mut line = Vec::with_capacity(bytes.len() + 1);
                line.extend_from_slice(bytes);
                line.push(b'\n');
                self.agent_step_answering(id, Input::Stdout(&line), answers);
            }
            Delivery::TooLong { len, head } => {
                self.agent_step_answering(id, Input::TooLong { len: *len, head: head.clone() }, answers);
            }
        }
    }

    /// The lines process `process` kept for a session member `id` now
    /// holds go to it; none are kept once no member waits for a
    /// `session/new` answer.
    fn give_held(&mut self, process: ProcessId, id: SessionId) {
        loop {
            let Some(entry) = self.processes.get_mut(&process) else {
                return;
            };
            if !entry.connection.holds_lines() {
                return;
            }
            let Some(acp) = self.sessions.get(&id).and_then(|session| session.agent_ref()).and_then(|agent| agent.acp()) else {
                return;
            };
            let Some(line) = entry.connection.take_held(|key| acp.owns(key)) else {
                let creating = entry.members.iter().any(|member| {
                    self.sessions
                        .get(member)
                        .and_then(|session| session.agent_ref())
                        .and_then(|agent| agent.acp())
                        .is_some_and(|acp| acp.creating())
                });
                if !creating {
                    let dropped = entry.connection.drop_held();
                    self.answer_unowned(process, &dropped);
                }
                return;
            };
            self.feed_member(id, &line.delivery, Answers::Write);
        }
    }

    /// `lines` of process `process` name sessions no member holds, such as
    /// the one a clear left, and are dropped: the permission requests and
    /// forms among them are answered cancelled
    /// ([`Connection::unowned_answer`]). A member is checkpointed first, so
    /// a core that reads the lines again finds them past its stream.
    fn answer_unowned(&mut self, process: ProcessId, lines: &[Routed]) {
        let Some(entry) = self.processes.get(&process) else {
            return;
        };
        let answers: Vec<Vec<u8>> = lines.iter().filter_map(|line| entry.connection.unowned_answer(line)).collect();
        if answers.is_empty() {
            return;
        }
        log!(
            "agent process {}: answered {} request(s) for a session no member holds cancelled",
            process.session(),
            answers.len()
        );
        if let Some(&member) = entry.members.first() {
            self.checkpoint_agent(member, AgentCheckpoint::Stepped(Some(Moment::Answered)));
        }
        self.write_process(process, answers.concat());
    }

    /// Process `process`'s greeting was answered: its connection is
    /// checkpointed, and every member waiting for it is stepped
    /// `Input::Joined`.
    fn greeting_settled(&mut self, process: ProcessId) {
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        if matches!(entry.life, ProcessLife::Greeting) {
            entry.life = ProcessLife::Ready;
        }
        if let Greeting::Failed { message } = entry.connection.greeting() {
            log!("agent process {}: its greeting failed: {message}", process.session());
        }
        let members: Vec<SessionId> = entry.members.iter().copied().collect();
        self.checkpoint_process(process);
        for member in members {
            self.join_greeted(member);
        }
        self.quota_greeted(process);
    }

    /// Member `id`'s fork of conversation `conversation` in `cwd` is
    /// recorded by its process (decision 8), and checkpointed.
    pub(super) fn record_fork(&mut self, id: SessionId, conversation: &str, cwd: &str) {
        let Some(process) = self.process_of(id) else {
            return;
        };
        if let Some(entry) = self.processes.get_mut(&process) {
            entry.connection.record_fork(conversation, cwd);
        }
        self.checkpoint_process(process);
    }

    /// Member `id` leaves its process (decision 6), as `policy::leave`
    /// says. Gives whether the member waits for the process's exit (it was
    /// the last member of a process now hung up); otherwise its record is
    /// hung up, whose `EXITED` ends or keeps the session. With
    /// [`Hang::Up`] the session is marked hung up.
    pub(super) fn leave_process(&mut self, id: SessionId, hang: Hang) {
        let Some(process) = self.process_of(id) else {
            return;
        };
        let now = Instant::now();
        let warm = warm();
        let ending = self.stopping.is_some() || self.stepping_down.is_some();
        let Some(entry) = self.processes.get(&process) else {
            return;
        };
        let draining = ending
            || self
                .holders
                .get(&entry.holder)
                .is_none_or(|holder| holder.adoption() == policy::Adoption::Drain);
        // A member whose own adoption hasn't finished has no reducer to
        // ask: it still leaves, closing nothing, and counts as having a
        // request unanswered, so a process it leaves last ends rather than
        // warming (question 13).
        let acp = self.sessions.get(&id).and_then(|session| session.agent_ref()).and_then(|agent| agent.acp());
        let (session, close_offered, unanswered) = match acp {
            Some(acp) => (acp.acp_session().map(str::to_owned), acp.closes(), acp.unanswered()),
            None => {
                log!("session {id}: leaves agent process {} before its own adoption finished", process.session());
                (None, false, true)
            }
        };
        let leaving = Leaving {
            others: entry.members.len().saturating_sub(1),
            session: session.as_deref(),
            close_offered,
            unanswered,
            sharing: entry.connection.sharing(),
            life: &entry.life,
            retired: entry.connection.retired() || entry.key.is_none(),
            draining,
        };
        let leave = plan::leave(leaving, now, warm);
        let holder = entry.holder;
        let slot = entry.connection.members().iter().find_map(|(&slot, &member)| (member == id).then_some(slot));
        log!("session {id}: leaves agent process {}: {leave:?}", process.session());
        let close = match &leave {
            Leave::EndProcess => {
                if let Some(entry) = self.processes.get_mut(&process) {
                    entry.life = ProcessLife::HungUp;
                }
                if let Some(session) = self.sessions.get_mut(&id)
                    && hang == Hang::Up
                {
                    session.life.mark_hung_up();
                }
                self.send_holder(holder, ToHolder::Hangup(h1::SessionRef { session: process.session() }));
                return;
            }
            Leave::Close { session } => Some(session.clone()),
            Leave::Warm { close, .. } => close.clone(),
            Leave::Forget => None,
        };
        if let Some(entry) = self.processes.get_mut(&process) {
            if let Some(slot) = slot {
                entry.connection.leave(slot);
            }
            entry.members.remove(&id);
            if let Leave::Warm { until, .. } = leave {
                entry.life = ProcessLife::Warm { until };
            }
        }
        if let Some(session) = close {
            let line = self
                .processes
                .get_mut(&process)
                .map(|entry| entry.connection.close(&session))
                .unwrap_or_default();
            self.write_process(process, line);
        }
        if let Some(session) = self.sessions.get_mut(&id) {
            if hang == Hang::Up {
                session.life.mark_hung_up();
            }
            if let Some(agent) = session.agent() {
                agent.process = None;
            }
        }
        self.send_holder(holder, ToHolder::Hangup(h1::SessionRef { session: id }));
        self.checkpoint_process(process);
        self.repause_process(process);
    }

    /// Member `id` lets its process go for a restart (a login's, or a
    /// clear's fallback, or a refused joiner's retry): it leaves, its
    /// record forgotten, and the process is retired when `retire`. A
    /// login's restart retires it by decision 9; an agent that refused a
    /// clear's second conversation serves one session, so its process takes
    /// no other zone either, and ends with its last member as before
    /// sharing. A refused joiner (decision 10) leaves the others' process
    /// as it was.
    pub(super) fn release_for_restart(&mut self, id: SessionId, retire: bool) {
        let Some(process) = self.process_of(id) else {
            return;
        };
        if retire && let Some(entry) = self.processes.get_mut(&process) {
            entry.connection.retire();
        }
        let Some(holder) = self.processes.get(&process).map(|entry| entry.holder) else {
            return;
        };
        self.leave_process(id, Hang::Keep);
        // A member that would wait for the process's exit doesn't: it moves,
        // its record forgotten. One whose record was hung up as it left has
        // that record's `EXITED` ignored.
        let waits = self.processes.get_mut(&process).is_some_and(|entry| {
            let slot = entry.connection.members().iter().find_map(|(&slot, &member)| (member == id).then_some(slot));
            if let Some(slot) = slot {
                entry.connection.leave(slot);
            }
            entry.members.remove(&id)
        });
        if waits {
            self.forget_record(holder, id);
        } else if let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) {
            agent.forgotten.push(holder);
        }
        if let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) {
            agent.process = None;
        }
    }

    /// Whether process `process`'s stream should be paused (decision 11):
    /// while any member's client is over its marks.
    pub(super) fn repause_process(&mut self, process: ProcessId) {
        let Some(entry) = self.processes.get(&process) else {
            return;
        };
        let over = entry
            .members
            .iter()
            .map(|member| self.sessions.get(member).is_some_and(|session| session.paused));
        let Some(mark) = plan::process_paused(entry.paused, over) else {
            return;
        };
        if !entry.runs() {
            return;
        }
        let holder = entry.holder;
        let target = h1::SessionRef { session: process.session() };
        let paused = match mark {
            Mark::Pause => {
                self.send_holder(holder, ToHolder::Pause(target));
                true
            }
            Mark::Resume => {
                self.send_holder(holder, ToHolder::Resume(target));
                false
            }
        };
        if let Some(entry) = self.processes.get_mut(&process) {
            entry.paused = paused;
        }
    }

    /// Writes process `process`'s connection checkpoint, with its base the
    /// lowest stream its members' stored checkpoints hold (decision 11):
    /// the tail up to it is covered. Once every member's stored stream
    /// reaches the line in progress, or an earlier checkpoint already
    /// covered part of it, the base is the connection's offset and the
    /// checkpoint holds the line (decision 14, amended overnight). It is a
    /// segment appended to what the holder stores where
    /// [`plan::connection_checkpoint_form`] allows, so a long line's bytes
    /// are sent once (`agents-checkpoint-partial-line`), and whole otherwise.
    pub(super) fn checkpoint_process(&mut self, process: ProcessId) {
        self.write_connection_checkpoint(process, false);
    }

    /// [`Core::checkpoint_process`]; `stepping_down` writes it whole.
    fn write_connection_checkpoint(&mut self, process: ProcessId, stepping_down: bool) {
        let Some(entry) = self.processes.get(&process) else {
            return;
        };
        if entry.adopting.is_some() || matches!(entry.life, ProcessLife::Ended) {
            return;
        }
        let appends = policy::holder_appends(self.holders.get(&entry.holder).and_then(|holder| holder.protocol()));
        let offset = entry.connection.offset();
        let line_start = entry.connection.line_start();
        let lowest = entry
            .members
            .iter()
            .filter_map(|member| self.sessions.get(member).and_then(|session| session.agent_ref()))
            .map(|agent| agent.checkpointed)
            .min();
        // A line whose start is lost, or past `MAX_LINE`, is no line the
        // tail could give the next core whole.
        let tail_keeps = match entry.connection.lines().partial() {
            Partial::Collecting(_) => CHECKPOINT_AFTER,
            Partial::TooLong { .. } | Partial::Resyncing { .. } => 0,
        };
        let base = plan::connection_base(offset, line_start, lowest, entry.base, tail_keeps);
        let segment = if plan::connection_appendable(&entry.stored, stepping_down, appends) {
            bacn::encode_segment(&entry.connection, base, entry.stored.held()).ok()
        } else {
            None
        };
        let size = |segment: &bacn::Segment| policy::SegmentSize {
            len: segment.bytes.len() as u64,
            line: segment.line,
        };
        let form = plan::connection_checkpoint_form(&entry.stored, stepping_down, segment.as_ref().map(size), appends);
        let (bytes, stored, form) = match (form, segment) {
            (CheckpointForm::Append, Some(segment)) => {
                let stored = entry.stored.appended(size(&segment), segment.held);
                (segment.bytes, stored, h1::BlobForm::Append)
            }
            (CheckpointForm::Append, None) | (CheckpointForm::Whole, _) => match bacn::encode(&entry.connection, base) {
                Ok(encoded) => {
                    let stored = plan::ConnectionStored::whole(encoded.bytes.len() as u64, encoded.held);
                    (encoded.bytes, stored, h1::BlobForm::Whole)
                }
                Err(too_large) => return log!("agent process {}: {too_large}", process.session()),
            },
        };
        if base > line_start {
            // Only a line longer than a checkpoint's spacing is held
            // (`plan::connection_base`): rare enough to say,
            // with the record's form and length, so the real-role tests can
            // sum what a line cost (`agents-checkpoint-partial-line`).
            let written = match form {
                h1::BlobForm::Whole => "whole",
                h1::BlobForm::Append => "appended",
            };
            match entry.connection.lines().partial() {
                Partial::Collecting(line) => log!(
                    "agent process {}: checkpointed with {} bytes of a line still arriving: {written} of {} bytes",
                    process.session(),
                    line.len(),
                    bytes.len()
                ),
                Partial::TooLong { len, .. } => log!(
                    "agent process {}: checkpointed past {len} bytes of an over-long line still arriving: \
                     {written} of {} bytes",
                    process.session(),
                    bytes.len()
                ),
                Partial::Resyncing { .. } => {}
            }
        }
        // An offset, so one the holder refuses leaves nothing behind: the
        // next it stores covers the tail up to its own (H1 3, amended).
        let covers = base - entry.origin;
        let holder = entry.holder;
        if let Some(entry) = self.processes.get_mut(&process) {
            entry.base = base;
            entry.stored = stored;
        }
        self.send_holder_sliced(holder, h1::checkpoint_frames(process.session(), &bytes, covers, form));
    }

    /// The holder sent an `ERROR` naming `session`: if it is one of its
    /// processes, what it stores of the connection checkpoint is no longer
    /// known, so the next is whole.
    pub(super) fn forget_process_stored(&mut self, holder: Token, session: SessionId) {
        if let Some(entry) = self.processes.get_mut(&ProcessId::new(session))
            && entry.holder == holder
        {
            entry.stored = plan::ConnectionStored::Unknown;
        }
    }

    /// Warm processes whose minute is over at `now`, or every warm process
    /// when the core is exiting (question 12), are hung up.
    pub(super) fn end_warm_processes(&mut self, now: Instant, exiting: bool) {
        let ended: Vec<ProcessId> = self
            .processes
            .iter()
            .filter(|(_, entry)| plan::warm_ends(&entry.life, now, exiting))
            .map(|(&id, _)| id)
            .collect();
        for process in ended {
            log!("agent process {}: its warm minute is over; hanging up", process.session());
            self.hang_up_process(process);
        }
    }

    /// Hangs up every process that still runs (`STOP`).
    pub(super) fn hang_up_processes(&mut self) {
        let running: Vec<ProcessId> = self
            .processes
            .iter()
            .filter(|(_, entry)| entry.runs() || entry.starting())
            .map(|(&id, _)| id)
            .collect();
        for process in running {
            self.hang_up_process(process);
        }
    }

    fn hang_up_process(&mut self, process: ProcessId) {
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        if matches!(entry.life, ProcessLife::HungUp | ProcessLife::Ended) {
            return;
        }
        entry.life = ProcessLife::HungUp;
        let holder = entry.holder;
        self.send_holder(holder, ToHolder::Hangup(h1::SessionRef { session: process.session() }));
    }

    /// Whether the core still holds an agent process, warm or hung up and
    /// not yet ended (`policy::exit_waits`).
    pub(super) fn processes_held(&self) -> bool {
        !self.processes.is_empty()
    }

    /// Whether any process runs with members, or is starting: the core
    /// isn't unused while one does. A warm process doesn't count
    /// (question 12).
    pub(super) fn processes_busy(&self) -> bool {
        self.processes.values().any(|entry| !entry.members.is_empty())
    }

    /// Before a step-down: warm processes are hung up, and every other
    /// process's connection checkpointed (decision 14), whole, so the next
    /// core adopts one compact base.
    pub(super) fn checkpoint_processes(&mut self) {
        self.end_warm_processes(Instant::now(), true);
        let ids: Vec<ProcessId> = self.processes.keys().copied().collect();
        for process in ids {
            self.write_connection_checkpoint(process, true);
        }
    }

    /// The holder `holder` is gone: its processes go with it (their
    /// members are lost with their records).
    pub(super) fn processes_lost(&mut self, holder: Token) {
        self.processes.retain(|_, entry| entry.holder != holder);
    }

    // --- adoption (decision 14) ---------------------------------------------

    /// A session a holder's `WELCOME` reports that is an agent process, or
    /// a dev build's agent pipe session: adopted as a process entry, or
    /// hung up. Gives whether it was one of these (and so not a session).
    pub(super) fn adopt_process(&mut self, holder: Token, held: &HeldSession) -> bool {
        let meta = SessionMeta::from_value(&held.meta).ok();
        let share = meta.as_ref().and_then(|meta| meta.share.clone());
        match (held.mode, share) {
            (h1::SpawnMode::Pipes, Some(Share::Process)) => {
                let Some(meta) = meta else {
                    return true;
                };
                let process = ProcessId::new(held.session);
                log!("agent process {}: adopted (pid {})", held.session, held.pid);
                let mut connection = Connection::new(Sharing::Shared);
                connection.retire();
                self.processes.insert(
                    process,
                    AgentProcess {
                        holder,
                        key: None,
                        meta_key: meta.key,
                        life: if held.exit.is_some() { ProcessLife::Ended } else { ProcessLife::Ready },
                        pid: NonZeroU32::new(held.pid),
                        connection,
                        members: BTreeSet::new(),
                        stderr: None,
                        paused: false,
                        terminals: false,
                        base: 0,
                        origin: 0,
                        stored: plan::ConnectionStored::Unknown,
                        adopting: Some(Adopting {
                            checkpoint: Vec::new(),
                            truncated: held.truncated,
                        }),
                        exit: held.exit.as_ref().map(|exit| exit.code),
                        tail: None,
                        early: Vec::new(),
                        faulted: false,
                    },
                );
                true
            }
            (h1::SpawnMode::Pipes, None) if held.exit.is_none() => {
                log!(
                    "session {}: an agent session of a build before shared agent processes; hung up",
                    held.session
                );
                self.send_holder(holder, ToHolder::Hangup(h1::SessionRef { session: held.session }));
                true
            }
            (h1::SpawnMode::Pipes, None) => true,
            (h1::SpawnMode::Pipes | h1::SpawnMode::Pty | h1::SpawnMode::Record, Some(Share::Member { .. }))
            | (h1::SpawnMode::Pty | h1::SpawnMode::Record, None | Some(Share::Process)) => false,
        }
    }

    /// The pids of the agent processes a `WELCOME` reports, by meta key:
    /// each record is listed with its process's.
    pub(super) fn process_pids(sessions: &[HeldSession]) -> HashMap<String, u32> {
        sessions
            .iter()
            .filter_map(|held| {
                let meta = SessionMeta::from_value(&held.meta).ok()?;
                (meta.share == Some(Share::Process)).then_some((meta.key, held.pid))
            })
            .collect()
    }

    /// An adopted process's stored connection checkpoint.
    pub(super) fn process_checkpoint(&mut self, id: SessionId, bytes: &[u8]) {
        if let Some(adopting) = self.processes.get_mut(&ProcessId::new(id)).and_then(|entry| entry.adopting.as_mut()) {
            adopting.checkpoint = bytes.to_vec();
        }
    }

    /// An adopted process's tail: kept until every record of its holder is
    /// in ([`Core::finish_adoptions`]).
    pub(super) fn process_tail(&mut self, id: SessionId, bytes: &[u8]) {
        if let Some(entry) = self.processes.get_mut(&ProcessId::new(id)) {
            entry.tail = Some(bytes.to_vec());
        }
    }

    /// `holder`'s sessions are all in: each process it holds is rebuilt
    /// with its records, and the records naming no process are lost.
    pub(super) fn finish_adoptions(&mut self, holder: Token) {
        let adopting: Vec<ProcessId> = self
            .processes
            .iter()
            .filter(|(_, entry)| entry.holder == holder && entry.adopting.is_some())
            .map(|(&id, _)| id)
            .collect();
        for process in adopting {
            self.finish_adoption(process);
        }
        // Records whose process entry is gone.
        let orphans: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, session)| session.holder == holder)
            .filter(|(_, session)| matches!(session.meta.share, Some(Share::Member { .. })))
            .filter(|(_, session)| session.agent_ref().is_some_and(|agent| agent.process.is_none() && agent.acp().is_some()))
            .filter(|(_, session)| session.life.is_live())
            .map(|(&id, _)| id)
            .collect();
        for id in orphans {
            log!("session {id}: its agent process is gone");
            self.forget_record(holder, id);
            self.session_lost(holder, id);
        }
    }

    /// Adopted process `process`'s connection checkpoint doesn't read
    /// (`railway R1`): nothing it says can be trusted, so it is neither
    /// fed its tail, written to, nor greeted. Each of its `members` is
    /// stepped [`Input::Lost`] with [`CONNECTION_UNREADABLE`], and the
    /// process is hung up (or, ended already, ends once its stderr tail is
    /// in); its exit then ends or keeps each member as a process's exit
    /// does, so a conversation that can be continued can be.
    fn process_unreadable(&mut self, process: ProcessId, members: &[SessionId]) {
        for &member in members {
            self.agent_step(member, Input::Lost { message: CONNECTION_UNREADABLE });
        }
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        if let Some(code) = entry.exit {
            if entry.stderr.is_some() {
                self.process_exited(process.session(), code);
            }
            return;
        }
        self.hang_up_process(process);
    }

    fn finish_adoption(&mut self, process: ProcessId) {
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        let Some(adopting) = entry.adopting.take() else {
            return;
        };
        let tail = entry.tail.take().unwrap_or_default();
        let holder = entry.holder;
        let meta_key = entry.meta_key.clone();
        let connection = if adopting.checkpoint.is_empty() {
            Ok(Connection::new(Sharing::Shared))
        } else {
            bacn::decode(&adopting.checkpoint)
        };
        let (mut connection, unreadable) = match connection {
            Ok(connection) => (connection, false),
            Err(why) => {
                log!("agent process {}: its connection checkpoint doesn't read ({why}); hung up", process.session());
                (Connection::new(Sharing::Shared), true)
            }
        };
        connection.retire();
        let base = connection.offset();
        entry.base = base;
        entry.origin = base;
        entry.stored = plan::ConnectionStored::Unknown;
        entry.connection = connection;
        let members: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, session)| session.holder == holder)
            .filter(|(_, session)| session.meta.share == Some(Share::Member { process: meta_key.clone() }))
            .map(|(&id, _)| id)
            .collect();
        let mut streams = BTreeMap::new();
        for &member in &members {
            let Some(agent) = self.sessions.get_mut(&member).and_then(|session| session.agent()) else {
                continue;
            };
            agent.process = Some(process);
            let Some(acp) = agent.running() else {
                continue;
            };
            let slot = acp.slot();
            streams.insert(member, acp.stream());
            agent.checkpointed = agent.checkpointed.max(base);
            let Some(entry) = self.processes.get_mut(&process) else {
                return;
            };
            entry.members.insert(member);
            match slot {
                Some(slot) => entry.connection.rejoin(slot, member),
                None => {
                    if let Ok(slot) = entry.connection.join(member)
                        && let Some(acp) = self.sessions.get_mut(&member).and_then(|session| session.agent()).and_then(|agent| agent.running())
                    {
                        acp.join(slot);
                    }
                }
            }
        }
        log!(
            "agent process {}: adopted with {} member(s), retired",
            process.session(),
            members.len()
        );
        if unreadable {
            return self.process_unreadable(process, &members);
        }
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        if entry.exit.is_none() {
            entry.life = match entry.connection.greeting() {
                Greeting::Greeted(_) => ProcessLife::Ready,
                Greeting::Unsent | Greeting::Sent { .. } | Greeting::Failed { .. } => ProcessLife::Greeting,
            };
        }
        // What its records wrote as they were adopted, now counted.
        let early = std::mem::take(&mut entry.early);
        self.write_process(process, early);
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        if adopting.truncated {
            log!(
                "agent process {}: its stdout was truncated; adopted from its checkpoint and the last {} bytes",
                process.session(),
                tail.len()
            );
            entry.connection.cut_front();
            for &member in &members {
                self.agent_step(member, Input::OutputLost);
            }
        }
        if !tail.is_empty() {
            let Some(entry) = self.processes.get_mut(&process) else {
                return;
            };
            let room = entry.connection.room();
            let settled = !matches!(entry.connection.greeting(), Greeting::Unsent | Greeting::Sent { .. });
            if let Some(routed) = self.guarded_route(process, &tail) {
                let filter = (!adopting.truncated).then_some(&streams);
                for line in routed {
                    self.deliver(process, line, settled, filter);
                }
                self.after_output(process, room);
            }
        }
        let Some(entry) = self.processes.get_mut(&process) else {
            return;
        };
        if let Some(code) = entry.exit {
            if entry.stderr.is_some() {
                self.process_exited(process.session(), code);
            }
            return;
        }
        if entry.members.is_empty() {
            log!("agent process {}: adopted with no member; hung up", process.session());
            return self.hang_up_process(process);
        }
        // Routing its tail failed: its members were told, and it reads
        // nothing more, so nothing is sent to it.
        if entry.faulted {
            return;
        }
        // A process whose greeting never went out is greeted now; members
        // already greeted are stepped nothing.
        let line = entry.connection.greet(VERSION, entry.terminals);
        let members: Vec<SessionId> = entry.members.iter().copied().collect();
        self.checkpoint_process(process);
        self.write_process(process, line);
        for member in members {
            self.join_greeted(member);
        }
    }
}
