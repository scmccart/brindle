//! One agent process's connection, shared by the zones it serves (OpenSpec
//! change `agents-shared-process`, design decision 4): what belongs to the
//! process and not to any one zone.
//!
//! - **The greeting is sent once.** [`Connection::greet`] writes
//!   `initialize` under slot 0 when the holder reports the process, and its
//!   answer is read once ([`Greeting`]): every member waiting for it, and
//!   every later joiner, is stepped `Input::Joined` with the same
//!   [`Greeted`], or into today's failed start with today's words.
//! - **Request ids carry their member.** Each member gets a [`Slot`] when it
//!   joins (from 1, never reused in the process's life, under
//!   [`MAX_SLOTS`]); its `Rpc` draws ids `slot × 2^32 + n`, and slot 0 is the
//!   connection's own. So an answer names its member by `id >> 32`, no id is
//!   rewritten, and every id stays an exact JavaScript number (capture C6:
//!   Claude, Codex, Antigravity, and Copilot echo ids past 2^32 exactly).
//! - **A line is routed by what it names** ([`Connection::route`],
//!   [`RouteKey`]): an answer by its id's slot, a session's update or
//!   request by its `sessionId`, `$/cancel_request` by the request it
//!   names, and a line that isn't a JSON-RPC message (or is past
//!   `MAX_LINE`) to every member. The shell resolves a key against its
//!   members with [`target`], each answering through
//!   [`AgentSession::owns`]. Every field is read through the session's
//!   [`Dialect`] (`ports R14`): no ACP method is named here.
//! - **Forks are remembered** ([`Connection::record_fork`]): a shared
//!   process keeps the last [`MAX_FORKS`] conversations its members forked,
//!   so a zone continuing one joins the process that made it (decision 8).
//!   An exclusive process ([`Sharing::Alone`]) keeps none.
//! - **Input is bounded** ([`Connection::room`], decision 12): the
//!   connection counts what the core wrote to the process and what the agent
//!   has shown it read (the end of any request it answered, or of a prompt
//!   whose session it has since updated), so two zones' largest prompts
//!   never pass the holder's queue together.
//!
//! The connection's checkpoint is `acp::checkpoint::connection` (`BACN`).
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::{BTreeMap, VecDeque};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::holder::PIPE_INPUT_QUEUE_LIMIT;
use brindle_remote_protocol::serde_json::Value;
use brindle_transcript::{Login, MAX_PATH, QuotaSnapshot, clean};

use super::dialect::{self, Dialect, Unsupported};
use super::envelope::{self, Id, Malformed, Message};
use super::forms::{self, Failure, Initialized, Methods, NotificationKind, QuotaRead, Request, RequestKind};
use super::quota::{Ask, QUOTA_REFRESH, QuotaMark, QuotaWatch, SendQuota};
use super::limits::MAX_SESSION_ID;
use super::lines::{Lines, Piece};
use super::reduce::{AgentSession, Answer, Unread};
use super::scan::{Head, Scan};

/// How far a slot's ids are shifted: slot `s` draws `s × 2^32 + n`.
pub const SLOT_SHIFT: u32 = 32;

/// The slots a process may hand out, slot 0 (the connection's) included:
/// under 2^21, so every id, `slot × 2^32 + n`, is under 2^53 and an exact
/// JavaScript number.
pub const MAX_SLOTS: u32 = 1 << 21;

/// The most forks a shared process remembers (decision 8): the oldest goes.
pub const MAX_FORKS: usize = 16;

/// What the room keeps back for the lines a member writes besides a prompt
/// (answers, cancels, sets), each far under it (decision 12).
pub const ROOM_MARGIN: u64 = 1024 * 1024;

/// The room of a connection with nothing unread: the holder's pipe queue
/// less [`ROOM_MARGIN`].
pub const EMPTY_ROOM: u64 = PIPE_INPUT_QUEUE_LIMIT as u64 - ROOM_MARGIN;

const _: () = assert!(
    super::limits::LARGEST_PROMPT_LINE as u64 <= EMPTY_ROOM,
    "the largest prompt line fits an empty connection's room"
);

/// A range of request ids in one process (decision 4): slot 0 is the
/// connection's own, and each member's is handed out once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slot(u32);

impl Slot {
    /// The connection's own: `initialize` and `session/close`.
    pub const CONNECTION: Slot = Slot(0);

    /// Slot `n`, when it is under [`MAX_SLOTS`].
    pub fn new(n: u32) -> Option<Slot> {
        (n < MAX_SLOTS).then_some(Slot(n))
    }

    pub fn get(self) -> u32 {
        self.0
    }

    /// The first id the slot draws: `slot × 2^32 + 1`.
    pub fn first_id(self) -> u64 {
        (u64::from(self.0) << SLOT_SHIFT) + 1
    }

    /// The last id the slot draws.
    pub fn last_id(self) -> u64 {
        (u64::from(self.0) << SLOT_SHIFT) | u64::from(u32::MAX)
    }

    /// The slot id `id` belongs to, when it is one a process hands out.
    pub fn of(id: u64) -> Option<Slot> {
        u32::try_from(id >> SLOT_SHIFT).ok().and_then(Slot::new)
    }

    /// Whether `id` is one of this slot's.
    pub fn holds(self, id: u64) -> bool {
        (self.first_id()..=self.last_id()).contains(&id)
    }
}

/// Whether a process takes more than the zone that started it (decision
/// 2): the profile's `share_process`, or the start's `alone`. One closed
/// enum, which the core's placement and the connection's fork records read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sharing {
    /// Other zones of the same key join it, and its forks are remembered.
    Shared,
    /// Nothing else joins it, and it remembers no fork (question 3).
    Alone,
}

/// What the agent's `initialize` answered, read once for the process: the
/// version it speaks, and everything a member reads from the answer
/// (decision 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Greeted {
    pub dialect: Dialect,
    pub initialized: Initialized,
    pub methods: Methods,
    /// The answer as it came, which the connection's checkpoint keeps and
    /// reads again.
    answer: Value,
}

impl Greeted {
    /// The answer `initialize` got, as the process's greeting, or today's
    /// words for why the agent couldn't start (`agents-sessions` decision
    /// 4, `agents-bounds-no-silent-loss` decision 3).
    pub(in crate::acp) fn read(answer: Answer<'_>) -> Result<Greeted, String> {
        // `initialize` asked for the newest version; the answer names the
        // one the process speaks.
        let newest = Dialect::newest().version();
        match answer {
            Answer::Unread(unread) => Err(format!(
                "the agent couldn't start: its answer to initialize {}",
                unread.cause()
            )),
            Answer::Result(result) => match dialect::spoken(&result).map(Dialect::from_version) {
                None => Err(UNREADABLE.to_owned()),
                Some(Err(Unsupported { version })) => Err(format!(
                    "the agent speaks ACP version {version}; Brindle speaks {newest}"
                )),
                Some(Ok(dialect)) => Self::decoded(dialect, result).ok_or_else(|| UNREADABLE.to_owned()),
            },
            Answer::Error(error) => Err(match Dialect::newest().failure(error) {
                Failure::VersionRefused {
                    supported: Some(versions),
                } => format!(
                    "the agent supports ACP version{} {}; Brindle speaks {newest}",
                    if versions.len() == 1 { "" } else { "s" },
                    versions
                        .iter()
                        .map(u16::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                Failure::VersionRefused { supported: None } => {
                    format!("the agent supports no ACP version Brindle speaks ({newest})")
                }
                Failure::AuthRequired | Failure::InvalidParams | Failure::QuotaExceeded { .. } | Failure::Other => {
                    format!("the agent couldn't start: {}", clean(&error.message))
                }
            }),
        }
    }

    /// A result the agent sent in `dialect`, decoded; `None` when it isn't
    /// one Brindle can read. A checkpoint's answer is read again this way.
    pub(super) fn decoded(dialect: Dialect, result: Value) -> Option<Greeted> {
        // Read by hand first, so the answer then moves into the decoder.
        // Brindle always advertises `auth.terminal`.
        let methods = dialect.auth_methods(&result, true);
        let answer = result.clone();
        let initialized = dialect.initialize_result(result).ok()?;
        Some(Greeted {
            dialect,
            initialized,
            methods,
            answer,
        })
    }

    /// The answer as it came.
    pub(super) fn answer(&self) -> &Value {
        &self.answer
    }
}

/// The words for an `initialize` answer Brindle can't read.
const UNREADABLE: &str = "the agent's answer to initialize isn't one Brindle can read";

/// Where the process's `initialize` stands (decision 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Greeting {
    /// The holder hasn't reported the process yet.
    Unsent,
    /// `initialize` went out under slot 0 as `id`, and isn't answered.
    Sent { id: u64 },
    /// It was answered with one Brindle reads.
    Greeted(Greeted),
    /// It failed, with today's words.
    Failed { message: String },
}

/// A conversation a member forked, which a zone continuing it joins this
/// process for (decision 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fork {
    pub conversation: String,
    pub cwd: String,
}

/// What a routed line is to its member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// A whole line, without its line end: the shell feeds it with `\n`.
    Line(Vec<u8>),
    /// A line past `MAX_LINE`, dropped as it came: its length and what the
    /// scan read of its top level, for the member to count or settle.
    TooLong { len: u64, head: Head },
}

/// Where a line goes (decision 4's table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteKey {
    /// An answer to the request of this slot's member; slot 0 is the
    /// connection's.
    Response(Slot),
    /// A message naming this ACP session.
    Session(String),
    /// `$/cancel_request` naming the agent's request.
    Cancel(Id),
    /// A line for the process's connection itself that is no answer: the
    /// agent's quota push (OpenSpec change `agents-quota-status`,
    /// decision 4), which names no session, and its auth status when it
    /// names none (`agents-billing-plan`, decision 1).
    Connection,
    /// Every member, which counts it as today.
    Everyone,
    /// No one: dropped, as today.
    Nobody,
}

/// One line routed: the absolute stdout offset just past it, what it is,
/// and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routed {
    pub end: u64,
    pub delivery: Delivery,
    pub key: RouteKey,
}

/// Who a [`RouteKey`] reaches among the members.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<M> {
    /// The connection's own answer: the greeting, or a close's.
    Connection,
    Member(M),
    Everyone,
    Nobody,
}

/// Who `key` reaches among `members`, each with its session (decision 4):
/// an answer the member of its slot; a session or a cancel the first member
/// that owns it; a key no member owns no one. [`Target::Everyone`] is fed
/// to the members [`answering`] gives, only the first answering.
pub fn target<'a, M: Copy>(key: &RouteKey, members: impl IntoIterator<Item = (M, &'a AgentSession)>) -> Target<M> {
    match key {
        RouteKey::Response(slot) if *slot == Slot::CONNECTION => Target::Connection,
        RouteKey::Connection => Target::Connection,
        RouteKey::Everyone => Target::Everyone,
        RouteKey::Nobody => Target::Nobody,
        RouteKey::Response(_) | RouteKey::Session(_) | RouteKey::Cancel(_) => members
            .into_iter()
            .find(|(_, session)| session.owns(key))
            .map_or(Target::Nobody, |(member, _)| Target::Member(member)),
    }
}

/// Whose answer a step's stdin is: written to the agent, or dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answers {
    Write,
    Drop,
}

/// The members a line every member counts ([`Target::Everyone`]) is fed
/// to, in the order given, each with whether its answer is written: only
/// the first's, so the agent gets one answer however many members count
/// the line (decision 4). The shell passes the members the line is for
/// (an adopted tail's skip those whose stored stream is past it).
pub fn answering<M>(members: impl IntoIterator<Item = M>) -> Vec<(M, Answers)> {
    members
        .into_iter()
        .enumerate()
        .map(|(n, member)| (member, if n == 0 { Answers::Write } else { Answers::Drop }))
        .collect()
}

/// A slot couldn't be handed out: the process gave out [`MAX_SLOTS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotsSpent;

/// One agent process's connection (decision 4).
#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    /// The process's stdout split into lines.
    lines: Lines,
    /// The absolute offset of the next stdout byte.
    offset: u64,
    greeting: Greeting,
    /// The next id under slot 0.
    next_id: u64,
    /// The members by slot.
    slots: BTreeMap<Slot, SessionId>,
    /// The next slot handed out.
    next_slot: u32,
    sharing: Sharing,
    /// The conversations members forked, oldest first.
    forks: VecDeque<Fork>,
    /// The bytes the core wrote to the process.
    written: u64,
    /// How many of them the agent has shown it read.
    confirmed: u64,
    /// The end of each request line not yet shown read, by id.
    pending: BTreeMap<u64, u64>,
    /// The end of each member's latest prompt not yet shown read.
    prompts: BTreeMap<Slot, u64>,
    /// Whether new zones start elsewhere (decision 2): a login restart
    /// moved a member away, a core adopted it, or its greeting failed.
    retired: bool,
    /// Lines naming an ACP session no member holds yet, oldest first,
    /// kept while a member waits for its `session/new` answer
    /// ([`Self::hold`]); memory only.
    held: VecDeque<Routed>,
    /// What [`Self::held`] costs ([`held_cost`]), at most [`HELD_BYTES`].
    held_bytes: u64,
    /// The agent's last quota snapshot (OpenSpec change
    /// `agents-quota-status`, decision 4): memory only, as the members'
    /// conversations keep it through a restart.
    quota: Option<QuotaSnapshot>,
    /// When the agent is asked for its quota; memory only.
    watch: QuotaWatch,
    /// The login the agent last reported (OpenSpec change
    /// `agents-billing-plan`, decision 1): memory only, as the quota is,
    /// and refilled by the status it sends at its next prompt.
    login: Option<Login>,
}

/// What a line for the connection itself came to (OpenSpec changes
/// `agents-quota-status`, decision 4, and `agents-billing-plan`, decision
/// 1): the agent's quota and its login, each when it changed, for every
/// member, and a request to write now (an ask that fell due while one was
/// out), when there is one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionRead {
    pub quota: Option<QuotaSnapshot>,
    pub login: Option<Login>,
    pub write: Vec<u8>,
}

/// Whether a greeting offered the agent's quota.
fn greeting_offers_quota(greeting: &Greeting) -> bool {
    match greeting {
        Greeting::Greeted(greeted) => greeted.initialized.quota,
        Greeting::Unsent | Greeting::Sent { .. } | Greeting::Failed { .. } => false,
    }
}

/// The most a connection keeps of lines for sessions no member holds yet
/// ([`Connection::hold`], decision 4), by [`held_cost`]. Such lines are a
/// session's first updates sent before its `session/new` answer (Copilot
/// sends `available_commands_update` first, a few KiB), so 1 MiB holds
/// hundreds of them while bounding what a process can make the core keep
/// to the size of the holder's tail (`process R9`).
pub const HELD_BYTES: u64 = 1024 * 1024;

/// What one held line costs against [`HELD_BYTES`]: its bytes, and a fixed
/// 256 for the line itself, so many small lines are bounded too.
pub fn held_cost(line: &Routed) -> u64 {
    let bytes = match &line.delivery {
        Delivery::Line(bytes) => bytes.len() as u64,
        Delivery::TooLong { .. } => 0,
    };
    bytes + 256
}

impl Connection {
    /// A new process's connection, before the holder reports it.
    pub fn new(sharing: Sharing) -> Self {
        Self {
            lines: Lines::new(),
            offset: 0,
            greeting: Greeting::Unsent,
            next_id: Slot::CONNECTION.first_id(),
            slots: BTreeMap::new(),
            next_slot: 1,
            sharing,
            forks: VecDeque::new(),
            written: 0,
            confirmed: 0,
            pending: BTreeMap::new(),
            prompts: BTreeMap::new(),
            retired: false,
            held: VecDeque::new(),
            held_bytes: 0,
            quota: None,
            watch: QuotaWatch::new(false),
            login: None,
        }
    }

    /// As a checkpoint left it (`acp::checkpoint::connection`), at stdout
    /// offset `base`, a line's end, with the members its records name.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn from_parts(
        sharing: Sharing,
        greeting: Greeting,
        next_id: u64,
        next_slot: u32,
        forks: VecDeque<Fork>,
        written: u64,
        confirmed: u64,
        retired: bool,
        base: u64,
    ) -> Self {
        Self {
            offset: base,
            // An adopted connection starts with an empty watch, and asks at
            // the next turn's end (`agents-quota-status`, decision 8).
            watch: QuotaWatch::new(greeting_offers_quota(&greeting)),
            greeting,
            next_id,
            next_slot,
            forks,
            written,
            confirmed,
            retired,
            ..Self::new(sharing)
        }
    }

    pub fn greeting(&self) -> &Greeting {
        &self.greeting
    }

    pub fn sharing(&self) -> Sharing {
        self.sharing
    }

    /// The absolute offset of the next stdout byte.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// The process's stdout split into lines: the line in progress.
    pub fn lines(&self) -> &Lines {
        &self.lines
    }

    /// Where the line in progress started: [`Self::offset`] when none is.
    pub fn line_start(&self) -> u64 {
        self.offset.saturating_sub(self.lines.held())
    }

    /// The line in progress as a connection checkpoint stored it, its
    /// bytes ending at [`Self::offset`].
    pub(super) fn restore_lines(&mut self, lines: Lines) {
        self.lines = lines;
    }

    pub fn written(&self) -> u64 {
        self.written
    }

    pub fn confirmed(&self) -> u64 {
        self.confirmed
    }

    pub fn retired(&self) -> bool {
        self.retired
    }

    /// New zones start elsewhere from now on (decision 2).
    pub fn retire(&mut self) {
        self.retired = true;
    }

    pub(super) fn next_id(&self) -> u64 {
        self.next_id
    }

    pub(super) fn next_slot(&self) -> u32 {
        self.next_slot
    }

    /// The forks remembered, oldest first.
    pub fn forks(&self) -> impl Iterator<Item = &Fork> {
        self.forks.iter()
    }

    /// The members by slot.
    pub fn members(&self) -> &BTreeMap<Slot, SessionId> {
        &self.slots
    }

    /// The version the process speaks: its greeting's, else the newest.
    pub fn dialect(&self) -> Dialect {
        match &self.greeting {
            Greeting::Greeted(greeted) => greeted.dialect,
            Greeting::Unsent | Greeting::Sent { .. } | Greeting::Failed { .. } => Dialect::newest(),
        }
    }

    /// The holder reported the process: `initialize` under slot 0, offering
    /// the terminal methods when `terminals` is set, as Brindle at
    /// `version`. Written once; a second call writes nothing.
    pub fn greet(&mut self, version: &str, terminals: bool) -> Vec<u8> {
        if self.greeting != Greeting::Unsent {
            return Vec::new();
        }
        let id = self.take_id();
        self.greeting = Greeting::Sent { id };
        let line = Dialect::newest().encode(Request::Initialize {
            id,
            version,
            terminals,
        });
        self.wrote(&line);
        line
    }

    /// `session/close` of ACP session `session` under slot 0, for a member
    /// that left while others remain (decision 6); its answer is ignored.
    pub fn close(&mut self, session: &str) -> Vec<u8> {
        let id = self.take_id();
        let line = self.dialect().encode(Request::CloseSession { id, session });
        self.wrote(&line);
        line
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        if Slot::CONNECTION.holds(id.saturating_add(1)) {
            self.next_id += 1;
        }
        id
    }

    /// Member `session` joins: its slot, from 1 and never handed out
    /// again, or none once the process gave out [`MAX_SLOTS`]. A connection
    /// with no slot left retires (decision 2), so no start picks it again
    /// by key; the joiner starts a process of its own.
    pub fn join(&mut self, session: SessionId) -> Result<Slot, SlotsSpent> {
        let Some(slot) = Slot::new(self.next_slot) else {
            self.retired = true;
            return Err(SlotsSpent);
        };
        self.next_slot += 1;
        self.slots.insert(slot, session);
        Ok(slot)
    }

    /// Member `session`, adopted by a core, takes back the slot its record
    /// names (decision 14).
    pub fn rejoin(&mut self, slot: Slot, session: SessionId) {
        self.slots.insert(slot, session);
        self.next_slot = self.next_slot.max(slot.get().saturating_add(1));
    }

    /// The member of `slot` left: its requests' answers no longer show
    /// anything read.
    pub fn leave(&mut self, slot: Slot) {
        self.slots.remove(&slot);
        self.prompts.remove(&slot);
        self.pending.retain(|id, _| !slot.holds(*id));
    }

    /// A member forked conversation `conversation` in `cwd` (decision 8):
    /// a shared process remembers it, the oldest going past [`MAX_FORKS`];
    /// an exclusive one doesn't, nor does it remember an id or directory it
    /// couldn't send back.
    pub fn record_fork(&mut self, conversation: &str, cwd: &str) {
        match self.sharing {
            Sharing::Alone => return,
            Sharing::Shared => {}
        }
        let usable = |text: &str, bound: usize| !text.is_empty() && text.len() <= bound && !text.chars().any(char::is_control);
        if !usable(conversation, MAX_SESSION_ID) || !usable(cwd, MAX_PATH) {
            return;
        }
        self.forks.retain(|fork| fork.conversation != conversation);
        if self.forks.len() == MAX_FORKS {
            self.forks.pop_front();
        }
        self.forks.push_back(Fork {
            conversation: conversation.to_owned(),
            cwd: cwd.to_owned(),
        });
    }

    /// Whether the process made conversation `conversation`'s fork (the
    /// core reads [`Self::forks`] through `policy::processes::process_for`).
    #[cfg(test)]
    pub fn forked(&self, conversation: &str) -> bool {
        self.forks.iter().any(|fork| fork.conversation == conversation)
    }

    /// A member joined to continue conversation `conversation`: its record
    /// goes, saying whether there was one.
    pub fn take_fork(&mut self, conversation: &str) -> bool {
        let before = self.forks.len();
        self.forks.retain(|fork| fork.conversation != conversation);
        self.forks.len() != before
    }

    /// The core wrote `bytes` to the process: whole lines, as the members
    /// and the connection write them. Each request line's end is kept
    /// until the agent shows it read.
    pub fn wrote(&mut self, bytes: &[u8]) {
        for line in bytes.split_inclusive(|byte| *byte == b'\n') {
            self.written = self.written.saturating_add(line.len() as u64);
            if let Head::Request { id, method } = Scan::of(line).finish()
                && let Some(id) = id.as_u64()
            {
                self.pending.insert(id, self.written);
                if self.dialect().is_prompt(&method)
                    && let Some(slot) = Slot::of(id)
                {
                    self.prompts.insert(slot, self.written);
                }
            }
        }
    }

    /// The agent updated a session of `slot`'s member: its latest prompt
    /// was read (decision 12).
    pub fn updated(&mut self, slot: Slot) {
        if let Some(end) = self.prompts.remove(&slot) {
            self.confirm(end);
        }
    }

    /// Everything up to `end` was read.
    fn confirm(&mut self, end: u64) {
        self.confirmed = self.confirmed.max(end).min(self.written);
        let confirmed = self.confirmed;
        self.pending.retain(|_, end| *end > confirmed);
        self.prompts.retain(|_, end| *end > confirmed);
    }

    /// The bytes a member may write now: the holder's queue, less what the
    /// agent hasn't shown it read and [`ROOM_MARGIN`]; never negative.
    pub fn room(&self) -> u64 {
        (PIPE_INPUT_QUEUE_LIMIT as u64)
            .saturating_sub(self.written.saturating_sub(self.confirmed))
            .saturating_sub(ROOM_MARGIN)
    }

    /// The tail the holder kept was cut before the next byte: the line in
    /// progress is lost, up to the next line end.
    pub fn cut_front(&mut self) {
        self.lines.cut_front();
    }

    /// Keeps `line`, which names an ACP session no member holds yet, for
    /// the member whose `session/new` answer will name it (decision 4). A
    /// line naming no session isn't kept. The oldest lines go while what
    /// is kept would cost more than [`HELD_BYTES`]; a line costing more
    /// on its own isn't kept. Gives how many lines were let go, `line`
    /// among them when it wasn't kept.
    pub fn hold(&mut self, line: Routed) -> usize {
        let RouteKey::Session(_) = line.key else {
            return 1;
        };
        let cost = held_cost(&line);
        if cost > HELD_BYTES {
            return 1;
        }
        let mut dropped = 0;
        while self.held_bytes + cost > HELD_BYTES {
            let Some(oldest) = self.held.pop_front() else {
                break;
            };
            self.held_bytes -= held_cost(&oldest);
            dropped += 1;
        }
        self.held_bytes += cost;
        self.held.push_back(line);
        dropped
    }

    /// The oldest kept line whose key `owns` says a member now holds,
    /// taken from what is kept.
    pub fn take_held(&mut self, owns: impl Fn(&RouteKey) -> bool) -> Option<Routed> {
        let at = self.held.iter().position(|line| owns(&line.key))?;
        let line = self.held.remove(at)?;
        self.held_bytes -= held_cost(&line);
        Some(line)
    }

    /// Whether any line is kept.
    pub fn holds_lines(&self) -> bool {
        !self.held.is_empty()
    }

    /// No member waits for a `session/new` answer any more: what is kept
    /// goes. Gives the lines let go, for [`Self::unowned_answer`].
    pub fn drop_held(&mut self) -> Vec<Routed> {
        self.held_bytes = 0;
        std::mem::take(&mut self.held).into()
    }

    /// The answer to `line`, which names a session no member holds (one a
    /// clear just left), when it asks a person for a permission or for a
    /// form's values: cancelled, since no log can show it and the agent
    /// would wait for good. `None` for any other line.
    pub fn unowned_answer(&self, line: &Routed) -> Option<Vec<u8>> {
        let Delivery::Line(bytes) = &line.delivery else {
            return None;
        };
        let Ok(Message::Request { id, method, .. }) = envelope::decode(bytes) else {
            return None;
        };
        let dialect = self.dialect();
        let answer = match dialect.request_kind(&method) {
            RequestKind::Permission => Request::PermissionAnswer { id: &id, option: None },
            RequestKind::Elicitation => Request::ElicitationAnswer { id: &id, answer: forms::Answer::Cancel },
            RequestKind::Terminal(_) | RequestKind::Unoffered => return None,
        };
        Some(dialect.encode(answer))
    }

    /// The process's stdout `bytes`, as lines routed by decision 4's table.
    /// The connection's own answers are read here: the greeting's answer
    /// settles [`Greeting`], and any answer to a request whose line the
    /// connection holds shows it read.
    pub fn route(&mut self, bytes: &[u8]) -> Vec<Routed> {
        let mut routed = Vec::new();
        for chunk in bytes.split_inclusive(|byte| *byte == b'\n') {
            self.offset = self.offset.saturating_add(chunk.len() as u64);
            for piece in self.lines.feed(chunk) {
                let (delivery, key) = match piece {
                    Piece::Line(line) => {
                        let key = self.line_key(&line);
                        (Delivery::Line(line), key)
                    }
                    Piece::TooLong { len, head } => {
                        let key = self.too_long_key(&head, len);
                        (Delivery::TooLong { len, head }, key)
                    }
                    // A cut tail's lost bytes: the members' own streams say
                    // what each lost.
                    Piece::Lost { .. } => continue,
                };
                routed.push(Routed {
                    end: self.offset,
                    delivery,
                    key,
                });
            }
        }
        routed
    }

    /// Where a whole line goes.
    fn line_key(&mut self, line: &[u8]) -> RouteKey {
        let dialect = self.dialect();
        match envelope::decode(line) {
            Ok(Message::Response { id, result }) => self.answer_key(&id, Answer::Result(result)),
            Ok(Message::Error { id: Some(id), error }) => self.answer_key(&id, Answer::Error(&error)),
            // The reducer ignores an error with no id.
            Ok(Message::Error { id: None, .. }) => RouteKey::Nobody,
            Ok(Message::Request { method, params, .. }) => match dialect.request_kind(&method) {
                RequestKind::Permission | RequestKind::Terminal(_) | RequestKind::Elicitation | RequestKind::Unoffered => {
                    dialect.session_of(&params).map_or(RouteKey::Everyone, RouteKey::Session)
                }
            },
            Ok(Message::Notification { method, params }) => match dialect.notification_kind(&method) {
                NotificationKind::SessionUpdate => {
                    dialect.session_of(&params).map_or(RouteKey::Everyone, RouteKey::Session)
                }
                NotificationKind::CancelRequest => {
                    dialect.cancel_request(&params).map_or(RouteKey::Everyone, RouteKey::Cancel)
                }
                // The agent's quota is the process's (`agents-quota-status`,
                // decision 4): its connection reads it.
                NotificationKind::Quota => RouteKey::Connection,
                // So is its login (`agents-billing-plan`, decision 1), but
                // for one that names a session, which is that session's.
                NotificationKind::AuthStatus => dialect.session_of(&params).map_or(RouteKey::Connection, RouteKey::Session),
                // Other connection-wide notifications are ignored.
                NotificationKind::Other => RouteKey::Nobody,
            },
            Err(Malformed::BadAnswer { id }) => self.answer_key(&id, Answer::Unread(Unread::BadShape)),
            Err(Malformed::Blank) => RouteKey::Nobody,
            Err(
                Malformed::NotJson
                | Malformed::Batch
                | Malformed::NotObject
                | Malformed::NotJsonRpc
                | Malformed::InvalidRequest
                | Malformed::BadShape,
            ) => RouteKey::Everyone,
        }
    }

    /// Where a line past `MAX_LINE` goes: an answer by its id, anything
    /// else to every member.
    fn too_long_key(&mut self, head: &Head, len: u64) -> RouteKey {
        match head {
            Head::Answer { id } => self.answer_key(id, Answer::Unread(Unread::TooLong { len })),
            Head::Request { .. } | Head::Notification { .. } | Head::Unknown => RouteKey::Everyone,
        }
    }

    /// Where an answer to request `id` goes: its slot's member, or the
    /// connection, which reads the greeting's here. An answer shows its
    /// request read.
    fn answer_key(&mut self, id: &Id, answer: Answer<'_>) -> RouteKey {
        let Some(number) = id.as_u64() else {
            return RouteKey::Nobody;
        };
        if let Some(end) = self.pending.get(&number).copied() {
            self.confirm(end);
        }
        let Some(slot) = Slot::of(number) else {
            return RouteKey::Nobody;
        };
        if slot == Slot::CONNECTION
            && let Greeting::Sent { id: greeting } = self.greeting
            && greeting == number
        {
            self.greeting = match Greeted::read(answer) {
                Ok(greeted) => Greeting::Greeted(greeted),
                Err(message) => {
                    self.retired = true;
                    Greeting::Failed { message }
                }
            };
            self.watch = QuotaWatch::new(greeting_offers_quota(&self.greeting));
        }
        RouteKey::Response(slot)
    }

    // --- the agent's quota (OpenSpec change `agents-quota-status`) -------

    /// The agent's last quota snapshot, which a member joining is given.
    pub fn quota(&self) -> Option<&QuotaSnapshot> {
        self.quota.as_ref()
    }

    /// The login the agent last reported, which a member joining is given
    /// (`agents-billing-plan`, decision 1).
    pub fn login(&self) -> Option<&Login> {
        self.login.as_ref()
    }

    /// Whether the agent offered its quota in its greeting.
    pub fn offers_quota(&self) -> bool {
        self.watch.offered()
    }

    /// Whether a `quota/status` is out.
    pub fn quota_in_flight(&self) -> bool {
        self.watch.in_flight()
    }

    /// When [`Self::tick_quota`] is due, in epoch seconds.
    pub fn quota_due(&self) -> Option<u64> {
        self.watch.due()
    }

    /// The mark a member's turn beginning now notes ([`QuotaWatch::mark`]).
    pub fn quota_mark(&self) -> QuotaMark {
        self.watch.mark()
    }

    /// `ask` happened at `now` (epoch seconds): the `quota/status` line to
    /// write, or nothing.
    pub fn ask_quota(&mut self, ask: Ask, now: u64) -> Vec<u8> {
        match self.watch.on(ask, now) {
            Some(send) => self.send_quota(send, now),
            None => Vec::new(),
        }
    }

    /// Time passed: a due ask's line, or nothing.
    pub fn tick_quota(&mut self, now: u64) -> Vec<u8> {
        match self.watch.tick(now) {
            Some(send) => self.send_quota(send, now),
            None => Vec::new(),
        }
    }

    /// The request the watch said to send, under slot 0's next id. The
    /// shell counts it as written when it writes it.
    fn send_quota(&mut self, _send: SendQuota, now: u64) -> Vec<u8> {
        let id = self.take_id();
        self.watch.sent(id, now);
        self.dialect().quota_status_request(id)
    }

    /// A line routed to the connection ([`Target::Connection`]), read at
    /// `now` (epoch seconds) for the agent's quota: a push, or the answer
    /// to the `quota/status` out. A snapshot replaces the last whole; an
    /// unreadable one, an error answer, or one past `MAX_LINE` keeps it
    /// (decision 4). An auth status's login replaces the last in the same
    /// way ([`Login::after`]; `agents-billing-plan`, decision 1). Any other
    /// line for the connection (the greeting's answer, a close's) is
    /// nothing here.
    pub fn read_connection_line(&mut self, routed: &Routed, now: u64) -> ConnectionRead {
        let dialect = self.dialect();
        let mut read = ConnectionRead::default();
        // Only a push, or an answer while a request is out, is decoded
        // again: the greeting's answer and a close's are left alone.
        let wanted = match &routed.key {
            RouteKey::Connection => true,
            RouteKey::Response(slot) => *slot == Slot::CONNECTION && self.watch.in_flight(),
            RouteKey::Session(_) | RouteKey::Cancel(_) | RouteKey::Everyone | RouteKey::Nobody => false,
        };
        if !wanted {
            return read;
        }
        let snapshot = match &routed.delivery {
            Delivery::Line(line) => match envelope::decode(line) {
                Ok(Message::Notification { method, params }) => match dialect.notification_kind(&method) {
                    NotificationKind::Quota => Some(dialect.quota_snapshot(&params, now)),
                    NotificationKind::AuthStatus => {
                        read.login = dialect.auth_status(&params).and_then(|login| self.take_login(login));
                        None
                    }
                    NotificationKind::SessionUpdate | NotificationKind::CancelRequest | NotificationKind::Other => None,
                },
                Ok(Message::Response { id, result }) => match id.as_u64().filter(|&id| self.watch.awaits(id)) {
                    Some(id) => {
                        read.write = self.answered_quota(id, now);
                        Some(dialect.quota_snapshot(&result, now))
                    }
                    None => None,
                },
                Ok(Message::Error { id: Some(id), .. }) | Err(Malformed::BadAnswer { id }) => {
                    if let Some(id) = id.as_u64().filter(|&id| self.watch.awaits(id)) {
                        read.write = self.answered_quota(id, now);
                    }
                    None
                }
                Ok(Message::Error { id: None, .. } | Message::Request { .. })
                | Err(
                    Malformed::Blank
                    | Malformed::NotJson
                    | Malformed::Batch
                    | Malformed::NotObject
                    | Malformed::NotJsonRpc
                    | Malformed::InvalidRequest
                    | Malformed::BadShape,
                ) => None,
            },
            Delivery::TooLong { head, .. } => {
                if let Head::Answer { id } = head
                    && let Some(id) = id.as_u64().filter(|&id| self.watch.awaits(id))
                {
                    read.write = self.answered_quota(id, now);
                }
                None
            }
        };
        match snapshot {
            // No pools is "nothing yet" (Claude answers the greeting's ask
            // so before its first session): not a snapshot that clears
            // the kept one, and not a receipt.
            Some(QuotaRead::Read(snapshot)) if snapshot.pools.is_empty() => {}
            Some(QuotaRead::Read(snapshot)) => {
                self.watch.received(now);
                if passes_on(self.quota.as_ref(), &snapshot, now) {
                    read.quota = Some(snapshot.clone());
                    self.quota = Some(snapshot);
                }
            }
            Some(QuotaRead::Unreadable) | None => {}
        }
        read
    }

    /// `read` over the login kept: the one now kept, when it changed.
    fn take_login(&mut self, read: Login) -> Option<Login> {
        let login = read.after(self.login.as_ref());
        if self.login.as_ref() == Some(&login) {
            return None;
        }
        self.login = Some(login.clone());
        Some(login)
    }

    /// Request `id` was answered: the slot is free, and an ask that fell
    /// due meanwhile goes now.
    fn answered_quota(&mut self, id: u64, now: u64) -> Vec<u8> {
        match self.watch.answered(id, now) {
            Some(send) => self.send_quota(send, now),
            None => Vec::new(),
        }
    }
}

/// Whether two snapshots say the same, whenever each was read.
pub fn same_quota(a: &QuotaSnapshot, b: &QuotaSnapshot) -> bool {
    QuotaSnapshot { observed_at: b.observed_at, ..a.clone() } == *b
}

/// Whether `read`, read at `now`, goes to the members in place of `kept`,
/// the snapshot they hold: when it says something else, or when `kept` is
/// [`QUOTA_REFRESH`] old, so the time it was read stays true (spec "The
/// server keeps the agent's quota": "with the time it was received").
/// Every read in between would only move the time, so it goes nowhere.
pub fn passes_on(kept: Option<&QuotaSnapshot>, read: &QuotaSnapshot, now: u64) -> bool {
    match kept {
        Some(kept) => !same_quota(kept, read) || now >= kept.observed_at.saturating_add(QUOTA_REFRESH),
        None => true,
    }
}

/// A process's connection standing in for the core's in the reducer's and
/// the checkpoints' test harnesses: it greets a session's agent under the
/// session's next id, as the session's own `initialize` did before slots,
/// so the ids after it stay as they were, and reads the stdout fed for the
/// greeting's answer.
#[cfg(test)]
pub(crate) struct Greeter(Connection);

#[cfg(test)]
impl Greeter {
    /// Greets `session`'s process when the session waits for it: the
    /// greeter and the `initialize` line written.
    pub(crate) fn spawned(session: &mut AgentSession) -> Option<(Greeter, Vec<u8>)> {
        if !session.joining() {
            return None;
        }
        let id = session.rpc.skip_id();
        let mut connection =
            Connection::from_parts(Sharing::Shared, Greeting::Unsent, id, 1, VecDeque::new(), 0, 0, false, 0);
        let line = connection.greet(&session.version, session.offers_terminals());
        Some((Greeter(connection), line))
    }

    /// Reads `bytes` of the process's stdout, saying whether the greeting
    /// has been answered.
    pub(crate) fn read(&mut self, bytes: &[u8]) -> bool {
        let _routed = self.0.route(bytes);
        match self.0.greeting() {
            Greeting::Greeted(_) | Greeting::Failed { .. } => true,
            Greeting::Unsent | Greeting::Sent { .. } => false,
        }
    }

    /// Lines past `limit` bytes are too long, as a test's session reads
    /// them.
    pub(crate) fn limit_lines(&mut self, limit: usize) {
        self.0.lines = Lines::with_limit(limit);
    }

    /// The greeting's answer as `Input::Joined` takes it, once read.
    pub(crate) fn joined(&self) -> Option<Result<&Greeted, &str>> {
        match self.0.greeting() {
            Greeting::Greeted(greeted) => Some(Ok(greeted)),
            Greeting::Failed { message } => Some(Err(message.as_str())),
            Greeting::Unsent | Greeting::Sent { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};

    use super::*;
    use crate::acp::lines::MAX_LINE;

    fn line(value: Value) -> Vec<u8> {
        let mut bytes = serde_json::to_vec(&value).unwrap_or_default();
        bytes.push(b'\n');
        bytes
    }

    fn greeted_answer() -> Value {
        json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"},
            "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"close": {}}},
            "authMethods": [{"id": "a", "name": "Agent login"}]})
    }

    fn greeting(connection: &mut Connection) -> u64 {
        connection.greet("0.3.0", false);
        match connection.greeting() {
            Greeting::Sent { id } => *id,
            other => panic!("{other:?}"),
        }
    }

    fn greeted() -> Connection {
        let mut connection = Connection::new(Sharing::Shared);
        let id = greeting(&mut connection);
        connection.route(&line(json!({"jsonrpc": "2.0", "id": id, "result": greeted_answer()})));
        assert!(matches!(connection.greeting(), Greeting::Greeted(_)));
        connection
    }

    // --- the greeting ---------------------------------------------------

    #[test]
    fn the_greeting_goes_out_once_under_slot_0_and_its_answer_is_read_once() {
        let mut connection = Connection::new(Sharing::Shared);
        let line = connection.greet("0.3.0", true);
        let sent: Value = serde_json::from_slice(&line).unwrap_or_default();
        assert_eq!(sent["method"], "initialize");
        assert_eq!(sent["id"], 1);
        assert_eq!(sent["params"]["clientCapabilities"]["terminal"], true);
        assert!(connection.greet("0.3.0", true).is_empty(), "sent once");
        let routed = connection.route(&super::tests::line(json!({"jsonrpc": "2.0", "id": 1, "result": greeted_answer()})));
        assert_eq!(routed[0].key, RouteKey::Response(Slot::CONNECTION));
        let Greeting::Greeted(greeted) = connection.greeting() else {
            panic!("{:?}", connection.greeting());
        };
        assert_eq!(greeted.dialect, Dialect::V1);
        assert_eq!(greeted.initialized.agent.as_ref().map(|agent| agent.name.as_str()), Some("fake"));
        assert!(greeted.initialized.closes);
        assert_eq!(greeted.methods.methods.len(), 1);
        assert!(!connection.retired());
        // A second answer to the same id changes nothing.
        let before = connection.greeting().clone();
        connection.route(&super::tests::line(json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1, "message": "late"}})));
        assert_eq!(*connection.greeting(), before);
    }

    #[test]
    fn each_failed_greeting_keeps_todays_words_and_retires_the_process() {
        let cases: [(Value, &str); 6] = [
            (
                json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32022, "message": "no", "data": {"supported": [2]}}}),
                "the agent supports ACP version 2; Brindle speaks 1",
            ),
            (
                json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32022, "message": "no", "data": {"supported": [2, 3]}}}),
                "the agent supports ACP versions 2, 3; Brindle speaks 1",
            ),
            (
                json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32022, "message": "no"}}),
                "the agent supports no ACP version Brindle speaks (1)",
            ),
            (
                json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32603, "message": "boom"}}),
                "the agent couldn't start: boom",
            ),
            (json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 2}}), "the agent speaks ACP version 2; Brindle speaks 1"),
            (json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": "one"}}), UNREADABLE),
        ];
        for (answer, words) in cases {
            let mut connection = Connection::new(Sharing::Shared);
            greeting(&mut connection);
            connection.route(&line(answer));
            assert_eq!(*connection.greeting(), Greeting::Failed { message: words.to_owned() });
            assert!(connection.retired(), "{words}");
        }
        // An answer whose body doesn't read, and one past `MAX_LINE`.
        let mut connection = Connection::new(Sharing::Shared);
        greeting(&mut connection);
        connection.route(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":1,\"error\":{\"code\":1,\"message\":\"x\"}}\n");
        assert_eq!(
            *connection.greeting(),
            Greeting::Failed { message: "the agent couldn't start: its answer to initialize isn't one Brindle can read".to_owned() }
        );
        let mut connection = Connection::new(Sharing::Shared);
        greeting(&mut connection);
        let mut long = br#"{"jsonrpc":"2.0","id":1,"result":{"pad":""#.to_vec();
        long.resize(MAX_LINE + 10, b'a');
        long.extend_from_slice(b"\"}}\n");
        connection.route(&long);
        let Greeting::Failed { message } = connection.greeting() else {
            panic!("{:?}", connection.greeting());
        };
        assert!(message.starts_with("the agent couldn't start: its answer to initialize was "), "{message}");
    }

    // --- slots ----------------------------------------------------------

    #[test]
    fn slots_count_from_1_are_never_reused_and_stay_under_2_to_the_21() {
        let mut connection = greeted();
        assert_eq!(connection.join(7), Ok(Slot(1)));
        assert_eq!(connection.join(8), Ok(Slot(2)));
        connection.leave(Slot(1));
        assert_eq!(connection.join(9), Ok(Slot(3)), "a slot isn't handed out again");
        assert_eq!(connection.members().values().copied().collect::<Vec<_>>(), [8, 9]);
        connection.next_slot = MAX_SLOTS - 1;
        assert_eq!(connection.join(10), Ok(Slot(MAX_SLOTS - 1)));
        assert!(!connection.retired());
        assert_eq!(connection.join(11), Err(SlotsSpent));
        // Spent, it retires: no start picks it by key again, and the
        // joiner wasn't counted.
        assert!(connection.retired(), "a connection with no slot left retires");
        assert!(!connection.members().values().any(|&member| member == 11));
        assert_eq!(Slot::new(MAX_SLOTS), None);
        connection.rejoin(Slot(4), 12);
        assert_eq!(connection.next_slot, MAX_SLOTS, "a rejoin never moves the next slot back");
    }

    #[test]
    fn ids_are_slot_times_2_to_the_32_plus_n_and_name_their_slot() {
        assert_eq!(Slot(1).first_id(), 4_294_967_297);
        assert_eq!(Slot(2).first_id(), 2 * (1 << 32) + 1);
        assert_eq!(Slot::CONNECTION.first_id(), 1);
        assert_eq!(Slot::of(4_294_967_298), Some(Slot(1)));
        assert_eq!(Slot::of(3), Some(Slot::CONNECTION));
        assert_eq!(Slot::of(u64::from(MAX_SLOTS) << 32), None);
        assert!(Slot(1).holds(Slot(1).last_id()) && !Slot(1).holds(Slot(2).first_id()));
        assert!(!Slot(1).holds(1 << 32), "n starts at 1");
        // The highest id any slot draws is an exact JavaScript number.
        assert!(Slot(MAX_SLOTS - 1).last_id() < 1 << 53);
    }

    // --- routing --------------------------------------------------------

    fn update(session: &str) -> Value {
        json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": session, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hi"}}}})
    }

    fn keys(connection: &mut Connection, bytes: &[u8]) -> Vec<RouteKey> {
        connection.route(bytes).into_iter().map(|routed| routed.key).collect()
    }

    #[test]
    fn every_row_of_decision_4s_table_routes_as_it_says() {
        let mut connection = greeted();
        let rows: [(Value, RouteKey); 12] = [
            (json!({"jsonrpc": "2.0", "id": Slot(3).first_id(), "result": {}}), RouteKey::Response(Slot(3))),
            (json!({"jsonrpc": "2.0", "id": Slot(2).first_id() + 4, "error": {"code": 1, "message": "x"}}), RouteKey::Response(Slot(2))),
            (json!({"jsonrpc": "2.0", "id": 5, "result": {}}), RouteKey::Response(Slot::CONNECTION)),
            (json!({"jsonrpc": "2.0", "id": "s", "result": {}}), RouteKey::Nobody),
            (json!({"jsonrpc": "2.0", "id": null, "error": {"code": 1, "message": "x"}}), RouteKey::Nobody),
            (update("A"), RouteKey::Session("A".to_owned())),
            (
                json!({"jsonrpc": "2.0", "id": 0, "method": "session/request_permission", "params": {"sessionId": "B", "toolCall": {}, "options": []}}),
                RouteKey::Session("B".to_owned()),
            ),
            (
                json!({"jsonrpc": "2.0", "id": "t", "method": "terminal/create", "params": {"sessionId": "C", "command": "ls"}}),
                RouteKey::Session("C".to_owned()),
            ),
            (
                json!({"jsonrpc": "2.0", "id": 9, "method": "elicitation/create", "params": {"sessionId": "D", "mode": "form"}}),
                RouteKey::Session("D".to_owned()),
            ),
            (
                json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": "p1"}}),
                RouteKey::Cancel(Id::parse(&json!("p1")).unwrap_or_else(|| Id::number(0))),
            ),
            // `agents-billing-plan`: the connection's, however it reads.
            (json!({"jsonrpc": "2.0", "method": "_auth/status_update", "params": {}}), RouteKey::Connection),
            (json!({"jsonrpc": "2.0", "method": "_account/changed", "params": {}}), RouteKey::Nobody),
        ];
        for (message, key) in rows {
            assert_eq!(keys(&mut connection, &line(message.clone())), [key], "{message}");
        }
        // Lines that aren't JSON-RPC messages go to every member; a blank
        // one to no one.
        assert_eq!(keys(&mut connection, b"not json\n"), [RouteKey::Everyone]);
        assert_eq!(keys(&mut connection, b"[1]\n"), [RouteKey::Everyone]);
        assert_eq!(keys(&mut connection, b"{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{}}\n"), [RouteKey::Everyone]);
        assert_eq!(keys(&mut connection, b"  \n"), [RouteKey::Nobody]);
    }

    #[test]
    fn a_line_split_across_reads_is_routed_once_whole_with_its_end() {
        let mut connection = greeted();
        let start = connection.offset();
        let bytes = line(update("A"));
        let (front, back) = bytes.split_at(17);
        assert!(connection.route(front).is_empty());
        let routed = connection.route(back);
        assert_eq!(routed.len(), 1);
        assert_eq!(routed[0].end, start + bytes.len() as u64);
        assert_eq!(routed[0].delivery, Delivery::Line(bytes[..bytes.len() - 1].to_vec()));
        // Two lines in one read, each with its own end.
        let two = [line(update("A")), line(update("B"))].concat();
        let routed = connection.route(&two);
        assert_eq!(routed.iter().map(|routed| routed.end).collect::<Vec<_>>(), [
            start + 2 * bytes.len() as u64,
            start + 3 * bytes.len() as u64
        ]);
    }

    /// A tail whose front the holder cut starts mid-line: the line in
    /// progress is lost, and the next whole line routes as ever.
    #[test]
    fn a_cut_tail_loses_the_line_in_progress_and_routes_the_next() {
        let mut connection = greeted();
        connection.cut_front();
        let bytes = line(update("A"));
        assert!(connection.route(&bytes[5..]).is_empty(), "the rest of a lost line");
        let routed = connection.route(&bytes);
        assert_eq!(routed.len(), 1);
        assert_eq!(routed[0].key, RouteKey::Session("A".into()));
    }

    #[test]
    fn a_line_past_max_line_goes_to_everyone_unless_it_is_an_answer() {
        let mut connection = greeted();
        let long = |head: &str| {
            let mut bytes = head.as_bytes().to_vec();
            bytes.resize(MAX_LINE + 10, b'a');
            bytes.extend_from_slice(b"\"}}\n");
            bytes
        };
        let routed = connection.route(&long(r#"{"jsonrpc":"2.0","method":"session/update","params":{"x":""#));
        assert_eq!(routed[0].key, RouteKey::Everyone);
        assert!(matches!(routed[0].delivery, Delivery::TooLong { .. }));
        let answer = format!(r#"{{"jsonrpc":"2.0","id":{},"result":{{"x":""#, Slot(2).first_id());
        let routed = connection.route(&long(&answer));
        assert_eq!(routed[0].key, RouteKey::Response(Slot(2)));
        let Delivery::TooLong { head: Head::Answer { id }, .. } = &routed[0].delivery else {
            panic!("{:?}", routed[0].delivery);
        };
        assert_eq!(id.as_u64(), Some(Slot(2).first_id()));
    }

    // --- target and members' sessions ------------------------------------

    #[test]
    fn a_key_reaches_the_member_that_owns_it_and_no_one_else() {
        use crate::acp::reduce::AgentSession;
        use brindle_term_core::shell_integration::PathStyle;
        let mut one = AgentSession::new("/a".into(), "0.3.0".into(), PathStyle::Posix);
        let mut two = AgentSession::new("/b".into(), "0.3.0".into(), PathStyle::Posix);
        one.join(Slot(1));
        two.join(Slot(2));
        let members = [(10u32, &one), (20u32, &two)];
        assert_eq!(target(&RouteKey::Response(Slot(2)), members), Target::Member(20));
        assert_eq!(target(&RouteKey::Response(Slot(3)), members), Target::Nobody, "an unknown slot is dropped");
        assert_eq!(target(&RouteKey::Response(Slot::CONNECTION), members), Target::Connection);
        assert_eq!(target(&RouteKey::Session("nobody's".to_owned()), members), Target::Nobody);
        assert_eq!(target(&RouteKey::Everyone, members), Target::Everyone);
        assert_eq!(target(&RouteKey::Nobody, members), Target::Nobody);
    }

    // --- fork records ---------------------------------------------------

    #[test]
    fn a_shared_process_remembers_16_forks_the_oldest_going_and_a_join_takes_one() {
        let mut connection = greeted();
        for n in 0..20 {
            connection.record_fork(&format!("f{n}"), "/w");
        }
        let kept: Vec<_> = connection.forks().map(|fork| fork.conversation.clone()).collect();
        assert_eq!(kept.len(), MAX_FORKS);
        assert_eq!(kept.first().map(String::as_str), Some("f4"));
        assert!(connection.forked("f19") && !connection.forked("f3"));
        assert!(connection.take_fork("f10"));
        assert!(!connection.forked("f10") && !connection.take_fork("f10"));
        // The same fork again moves to the end, once.
        connection.record_fork("f4", "/w");
        assert_eq!(connection.forks().last().map(|fork| fork.conversation.as_str()), Some("f4"));
        assert_eq!(connection.forks().filter(|fork| fork.conversation == "f4").count(), 1);
        // One that couldn't be sent back isn't kept.
        connection.record_fork(&"x".repeat(MAX_SESSION_ID + 1), "/w");
        connection.record_fork("bad\u{7}id", "/w");
        connection.record_fork("ok", "");
        assert!(!connection.forked("ok"));
    }

    #[test]
    fn an_exclusive_process_remembers_no_fork() {
        let mut connection = Connection::new(Sharing::Alone);
        connection.record_fork("f1", "/w");
        assert_eq!(connection.forks().count(), 0);
        assert!(!connection.forked("f1"));
    }

    // --- the input room ---------------------------------------------------

    fn request(id: u64, method: &str) -> Vec<u8> {
        line(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {"sessionId": "A"}}))
    }

    #[test]
    fn a_later_requests_answer_shows_everything_before_it_read() {
        let mut connection = greeted();
        let base = connection.written();
        let prompt = request(Slot(1).first_id(), "session/prompt");
        let set = request(Slot(2).first_id(), "session/set_mode");
        connection.wrote(&prompt);
        connection.wrote(&set);
        assert_eq!(connection.written(), base + (prompt.len() + set.len()) as u64);
        assert_eq!(connection.room(), EMPTY_ROOM - (prompt.len() + set.len()) as u64);
        connection.route(&line(json!({"jsonrpc": "2.0", "id": Slot(2).first_id(), "result": {}})));
        assert_eq!(connection.confirmed(), connection.written(), "the set's answer shows the prompt before it read");
        assert_eq!(connection.room(), EMPTY_ROOM);
    }

    #[test]
    fn a_session_update_after_a_prompt_shows_the_prompt_read() {
        let mut connection = greeted();
        let confirmed = connection.confirmed();
        let prompt = request(Slot(1).first_id() + 3, "session/prompt");
        connection.wrote(&prompt);
        let end = connection.written();
        assert_eq!(connection.confirmed(), confirmed);
        // Another member's update shows nothing of this one's prompt.
        connection.updated(Slot(2));
        assert_eq!(connection.confirmed(), confirmed);
        connection.updated(Slot(1));
        assert_eq!(connection.confirmed(), end);
        // A request that isn't a prompt isn't confirmed by an update.
        connection.wrote(&request(Slot(1).first_id() + 4, "session/set_mode"));
        connection.updated(Slot(1));
        assert_eq!(connection.confirmed(), end);
    }

    #[test]
    fn the_room_is_never_negative_and_a_left_member_confirms_nothing() {
        let mut connection = greeted();
        let big = vec![b'x'; 9 * 1024 * 1024];
        let mut line_of = big.clone();
        line_of.push(b'\n');
        connection.wrote(&line_of);
        connection.wrote(&line_of);
        assert_eq!(connection.room(), 0);
        connection.wrote(&request(Slot(1).first_id(), "session/prompt"));
        connection.leave(Slot(1));
        connection.route(&line(json!({"jsonrpc": "2.0", "id": Slot(1).first_id(), "result": {}})));
        assert_eq!(connection.room(), 0, "a left member's answer shows nothing read");
        // Writes past the greeting are counted, and the greeting's answer
        // showed the greeting read.
        let fresh = greeted();
        assert_eq!(fresh.confirmed(), fresh.written());
    }

    #[test]
    fn a_close_goes_out_under_slot_0_and_its_answer_is_the_connections() {
        let mut connection = greeted();
        let line_bytes = connection.close("A");
        let sent: Value = serde_json::from_slice(&line_bytes).unwrap_or_default();
        assert_eq!(sent["method"], "session/close");
        assert_eq!(sent["params"]["sessionId"], "A");
        let id = sent["id"].as_u64().unwrap_or_default();
        assert_eq!(Slot::of(id), Some(Slot::CONNECTION));
        let routed = connection.route(&line(json!({"jsonrpc": "2.0", "id": id, "result": {}})));
        assert_eq!(routed[0].key, RouteKey::Response(Slot::CONNECTION));
        assert_eq!(connection.room(), EMPTY_ROOM);
    }

    /// Decision 4: a line every member counts is answered by the first.
    #[test]
    fn only_the_first_member_answers_a_line_every_member_counts() {
        assert_eq!(answering([3, 1, 2]), [(3, Answers::Write), (1, Answers::Drop), (2, Answers::Drop)]);
        assert_eq!(answering(Vec::<u32>::new()), []);
    }

    fn held(session: &str, bytes: usize, end: u64) -> Routed {
        Routed {
            end,
            delivery: Delivery::Line(vec![b'x'; bytes]),
            key: RouteKey::Session(session.into()),
        }
    }

    /// Decision 4: lines for a session no member holds yet are kept in
    /// order and taken by the member that comes to own them.
    #[test]
    fn held_lines_are_taken_in_order_by_the_session_they_name() {
        let mut connection = Connection::new(Sharing::Shared);
        assert!(!connection.holds_lines());
        assert_eq!(connection.hold(held("s1", 10, 1)), 0);
        assert_eq!(connection.hold(held("s2", 10, 2)), 0);
        assert_eq!(connection.hold(held("s1", 10, 3)), 0);
        // A line naming no session isn't kept.
        let everyone = Routed { key: RouteKey::Everyone, ..held("s1", 10, 4) };
        assert_eq!(connection.hold(everyone), 1);
        let s1 = |key: &RouteKey| *key == RouteKey::Session("s1".into());
        assert_eq!(connection.take_held(s1).map(|line| line.end), Some(1));
        assert_eq!(connection.take_held(s1).map(|line| line.end), Some(3));
        assert_eq!(connection.take_held(s1), None);
        assert!(connection.holds_lines());
        assert_eq!(connection.drop_held().iter().map(|line| line.end).collect::<Vec<_>>(), [2]);
        assert!(!connection.holds_lines());
        assert_eq!(connection.held_bytes, 0);
    }

    /// A person's request for a session no member holds is answered as its
    /// kind is cancelled; nothing else gets an answer from here.
    #[test]
    fn only_a_persons_request_for_an_unowned_session_is_answered() {
        let connection = Connection::new(Sharing::Shared);
        let answer = |line: &str| {
            let line = Routed { delivery: Delivery::Line(line.as_bytes().to_vec()), ..held("s1", 0, 1) };
            connection.unowned_answer(&line).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        };
        assert_eq!(
            answer(r#"{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"sessionId":"s1"}}"#).as_deref(),
            Some("{\"jsonrpc\":\"2.0\",\"id\":\"p1\",\"result\":{\"outcome\":{\"outcome\":\"cancelled\"}}}\n")
        );
        assert_eq!(
            answer(r#"{"jsonrpc":"2.0","id":7,"method":"elicitation/create","params":{"sessionId":"s1"}}"#).as_deref(),
            Some("{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"action\":\"cancel\"}}\n")
        );
        for line in [
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1"}}"#,
            r#"{"jsonrpc":"2.0","id":8,"method":"fs/read_text_file","params":{"sessionId":"s1"}}"#,
            r#"{"jsonrpc":"2.0","id":9,"result":{}}"#,
            "not JSON",
        ] {
            assert_eq!(answer(line), None, "{line}");
        }
    }

    /// `process R9`: what is kept costs at most `HELD_BYTES`, the oldest
    /// lines going first; a line costing more alone isn't kept.
    #[test]
    fn held_lines_are_bounded_in_bytes_and_the_oldest_go_first() {
        let mut connection = Connection::new(Sharing::Shared);
        let quarter = (HELD_BYTES / 4) as usize - 256;
        for end in 1..=4 {
            assert_eq!(connection.hold(held("s1", quarter, end)), 0);
        }
        assert_eq!(connection.held_bytes, HELD_BYTES);
        // A fifth lets the oldest go.
        assert_eq!(connection.hold(held("s2", quarter, 5)), 1);
        assert_eq!(connection.held_bytes, HELD_BYTES);
        let any = |_: &RouteKey| true;
        assert_eq!(connection.take_held(any).map(|line| line.end), Some(2));
        // Many small lines are bounded by their count too.
        let mut small = Connection::new(Sharing::Shared);
        let lines = HELD_BYTES / 256;
        for end in 0..lines {
            assert_eq!(small.hold(held("s1", 0, end)), 0);
        }
        assert_eq!(small.hold(held("s1", 0, lines)), 1);
        // Too large on its own: not kept, and nothing else goes.
        assert_eq!(connection.hold(held("s3", HELD_BYTES as usize, 6)), 1);
        assert_eq!(connection.held_bytes, HELD_BYTES - held_cost(&held("s1", quarter, 0)));
        // A line past MAX_LINE costs its fixed 256.
        let too_long = Routed {
            end: 7,
            delivery: Delivery::TooLong { len: 1 << 30, head: Head::Unknown },
            key: RouteKey::Session("s4".into()),
        };
        assert_eq!(held_cost(&too_long), 256);
    }

    // --- the agent's login (OpenSpec change `agents-billing-plan`) -------

    /// A connection's own line: Codex's two statuses are one login, said
    /// once to the members, kept for a joiner, and an unreadable one
    /// changes nothing. One that names a session is that session's.
    #[test]
    fn an_auth_status_is_the_connections_and_passed_on_only_when_it_changes() {
        let mut connection = greeted();
        assert_eq!(connection.login(), None);
        let fixture = |text: &str| -> Value { serde_json::from_str(text).unwrap_or_default() };
        let old = fixture(include_str!("../../tests/fixtures/acp/codex-acp-2.16.1-auth-status-old.json"));
        let stable = fixture(include_str!("../../tests/fixtures/acp/codex-acp-2.16.1-auth-status.json"));
        let (key, read) = read_quota(&mut connection, old.clone(), T);
        assert_eq!(key, RouteKey::Connection);
        let login = read.login.expect("a new login");
        assert_eq!((login.kind.as_str(), login.plan.as_deref(), login.label.as_deref()), ("subscription", Some("free"), Some("ChatGPT Free")));
        assert_eq!(connection.login(), Some(&login), "kept for a member that joins");
        for again in [stable, old, json!({"jsonrpc": "2.0", "method": "auth/status_update", "params": "busy"})] {
            let (_, read) = read_quota(&mut connection, again, T + 1);
            assert_eq!(read, ConnectionRead::default());
        }
        assert_eq!(connection.login(), Some(&login));
        // Logged out: another login.
        let (_, out) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "method": "auth/status_update", "params": {"state": "unauthenticated"}}), T + 2);
        assert_eq!(out.login.map(|login| login.kind), Some(brindle_transcript::AccountKind::None));
        // The email is nowhere in what the connection keeps.
        assert!(!format!("{connection:?}").contains("example.invalid"));
        let named = json!({"jsonrpc": "2.0", "method": "_auth/status_update", "params": {"sessionId": "s1", "authStatus": {"kind": "api_key"}}});
        let (key, read) = read_quota(&mut connection, named, T + 3);
        assert_eq!((key, read), (RouteKey::Session("s1".into()), ConnectionRead::default()));
    }

    // --- the agent's quota (OpenSpec change `agents-quota-status`) -------

    const T: u64 = 1_797_570_000;

    fn quota_pools(used: f64) -> Value {
        json!({"pools": [{"poolId": "plan", "state": "available", "meters": [
            {"meterId": "five_hour", "usedPercent": used, "window": "PT5H"}
        ]}]})
    }

    /// A connection greeted by an agent that offers its quota.
    fn offering() -> Connection {
        let mut connection = Connection::new(Sharing::Shared);
        let id = greeting(&mut connection);
        let mut answer = greeted_answer();
        answer["agentCapabilities"]["quota"] = json!({});
        connection.route(&line(json!({"jsonrpc": "2.0", "id": id, "result": answer})));
        assert!(connection.offers_quota());
        connection
    }

    /// Routes `value` and reads its one line for the quota at `now`.
    fn read_quota(connection: &mut Connection, value: Value, now: u64) -> (RouteKey, ConnectionRead) {
        let routed = connection.route(&line(value));
        assert_eq!(routed.len(), 1);
        let read = connection.read_connection_line(&routed[0], now);
        (routed[0].key.clone(), read)
    }

    #[test]
    fn a_push_is_routed_to_the_connection_and_kept_for_every_member_and_a_joiner() {
        let mut connection = offering();
        let push = json!({"jsonrpc": "2.0", "method": "quota/status_update", "params": quota_pools(10.6)});
        let (key, read) = read_quota(&mut connection, push.clone(), T);
        assert_eq!(key, RouteKey::Connection);
        let members: [(u32, &AgentSession); 0] = [];
        assert_eq!(target(&key, members), Target::Connection);
        let snapshot = read.quota.expect("a new snapshot");
        assert_eq!(snapshot.pools[0].meters[0].share, Some(brindle_transcript::Share::from_tenths(106)));
        assert_eq!(connection.quota(), Some(&snapshot), "kept for a member that joins");
        assert!(read.write.is_empty());
        // The same push again, soon after, changes nothing for the members,
        // who keep the time they were given.
        let (_, again) = read_quota(&mut connection, push.clone(), T + 30);
        assert_eq!(again.quota, None);
        assert_eq!(connection.quota().map(|kept| kept.observed_at), Some(T));
        // An unreadable one keeps the last.
        let (_, bad) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "method": "quota/status_update", "params": "busy"}), T + 40);
        assert_eq!((bad.quota, connection.quota().map(|kept| kept.observed_at)), (None, Some(T)));
        // Once what the members hold is `QUOTA_REFRESH` old, the same push
        // reaches them for its new time.
        let (_, early) = read_quota(&mut connection, push.clone(), T + QUOTA_REFRESH - 1);
        assert_eq!(early.quota, None);
        let (_, refreshed) = read_quota(&mut connection, push, T + QUOTA_REFRESH);
        assert_eq!(refreshed.quota.map(|snapshot| snapshot.observed_at), Some(T + QUOTA_REFRESH));
        assert_eq!(connection.quota().map(|kept| kept.observed_at), Some(T + QUOTA_REFRESH));
        // A new one replaces it whole.
        let codex = json!({"pools": [{"poolId": "codex", "meters": [{"meterId": "primary", "usedPercent": 17}]}]});
        let (_, newer) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "method": "quota/status_update", "params": codex}), T + QUOTA_REFRESH + 1);
        let pools: Option<Vec<String>> = newer.quota.map(|snapshot| snapshot.pools.into_iter().map(|pool| pool.id).collect());
        assert_eq!(pools, Some(vec!["codex".to_owned()]));
    }

    /// Claude answers the greeting's `quota/status` with no pools before
    /// its first session (the Windows session's probe of 0.118.1,
    /// 2026-12-19): "nothing yet", neither a snapshot for the members nor
    /// one that clears what a later push gave.
    #[test]
    fn an_answer_with_no_pools_is_nothing_yet_and_clears_nothing() {
        let empty: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/acp/claude-agent-acp-0.118.1-quota-answer-empty.json"))
                .unwrap_or_default();
        assert_eq!(empty["result"], json!({"pools": []}));
        let mut connection = offering();
        let line = connection.ask_quota(Ask::Greeted, T);
        let id = serde_json::from_slice::<Value>(&line).unwrap_or_default()["id"].as_u64().unwrap();
        connection.wrote(&line);
        let began = connection.quota_mark();
        let (_, read) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "id": id, "result": empty["result"].clone()}), T + 2);
        assert_eq!(read, ConnectionRead::default());
        assert!(connection.quota().is_none() && !connection.quota_in_flight());
        // Not a receipt: a turn that began before it still asks.
        assert_eq!(connection.quota_mark(), began);
        // After a push, an empty answer keeps the push's snapshot.
        let push = json!({"jsonrpc": "2.0", "method": "quota/status_update", "params": quota_pools(10.6)});
        let (_, pushed) = read_quota(&mut connection, push, T + 100);
        assert!(pushed.quota.is_some());
        let line = connection.ask_quota(Ask::ClientAsked, T + 300);
        let id = serde_json::from_slice::<Value>(&line).unwrap_or_default()["id"].as_u64().unwrap();
        connection.wrote(&line);
        let (_, read) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "id": id, "result": empty["result"].clone()}), T + 301);
        assert_eq!(read.quota, None);
        assert_eq!(connection.quota().map(|kept| (kept.pools.len(), kept.observed_at)), Some((1, T + 100)));
    }

    #[test]
    fn a_greeted_offering_agent_is_asked_under_slot_0_and_its_answer_read() {
        let mut connection = offering();
        let line = connection.ask_quota(Ask::Greeted, T);
        let sent: Value = serde_json::from_slice(&line).unwrap_or_default();
        assert_eq!((sent["method"].as_str(), sent["params"].clone()), (Some("quota/status"), json!({})));
        let id = sent["id"].as_u64().unwrap();
        assert_eq!(Slot::of(id), Some(Slot::CONNECTION));
        connection.wrote(&line);
        assert!(connection.quota_in_flight());
        assert_eq!(connection.quota_due(), Some(T + super::super::quota::QUOTA_TIMEOUT));
        // A second ask meanwhile is folded into it.
        assert!(connection.ask_quota(Ask::ClientAsked, T + 1).is_empty());
        let (key, read) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "id": id, "result": quota_pools(17.0)}), T + 2);
        assert_eq!(key, RouteKey::Response(Slot::CONNECTION));
        assert!(read.quota.is_some());
        assert!(!connection.quota_in_flight());
        // Asked again later: an error answer frees the slot and keeps the
        // snapshot.
        let line = connection.ask_quota(Ask::ClientAsked, T + 200);
        let id = serde_json::from_slice::<Value>(&line).unwrap_or_default()["id"].as_u64().unwrap();
        let (_, read) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "down"}}), T + 201);
        assert_eq!(read.quota, None);
        assert!(!connection.quota_in_flight());
        assert!(connection.quota().is_some());
    }

    #[test]
    fn an_agent_that_doesnt_offer_quota_is_never_asked_and_other_lines_are_left_alone() {
        let mut connection = greeted();
        assert!(!connection.offers_quota());
        for ask in [Ask::Greeted, Ask::TurnEnded { began: connection.quota_mark() }, Ask::ClientAsked] {
            assert!(connection.ask_quota(ask, T).is_empty(), "{ask:?}");
        }
        assert!(connection.tick_quota(T + 1000).is_empty());
        // A slot-0 answer with nothing out (a close's) isn't read.
        let (_, read) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "id": 2, "result": quota_pools(1.0)}), T);
        assert_eq!(read, ConnectionRead::default());
        // A push is still kept, offered or not.
        let (_, read) = read_quota(&mut connection, json!({"jsonrpc": "2.0", "method": "quota/status_update", "params": quota_pools(1.0)}), T);
        assert!(read.quota.is_some());
    }

    #[test]
    fn an_adopted_connection_starts_with_an_empty_watch_and_asks_after_a_turn() {
        let connection = offering();
        let mut adopted = Connection::from_parts(
            Sharing::Shared,
            connection.greeting().clone(),
            2,
            1,
            VecDeque::new(),
            0,
            0,
            false,
            0,
        );
        assert!(adopted.offers_quota() && adopted.quota().is_none() && !adopted.quota_in_flight());
        let began = adopted.quota_mark();
        assert!(!adopted.ask_quota(Ask::TurnEnded { began }, T + 5).is_empty());
    }
}
