//! The ACP reducer (design decisions 4, 7, 8, 10, 13, 14 and 17 of the
//! OpenSpec change `agents-sessions`): [`step`] takes one [`Input`] for an
//! agent session (the agent's stdout, a client's command, a holder event)
//! and returns what the core does about it as data ([`Output`]): the
//! transcript events to send, the bytes to write to the agent's stdin, the
//! reply to the client's request, whether to checkpoint and whether to hang
//! the agent up. The core's handlers gather, call `step` and apply; they
//! decide nothing (`fcis R1`, `R9`).
//!
//! - **The log changes only here.** [`AgentSession`] holds the
//!   [`Transcript`], and `step` applies every event it returns before
//!   returning it, so the core sends [`Output::events`] as they are. A
//!   [`FoldError`] from its own events is a bug in this reducer: the step
//!   stops and the session's ACP handling is marked failed (decision 13).
//! - **Lines are split here.** The session holds the [`Lines`] the agent's
//!   stdout goes through, so [`Input::Stdout`] takes the holder's bytes as
//!   they come and [`AgentSession::lines`] gives the checkpoint its `covers`.
//! - **Text from the agent is cleaned** ([`clean`]): control characters
//!   other than `\n`, `\t` and the `\r` of a `\r\n` become U+FFFD, so no
//!   client renders an escape sequence an agent wrote. Text fields are
//!   bounded at [`TEXT_CHUNK`]; growing text is split into `Appended`s.
//! - **Time is an argument.** A run of lines that aren't ACP messages is
//!   one notice with its count, written when a message follows, at any
//!   other input, or at an [`Input::Tick`] once [`BAD_RUN_QUIET`] has passed
//!   with no more; [`Output::wake`] says when to tick.
//! - **A conversation can be continued** (OpenSpec change
//!   `agents-session-recovery`). The transcript names it
//!   ([`Event::Conversation`]) once `session/new`, `session/resume` or
//!   `session/load` succeeds. An ended agent ([`Phase::Exited`], or
//!   [`Phase::Lost`] with its holder) whose conversation can be continued
//!   ([`AgentSession::continuable`]) is spawned again by [`Input::Restart`]
//!   into the same log, and a session the server no longer had is started
//!   by [`AgentSession::continuing`] into a fresh one. After `initialize`,
//!   [`choose`] picks `session/resume` or `session/load` from what the new
//!   agent offers; a kept log's load replay is muted (counted, not
//!   applied), a fresh log's is shown. No continue falls back to
//!   `session/new`.
//! - **The agent names the conversation** (OpenSpec change
//!   `agents-session-title`). A `session_info_update`'s title, made one line
//!   and bounded by `text::session_title`, is the conversation's title: a new
//!   [`Event::Conversation`] when it changes, applied (and not counted)
//!   during a muted load too. [`AgentSession`]'s `ready` keeps it for the
//!   same ACP session, so a restart that continues it keeps the title, and
//!   a new ACP session starts without one. The same holds for everything
//!   else a `session_info_update` or `usage_update` says (`agents-session-info`
//!   decisions 3 and 14, `info.rs`): the usage, `updatedAt` and the cost
//!   typed, every other key kept as sent, and a key left out never clearing
//!   one kept.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::time::{Duration, Instant};

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::{BillingSetting, OptionValue, Reply, StartingOption, Suggestions};
use brindle_remote_protocol::serde_json::{Map, Value};
use brindle_remote_protocol::tools::ToolToken;
use brindle_term_core::shell_integration::PathStyle;
use brindle_transcript::{
    AgentState, Attachment, AttachmentId, Citation, Conversation, Entry, EntryId, Event, LoginMethod,
    MAX_CITATIONS, NoticeLevel, NoticeWeight, Plan, SendingHow, Slot, Thread, ThreadId, Transcript, TurnState,
    chunks, clean,
};
use brindle_transcript::{AgentTurn, GoalAction, HoldReason, MAX_EVENT, MessagePhase, QuotaSnapshot};
use brindle_transcript::form::FieldProblem;

use super::air::AgentAir;
use super::envelope::{self, Malformed, Message, RpcError};
use super::forms::{
    self, BackgroundKind, Content, ContentKind, NotificationKind, OptionKey, PromptSupport, Refusal,
    Request, RequestKind, ToldOfCalls, Update,
};
use super::limits::{ENTRY_LIMIT, LOG_LIMIT, LOG_TRIM_TO, MAX_PROMPT, SHORT_ENTRY_LIMIT};
use super::lines::{Lines, Piece};
use super::rpc::{Ask, Cancelled, Purpose, Rpc};
use super::scan::Head;
use super::share::{self, EMPTY_ROOM, Greeted, RouteKey};
use crate::agent_files::Source;

use text::bound;
use tools::placeholder;

pub use attach::Store;

mod asks;
pub mod attach;
mod billing;
mod children;
mod clear;
mod compaction;
mod cursors;
#[cfg(test)]
mod manage_captures;
#[cfg(test)]
mod shared_captures;
mod failures;
mod files;
mod fork;
mod goal;
mod info;
mod instructions;
mod lifecycle;
mod list;
mod login;
mod messages;
mod options;
mod own_calls;
mod permission;
mod plans;
mod question;
mod remote;
mod rename;
mod restore;
mod rewind;
mod rules;
mod send_now;
mod sent;
mod starting;
mod suggestion;
mod tasks;
mod terminals;
mod text;
mod tools;
mod tools_server;
mod turn;
mod usage;

#[cfg(test)]
mod harness;

pub(in crate::acp) use children::{Announced, Children, LogSize, ThreadLog, ended_turn};
pub(in crate::acp) use messages::MessageCalls;
pub(in crate::acp) use plans::keep_plan_file;
pub use clear::{Clearing, Via};
pub(in crate::acp) use turn::OwnStop;
#[cfg(test)]
pub(in crate::acp) use turn::STOP_AGAIN_AFTER;
pub use turn::{StopDid, StopOf, Stopped};
pub(in crate::acp) use cursors::{Anchors, bound as anchor_bound, weight as anchor_weight};
pub(in crate::acp) use rewind::REWOUND;
#[cfg(test)]
pub(in crate::acp) use rewind::REWIND_LOST;
pub(in crate::acp) use instructions::Instructions;
pub use lifecycle::{Applied, ContinueOrigin, Greeting, Log, Phase, Replay, ReplayEnd, Start};
pub use rules::{GivenRules, Paused, RulesInput};
pub(in crate::acp) use rules::{HeardCall, HeardCalls, KeptRequests, Lost, MAX_HEARD_CALLS, MAX_HEARD_ID, MAX_HEARD_MCP, SessionRules};
pub use restore::{KeptValue, brought_refusal, kept_from_value, kept_to_value};
pub use list::{ListAnswer, ListCursor};
pub use options::{MAX_OPTION_ID, MAX_OPTION_NAME};
pub use login::{AfterLogin, Login};
pub use terminals::{COMMAND_COLS, COMMAND_ROWS, CommandEvent, TerminalOp};
pub(in crate::acp) use terminals::{Offer, Terminal, Terminals, env_len};
pub use tools::{MAX_OPEN_OUTPUTS, OpenOutput};
pub(in crate::acp) use usage::UsageFacts;
pub(super) use tools::{ToolBook, tool_index};
pub(in crate::acp) use own_calls::{MAX_OWN_CALL_ID, MAX_OWN_CALLS, OwnCall, OwnCalls, OwnStage, Resent};
pub use sent::{EntryLooked, SentCall, SentStore, ToLookAt, ToolAnswer};
pub use tools_server::{ENDPOINT_VARIABLE, TOKEN_VARIABLE, TOOL, ToolServer, ToolSupply, Tools, Which};
pub(in crate::acp) use tools_server::{LastCalls, MAX_LAST_CALLS, MAX_SERVER_NAME, Missing, Start as ToolStart, Starts, Told};

#[cfg(test)]
pub(super) use harness::{blocked_apart, check_children, over};
#[cfg(test)]
pub(super) use permission::pending_permissions;

/// How long a run of lines that aren't ACP messages may go without another
/// before its notice is written.
pub const BAD_RUN_QUIET: Duration = Duration::from_secs(1);

/// `MAX_LINE` in MiB, as the notices name it.
const MAX_LINE_MIB: usize = super::lines::MAX_LINE / (1024 * 1024);

/// An answer to one of Brindle's requests, as [`Step::response`] routes it
/// to its purpose's handler (OpenSpec change `agents-bounds-no-silent-loss`,
/// decision 3).
pub(super) enum Answer<'a> {
    /// A result, owned, so a decoder moves it.
    Result(Value),
    /// The agent's error.
    Error(&'a RpcError),
    /// An answer to this request arrived and couldn't be taken. It is never
    /// the agent's refusal (`railway R8`): each handler says the answer
    /// couldn't be read, and why.
    Unread(Unread),
}

/// Why an answer couldn't be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unread {
    /// Over `MAX_LINE`: its length.
    TooLong { len: u64 },
    /// An envelope with this id whose `result` and `error` don't read.
    BadShape,
}

impl Unread {
    /// What was wrong with the answer, after "its answer to …".
    pub(super) fn cause(self) -> String {
        match self {
            Self::TooLong { len } => format!("was {len} bytes, over the {MAX_LINE_MIB} MiB limit"),
            Self::BadShape => "isn't one Brindle can read".to_owned(),
        }
    }
}

/// The notice after a muted replay of `updates` updates.
fn muted_notice(updates: u64) -> String {
    let plural = if updates == 1 { "" } else { "s" };
    format!("conversation continued; the agent's replay of {updates} update{plural} wasn't shown")
}

/// The notice for the first unreadable background-work update of `kind`.
fn unread_background(kind: BackgroundKind) -> String {
    format!("the agent sent a {} update Brindle couldn't read; it was ignored", kind.name())
}

/// The kind of text entry a run of chunks grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    User,
    Agent,
    Thought,
    /// The agent's user-side text during a live turn (OpenSpec change
    /// `agents-ui-reference-gaps`, decision 1).
    Relayed,
}

/// What a user entry of a prompt holds beside its text: its attachments
/// (OpenSpec change `agents-prompt-context`), and whether the agent took it
/// into the turn it ran (`agents-prompt-ghost-text-send-now`, decision 9).
#[derive(Debug, Default)]
struct UserParts {
    attachments: Vec<Attachment>,
    steered: bool,
}

/// The chunk run in progress: chunks of `kind` append to `entry` (decision
/// 7); a chunk of another kind or another message, any other new entry or a
/// turn's end ends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub kind: RunKind,
    pub entry: EntryId,
    /// The message the chunks are of, once one said.
    pub message: Option<MessageMark>,
}

/// An open message's `messageId`, by its digest: only whether the next
/// chunk's is the same is asked (OpenSpec change
/// `agents-messaged-line-from-call`, decision 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageMark(pub(in crate::acp) u64);

impl MessageMark {
    /// FNV-1a, not the standard library's hasher: a checkpoint holds it, and
    /// the build that reads one may come from another toolchain.
    fn of(id: &str) -> Self {
        Self(brindle_remote_protocol::build_id::fnv1a(id.as_bytes()))
    }
}

/// One log's entry-making state, to read (OpenSpec change
/// `agents-air-background-work`, decision 3): its transcript, its chunk
/// run and its tool book. The main log's are the session's transcript and
/// its agent process's run and book.
pub(super) struct LogRef<'a> {
    pub(super) transcript: &'a Transcript,
    pub(super) run: Option<Run>,
    pub(super) book: &'a ToolBook,
}

/// One log's entry-making state, to change: what the code that makes
/// entries from chunks, tool calls, compactions and permission requests
/// writes to, the log its thread names.
pub(super) struct LogMut<'a> {
    pub(super) transcript: &'a mut Transcript,
    pub(super) run: &'a mut Option<Run>,
    pub(super) book: &'a mut ToolBook,
}

/// A run of lines that weren't ACP messages, not yet written as a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadRun {
    pub lines: u64,
    /// When the last of them came.
    pub last: Instant,
}

/// What a session keeps of one agent process, which a respawn resets
/// whole: its stdout's line in progress, its chunk run, its run of bad
/// lines and its tool calls and outputs by the agent's ids. The request
/// ids (`Rpc`) go on across processes, so they aren't here.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::acp) struct Process {
    pub(in crate::acp) lines: Lines,
    pub(in crate::acp) run: Option<Run>,
    pub(in crate::acp) bad: Option<BadRun>,
    /// The tool calls and open outputs by the agent's ids.
    pub(in crate::acp) book: ToolBook,
    /// Whether this agent sent ACP's own predicted prompt
    /// (`agents-air-extensions`, decision 8): from then on its `_meta`
    /// form is ignored. Not checkpointed.
    pub(in crate::acp) standard_seen: StandardSeen,
    /// When the agent's own turn was last stopped (`agents-stop-own-turn`,
    /// decision 6). Not checkpointed.
    pub(in crate::acp) own_stop: OwnStop,
}

/// Whether an agent process sent ACP's own `prompt_suggestions_update`
/// (`agents-air-extensions`, decision 8). Never checkpointed: after a core
/// restart a `_meta` form read before the next standard update carries the
/// same text as it, so nothing shows twice. Always equal, as `DiffMemo` is,
/// so a restored session equals the live one it came from.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::acp) struct StandardSeen(pub(in crate::acp) bool);

impl PartialEq for StandardSeen {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Process {
    /// A new session's process, whose stdout hasn't been read yet.
    pub(in crate::acp) fn new() -> Self {
        Self::starting_at(EntryId::FIRST)
    }

    /// A process whose first entry will be `epoch` (OpenSpec change
    /// `agents-checkpoint-deltas`, decision 2): the log's next id when it
    /// is respawned.
    pub(in crate::acp) fn starting_at(epoch: EntryId) -> Self {
        Self {
            lines: Lines::new(),
            run: None,
            bad: None,
            book: ToolBook::starting_at(epoch),
            standard_seen: StandardSeen::default(),
            own_stop: OwnStop::default(),
        }
    }
}

/// One agent session's ACP state: its log, its JSON-RPC bookkeeping, its
/// agent process's state and the rest of what `step` keeps. The
/// checkpoint (`acp::checkpoint`) encodes it whole.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentSession {
    pub(super) transcript: Transcript,
    pub(super) rpc: Rpc,
    pub(super) process: Process,
    pub(super) phase: Phase,
    /// The absolute directory `session/new` is given.
    pub(super) cwd: String,
    /// How the host writes directories, which a list's conversations are
    /// compared in (OpenSpec change `directory-normalization`, decision
    /// 5). The host's, never checkpointed: a core that adopts the session
    /// runs on the same host and gives its own.
    pub(super) style: PathStyle,
    /// Brindle's version, for `initialize`'s `clientInfo`.
    pub(super) version: String,
    /// The login methods the agent's `initialize` advertised, in its order
    /// (`agents-login` decision 3), sent with every `LoginRequired`. The
    /// agent process's, not the phase's: replaced by each `initialize`
    /// answer, and read in [`Phase::Ready`] (after a prompt's `-32000`),
    /// which carries no greeting to hold them (OpenSpec change
    /// `agents-reducer-phase-flags`, decision 1).
    pub(super) methods: Vec<LoginMethod>,
    /// Whether the agent's `initialize` offered a list of its
    /// conversations (`agents-session-list` decision 2). The agent
    /// process's, as `methods` is: replaced by each `initialize` answer,
    /// and read in [`Phase::Ready`], which carries no greeting
    /// (`agents-reducer-phase-flags`, decision 1).
    pub(super) lists: bool,
    /// What the agent's `initialize` declared of AIR's session management
    /// (OpenSpec change `agents-air-session-management`, decision 2): its
    /// index, archive, rename and rewind. The agent process's, as `lists`
    /// is, checkpointed.
    pub(super) air: AgentAir,
    /// Whether the agent's `initialize` offered to fork a conversation
    /// (`sessionCapabilities.fork`, the same decision): the conversation's
    /// `fork`. Checkpointed.
    pub(super) forks: bool,
    /// The log's entries by the agent's message ids, and the placed
    /// cursors by theirs (`agents-air-session-management`, decision 3):
    /// trimmed with the log, checkpointed.
    pub(super) anchors: Anchors,
    /// Whether the agent's predicted next prompt is asked for and kept
    /// (OpenSpec change `agents-air-extensions`, decision 8): set by the
    /// spawn, a choice and a restart, checkpointed.
    pub(super) suggestions: Suggestions,
    /// How each held option is set, by its id (OpenSpec change
    /// `agents-commands`, decision 3): opaque here, compared whole and
    /// handed back to the dialect. Emptied with the options.
    pub(super) keys: BTreeMap<String, OptionKey>,
    /// The current value of each mode option as last in effect, by its id,
    /// kept across a stop (decision 12), so a run whose first list is in
    /// another mode says so.
    pub(super) modes: BTreeMap<String, String>,
    /// Where the session keeps attached text (OpenSpec change
    /// `agents-prompt-context`): set by the core's shell at the spawn,
    /// checkpointed whole.
    pub(super) store: Store,
    /// Where the copies of the files its agent sent are kept (OpenSpec
    /// change `agents-sent-files`, decision 2), beside the store above and
    /// never named to the agent: set by the core's shell, checkpointed
    /// whole. None in a session from before copies, until a core adopts it.
    pub(super) sent_store: Option<SentStore>,
    /// What the agent takes in a prompt, from its `initialize`: read again
    /// from each agent a continue starts (design decision 13).
    pub(super) prompts: PromptSupport,
    /// Whether the agent takes the store's directory into its session's
    /// scope (`sessionCapabilities.additionalDirectories`, decision 6).
    pub(super) directories: bool,
    /// Whether the agent closes a conversation it is asked to
    /// (`sessionCapabilities.close`; OpenSpec change `agents-clear-rename`,
    /// decision 3): a clear then closes the conversation it left. Read
    /// again from each agent a start or restart spawns, checkpointed.
    pub(super) closes: bool,
    /// A clear taken during a turn, waiting for the cancelled prompt's
    /// answer (OpenSpec change `agents-clear-rename`, decision 3): the
    /// turn's end opens the new conversation. Checkpointed.
    pub(super) pending_clear: bool,
    /// The kept texts the session's prompts name, read by the core's shell
    /// before each step that may send one (decision 6); never
    /// checkpointed. One missing here is missing from the store. Kept as
    /// sent, and cleaned when embedded (`agents-prompt-images`, decision
    /// 3).
    pub texts: BTreeMap<AttachmentId, String>,
    /// The kept images the session's prompts name, as base64, read and
    /// encoded by the core's shell beside [`Self::texts`]
    /// (`agents-prompt-images`, decision 5); never checkpointed.
    pub images: BTreeMap<AttachmentId, String>,
    /// The starting values not yet set (OpenSpec change
    /// `agents-option-defaults`): set once `session/new` answers, before
    /// the agent is ready, and emptied, set or not, once any conversation
    /// of the session is ready.
    pub(super) starting: Vec<StartingOption>,
    /// The conversation's option values as last in effect while it was
    /// open (OpenSpec change `agents-option-restore`, decision 5), kept
    /// across a stop and set back by a continue of it.
    pub(super) kept: Vec<KeptValue>,
    /// The kept values a continue hasn't set back yet (decision 11):
    /// filled at the continue's answer, emptied as each is set back or
    /// said, and when the agent stops.
    pub(super) restoring: Vec<KeptValue>,
    /// The conversation whose [`Self::kept`] values a client brought to
    /// this session (OpenSpec change `agents-option-restore-fresh`,
    /// decision 4): a continue answered in it sets them back, each said as
    /// the client's. Set only with values, by `SPAWN_AGENT`'s conversation
    /// or an `AGENT_CHOOSE`, and cleared once the agent is first ready or
    /// a new conversation opens. Checkpointed while set.
    pub(super) brought: Option<String>,
    /// The terminals the agent is offered and created (OpenSpec change
    /// `agents-client-terminals`).
    pub(super) terminals: Terminals,
    /// The plans a client dismissed, by id, as they were (OpenSpec change
    /// `agents-plans`, decision 4): one the agent sends unchanged stays
    /// away. Counted within `PLANS_LIMIT`, checkpointed.
    pub(super) dismissed: BTreeMap<String, Plan>,
    /// The plan ids whose appended text had nowhere to go and was warned
    /// about (OpenSpec change `agents-air-codex`, decision 6), so each is
    /// warned about once until a whole plan of that id is kept or removed.
    /// At most `MAX_UNPLACED_PLANS`, each within `MAX_PLAN_ID`; not
    /// checkpointed, so a restart may warn once more.
    pub(super) unplaced: BTreeSet<String>,
    /// The background-work update kinds an unreadable one of was warned
    /// about (OpenSpec change `agents-air-background-work`, decision 14),
    /// so each is warned about once a session; not checkpointed, so a
    /// restart may warn once more, as `unplaced`.
    pub(super) unread_background: BTreeSet<BackgroundKind>,
    /// The subagents' child sessions and logs (OpenSpec change
    /// `agents-air-background-work`, decision 3); their records are the
    /// main transcript's.
    pub(super) children: Children,
    /// The background tasks' ids in the order they ended, oldest first
    /// (decision 7): the task a new one's room is made from.
    pub(super) task_ends: Vec<String>,
    /// The plan files ExitPlanMode named, by its tool call id, oldest
    /// first (decision 11): a Markdown plan `plan-mode:<call>` with no
    /// path takes its call's. At most [`MAX_PLAN_FILES`](crate::acp::limits::MAX_PLAN_FILES).
    pub(super) plan_files: VecDeque<(String, String)>,
    /// The `updatedAt` of the goal snapshot last applied, when it carried
    /// one (decision 12): an earlier one is ignored (B12).
    pub(super) goal_updated: Option<u64>,
    /// Whose files beside the agent the server reads (OpenSpec change
    /// `agents-usage-codex`, decision 2): from the name in each agent's
    /// `initialize` answer, read again at every start, checkpointed.
    pub(super) files_source: Option<Source>,
    /// Where each source keeps its files for this agent (Codex's sessions
    /// folder), resolved by the core's shell from the agent's environment
    /// at the spawn and each restart (decision 7), checkpointed. `None`
    /// until a spawn or restart resolved them (a state written before this
    /// change), which reads from the core's own home; a source absent from
    /// a resolved map has none, and reads nothing.
    pub(super) files_home: Option<BTreeMap<Source, String>>,
    /// The last entry left out of `files` for its size, by source, as a
    /// hash of its encoding (decision 6): the same one read again is
    /// nothing new, so it isn't counted or sent again. Memory only: a new
    /// core counts it once more.
    pub(super) files_omitted: BTreeMap<Source, u64>,
    /// What the usage ledger's reports name (OpenSpec change
    /// `agents-usage-ledger`, decisions 4 and 6): the agent process's run,
    /// the agent's name and title, and whether the conversation was
    /// continued. Checkpointed.
    pub(super) usage: UsageFacts,
    /// The slot the session's agent process gave it (OpenSpec change
    /// `agents-shared-process`, decision 4), whose range its request ids
    /// come from: none until it first joins one. Checkpointed.
    pub(super) slot: Option<share::Slot>,
    /// The process's stdout offset just past the last line routed to the
    /// session (decision 4): a core that adopts it feeds it the tail's lines
    /// from here on. Checkpointed.
    pub(super) stream: u64,
    /// The bytes its process takes before a prompt line must wait
    /// (decision 12), set by the core's shell from the connection before
    /// each step, as [`Self::texts`] is; never checkpointed.
    pub room: u64,
    /// Other sessions share its process (decision 10), set by the core's
    /// shell before each step as [`Self::room`] is; never checkpointed. A
    /// refused start is retried alone only while it is set, and the retry's
    /// process is exclusive, so it is retried once.
    pub others: bool,
    /// The agent's quota as its process last gave it (OpenSpec change
    /// `agents-quota-status`, decision 4), which a conversation opened
    /// later takes. Memory only: the conversation keeps its own.
    pub(super) quota: Option<QuotaSnapshot>,
    /// Its process's agent offered its quota (decision 6), set by the
    /// core's shell before each step as [`Self::room`] is; never
    /// checkpointed. Its other limit reports then go to the conversation
    /// only, not the ledger.
    pub quota_offered: bool,
    /// The login its agent process last reported (OpenSpec change
    /// `agents-billing-plan`, decision 1), which a conversation opened
    /// later takes: none once it joins a process, until that one says. Not
    /// in the checkpoint on its own: a session adopted with its process
    /// takes it back from its conversation.
    pub(super) login: Option<brindle_transcript::Login>,
    /// Brindle's own MCP server in the session (OpenSpec change
    /// `agents-mcp-server`): whether its starts name it, the tokens they
    /// gave, and the last calls. Checkpointed.
    pub(super) tools: Tools,
    /// The agent's calls of its tool that are held, by their structured
    /// names (decision 8). Checkpointed.
    pub(super) own_calls: OwnCalls,
    /// The user's permission rules (OpenSpec change
    /// `agents-permission-rules`), from [`Input::Rules`]. Never
    /// checkpointed: the core keeps them in the session's meta, and steps
    /// them in before it reads anything of the agent's.
    pub(super) rules: SessionRules,
    /// The worktrees of the repository that the session's directory is in
    /// (OpenSpec change `agents-rules-joined-commands`, decision 7), from
    /// [`Input::Worktrees`]. Never checkpointed: the core reads them again.
    pub(super) worktrees: Vec<String>,
    /// The requests that the rule editor may try a filter on (its decision
    /// 11). Never checkpointed: one that waits over a restart can't be tried
    /// on again.
    pub(super) kept_requests: KeptRequests,
    /// What was heard of the calls that run, beside what the log keeps
    /// (its decision 5). Checkpointed.
    pub(super) heard_calls: HeardCalls,
    /// What a start written by the next step may name (decision 3), its
    /// token fresh: set by the core's shell before a step that may write one
    /// ([`Self::may_start`]), none where the server can't be offered. Never
    /// checkpointed.
    pub tool_supply: Option<ToolSupply>,
    /// Whether its starts carry Brindle's instructions (OpenSpec change
    /// `agents-brindle-instructions`): from each agent's `initialize`
    /// answer. Checkpointed, since a start may be out.
    pub(super) instructions: Instructions,
}

/// Where a source keeps its files for an agent
/// ([`AgentSession::files_home`]; `agents-usage-codex`, decision 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesHome<'a> {
    /// No spawn or restart resolved it: a session adopted from a state
    /// written before this change. Read from the core's own home.
    Unresolved,
    /// Resolved from the agent's environment: the folder, or none (a
    /// relative `CODEX_HOME`, no home, or a path past `MAX_PATH` or not
    /// UTF-8), which reads nothing.
    Resolved(Option<&'a str>),
}

impl AgentSession {
    /// A session whose agent is being spawned in `cwd` (already absolute,
    /// decision 4), by Brindle at `version`, on a host that writes
    /// directories in `style`.
    pub fn new(cwd: String, version: String, style: PathStyle) -> Self {
        Self::starting(Start::New, cwd, version, style)
    }

    /// A new session whose agent is spawned to continue `conversation`,
    /// in the conversation's own directory, into a fresh log (a
    /// `SPAWN_AGENT` naming a conversation the server no longer had).
    pub fn continuing(conversation: Conversation, version: String, style: PathStyle) -> Self {
        let cwd = conversation.cwd.clone();
        let start = Start::Continue {
            conversation,
            log: Log::Fresh,
            origin: ContinueOrigin::Named,
        };
        Self::starting(start, cwd, version, style)
    }

    /// A new session whose agent, once initialized in `cwd`, waits for a
    /// client to choose a conversation (`SPAWN_AGENT`'s `start: "choose"`).
    pub fn choosing(cwd: String, version: String, style: PathStyle) -> Self {
        Self::starting(Start::Choose, cwd, version, style)
    }

    fn starting(start: Start, cwd: String, version: String, style: PathStyle) -> Self {
        Self {
            transcript: Transcript::new(),
            rpc: Rpc::new(),
            process: Process::new(),
            phase: Phase::Spawning { start },
            cwd,
            style,
            version,
            methods: Vec::new(),
            lists: false,
            air: AgentAir::default(),
            forks: false,
            anchors: Anchors::default(),
            suggestions: Suggestions::On,
            keys: BTreeMap::new(),
            modes: BTreeMap::new(),
            store: Store::default(),
            sent_store: None,
            prompts: PromptSupport::default(),
            directories: false,
            closes: false,
            pending_clear: false,
            texts: BTreeMap::new(),
            images: BTreeMap::new(),
            starting: Vec::new(),
            kept: Vec::new(),
            restoring: Vec::new(),
            brought: None,
            terminals: Terminals::default(),
            dismissed: BTreeMap::new(),
            unplaced: BTreeSet::new(),
            unread_background: BTreeSet::new(),
            children: Children::default(),
            task_ends: Vec::new(),
            plan_files: VecDeque::new(),
            goal_updated: None,
            files_source: None,
            files_home: None,
            files_omitted: BTreeMap::new(),
            usage: UsageFacts::default(),
            slot: None,
            stream: 0,
            room: EMPTY_ROOM,
            others: false,
            quota: None,
            quota_offered: false,
            login: None,
            tools: Tools::default(),
            own_calls: OwnCalls::default(),
            rules: SessionRules::default(),
            worktrees: Vec::new(),
            kept_requests: KeptRequests::default(),
            heard_calls: HeardCalls::default(),
            tool_supply: None,
            instructions: Instructions::default(),
        }
    }

    /// Whether the agent is given Brindle's MCP server, by the profile of
    /// the spawn or restart about to start it (`agents-mcp-server`,
    /// decision 7).
    pub fn set_tools(&mut self, wanted: bool) {
        self.tools = Tools::wanted(wanted);
    }

    /// Brindle's MCP server in the session.
    pub fn tools(&self) -> &Tools {
        &self.tools
    }

    /// The session joins an agent process under `slot` (OpenSpec change
    /// `agents-shared-process`, decision 5): its request ids move into the
    /// slot's range ([`Rpc::rebase`]). The core's shell calls it when it
    /// places the session, before [`Input::Joined`].
    pub fn join(&mut self, slot: share::Slot) {
        self.slot = Some(slot);
        self.rpc.rebase(slot);
    }

    /// Whether the session waits for its agent process (spawned, then
    /// greeted), to be stepped [`Input::Joined`] once its greeting is
    /// answered.
    pub fn joining(&self) -> bool {
        matches!(self.phase, Phase::Spawning { .. })
    }

    /// The slot of the process the session last joined.
    pub fn slot(&self) -> Option<share::Slot> {
        self.slot
    }

    /// The process's stdout offset just past the last line routed to the
    /// session.
    pub fn stream(&self) -> u64 {
        self.stream
    }

    /// The process's stdout up to `end`, a line's end, was routed: lines
    /// before it are never fed to the session again (decision 14).
    pub fn advance_stream(&mut self, end: u64) {
        self.stream = self.stream.max(end);
    }

    /// Whether a line routed by `key` is this session's (decision 4): an
    /// answer under its slot; a message naming its conversation, an
    /// announced subagent's session, or one a muted replay announced; a
    /// cancel of a request waiting on a person here; and a line every
    /// member counts.
    pub fn owns(&self, key: &RouteKey) -> bool {
        match key {
            RouteKey::Response(slot) => self.slot == Some(*slot),
            RouteKey::Session(id) => {
                self.conversation_id() == Some(id.as_str())
                    || self.children.thread(id).is_some()
                    || self.children.is_muted(id)
            }
            RouteKey::Cancel(id) => self.rpc.waits_on(id),
            RouteKey::Everyone => true,
            // The connection's own: each member gets its quota as
            // `Input::Quota` (`agents-quota-status`) and its login as
            // `Input::Login` (`agents-billing-plan`).
            RouteKey::Connection | RouteKey::Nobody => false,
        }
    }

    /// The ACP session the member holds, which a `session/close` names
    /// when it leaves a process others stay on (OpenSpec change
    /// `agents-shared-process`, decision 6).
    pub fn acp_session(&self) -> Option<&str> {
        self.conversation_id()
    }

    /// Whether its agent's greeting offered `session/close`.
    pub fn closes(&self) -> bool {
        self.closes
    }

    /// Whether a request to its agent waits for an answer that would end a
    /// turn: a prompt running, or one whose cancel the agent hasn't
    /// answered (decision 7, question 13). A change of Remote Control is
    /// one to the agent (`agents-remote-control`).
    pub fn unanswered(&self) -> bool {
        self.rpc.remote_control().is_some() || self.rpc.outgoing().values().any(|purpose| *purpose == Purpose::Prompt)
    }

    /// Whether it waits for the agent's answer to the `session/new` that
    /// names its conversation (a start, or a clear's): an update naming a
    /// session no member holds yet may be that conversation's (Copilot
    /// sends `available_commands_update` before its answer), so its
    /// process keeps such lines until the answer comes.
    pub fn creating(&self) -> bool {
        matches!(self.phase, Phase::Creating { .. })
    }

    /// The ACP session of the conversation, once known: the one whose
    /// updates are the log's own.
    fn conversation_id(&self) -> Option<&str> {
        match &self.phase {
            Phase::Ready { session: id }
            | Phase::Applying { session: id, .. }
            | Phase::Resuming {
                conversation: id, ..
            }
            | Phase::Loading {
                conversation: id, ..
            } => Some(id),
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => None,
        }
    }

    /// The run of the agent process now starting (OpenSpec change
    /// `agents-usage-ledger`, decision 4), from the ledger's counter: set
    /// by the core's shell at each start of an agent process
    /// (`SPAWN_AGENT`, `AGENT_RESTART`, and a restart the reducer asks
    /// for, such as a clear's).
    pub fn set_usage_run(&mut self, run: crate::usage::RunId) {
        self.usage.run = Some(run);
    }

    /// How the profile says its agent is paid for (`SPAWN_AGENT`'s and
    /// `AGENT_RESTART`'s `billing`; OpenSpec change `agents-billing-plan`,
    /// decision 2), for the costs reported from here on.
    pub fn set_billing(&mut self, billing: BillingSetting) {
        self.usage.billing = billing;
    }

    /// What [`Self::set_billing`] last set.
    pub fn billing(&self) -> BillingSetting {
        self.usage.billing
    }

    /// The run of the session's agent process, if one was set.
    pub fn usage_run(&self) -> Option<crate::usage::RunId> {
        self.usage.run
    }

    /// The agent's name as its `initialize` gave it (bounded), which the
    /// ledger keys its reports by; empty before it answered or when it
    /// sent none (OpenSpec change `agents-usage-antigravity`, decision 5).
    pub fn usage_agent(&self) -> &str {
        &self.usage.agent
    }

    /// Agent `fake`'s session ready in conversation `s1`, for the core's
    /// tests.
    #[cfg(test)]
    pub fn ready_for_test() -> AgentSession {
        harness::Agent::ready().s
    }

    /// Where each source keeps its files for this agent, as the core's
    /// shell resolved them from its environment (`agents-usage-codex`,
    /// decision 7): set at the spawn and each restart.
    pub fn set_files_home(&mut self, homes: BTreeMap<Source, String>) {
        self.files_home = Some(homes);
    }

    /// Where `source` keeps its files for this agent.
    pub fn files_home(&self, source: Source) -> FilesHome<'_> {
        match &self.files_home {
            None => FilesHome::Unresolved,
            Some(homes) => FilesHome::Resolved(homes.get(&source).map(String::as_str)),
        }
    }

    /// This session with the starting values `starting` for a new
    /// conversation (`SPAWN_AGENT`'s `options`).
    pub fn with_starting(self, starting: Vec<StartingOption>) -> Self {
        Self { starting, ..self }
    }

    /// This session with the values `kept` a client brought for the
    /// conversation `conversation` it continues (`SPAWN_AGENT`'s
    /// `conversation.kept`; OpenSpec change `agents-option-restore-fresh`,
    /// decision 4), set back once the agent answers the continue.
    pub fn bringing(self, conversation: &str, kept: Vec<KeptValue>) -> Self {
        let brought = (!kept.is_empty()).then(|| conversation.to_owned());
        Self { kept, brought, ..self }
    }

    /// Whether the agent's predicted next prompt is asked for and kept
    /// (`SPAWN_AGENT`'s, `AGENT_CHOOSE`'s and `AGENT_RESTART`'s
    /// `suggestions`; OpenSpec change `agents-air-extensions`, decision 8):
    /// the next start or continue the session sends asks as it says. The
    /// agent's own setting changes only with that request, since ACP can't
    /// change it in a running session.
    pub fn set_suggestions(&mut self, suggestions: Suggestions) {
        self.suggestions = suggestions;
    }

    /// The kept texts and images user entry `entry` names: what the core's
    /// shell reads into [`AgentSession::texts`] and [`AgentSession::images`]
    /// before it steps an `AGENT_RETRY` of it (`agents-air-extensions`,
    /// decision 13). None for any other entry.
    // Read by the core's `AGENT_RETRY` from task 5.6 of
    // `agents-air-extensions` on.
    #[allow(dead_code)]
    pub fn entry_texts(&self, entry: EntryId) -> Vec<AttachmentId> {
        self.transcript
            .entry(entry)
            .map(|entry| attach::kept_ids(entry.attachments()).collect())
            .unwrap_or_default()
    }

    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    /// Subagent thread `thread`'s log, which a watch pages and a thread's
    /// fetch reads (OpenSpec change `agents-air-background-work`, decision
    /// 14); `None` when no record names the thread: never announced, or
    /// forgotten by a clear.
    pub fn thread_log(&self, thread: ThreadId) -> Option<&Transcript> {
        self.transcript.child(thread)?;
        self.children.log(thread).map(|log| &log.transcript)
    }

    /// Where the session keeps attached text.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The store, for the core's shell to set at the spawn and take ids
    /// from at an attach.
    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    /// The kept texts and images the queue slot's prompt names: what the
    /// core's shell keeps read in [`AgentSession::texts`] and
    /// [`AgentSession::images`] beside a prompt's own.
    pub fn slot_texts(&self) -> Vec<AttachmentId> {
        attach::kept_ids(self.transcript.slot().attachments()).collect()
    }

    /// The queue slot's prompt's attachments.
    pub fn slot_attachments(&self) -> &[brindle_transcript::Attachment] {
        self.transcript.slot().attachments()
    }

    /// Every kept text the log's entries and the queue slot name: what the
    /// store keeps while the session lives (decision 4).
    pub fn referenced(&self) -> std::collections::BTreeSet<AttachmentId> {
        self.transcript
            .entries()
            .flat_map(|(_, entry)| attach::kept_ids(entry.attachments()))
            .chain(self.slot_texts())
            .collect()
    }

    /// Whether the agent has ended (exited, or lost with its holder) and
    /// its conversation can be continued: the agent gave an ACP session,
    /// offered `session/load` or `session/resume`, and didn't fail its
    /// start (a failed start, a continue's included, stays `Failed`).
    pub fn continuable(&self) -> bool {
        let ended = self.has_ended();
        let agent_ended = match self.transcript.agent() {
            AgentState::Exited { .. } | AgentState::Lost { .. } => true,
            AgentState::Starting { .. }
            | AgentState::Ready { .. }
            | AgentState::LoginRequired { .. }
            | AgentState::LoggingIn { .. }
            | AgentState::Failed { .. }
            | AgentState::Choosing { .. } => false,
        };
        ended
            && agent_ended
            && self
                .transcript
                .conversation()
                .is_some_and(|conversation| conversation.continuation.continuable())
    }

    /// Whether the agent's end (its exit, or its loss with its holder) has
    /// been stepped: a replay of the log then ends with it (OpenSpec change
    /// `agents-process-lifecycle`, decision 7).
    pub fn has_ended(&self) -> bool {
        match self.phase {
            Phase::Exited | Phase::Lost => true,
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken => false,
        }
    }

    /// Whether the agent runs and waits for a login (`agents-login`): an
    /// `AGENT_RESTART` is taken then, as well as once it has ended.
    pub fn needs_login(&self) -> bool {
        matches!(self.phase, Phase::LoginRequired(_))
    }

    /// Whether its `authenticate` is out (`agents-login`): a step that
    /// leaves this phase other than for [`AgentSession::needs_login`]
    /// logged in, which the other members of its process waiting for a
    /// login are told (OpenSpec change `agents-shared-process`, decision 9).
    pub fn logging_in(&self) -> bool {
        matches!(self.phase, Phase::LoggingIn { .. })
    }

    /// Why it is hung up to start again, while it is (the core acts on
    /// [`Release::Restart`]'s, and logs this one).
    pub fn restarting(&self) -> Option<Restart> {
        match &self.phase {
            Phase::Restarting { restart, .. } => Some(*restart),
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => None,
        }
    }

    /// The stdout line in progress and the bytes fed, for the checkpoint.
    pub fn lines(&self) -> &Lines {
        &self.process.lines
    }

    // What the tests look at; the core sees a session through its
    // transcript and its lines.

    #[cfg(test)]
    pub fn rpc(&self) -> &Rpc {
        &self.rpc
    }

    #[cfg(test)]
    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The session's directory, which its conversation is opened or continued
    /// in.
    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// The worktrees that its permission rules go by, from
    /// [`Input::Worktrees`].
    pub fn worktrees(&self) -> &[String] {
        &self.worktrees
    }
}

/// What happened to an agent session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input<'a> {
    /// The session's agent process answered its greeting (OpenSpec change
    /// `agents-shared-process`, decision 5): with what `initialize`
    /// answered, the session goes on as that answer leads (`session/new`, a
    /// continue by what the greeting offers, or choosing); with the failed
    /// greeting's words, its start fails as a refused `initialize` did. A
    /// session not waiting for its process ([`Phase::Spawning`]) ignores
    /// it. No session sends `initialize`: its process's connection does
    /// (`acp::share`).
    Joined { greeted: Result<&'a Greeted, &'a str> },
    /// Bytes of the agent's stdout, as the holder sent them, or whole lines
    /// a shared process's connection routed to the session.
    Stdout(&'a [u8]),
    /// A line past `MAX_LINE` that the session's process's connection
    /// routed to it (decision 4), dropped as it came: its length, and what
    /// the scan read of its top level, counted or settled as one the
    /// session's own stdout held.
    TooLong { len: u64, head: Head },
    /// Another session of the same agent process logged in (decision 9):
    /// one waiting for a login starts as its own login's success would, as
    /// one account serves the process. Ignored unless the login is needed.
    Authenticated,
    /// The holder's tail was truncated in an adoption (decision 11): the
    /// bytes fed next follow a gap.
    OutputLost,
    /// The agent's process ended (`EXITED`), with the stderr tail the
    /// holder sent before it (`STDERR_TAIL`, at most 16 KiB).
    Exited { code: Option<i32>, stderr: &'a [u8] },
    /// The agent process this session shared ended without Brindle ending
    /// it (OpenSpec change `agents-shared-process`, decision 6): stepped
    /// right after its [`Input::Exited`], `message` names the other zones
    /// that stopped with it, as a notice after the exit's.
    SharedEnd { message: &'a str },
    /// The agent's holder ended while the core ran, and the agent with it:
    /// as [`Input::Exited`], but the agent is `Lost` with `message`.
    Lost { message: &'a str },
    /// `AGENT_RESTART`: the agent ended and is spawned again to continue
    /// its conversation in this log. Refused unless
    /// [`AgentSession::continuable`], or the agent needs a login
    /// ([`Phase::LoginRequired`]): then it is hung up first
    /// ([`Phase::Restarting`]), and stepped again once it has exited.
    Restart,
    /// A command from the client that has the session attached.
    Command(Command),
    /// Handling this session failed in the core (a panic caught around
    /// `step`, decision 13): its ACP handling stops, with this reason.
    Fault { reason: String },
    /// What the command the server runs for terminal `terminal` did
    /// (OpenSpec change `agents-client-terminals`).
    Terminal {
        terminal: &'a str,
        event: CommandEvent<'a>,
    },
    /// The session was adopted by a new core, which ended the commands the
    /// last one ran for it (decision 5): their waiting requests are
    /// answered.
    TerminalsLost,
    /// The session was adopted from a checkpoint that still awaited these
    /// requests, whose entries an earlier core's clear or rewind had cut
    /// from the log: each is answered cancelled.
    CutUnanswered(Vec<Cancelled>),
    /// Time passed (at the [`Output::wake`] asked for).
    Tick,
    /// What the core's shell read of ACP session `session` from `source`'s
    /// files beside the agent, for an [`Output::read`] (OpenSpec change
    /// `agents-usage-codex`, decision 6): the source's whole entry in the
    /// conversation's `files`.
    Files {
        source: Source,
        session: &'a str,
        value: Map<String, Value>,
    },
    /// The agent's quota, as its process's connection last read it
    /// (OpenSpec change `agents-quota-status`, decision 4): the
    /// conversation takes it, now or once it opens. Stepped for every
    /// member at each new snapshot, and for a member joining a process
    /// that holds one.
    Quota(&'a QuotaSnapshot),
    /// The login the agent process reported (OpenSpec change
    /// `agents-billing-plan`, decision 1), as its connection last read it:
    /// stepped as [`Input::Quota`] is.
    Login(&'a brindle_transcript::Login),
    /// The conversation's total cost as the host's usage ledger now counts
    /// it (`agents-billing-plan`, decision 6): stepped once a report
    /// changed it, and when the conversation opens.
    Spent(Vec<brindle_transcript::SpentCost>),
    /// The process of Brindle's MCP server that was given `token` is there
    /// (OpenSpec change `agents-mcp-server`, decision 4).
    ToolSeen { token: &'a ToolToken },
    /// The files of a call of its tool were looked at (decisions 5 and 10):
    /// answered in [`Output::tool`].
    ToolSent(SentCall<'a>),
    /// The files of entries shown as still to be looked at were
    /// ([`AgentSession::to_look_at`]): every one that is done now in one
    /// step, since each step that completes any makes a checkpoint.
    ToolLooked(Vec<EntryLooked>),
    /// What became of the session's permission rules (OpenSpec change
    /// `agents-permission-rules`, decision 8): stepped before anything else
    /// at a start and an adoption.
    Rules(RulesInput<'a>),
    /// The worktrees of the session's repository, read again: whole paths,
    /// each named by both of its sides (OpenSpec change
    /// `agents-rules-joined-commands`, decision 7). They count from the next
    /// request on.
    Worktrees(&'a [String]),
}

/// A read of the agent's own files the core's shell runs for the reducer
/// (OpenSpec change `agents-usage-codex`, decision 4): `source`'s files
/// of ACP session `session`, whose conversation works in `cwd` (Claude's
/// transcript is in a folder named for it; `agents-usage-ledger`, decision
/// 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRequest {
    pub source: Source,
    pub session: String,
    pub cwd: String,
}

/// A client's command for an agent session (client protocol 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `AGENT_PROMPT`, with its attachments in the client's order, a text
    /// one already kept by the core under its id (OpenSpec change
    /// `agents-prompt-context`).
    Prompt {
        text: String,
        attachments: Vec<Attachment>,
    },
    /// `AGENT_UNQUEUE`: discard the slot's prompt, waiting or held.
    Unqueue,
    /// `AGENT_RESEND`: send the held prompt again.
    Resend,
    /// `AGENT_SEND_NOW`: send the waiting prompt before the running turn
    /// ends (OpenSpec change `agents-prompt-ghost-text-send-now`, decision
    /// 3).
    SendNow,
    /// `AGENT_CANCEL`.
    Cancel,
    /// `AGENT_PERMISSION`: the chosen option's id, or `None` for cancelled.
    Answer {
        entry: EntryId,
        option: Option<String>,
    },
    /// `AGENT_PERMISSION` with a `thread`: the answer to a permission
    /// request in subagent `thread`'s log, whose entry ids are its own
    /// (OpenSpec change `agents-air-background-work`, decision 3).
    AnswerSubagent {
        thread: ThreadId,
        entry: EntryId,
        option: Option<String>,
    },
    /// `AGENT_LOGIN`: log in with the agent's method `method`
    /// (`agents-login` decision 4).
    Login { method: String },
    /// `AGENT_LIST` `req`: a page of the agent's conversations after
    /// `cursor`, answered in [`Output::listed`] (`agents-session-list`);
    /// the archived ones with `archived`, from an agent that serves AIR's
    /// index (`agents-air-session-management`, decision 8).
    List {
        req: RequestId,
        cursor: Option<String>,
        archived: bool,
    },
    /// `AGENT_CHOOSE`: continue `conversation` in the session's directory,
    /// or start a new one with none; `suggestions` as the choice says
    /// (OpenSpec change `agents-air-extensions`, decision 8); `kept` the
    /// values the client brought for the conversation (OpenSpec change
    /// `agents-option-restore-fresh`, decision 4).
    Choose {
        conversation: Option<String>,
        suggestions: Suggestions,
        kept: Vec<KeptValue>,
    },
    /// `AGENT_SET_OPTION`: set the session option `option` to `value`
    /// (OpenSpec change `agents-commands`, decision 4).
    SetOption { option: String, value: OptionValue },
    /// `AGENT_SET_TITLE`: name the conversation `title` (OpenSpec change
    /// `agents-session-info`, decision 8).
    SetTitle { title: String },
    /// `AGENT_DISMISS_PLAN`: put away plan `plan`, or every plan with none
    /// (OpenSpec change `agents-plans`, decision 4).
    DismissPlan { plan: Option<String> },
    /// `AGENT_RETRY`: send user entry `entry`'s text and attachments again
    /// as a new prompt (OpenSpec change `agents-air-extensions`, decision
    /// 13).
    Retry { entry: EntryId },
    /// `AGENT_CLEAR`: a new conversation with the running agent (OpenSpec
    /// change `agents-clear-rename`, decision 3).
    Clear,
    /// `AGENT_REPLY`: answer waiting question `entry` (OpenSpec change
    /// `agents-form-elicitation`, decision 5).
    Reply { entry: EntryId, reply: Reply },
    /// `AGENT_REWIND` `req`: rewind the conversation to before user entry
    /// `entry`, answered in [`Output::managed`] (OpenSpec change
    /// `agents-air-session-management`, decision 4).
    Rewind { req: RequestId, entry: EntryId },
    /// `AGENT_FORK` `req`: fork the conversation before user entry `entry`,
    /// or whole with none, answered in [`Output::managed`] (decision 5).
    Fork { req: RequestId, entry: Option<EntryId> },
    /// `AGENT_ARCHIVE` `req`: archive listed conversation `conversation`,
    /// or unarchive it when `archived` is false (decision 6).
    Archive {
        req: RequestId,
        conversation: String,
        archived: bool,
    },
    /// `AGENT_RENAME` `req`: give listed conversation `conversation` the
    /// title `title` (decision 7).
    Rename {
        req: RequestId,
        conversation: String,
        title: String,
    },
    /// `AGENT_STOP_TASK` `req`: stop background task `task` (OpenSpec
    /// change `agents-air-background-work`, decision 8).
    StopTask { req: RequestId, task: String },
    /// `AGENT_GOAL` `req`: `action` the agent's goal (decision 12).
    Goal { req: RequestId, action: GoalAction },
    /// `AGENT_REMOTE`: turn the agent's Remote Control on or off (OpenSpec
    /// change `agents-remote-control`, decision 4).
    RemoteControl { on: bool },
}

impl Command {
    /// A prompt of `text` alone.
    #[cfg(test)]
    pub fn prompt(text: impl Into<String>) -> Self {
        Self::Prompt {
            text: text.into(),
            attachments: Vec::new(),
        }
    }
}

/// Why a client's command was refused; its text is the `ERROR`'s, which
/// the core prefixes with the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    NotReady,
    LoginRequired,
    /// The agent can't be used: its start failed or its handling did.
    Failed {
        message: String,
    },
    Exited,
    /// The agent was lost with its holder.
    Lost,
    /// An `AGENT_RESTART` for an agent that is still running or starting.
    NotEnded,
    /// An `AGENT_RESTART` for an agent whose conversation can't be
    /// continued (none, neither offered, or a failed start).
    CannotContinue,
    AlreadyQueued,
    TooLong {
        len: usize,
    },
    NothingQueued,
    NoneHeld,
    /// An `AGENT_SEND_NOW` while the agent isn't ready, whose waiting prompt
    /// goes once it is (OpenSpec change `agents-prompt-ghost-text-send-now`,
    /// decision 3).
    SentOnceReady,
    /// An `AGENT_UNQUEUE` of a message given to the turn that still runs, or
    /// an `AGENT_CLEAR` while the agent hasn't answered about one (decision
    /// 4).
    WithTheAgent,
    NoSuchRequest {
        entry: EntryId,
    },
    AlreadyAnswered {
        entry: EntryId,
    },
    NoSuchOption {
        entry: EntryId,
        option: String,
    },
    /// An `AGENT_LOGIN` while the agent doesn't need a login.
    NoLoginNeeded,
    /// An `AGENT_LOGIN` while a login runs.
    AlreadyLoggingIn,
    /// An `AGENT_LOGIN` naming a method the agent didn't advertise.
    NoSuchMethod {
        method: String,
    },
    /// An `AGENT_LOGIN` naming a terminal method, which the client runs.
    RunByClient {
        method: String,
    },
    /// A prompt or resend while a login runs.
    LoggingIn,
    /// An `AGENT_CHOOSE` while the agent isn't choosing.
    NotChoosing,
    /// An `AGENT_LIST` of an agent that offers no list.
    NotOffered,
    /// An `AGENT_LIST` while another is awaited.
    ListBusy,
    /// An `AGENT_LIST` or `AGENT_CHOOSE` naming a cursor or conversation
    /// past its bound, in bytes.
    TooLongToList { what: &'static str, len: usize },
    /// An `AGENT_LIST` whose cursor isn't a [`list::ListCursor`] this
    /// session gave (OpenSpec change `agents-bounds-no-silent-loss`,
    /// decision 10).
    BadCursor,
    /// An `AGENT_CHOOSE` bringing values past the protocol's bounds, as
    /// `why` says ([`brought_refusal`]; OpenSpec change
    /// `agents-option-restore-fresh`, decision 7).
    KeptTooLarge { why: &'static str },
    /// An `AGENT_CHOOSE` bringing values with no conversation to continue.
    KeptWithoutConversation,
    /// An `AGENT_SET_OPTION` naming no option the agent offers.
    NoSuchSessionOption { id: String },
    /// An `AGENT_SET_OPTION` with a choice the option doesn't list, or the
    /// wrong kind of value (`value` as text).
    ChoiceNotOffered { id: String, value: String },
    /// An `AGENT_SET_OPTION` while an earlier set awaits its answer.
    OptionBusy,
    /// An `AGENT_SET_TITLE` for an agent that takes no title.
    TitleNotOffered,
    /// An `AGENT_SET_TITLE` whose title cleans to nothing.
    NoTitle,
    /// An `AGENT_SET_TITLE` while an earlier rename awaits its answer.
    TitleBusy,
    /// The agent is started again after its login: what was out to the
    /// one hung up is closed (OpenSpec change `agents-process-lifecycle`,
    /// decision 1).
    Restarted,
    /// A prompt with more than `MAX_ATTACHMENTS` attachments (OpenSpec
    /// change `agents-prompt-context`).
    TooManyAttachments { count: usize },
    /// A prompt linking a path past `MAX_PATH` bytes, which can't be cut.
    PathTooLong { len: usize },
    /// A prompt with an attachment whose place is past its text or inside a
    /// character (OpenSpec change `agents-prompt-paste-attachment`,
    /// decision 6).
    BadPlace { at: u64 },
    /// A prompt whose images together pass `PROMPT_IMAGES` (OpenSpec
    /// change `agents-prompt-images`, decision 4).
    TooManyImageBytes { bytes: u64 },
    /// An `AGENT_DISMISS_PLAN` naming a plan the session doesn't hold, or,
    /// with none named, while it holds none (`agents-plans`).
    NoSuchPlan { id: Option<String> },
    /// An `AGENT_RETRY` naming an entry that isn't a user entry the log
    /// holds (`agents-air-extensions`, decision 13).
    NotAPrompt { entry: EntryId },
    /// An `AGENT_RETRY` while a turn runs.
    TurnRunning,
    /// An `AGENT_CLEAR` while a clear is under way (`agents-clear-rename`).
    ClearBusy,
    /// An `AGENT_CLEAR` while the agent starts or opens its conversation.
    ClearNotReady,
    /// An `AGENT_REPLY` naming an entry that isn't a question
    /// (`agents-form-elicitation`, decision 5).
    NotAQuestion { entry: EntryId },
    /// An `AGENT_REPLY` to a question no longer waiting.
    AlreadyReplied { entry: EntryId },
    /// An `AGENT_REPLY` whose values `form::check` refuses, at the first
    /// failing field.
    BadReply {
        entry: EntryId,
        field: String,
        problem: FieldProblem,
    },
    /// An `AGENT_REWIND` or `AGENT_FORK` while a turn runs or a prompt
    /// waits (OpenSpec change `agents-air-session-management`, decisions 4
    /// and 5): Brindle never cancels a turn for them.
    StopTurnFirst,
    /// An `AGENT_REWIND` or `AGENT_FORK` while a rewind, clear or fork is
    /// out.
    ManageBusy,
    /// An `AGENT_REWIND` of an agent that didn't declare `sessionRewind`.
    RewindNotOffered,
    /// An `AGENT_REWIND` naming an entry with no point that allows it.
    NoRewindPoint { entry: EntryId },
    /// An `AGENT_FORK` of a conversation the agent can't fork.
    ForkNotOffered,
    /// An `AGENT_FORK` naming an entry with no point that allows it.
    NoForkPoint { entry: EntryId },
    /// An archived `AGENT_LIST` of an agent without AIR's index (decision
    /// 8).
    ArchivedNotOffered,
    /// An `AGENT_ARCHIVE` of an agent that doesn't archive (decision 6).
    ArchiveNotOffered,
    /// An `AGENT_RENAME` of an agent that doesn't rename listed
    /// conversations (decision 7).
    RenameNotOffered,
    /// An `AGENT_ARCHIVE` naming the session's own conversation.
    ArchiveOwn,
    /// An `AGENT_RENAME` naming the session's own conversation, which
    /// `AGENT_SET_TITLE` renames.
    RenameOwn,
    /// An `AGENT_ARCHIVE` or `AGENT_RENAME` while another is out.
    ListedBusy,
    /// An `AGENT_STOP_TASK` naming a task the session doesn't hold
    /// (`agents-air-background-work`, decision 8).
    NoTask { task: String },
    /// An `AGENT_STOP_TASK` of a task that had already ended, by its name.
    TaskEnded { name: String },
    /// An `AGENT_STOP_TASK` of a task the agent didn't mark stoppable, by
    /// its name.
    TaskNotStoppable { name: String },
    /// An `AGENT_GOAL` while the agent holds no goal (decision 12).
    NoGoal,
    /// An `AGENT_GOAL` of an action the agent didn't advertise.
    GoalActionNotOffered { action: GoalAction },
    /// An `AGENT_REMOTE` of an agent that doesn't offer Remote Control
    /// (`agents-remote-control`, decision 4).
    RemoteNotOffered,
    /// An `AGENT_REMOTE` while the agent works.
    Working,
    /// A request that can't go beside a change of Remote Control that is
    /// out.
    RemoteChanging,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotReady => f.write_str("the agent isn't ready"),
            Self::LoginRequired => f.write_str("the agent needs a login"),
            Self::Failed { message } => write!(f, "the agent can't take prompts: {message}"),
            Self::Exited => f.write_str("the agent has exited"),
            Self::Lost => f.write_str("the agent was lost with its holder"),
            Self::NotEnded => f.write_str("the agent hasn't ended"),
            Self::CannotContinue => f.write_str("the agent can't continue this conversation"),
            Self::AlreadyQueued => f.write_str("a prompt is already queued"),
            Self::TooLong { len } => write!(
                f,
                "the prompt is {len} bytes, over the limit of {} KiB",
                MAX_PROMPT / 1024
            ),
            Self::NothingQueued => f.write_str("nothing is queued"),
            Self::NoneHeld => f.write_str("no prompt is held"),
            Self::SentOnceReady => f.write_str("the agent isn't ready; the queued message is sent once it is"),
            Self::WithTheAgent => {
                f.write_str("the queued message is with the agent, which hasn't said whether it took it")
            }
            Self::NoSuchRequest { entry } => {
                write!(f, "entry {entry} isn't a permission request")
            }
            Self::AlreadyAnswered { entry } => {
                write!(f, "permission request {entry} was already answered")
            }
            Self::NoSuchOption { entry, option } => {
                write!(
                    f,
                    "permission request {entry} doesn't offer option {option:?}"
                )
            }
            Self::NoLoginNeeded => f.write_str("the agent isn't waiting for a login"),
            Self::AlreadyLoggingIn => f.write_str("a login is already running"),
            Self::NoSuchMethod { method } => {
                write!(f, "the agent offers no login method {method:?}")
            }
            Self::RunByClient { method } => write!(
                f,
                "login method {method:?} runs in a terminal, which Brindle opens"
            ),
            Self::LoggingIn => f.write_str("the agent is logging in"),
            Self::NotChoosing => f.write_str("the agent isn't choosing"),
            Self::NotOffered => f.write_str(brindle_remote_protocol::client::LIST_NOT_OFFERED),
            Self::ListBusy => f.write_str("a list of conversations is already being answered"),
            Self::TooLongToList { what, len } => write!(f, "the {what} is {len} bytes, over the limit"),
            Self::BadCursor => f.write_str("the cursor isn't one this session gave"),
            Self::KeptTooLarge { why } => f.write_str(why),
            Self::KeptWithoutConversation => {
                f.write_str("values belong to a continued conversation, and a new one was chosen")
            }
            Self::NoSuchSessionOption { id } => write!(f, "the agent offers no option {id:?}"),
            Self::ChoiceNotOffered { id, value } => {
                write!(f, "option {id:?} offers no choice {value:?}")
            }
            Self::OptionBusy => {
                f.write_str("an earlier change of an option hasn't been answered yet")
            }
            Self::TitleNotOffered => f.write_str("the agent can't take a title"),
            Self::NoTitle => f.write_str("the title is blank"),
            Self::TitleBusy => {
                f.write_str("an earlier rename of the conversation hasn't been answered yet")
            }
            Self::Restarted => f.write_str("the agent is started again after its login"),
            Self::TooManyAttachments { count } => write!(
                f,
                "a prompt takes at most {} attachments, not {count}",
                brindle_transcript::MAX_ATTACHMENTS
            ),
            Self::PathTooLong { len } => write!(
                f,
                "an attached path is {len} bytes, over the limit of {}",
                brindle_transcript::MAX_PATH
            ),
            Self::BadPlace { at } => brindle_transcript::BadPlace { at: *at }.fmt(f),
            Self::TooManyImageBytes { bytes } => write!(
                f,
                "the prompt's images are {bytes} bytes together, over the limit of {} ({} MiB)",
                brindle_transcript::PROMPT_IMAGES,
                brindle_transcript::PROMPT_IMAGES / (1024 * 1024)
            ),
            Self::NoSuchPlan { id: Some(id) } => write!(f, "the session has no plan {id:?}"),
            Self::NoSuchPlan { id: None } => f.write_str("the session has no plan"),
            Self::NotAPrompt { entry } => write!(f, "entry {entry} isn't a prompt the log holds"),
            Self::TurnRunning => f.write_str("a turn is running"),
            Self::ClearBusy => f.write_str("a clear is under way"),
            Self::ClearNotReady => f.write_str("the agent isn't ready to start a new conversation"),
            Self::NotAQuestion { entry } => write!(f, "entry {entry} isn't a question"),
            Self::AlreadyReplied { entry } => write!(f, "question {entry} was already answered"),
            Self::BadReply {
                entry,
                field,
                problem,
            } => write!(f, "question {entry}: field `{field}` {problem}"),
            Self::StopTurnFirst => f.write_str("stop the agent's turn first"),
            Self::ManageBusy => f.write_str("a rewind, clear or fork is under way"),
            Self::RewindNotOffered => f.write_str("the agent can't rewind conversations"),
            Self::NoRewindPoint { .. } => f.write_str("this message can't be rewound to"),
            Self::ForkNotOffered => f.write_str("the agent can't fork conversations"),
            Self::NoForkPoint { .. } => f.write_str("this message can't be forked from"),
            Self::ArchivedNotOffered => f.write_str("the agent can't list archived conversations"),
            Self::ArchiveNotOffered => f.write_str("the agent can't archive conversations"),
            Self::RenameNotOffered => f.write_str("the agent can't rename its conversations"),
            Self::ArchiveOwn => f.write_str("close its zone first"),
            Self::RenameOwn => f.write_str("rename the session's own conversation in its zone"),
            Self::ListedBusy => {
                f.write_str("an earlier archive or rename of a conversation hasn't been answered yet")
            }
            Self::NoTask { task } => write!(f, "no background task {task}"),
            Self::TaskEnded { name } => write!(f, "\"{name}\" had already ended"),
            Self::TaskNotStoppable { name } => write!(f, "the agent can't stop \"{name}\""),
            Self::NoGoal => f.write_str("the agent has no goal"),
            Self::GoalActionNotOffered { action } => {
                write!(f, "the agent doesn't take a goal {}", action.name())
            }
            Self::RemoteNotOffered => f.write_str("the agent has no Remote Control"),
            Self::Working => f.write_str("the agent is working"),
            Self::RemoteChanging => f.write_str("Remote Control is changing; try again once it has"),
        }
    }
}

/// Why the core checkpoints now (decision 11's moments that the reducer
/// sees; `policy::agent_checkpoint_due` decides with the rest).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The agent became ready or needs a login: the session id is known.
    Started,
    /// A request is about to be written ([`Output::stdin`]): its id, and a
    /// prompt's user entry, reach the holder ahead of its bytes.
    BeforeRequest,
    TurnEnded,
    QueueChanged,
    /// A permission request arrived, or was answered.
    Permission,
    /// A form arrived as a question, or was answered (OpenSpec change
    /// `agents-form-elicitation`, decision 8).
    Question,
    /// The agent's own turn started, was stopped or ended (decision 14).
    AgentTurn,
    /// The agent stopped being usable: it failed or exited.
    Stopped,
    /// A login's state changed: it succeeded, failed or was cancelled
    /// (`agents-login` decision 15).
    Login,
    /// The server answered one of the agent's requests itself: the line it
    /// read reaches the holder, as consumed, ahead of the answer's bytes
    /// (`agents-process-lifecycle` decision 8).
    Answered,
    /// A client dismissed a plan: the record that keeps it away survives a
    /// restart (OpenSpec change `agents-plans`, decision 12).
    Dismissed,
    /// What the server read beside the agent changed the conversation
    /// (OpenSpec change `agents-usage-codex`): kept through a core restart
    /// that follows, as the turn's end before it was.
    Read,
    /// A rewind was answered (OpenSpec change
    /// `agents-air-session-management`, decision 4): the cut, or the
    /// refusal that leaves the log, and the rewind no longer out.
    Rewound,
    /// Brindle's file tool said it is there, or files it sent were answered
    /// for or looked at (OpenSpec change `agents-mcp-server`, decision 5):
    /// kept ahead of the call's answer, so a new core answers it the same.
    Tools,
    /// The agent answered a change of Remote Control (OpenSpec change
    /// `agents-remote-control`, decision 6), or the person stopped one.
    RemoteControl,
    /// The session's permission rules were replaced by others (OpenSpec
    /// change `agents-permission-rules`, decision 9): the notice that says so
    /// outlasts the core.
    Rules,
}

impl Moment {
    /// The moment of two outputs taken as one, `later` after `earlier`:
    /// [`Moment::BeforeRequest`] from either side, since a request's bytes
    /// must not reach the agent before its checkpoint; else the later one,
    /// else the earlier one.
    pub fn wins(earlier: Option<Moment>, later: Option<Moment>) -> Option<Moment> {
        match (earlier, later) {
            (Some(Moment::BeforeRequest), _) | (_, Some(Moment::BeforeRequest)) => {
                Some(Moment::BeforeRequest)
            }
            (earlier, None) => earlier,
            (_, Some(later)) => Some(later),
        }
    }
}

/// Why a session lets its agent process go (OpenSpec change
/// `agents-shared-process`, decision 5). The core decides what each does
/// to the process: a process alone with the session is hung up, and a
/// shared one keeps serving its other members (decisions 6, 9, and 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Release {
    /// Its start failed (`refuse`): it is done with the process.
    End,
    /// It is to start again in a new process, for the reason given.
    Restart(Restart),
}

/// Why an agent hung up to start again in a new process (`types R1`):
/// carried by [`Phase::Restarting`] and [`Release::Restart`], and mapped to
/// what the core does by `policy::processes::restart_plan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    /// A login's restart (`agents-login` decision 8): its process retires
    /// (`agents-shared-process` decision 9), and the core starts it again
    /// once it has exited.
    Login,
    /// A clear the agent refused a second conversation for
    /// (`agents-clear-rename` decision 3), or a login's restart whose start
    /// was a clear: started at once, alone, with the clear's restart.
    Clear,
    /// A joiner the agent refused (`agents-shared-process` decision 10):
    /// started at once, alone, with its own start, the process serving the
    /// others on.
    Alone,
}

/// What the core does after a step, in this order: send `events` to the
/// attached client, checkpoint when `checkpoint` says so, then write
/// `stdin` to the agent, then let its process go when `release` says so.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    /// Already applied to the session's transcript.
    pub events: Vec<Event>,
    /// Already applied to a subagent's log, each with its thread (OpenSpec
    /// change `agents-air-background-work`, decision 3), for the thread's
    /// watchers.
    pub threads: Vec<(ThreadId, Event)>,
    /// The subagents' requests the main conversation is told of, and those
    /// settled (OpenSpec change `agents-breadcrumb-menus`, decision 4), for
    /// the attached client after `events`. In no log, so in no checkpoint:
    /// a restored session gives them again ([`AgentSession::asks`]).
    pub asks: Vec<Event>,
    pub stdin: Vec<u8>,
    /// The answer to a client's command or an [`Input::Restart`]; `None`
    /// for other inputs and for a cancel, which is never refused here.
    pub reply: Option<Result<(), Refused>>,
    pub checkpoint: Option<Moment>,
    /// The session lets its agent process go, and why (OpenSpec change
    /// `agents-shared-process`, decision 5).
    pub release: Option<Release>,
    /// When to step [`Input::Tick`].
    pub wake: Option<Instant>,
    /// The answer to a client's list (`agents-session-list`), when the
    /// agent answered it or it can no longer be.
    pub listed: Option<ListAnswer>,
    /// What to do with the agent's commands, in order, after its stdin
    /// (OpenSpec change `agents-client-terminals`).
    pub terminals: Vec<TerminalOp>,
    /// A read of the agent's own files to run (OpenSpec change
    /// `agents-usage-codex`, decision 4): asked when the session becomes
    /// ready and at each turn's end, for an agent whose files are read.
    pub read: Option<ReadRequest>,
    /// What the agent reported for the usage ledger, in order (OpenSpec
    /// change `agents-usage-ledger`, decision 6), for the core's shell to
    /// fold with the session's profile and the wall clock's day.
    pub usage: Vec<crate::usage::UsageReport>,
    /// The answers to clients' rewinds, forks, archives and renames, in
    /// order (OpenSpec change `agents-air-session-management`), when the
    /// agent answered them or they can no longer be.
    pub managed: Vec<Managed>,
    /// A prompt went out, starting a turn (OpenSpec change
    /// `agents-quota-status`, decision 4): the core's shell notes the time,
    /// by its clock, for the turn's end.
    pub turn_began: bool,
    /// A turn of the session's prompt ended: the core's shell steps its
    /// process's quota watch with when it began. When both are set, the
    /// end came first.
    pub turn_ended: bool,
    /// The answer to an [`Input::ToolSent`], for its tool process once the
    /// checkpoint is taken (OpenSpec change `agents-mcp-server`, decision
    /// 5).
    pub tool: Option<ToolAnswer>,
    /// The files of replayed calls of that tool to look at (decision 9):
    /// all of a load's at once when it is over, so that the newest can be
    /// first (`agents-sent-files`, decision 3), and one whose input came
    /// later by itself. An adopted session gives what a core before it left
    /// ([`AgentSession::to_look_at`]).
    pub look: Vec<ToLookAt>,
    /// What the core's log says of its agent and Brindle's instructions
    /// (OpenSpec change `agents-brindle-instructions`, decision 5): that a
    /// start in `stdin` carries them, or that the agent refused one.
    pub instructions: Option<String>,
    /// The stop the step took, for the core's log (OpenSpec change
    /// `agents-stop-own-turn`, decision 5).
    pub stop: Option<Stopped>,
    /// No permission rule allows a call of the conversation any more, since
    /// something its agent said was lost (OpenSpec change
    /// `agents-permission-rules`, decision 5), for the core's log.
    pub calls_in_doubt: bool,
}

/// The answer to a client's rewind, fork, archive or rename `req`: what it
/// came to, or why it failed, as the `ERROR`'s text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Managed {
    pub req: RequestId,
    pub result: Result<Settled, String>,
}

/// What a rewind, fork, archive or rename came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    /// It is done: `OK`.
    Done,
    /// A fork made conversation `id` in `cwd`, which the agent no longer
    /// holds: `AGENT_FORKED` (decision 5).
    Forked { id: String, cwd: String },
}

impl Output {
    /// This output and then `later`'s, as one: the events, thread events, asks, stdin,
    /// terminal operations, usage reports, managed answers and files to look at appended, the later reply, wake, list answer, tool answer and read (the earlier
    /// reply, list answer, tool answer and read when the later has none), the
    /// checkpoint by [`Moment::wins`], and a release from either, the
    /// later's when both have one.
    pub fn then(self, later: Output) -> Output {
        let Output {
            events,
            threads,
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
            tool,
            look,
            instructions,
            stop,
            calls_in_doubt,
        } = later;
        let mut both = self;
        both.events.extend(events);
        both.threads.extend(threads);
        both.asks.extend(asks);
        both.stdin.extend(stdin);
        both.terminals.extend(terminals);
        both.usage.extend(usage);
        both.managed.extend(managed);
        both.look.extend(look);
        Output {
            turn_began: both.turn_began || turn_began,
            turn_ended: both.turn_ended || turn_ended,
            reply: reply.or(both.reply),
            checkpoint: Moment::wins(both.checkpoint, checkpoint),
            release: release.or(both.release),
            wake,
            listed: listed.or(both.listed),
            read: read.or(both.read),
            tool: tool.or(both.tool),
            instructions: instructions.or(both.instructions),
            stop: stop.or(both.stop),
            calls_in_doubt,
            ..both
        }
    }
}

/// Steps `session` with one input.
pub fn step(session: &mut AgentSession, input: Input<'_>, now: Instant) -> Output {
    run(session, input, now, MAX_EVENT)
}

/// Stands in for a process's connection in tests outside the reducer's own
/// harness (OpenSpec change `agents-shared-process`, decision 4): the
/// greeting draws the session's next id, as its `initialize` did, so the
/// ids after it stay as they were, and `result` is its answer, read as the
/// connection reads it and stepped as [`Input::Joined`].
#[cfg(test)]
pub fn greeted(session: &mut AgentSession, result: Value, now: Instant) -> Output {
    session.rpc.skip_id();
    let read = Greeted::read(Answer::Result(result));
    let greeted = match &read {
        Ok(greeted) => Ok(greeted),
        Err(message) => Err(message.as_str()),
    };
    step(session, Input::Joined { greeted }, now)
}

/// [`step`] with the most one event may encode to as an argument, which
/// the tests lower to reach the emit guard (`testing R7`: no environment).
fn run(session: &mut AgentSession, input: Input<'_>, now: Instant, event_limit: usize) -> Output {
    let loading = session.replaying();
    let mut out = run_step(session, input, now, event_limit);
    // The files a load sends again wait for its end, however it ends.
    if session.replaying() {
        out.look.clear();
    } else if loading {
        out.look = session.to_look_at();
    }
    out
}

fn run_step(session: &mut AgentSession, input: Input<'_>, now: Instant, event_limit: usize) -> Output {
    let mut step = Step {
        asking: asks::waiting(&session.rpc),
        s: session,
        out: Output::default(),
        fault: None,
        now,
        event_limit,
        repeats: false,
        doubled: false,
    };
    let allowed_nothing = step.rules_allow_nothing_more();
    match input {
        Input::Joined { greeted } => step.joined(greeted),
        Input::Stdout(bytes) => step.stdout(bytes),
        Input::TooLong { len, head } => {
            if step.reading() {
                step.flush_bad();
                step.too_long(len, head);
            }
        }
        Input::Authenticated => {
            step.flush_bad();
            step.logged_in_elsewhere();
        }
        Input::OutputLost => {
            step.flush_bad();
            step.output_lost();
        }
        Input::Exited { code, stderr } => {
            step.flush_bad();
            step.exited(code, stderr);
        }
        Input::SharedEnd { message } => {
            step.notice(NoticeLevel::Warning, NoticeWeight::Normal, bound(clean(message)));
        }
        Input::Lost { message } => {
            step.flush_bad();
            step.lost(message);
        }
        Input::Restart => {
            step.flush_bad();
            let reply = step.restart();
            step.out.reply = Some(reply);
        }
        Input::Command(command) => {
            step.flush_bad();
            step.command(command);
        }
        Input::Fault { reason } => {
            step.flush_bad();
            step.fail(&reason);
        }
        Input::Terminal { terminal, event } => step.command_event(terminal, event),
        Input::TerminalsLost => step.terminals_lost(),
        Input::CutUnanswered(cut) => step.cut_unanswered(cut),
        Input::Tick => {
            step.tick();
            // A prompt waiting for its process's room goes once there is
            // room (`agents-shared-process`, decision 12).
            step.send_waiting();
        }
        Input::Files { source, session, value } => {
            step.flush_bad();
            step.files_read(source, session, value);
        }
        Input::Quota(snapshot) => step.quota_read(snapshot),
        Input::Login(login) => step.login_read(login),
        Input::Spent(spent) => step.spent_counted(spent),
        Input::ToolSeen { token } => step.tool_seen(token),
        Input::ToolSent(sent) => {
            step.flush_bad();
            step.files_sent(sent);
        }
        Input::ToolLooked(looked) => looked.into_iter().for_each(|looked| step.files_looked_at(looked)),
        Input::Rules(rules) => step.rules(rules),
        Input::Worktrees(worktrees) => step.s.worktrees = worktrees.to_vec(),
    }
    // Once, and not of an agent that is gone: the next one starts anew.
    if step.rules_allow_nothing_more() && !allowed_nothing && !step.ended() {
        step.say_nothing_more();
    }
    step.finish()
}

struct Step<'s> {
    s: &'s mut AgentSession,
    out: Output,
    /// A fold error from this step's own events, or one too large to
    /// send: the rest is skipped.
    fault: Option<String>,
    now: Instant,
    /// The most one event may encode to: [`MAX_EVENT`], lower in tests.
    event_limit: usize,
    /// The line being read has a key twice, so what it says can't be decided
    /// on ([`own_calls`]). Looked at only where that is.
    repeats: bool,
    /// The line tells of a tool call or asks a permission, and has a key
    /// twice, or is too long to look: no permission rule may go by it
    /// ([`rules`]).
    doubled: bool,
    /// The subagents' requests that waited before the step, which the main
    /// conversation was told of (OpenSpec change `agents-breadcrumb-menus`,
    /// decision 4).
    asking: Vec<asks::Place>,
}

impl Step<'_> {
    fn finish(mut self) -> Output {
        if let Some(reason) = self.fault.take() {
            // Decision 2 of `agents-process-lifecycle`: a faulted step
            // writes nothing it asked for; `fail`'s answers are all the
            // agent gets.
            self.out.stdin.clear();
            self.out.read = None;
            self.out.usage.clear();
            // Nor does its tool say files are shown that aren't.
            self.out.tool = self.out.tool.take().map(|_| ToolAnswer::Over);
            self.out.look.clear();
            self.out.instructions = None;
            self.fail(&reason);
        }
        // Before the trims, which may take a request's call; settled after
        // them, since they may take the request.
        let asks = self.new_asks();
        self.trim();
        self.trim_children();
        self.settle_own_calls();
        self.settle_heard_calls();
        self.settle_kept_requests();
        self.out.calls_in_doubt = self.s.calls_in_doubt();
        self.settle_asks(asks);
        self.out.wake = self.s.process.bad.map(|bad| bad.last + BAD_RUN_QUIET);
        self.out
    }

    // --- emitting -------------------------------------------------------

    /// Applies `event` and keeps it for the client; after a fold error,
    /// does nothing. An event past the step's `event_limit` (the bounds in
    /// `acp::limits` rule one out: I1) isn't applied, and fails the
    /// session saying what it was (`agents-event-bounds` decision 4).
    fn emit(&mut self, event: Event) {
        self.emit_in(Thread::Main, event);
    }

    /// [`Step::emit`] to the log `thread` names (OpenSpec change
    /// `agents-air-background-work`, decision 3): a subagent's event goes
    /// out with its thread. One for a subagent not held is dropped.
    fn emit_in(&mut self, thread: Thread, event: Event) {
        if self.fault.is_some() {
            return;
        }
        let len = event.encoded_len();
        if len > self.event_limit {
            self.fault = Some(oversized(&event, len, self.event_limit));
            return;
        }
        let Some(log) = self.log_mut(thread) else {
            return;
        };
        match log.transcript.apply(&event) {
            Ok(()) => {
                self.messages_unsent(thread, &event);
                match thread {
                    Thread::Main => self.out.events.push(event),
                    Thread::Child(child) => self.out.threads.push((child, event)),
                }
            }
            Err(error) => self.fault = Some(error.to_string()),
        }
    }

    fn mark(&mut self, moment: Moment) {
        self.out.checkpoint = Moment::wins(self.out.checkpoint, Some(moment));
    }

    // --- the logs ---------------------------------------------------------

    /// The log `thread` names, to read: the main one, or a subagent's while
    /// it is kept (`agents-air-background-work`, decision 3).
    fn log(&self, thread: Thread) -> Option<LogRef<'_>> {
        match thread {
            Thread::Main => Some(LogRef {
                transcript: &self.s.transcript,
                run: self.s.process.run,
                book: &self.s.process.book,
            }),
            Thread::Child(child) => self.s.children.log(child).map(|log| LogRef {
                transcript: &log.transcript,
                run: log.run,
                book: &log.book,
            }),
        }
    }

    /// The log `thread` names, to change.
    fn log_mut(&mut self, thread: Thread) -> Option<LogMut<'_>> {
        match thread {
            Thread::Main => Some(LogMut {
                transcript: &mut self.s.transcript,
                run: &mut self.s.process.run,
                book: &mut self.s.process.book,
            }),
            Thread::Child(child) => self.s.children.log_mut(child).map(|log| LogMut {
                transcript: &mut log.transcript,
                run: &mut log.run,
                book: &mut log.book,
            }),
        }
    }

    /// The entry `id` of `thread`'s log, when it holds it.
    fn entry_in(&self, thread: Thread, id: EntryId) -> Option<&Entry> {
        self.log(thread)?.transcript.entry(id)
    }

    /// The id `thread`'s log gives its next entry; the main log's for a
    /// subagent not held, whose events are dropped.
    fn next_id_in(&self, thread: Thread) -> EntryId {
        self.log(thread).map_or_else(|| self.s.transcript.next_id(), |log| log.transcript.next_id())
    }

    /// The most text one text entry of `thread`'s log holds:
    /// [`ENTRY_LIMIT`] in the main log, its size's in a subagent's, so a
    /// subagent log's trim reaches its mark (OpenSpec changes
    /// `agents-air-background-work`, decision 4, and
    /// `agents-breadcrumb-menus`, decision 5).
    fn entry_limit(&self, thread: Thread) -> usize {
        match thread {
            Thread::Main => ENTRY_LIMIT,
            Thread::Child(child) => self.s.children.log(child).map_or(SHORT_ENTRY_LIMIT, |log| log.size.entry_limit()),
        }
    }

    /// Sets `thread`'s chunk run.
    fn set_run(&mut self, thread: Thread, run: Option<Run>) {
        if let Some(log) = self.log_mut(thread) {
            *log.run = run;
        }
    }

    /// Adds an entry that isn't text, ending the chunk run.
    fn add(&mut self, entry: Entry) -> EntryId {
        self.add_in(Thread::Main, entry)
    }

    /// [`Step::add`] to `thread`'s log.
    fn add_in(&mut self, thread: Thread, entry: Entry) -> EntryId {
        let id = self.next_id_in(thread);
        self.set_run(thread, None);
        self.emit_in(thread, Event::Added { id, entry });
        id
    }

    /// [`Step::text_run_in`] the main log.
    #[cfg(test)]
    fn text_run(&mut self, kind: RunKind, phase: Option<MessagePhase>, text: &str) {
        self.text_run_in(Thread::Main, kind, phase, text);
    }

    /// Streams `text` into the chunk run of `kind` in `thread`'s log
    /// (`agents-event-bounds` decision 2, A-1): appended to the run's
    /// entry while it holds less than its log's entry limit
    /// ([`Step::entry_limit`]), and
    /// continued past it in a new entry of the same kind, cut at the last
    /// line break in the room when there is one, else at a character
    /// boundary. With no run of `kind`, it starts one, even for no text. So
    /// no entry outgrows a trim's low mark, and the log stays within
    /// [`LOG_LIMIT`] however long a reply.
    ///
    /// An agent run continues only in its entry's phase: text of another
    /// phase, or none after a phase, starts a new entry in its own
    /// (`agents-air-codex`, decision 3). The phase is read from the entry
    /// in the log, so the run and the checkpoint carry none. Every other
    /// kind passes `None`.
    fn text_run_in(&mut self, thread: Thread, kind: RunKind, phase: Option<MessagePhase>, text: &str) {
        let limit = self.entry_limit(thread);
        let mut rest = text;
        loop {
            let open = self
                .log(thread)
                .and_then(|log| log.run)
                .filter(|run| run.kind == kind)
                // A run at an entry without text (a bug) appends to it
                // anyway, so the fold refuses it and the handling fails.
                .and_then(|run| {
                    let entry = self.entry_in(thread, run.entry)?;
                    (entry.phase() == phase).then(|| (run.entry, text_len(entry).unwrap_or(0)))
                });
            match open {
                Some((entry, held)) => {
                    if rest.is_empty() {
                        return;
                    }
                    let (now, later) = within_room(rest, limit.saturating_sub(held));
                    for piece in chunks(now).filter(|piece| !piece.is_empty()) {
                        self.emit_in(
                            thread,
                            Event::Appended {
                                id: entry,
                                text: piece.to_owned(),
                            },
                        );
                    }
                    rest = later;
                    if !rest.is_empty() {
                        // Full: the rest goes in a new entry.
                        self.set_run(thread, None);
                    }
                }
                None => {
                    // `rest` shrinks each time round unless it is empty,
                    // when this is the last, so the loop ends whatever
                    // `emit` did.
                    let (now, later) = within_room(rest, limit);
                    self.new_text_entry_with(thread, kind, phase, now, UserParts::default());
                    rest = later;
                    if rest.is_empty() {
                        return;
                    }
                }
            }
        }
    }

    /// Adds a text entry of `kind` holding `text` (continued in more
    /// entries past [`ENTRY_LIMIT`]), and makes the last the chunk run.
    /// The first entry's id.
    #[cfg(test)]
    fn add_text(&mut self, kind: RunKind, text: &str) -> EntryId {
        let id = self.s.transcript.next_id();
        self.s.process.run = None;
        self.text_run(kind, None, text);
        id
    }

    /// A prompt's user entry, with its attachments (OpenSpec change
    /// `agents-prompt-context`): one entry, since a prompt is at most
    /// [`MAX_PROMPT`], within [`ENTRY_LIMIT`]. Returns its id.
    fn add_prompt(&mut self, text: &str, user: UserParts) -> EntryId {
        const _: () = assert!(MAX_PROMPT <= ENTRY_LIMIT);
        let id = self.s.transcript.next_id();
        self.s.process.run = None;
        self.new_text_entry_with(Thread::Main, RunKind::User, None, text, user);
        id
    }

    /// A new text entry of `kind` in `thread`'s log holding `text`, an
    /// agent message's in `phase`, split into `Appended`s, made the chunk
    /// run; a user entry with `user`, which any other kind leaves out.
    fn new_text_entry_with(
        &mut self,
        thread: Thread,
        kind: RunKind,
        phase: Option<MessagePhase>,
        text: &str,
        user: UserParts,
    ) {
        let id = self.next_id_in(thread);
        let mut pieces = chunks(text);
        let first = pieces.next().unwrap_or_default().to_owned();
        let entry = match kind {
            RunKind::User => Entry::User {
                text: first,
                attachments: user.attachments,
                point: None,
                steered: user.steered,
            },
            RunKind::Agent => Entry::agent_in(first, phase),
            RunKind::Thought => Entry::Thought { text: first },
            RunKind::Relayed => Entry::Relayed { text: first },
        };
        self.emit_in(thread, Event::Added { id, entry });
        for piece in pieces {
            self.emit_in(
                thread,
                Event::Appended {
                    id,
                    text: piece.to_owned(),
                },
            );
        }
        self.set_run(thread, Some(Run { kind, entry: id, message: None }));
    }

    fn notice(&mut self, level: NoticeLevel, weight: NoticeWeight, text: String) {
        self.notice_in(Thread::Main, level, weight, text);
    }

    /// [`Step::notice`] in `thread`'s log.
    fn notice_in(&mut self, thread: Thread, level: NoticeLevel, weight: NoticeWeight, text: String) {
        self.add_in(
            thread,
            Entry::Notice {
                level,
                weight,
                text: bound(text),
            },
        );
    }

    fn turn(&mut self, state: TurnState) {
        self.emit(Event::Turn { state });
    }

    fn agent(&mut self, state: AgentState) {
        self.emit(Event::Agent { state });
    }

    /// The slot's prompt when it goes on its own and hasn't gone to the
    /// agent: waiting, or the one the turn is being stopped for (OpenSpec
    /// change `agents-prompt-ghost-text-send-now`, decision 4). Not one
    /// given to the turn, which only the agent's answer settles.
    fn unsent(&self) -> Option<(String, Vec<Attachment>)> {
        match self.s.transcript.slot() {
            Slot::Waiting { text, attachments } | Slot::Sending { text, attachments, how: SendingHow::Stopping } => {
                Some((text.clone(), attachments.clone()))
            }
            Slot::Empty | Slot::Held { .. } | Slot::Sending { how: SendingHow::Steering, .. } => None,
        }
    }

    /// Holds a prompt that goes on its own ([`Self::unsent`]) with `reason`;
    /// any other slot stays.
    fn hold_unsent(&mut self, reason: HoldReason) {
        if let Some((text, attachments)) = self.unsent() {
            self.emit(Event::Queue {
                slot: Slot::Held {
                    text,
                    reason,
                    attachments,
                },
            });
            self.mark(Moment::QueueChanged);
        }
    }

    // --- reading the state ----------------------------------------------

    fn running(&self) -> bool {
        running(self.s.transcript.turn())
    }

    /// Whether a turn runs, Brindle's prompt's or the agent's own
    /// (`agents-form-elicitation`, decision 14): a prompt waits in the
    /// slot, and a retry is refused.
    fn occupied(&self) -> bool {
        self.running() || self.s.transcript.agent_turn() != AgentTurn::Idle
    }

    /// Whether a prompt sent now waits in the slot: while a turn runs, or
    /// a rewind is out (OpenSpec change `agents-air-session-management`,
    /// decision 4) or a change of Remote Control
    /// (`agents-remote-control`, decision 4), whose answer sends it.
    fn holds_prompts(&self) -> bool {
        self.occupied() || self.s.rpc.rewinding().is_some() || self.changing_remote()
    }

    fn prompt_awaited(&self) -> bool {
        self.s
            .rpc
            .outgoing()
            .values()
            .any(|purpose| *purpose == Purpose::Prompt)
    }

    /// The ACP session id when prompts can be sent, else why not.
    fn readiness(&self) -> Result<String, Refused> {
        match &self.s.phase {
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Choosing { .. }
            | Phase::Restarting { .. } => Err(Refused::NotReady),
            Phase::Ready { session } => Ok(session.clone()),
            Phase::LoginRequired(_) => Err(Refused::LoginRequired),
            Phase::LoggingIn { .. } => Err(Refused::LoggingIn),
            Phase::Refused | Phase::Broken => Err(Refused::Failed {
                message: self.failure(),
            }),
            Phase::Exited => Err(Refused::Exited),
            Phase::Lost => Err(Refused::Lost),
        }
    }

    fn failure(&self) -> String {
        match self.s.transcript.agent() {
            AgentState::Failed { message } => message.clone(),
            AgentState::Starting { .. }
            | AgentState::Ready { .. }
            | AgentState::LoginRequired { .. }
            | AgentState::LoggingIn { .. }
            | AgentState::Exited { .. }
            | AgentState::Lost { .. }
            | AgentState::Choosing { .. } => "ACP handling failed".to_owned(),
        }
    }

    /// Whether the agent's lines are still read: not after a failed start,
    /// a failed handling, an exit or a lost holder, nor from an agent hung
    /// up to be started again. A session waiting for its process reads
    /// what reaches it, as one waiting for `initialize`'s answer did: a
    /// line that isn't a JSON-RPC message is every member's (OpenSpec
    /// change `agents-shared-process`, decision 4), and the greeting's
    /// answer is no request of the session's.
    fn reading(&self) -> bool {
        match self.s.phase {
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. } => true,
            Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => false,
        }
    }

    /// Whether the agent's process has ended, by an exit or with its
    /// holder.
    fn ended(&self) -> bool {
        matches!(self.s.phase, Phase::Exited | Phase::Lost)
    }

    fn stdout(&mut self, bytes: &[u8]) {
        for piece in self.s.process.lines.feed(bytes) {
            if !self.reading() {
                continue;
            }
            match piece {
                Piece::Line(line) => self.line(&line),
                Piece::TooLong { len, head } => {
                    self.flush_bad();
                    self.too_long(len, head);
                }
                // `OutputLost` wrote the notice for the gap.
                Piece::Lost { .. } => {}
            }
        }
    }

    /// A line over `MAX_LINE`, dropped, whose top level the scan read as
    /// `head` (OpenSpec change `agents-bounds-no-silent-loss`, decisions 2
    /// and 3): a request is answered as an unreadable one of its kind, an
    /// answer Brindle awaits settles its request, and anything else is
    /// only said.
    fn too_long(&mut self, len: u64, head: Head) {
        match head {
            Head::Request { id, method } => {
                let kind = self.s.rpc.dialect().request_kind(&method);
                self.s.heard_calls.line_lost();
                self.oversized_request(kind, &id, len);
            }
            Head::Answer { id } => match self.s.rpc.answered(&id) {
                Some(purpose) => self.response(purpose, Answer::Unread(Unread::TooLong { len })),
                None => self.dropped_line(len),
            },
            Head::Notification { .. } | Head::Unknown => {
                self.s.heard_calls.line_lost();
                self.dropped_line(len);
            }
        }
    }

    /// The notice for a line over `MAX_LINE` that nothing answers or
    /// settles.
    fn dropped_line(&mut self, len: u64) {
        self.notice(
            NoticeLevel::Warning, NoticeWeight::Normal,
            format!(
                "a line of {len} bytes from the agent was over the {MAX_LINE_MIB} MiB limit and was dropped"
            ),
        );
    }

    /// A request in a line of `len` bytes over `MAX_LINE`, of `kind`:
    /// answered as one of its kind Brindle can't read is, with a warning
    /// naming the size, and never held, so no entry is recorded (decision
    /// 2, the user's answer to Q4). A subagent's is answered the same way,
    /// its notice in the main log, since its session id was in the dropped
    /// params.
    fn oversized_request(&mut self, kind: RequestKind, id: &envelope::Id, len: u64) {
        let dialect = self.s.rpc.dialect();
        let (line, words) = match kind {
            RequestKind::Permission => (
                dialect.encode(Request::PermissionAnswer { id, option: None }),
                Some(format!(
                    "the agent asked for a permission in a message of {len} bytes, over the {MAX_LINE_MIB} MiB limit, which was answered cancelled"
                )),
            ),
            RequestKind::Elicitation => (
                dialect.encode(Request::ElicitationAnswer {
                    id,
                    answer: forms::Answer::Decline,
                }),
                Some(format!(
                    "the agent asked a question in a message of {len} bytes, over the {MAX_LINE_MIB} MiB limit, which was declined"
                )),
            ),
            RequestKind::Terminal(_) if self.s.offers_terminals() => (
                dialect.encode(Request::Error {
                    id: Some(id),
                    refusal: Refusal::TooLarge,
                }),
                Some(format!(
                    "the agent's terminal request of {len} bytes was over the {MAX_LINE_MIB} MiB limit and was refused"
                )),
            ),
            // Not offered: as an unoffered method, with the drop notice.
            RequestKind::Terminal(_) | RequestKind::Unoffered => (
                dialect.encode(Request::Error {
                    id: Some(id),
                    refusal: Refusal::MethodNotFound,
                }),
                None,
            ),
        };
        self.out.stdin.extend(line);
        match words {
            Some(words) => self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words),
            None => self.dropped_line(len),
        }
        self.mark(Moment::Answered);
    }

    fn output_lost(&mut self) {
        // A member of a process is fed whole lines, its process's connection
        // having cut the lost line's rest (OpenSpec change
        // `agents-shared-process`, decision 14): a cut here would drop the
        // next whole line instead.
        if self.s.slot().is_none() {
            self.s.process.lines.cut_front();
        }
        self.s.heard_calls.line_lost();
        if self.ended() {
            return;
        }
        self.notice(
            NoticeLevel::Warning, NoticeWeight::Normal,
            "output from the agent was lost while the terminal server restarted".to_owned(),
        );
        let lost = "output was lost while the terminal server restarted";
        // An answer about a message given to the turn may be in the lost
        // bytes, and so may the end of a turn stopped for one (OpenSpec
        // change `agents-prompt-ghost-text-send-now`, decision 6).
        self.steer_unanswered(send_now::Unanswered::OutputLost);
        if self.stopping() {
            self.hold_unsent(HoldReason::OutputLost);
        }
        let turn_lost = self.s.rpc.forget(Purpose::Prompt);
        if turn_lost {
            self.hold_unsent(HoldReason::OutputLost);
            self.typed_remote_ended(None);
            self.cancel_lost_turn();
            self.s.process.run = None;
            self.turn(TurnState::failed(lost));
            self.mark(Moment::TurnEnded);
        }
        // A rewind's answer lost with the tail: the log stays, and says so
        // (`agents-air-session-management`, decision 13).
        self.rewind_lost();
        // So for a change of Remote Control (`agents-remote-control`).
        self.remote_lost();
        // A clear's `session/new` answer lost with the tail: the running
        // agent goes on in the old conversation, uncut, and the clear can
        // be sent again (`agents-clear-rename`, decision 4).
        if let Phase::Creating {
            greeting,
            clearing: Some(clearing),
        } = &self.s.phase
            && clearing.via == Via::Session
            && self.s.rpc.forget(Purpose::NewSession)
        {
            let (old, greeting) = (clearing.old.clone(), greeting.clone());
            self.notice(NoticeLevel::Warning, NoticeWeight::Normal, clear::CLEAR_LOST.to_owned());
            self.s.tools.not_opened();
            self.become_ready(old, greeting);
            return;
        }
        // A login's answer lost with the tail: the user chooses again
        // (`agents-login` decision 4).
        if let Phase::LoggingIn { login, .. } = &self.s.phase
            && self.s.rpc.forget(Purpose::Authenticate)
        {
            let login = Login {
                message: "the login's answer was lost while the terminal server restarted"
                    .to_owned(),
                ..login.clone()
            };
            self.needs_login(login);
            self.mark(Moment::Login);
        }
        // A starting or kept value's answer lost with the tail: said, and
        // the next one set (`agents-option-defaults` decision 12,
        // `agents-option-restore` decision 12).
        if let Phase::Applying { .. } = &self.s.phase
            && self.s.rpc.forget(Purpose::Starting)
        {
            self.applying_lost();
        }
        let starting = match self.s.phase {
            Phase::Creating { .. } => self.s.rpc.forget(Purpose::NewSession),
            Phase::Resuming { .. } => self.s.rpc.forget(Purpose::Resume),
            Phase::Loading { .. } => self.s.rpc.forget(Purpose::Load),
            Phase::Spawning { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => false,
        };
        if starting {
            let message = match self.s.phase {
                Phase::Resuming { .. } | Phase::Loading { .. } => {
                    format!("the agent couldn't continue the conversation: {lost}")
                }
                Phase::Spawning { .. }
                | Phase::Creating { .. }
                | Phase::Applying { .. }
                | Phase::Ready { .. }
                | Phase::Choosing { .. }
                | Phase::LoginRequired(_)
                | Phase::LoggingIn { .. }
                | Phase::Restarting { .. }
                | Phase::Refused
                | Phase::Broken
                | Phase::Exited
                | Phase::Lost => format!("the agent couldn't start: {lost}"),
            };
            self.refuse(message);
        }
        // The clear that waited for the turn's end starts last: nothing
        // above, which forgets what was asked before the loss, is to take
        // its `session/new` for one whose answer was lost.
        if turn_lost {
            self.clear_after_turn();
        }
    }

    /// A turn whose prompt the lost output forgot (OpenSpec change
    /// `agents-bounds-no-silent-loss`, decision 4): `session/cancel` for
    /// the conversation, and every request waiting on a person, in the main
    /// log and the subagents', answered as [`Step::cancel`] answers them
    /// after its cancel, since the agent may wait on something it asked in
    /// the lost bytes.
    fn cancel_lost_turn(&mut self) {
        let Phase::Ready { session } = &self.s.phase else {
            return;
        };
        let session = session.clone();
        self.write_cancel(&session);
    }

    fn tick(&mut self) {
        if let Some(bad) = self.s.process.bad
            && self.now >= bad.last + BAD_RUN_QUIET
        {
            self.flush_bad();
        }
    }

    // --- lines from the agent -------------------------------------------

    fn bad_line(&mut self) {
        let lines = self.s.process.bad.map_or(0, |bad| bad.lines);
        self.s.process.bad = Some(BadRun {
            lines: lines.saturating_add(1),
            last: self.now,
        });
    }

    /// Writes the run of bad lines as one notice.
    fn flush_bad(&mut self) {
        if let Some(bad) = self.s.process.bad.take() {
            let text = if bad.lines == 1 {
                "a line from the agent wasn't an ACP message".to_owned()
            } else {
                format!("{} lines from the agent weren't ACP messages", bad.lines)
            };
            self.notice(NoticeLevel::Warning, NoticeWeight::Normal, text);
        }
    }

    fn line(&mut self, line: &[u8]) {
        match envelope::decode(line) {
            Ok(message) => {
                let own = self.s.tools.is_on() && own_calls::decides(&message);
                let call = self.tells_of_a_call(&message);
                let short = line.len() <= rules::MAX_LOOKED_AT;
                let twice = (own || (call && short)) && envelope::repeats_a_key(line);
                self.repeats = own && twice;
                self.doubled = call && (twice || !short);
                self.message(message);
            }
            // An empty line is no message and no fault.
            Err(Malformed::Blank) => {}
            Err(Malformed::InvalidRequest) => {
                self.s.heard_calls.line_lost();
                self.bad_line();
                self.out
                    .stdin
                    .extend(self.s.rpc.dialect().encode(Request::Error {
                        id: None,
                        refusal: Refusal::InvalidRequest,
                    }));
                self.mark(Moment::Answered);
            }
            // An answer Brindle awaits whose body doesn't read settles its
            // request (`agents-bounds-no-silent-loss`, decision 3); one to
            // no request of Brindle's is a bad line.
            Err(Malformed::BadAnswer { id }) => match self.s.rpc.answered(&id) {
                Some(purpose) => {
                    self.flush_bad();
                    self.response(purpose, Answer::Unread(Unread::BadShape));
                }
                None => {
                    self.s.heard_calls.line_lost();
                    self.bad_line();
                }
            },
            // A batch is skipped and counted, never answered.
            Err(
                Malformed::NotJson
                | Malformed::Batch
                | Malformed::NotObject
                | Malformed::NotJsonRpc
                | Malformed::BadShape,
            ) => {
                // A message, whole or not, may have told of any call. What else
                // an adapter prints didn't.
                if self.s.rpc.dialect().may_be_a_message(line) {
                    self.s.heard_calls.line_lost();
                }
                self.bad_line();
            }
        }
    }

    /// Whether `message` asks a permission, or tells of a tool call that one
    /// may be asked for.
    fn tells_of_a_call(&self, message: &Message) -> bool {
        let dialect = self.s.rpc.dialect();
        match message {
            Message::Request { method, .. } => dialect.request_kind(method) == RequestKind::Permission,
            Message::Notification { params, .. } => dialect.tells_of_a_call(params),
            Message::Response { .. } | Message::Error { .. } => false,
        }
    }

    fn message(&mut self, message: Message) {
        match message {
            Message::Request { id, method, params } => {
                self.flush_bad();
                match self.s.rpc.dialect().request_kind(&method) {
                    RequestKind::Permission => self.permission(id, params),
                    RequestKind::Terminal(method) => self.terminal_request(id, method, params),
                    RequestKind::Elicitation => self.question(id, params),
                    RequestKind::Unoffered => {
                        if let Some(calls) = self.s.rpc.dialect().calls_named(&params) {
                            self.s.heard_calls.calls_lost(&calls);
                        }
                        self.out
                            .stdin
                            .extend(self.s.rpc.dialect().encode(Request::Error {
                                id: Some(&id),
                                refusal: Refusal::MethodNotFound,
                            }));
                        self.mark(Moment::Answered);
                    }
                }
            }
            Message::Notification { method, params } => {
                match self.s.rpc.dialect().notification_kind(&method) {
                    NotificationKind::SessionUpdate => {
                        let told = self.s.rpc.dialect().told_of_calls(&params);
                        let update = self.s.rpc.dialect().session_update(params);
                        match told {
                            ToldOfCalls::Reads(calls) if update.is_err() => self.s.heard_calls.calls_lost(&calls),
                            ToldOfCalls::Unread(calls) => self.s.heard_calls.calls_lost(&calls),
                            ToldOfCalls::Reads(_) | ToldOfCalls::Nothing => {}
                        }
                        match update {
                            Ok(update) => {
                                self.flush_bad();
                                self.update(update);
                            }
                            // A muted replay counts even an update Brindle can't
                            // read: it would show nothing either way.
                            Err(_) if self.mute() => {}
                            Err(_) => self.bad_line(),
                        }
                    }
                    NotificationKind::CancelRequest => {
                        match self.s.rpc.dialect().cancel_request(&params) {
                            Ok(id) => {
                                self.flush_bad();
                                self.withdraw(&id);
                            }
                            Err(_) => self.bad_line(),
                        }
                    }
                    // One that names no session is the connection's, which
                    // steps each member `Input::Login` with it
                    // (`agents-billing-plan`, decision 1).
                    NotificationKind::AuthStatus => {
                        self.flush_bad();
                        let dialect = self.s.rpc.dialect();
                        if dialect.session_of(&params).is_some()
                            && let Some(login) = dialect.auth_status(&params)
                        {
                            self.login_read(&login);
                        }
                    }
                    // The process's connection reads the agent's quota, and
                    // steps each member `Input::Quota` with it
                    // (`agents-quota-status`, decision 4).
                    NotificationKind::Quota => self.flush_bad(),
                    NotificationKind::Other => {
                        if let Some(calls) = self.s.rpc.dialect().calls_named(&params) {
                            self.s.heard_calls.calls_lost(&calls);
                        }
                        self.flush_bad();
                    }
                }
            }
            Message::Response { id, result } => {
                self.flush_bad();
                if let Some(purpose) = self.s.rpc.answered(&id) {
                    self.response(purpose, Answer::Result(result));
                }
            }
            Message::Error { id, error } => {
                self.flush_bad();
                if let Some(id) = id
                    && let Some(purpose) = self.s.rpc.answered(&id)
                {
                    self.response(purpose, Answer::Error(&error));
                }
            }
        }
    }

    /// Whether a muted replay runs, counting nothing.
    fn muted_replay(&self) -> bool {
        matches!(
            self.s.phase,
            Phase::Loading {
                replay: Replay::Muted { .. },
                end: ReplayEnd::Open,
                ..
            }
        )
    }

    /// Counts an update of a muted replay, saying whether it was one.
    fn mute(&mut self) -> bool {
        match &mut self.s.phase {
            Phase::Loading {
                replay: Replay::Muted { updates },
                end: ReplayEnd::Open,
                ..
            } => {
                *updates = updates.saturating_add(1);
                true
            }
            // Past the replay's end, updates are live ones
            // (`agents-air-extensions`, decision 10).
            Phase::Loading {
                replay: Replay::Muted { .. },
                end: ReplayEnd::Seen,
                ..
            }
            | Phase::Loading {
                replay: Replay::Shown,
                ..
            }
            | Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => false,
        }
    }

    /// The ACP session of the conversation, once known: the one whose
    /// updates are the log's own.
    fn conversation_id(&self) -> Option<&str> {
        self.s.conversation_id()
    }

    fn update(&mut self, update: forms::SessionUpdate) {
        // Only the conversation's own updates count once it is known; the
        // root's are taken as its own first, so no announced id can claim
        // them (`agents-air-background-work`, decision 3).
        let root = self.conversation_id();
        let own = root.is_none_or(|id| id == update.session_id);
        if root != Some(update.session_id.as_str()) {
            // An announced subagent's go to its log; a muted replay's
            // subagent's are counted.
            if let Some(child) = self.child_of(&update.session_id) {
                return self.child_update(child, update.update);
            }
            if self.s.children.is_muted(&update.session_id) {
                self.mute();
                return;
            }
        }
        if !own {
            return;
        }
        // A title is the conversation's state, not its log: a muted load's
        // replay applies it and doesn't count it, so the agent's latest
        // title is the one kept.
        if let Update::SessionInfo(info) = update.update {
            return self.session_info(&update.session_id, info);
        }
        // So is the context's usage (`agents-session-info`, decision 3).
        if let Update::Usage(usage) = update.update {
            return self.usage(&update.session_id, usage);
        }
        // So is that Remote Control connected (`agents-remote-control`,
        // decision 3).
        if let Update::Notice(notice) = &update.update
            && self.connects(&update.session_id, notice)
        {
            return;
        }
        // Any other notice is live too, never a replay's.
        // So are the commands and options (`agents-commands`, decision
        // 12): applied, muted or shown, and never counted.
        let update = match update.update {
            Update::Commands {
                commands,
                unreadable,
            } => return self.offer_commands(commands, unreadable),
            Update::Options(offered) => {
                let merged = self.s.rpc.dialect().merge_options(&self.held_options(), offered);
                return self.offer_options(merged, self.comparing());
            }
            Update::Current { key, value } => return self.set_current(&key, value),
            // And the plans (`agents-plans`, decision 11).
            Update::Plan(change) => return self.plan_change(change),
            Update::Notice(notice) => return self.main_notice(notice),
            update @ (Update::UserChunk { .. }
            | Update::AgentChunk { .. }
            | Update::ThoughtChunk { .. }
            | Update::Cursor(_)
            | Update::ToolCall(_)
            | Update::ToolChanged(_)
            | Update::SessionInfo(_)
            | Update::Usage(_)
            | Update::Compaction(_)
            | Update::CompactionChunk { .. }
            | Update::Suggested { .. }
            | Update::SubagentSpawned(_)
            | Update::SubagentState { .. }
            | Update::TaskSpawned(_)
            | Update::TaskProgress(_)
            | Update::TaskState { .. }
            | Update::Unreadable { .. }
            | Update::Ignored { .. }) => update,
        };
        // Antigravity's `update_steps` is the plan, muted replay or not
        // (`agents-antigravity-steps`), and then has no row of its own.
        if self.steps_update(Thread::Main, &update) {
            self.mute();
            return;
        }
        if self.mute() {
            // A muted replay's subagent adds no record: the kept log holds
            // the live ones, under other ids (`agents-air-background-work`,
            // decision 14). Its traffic is counted.
            if let Update::SubagentSpawned(form) = update {
                self.mute_child(form.child);
            }
            return;
        }
        match update {
            // Each chunk's `messageId` names the entry it went to, so a
            // cursor can be placed beside it (`agents-air-session-management`,
            // decision 3).
            Update::UserChunk { content, message } => {
                // While a prompt Brindle sent runs, user-side text is the
                // agent's; in a replay it is the person's (decision 1).
                let kind = if self.relaying() { RunKind::Relayed } else { RunKind::User };
                self.chunk(Thread::Main, kind, None, message.as_deref(), content);
                self.identify(kind, message);
            }
            // The answer to a change of Remote Control isn't the
            // conversation's (`agents-remote-control`, decision 4). It has no
            // message id, as what the agent writes in it has.
            Update::AgentChunk { content, message: None, .. }
                if self.heard_of_change(&content) || self.heard_too_late(&content) => {}
            Update::AgentChunk { content, phase, message } => {
                self.chunk(Thread::Main, RunKind::Agent, phase, message.as_deref(), content);
                self.identify(RunKind::Agent, message);
            }
            Update::ThoughtChunk { content, message } => {
                self.chunk(Thread::Main, RunKind::Thought, None, message.as_deref(), content);
                self.identify(RunKind::Thought, message);
            }
            Update::Cursor(cursor) => self.cursor(cursor),
            Update::ToolCall(call) => self.tool_call(Thread::Main, call),
            Update::ToolChanged(change) => self.tool_change(Thread::Main, change),
            Update::Compaction(form) => self.compaction(Thread::Main, form),
            Update::CompactionChunk { compaction, content } => {
                self.compaction_chunk(Thread::Main, &compaction, content)
            }
            Update::Suggested { text, from } => self.suggested(text, from),
            // Said once a session per kind (`agents-air-background-work`,
            // decision 14), never a failure.
            Update::Unreadable { kind } => self.unreadable(kind),
            Update::SubagentSpawned(form) => self.subagent_spawned(Thread::Main, form),
            Update::SubagentState { child, end } => self.subagent_state(&child, end),
            Update::TaskSpawned(form) => self.task_spawned(Thread::Main, form),
            Update::TaskProgress(form) => self.task_progress(form),
            Update::TaskState { id, state, summary } => self.task_state(&id, state, summary),
            // Applied above.
            Update::SessionInfo(_)
            | Update::Commands { .. }
            | Update::Options(_)
            | Update::Current { .. }
            | Update::Usage(_)
            | Update::Plan(_)
            | Update::Notice(_)
            | Update::Ignored { .. } => {}
        }
    }

    /// A link the agent cites in its message (decision 3): a `Cited` at
    /// the open agent run's text length, the run started empty when none
    /// is open; past [`MAX_CITATIONS`] the link's name goes in as text. A
    /// link of another phase than the open run's starts its own entry, as
    /// text does (`agents-air-codex`, decision 3).
    fn cite(
        &mut self,
        thread: Thread,
        phase: Option<MessagePhase>,
        uri: String,
        name: String,
        title: Option<String>,
        description: Option<String>,
    ) {
        let open = self.log(thread).and_then(|log| log.run).filter(|run| run.kind == RunKind::Agent).and_then(|run| {
            let entry = self.entry_in(thread, run.entry)?;
            (entry.phase() == phase).then(|| (run.entry, text_len(entry).unwrap_or(0), entry.citations().len()))
        });
        let (id, at) = match open {
            Some((_, _, cited)) if cited >= MAX_CITATIONS => {
                let words = if name.is_empty() { uri } else { name };
                return self.text_run_in(thread, RunKind::Agent, phase, &words);
            }
            Some((id, at, _)) => (id, at),
            None => {
                let id = self.next_id_in(thread);
                self.new_text_entry_with(thread, RunKind::Agent, phase, "", UserParts::default());
                (id, 0)
            }
        };
        self.emit_in(
            thread,
            Event::Cited {
                id,
                citation: Citation {
                    at: at as u64,
                    uri,
                    name,
                    title,
                    description,
                },
            },
        );
    }

    /// Whether a turn Brindle sent runs on a ready session: a user chunk
    /// then is the agent's relayed text.
    fn relaying(&self) -> bool {
        matches!(self.s.phase, Phase::Ready { .. }) && self.running()
    }

    /// A chunk of `kind` in `thread`'s log, an agent message's in `phase`
    /// (`None` for every other kind), of `message` when it says which: one
    /// of another message than the open run's starts its own entry (OpenSpec
    /// change `agents-messaged-line-from-call`, decision 5). A chunk that
    /// doesn't say goes on, and the first that does names the run's.
    fn chunk(&mut self, thread: Thread, kind: RunKind, phase: Option<MessagePhase>, message: Option<&str>, content: Content) {
        if matches!(&content, Content::Text(text) if text.is_empty()) {
            return;
        }
        let message = message.map(MessageMark::of);
        let open = self.log(thread).and_then(|log| log.run).filter(|run| run.kind == kind).and_then(|run| run.message);
        if open.is_some() && message.is_some() && open != message {
            self.set_run(thread, None);
        }
        match content {
            Content::Text(text) => self.text_run_in(thread, kind, phase, &clean(&text)),
            Content::Other(what) => self.text_run_in(thread, kind, phase, placeholder(what)),
            Content::Link { uri, name, title, description } => match kind {
                RunKind::Agent => self.cite(thread, phase, uri, name, title, description),
                RunKind::User | RunKind::Thought | RunKind::Relayed => {
                    self.text_run_in(thread, kind, phase, placeholder(ContentKind::ResourceLink));
                }
            },
        }
        if let Some(log) = self.log_mut(thread)
            && let Some(run) = log.run
        {
            run.message = message.or(open);
        }
    }

    // --- answers to the core's requests ---------------------------------

    /// An answer to a request of ours, owned, so a decoder moves it
    /// (`agents-checkpoint-deltas` decision 12), or one that arrived and
    /// couldn't be taken (`agents-bounds-no-silent-loss`, decision 3).
    fn response(&mut self, purpose: Purpose, result: Answer<'_>) {
        match purpose {
            Purpose::NewSession => self.created(result),
            Purpose::Prompt => self.prompted(result),
            Purpose::Steer { stopped } => self.steered(result, stopped),
            Purpose::Resume | Purpose::Load => self.continued(result),
            Purpose::Authenticate => self.authenticated(result),
            Purpose::List { req, agent, skip } => self.listed(req, ListCursor::new(agent, skip), result),
            Purpose::SetOption { id, value } => self.option_set(&id, &value, result),
            Purpose::Starting => self.applying_answered(result),
            Purpose::SetTitle { title } => self.title_set(&title, result),
            // A close's answer changes nothing: an error leaves the old
            // conversation to the agent, as an agent without `close` does
            // (`agents-clear-rename`, decision 3).
            Purpose::Close => {}
            Purpose::Rewind { req, entry, connected } => self.rewound(req, entry, connected, result),
            Purpose::RemoteControl(change) => self.remote_answered(change, result),
            Purpose::Fork { req } => self.forked(req, result),
            Purpose::Archive { req } => self.archive_answered(req, result),
            Purpose::Rename { req } => self.rename_answered(req, result),
            Purpose::StopTask { req, name } => self.task_stopped(req, &name, result),
            Purpose::Goal { req, action } => self.goal_answered(req, action, result),
        }
    }

    // --- client commands ------------------------------------------------

    fn command(&mut self, command: Command) {
        let reply = match command {
            Command::Prompt { text, attachments } => self.prompt(&text, attachments),
            Command::Unqueue => self.unqueue(),
            Command::Resend => self.resend(),
            Command::SendNow => self.send_now(),
            Command::Cancel => {
                self.stop();
                return;
            }
            Command::Answer { entry, option } => self.answer(entry, option),
            Command::AnswerSubagent { thread, entry, option } => self.answer_subagent(thread, entry, option),
            Command::Login { method } => self.login(method),
            Command::List { req, cursor, archived } => self.list(req, cursor, archived),
            Command::Choose {
                conversation,
                suggestions,
                kept,
            } => self.choose_conversation(conversation, suggestions, kept),
            Command::SetOption { option, value } => self.set_option(option, value),
            Command::SetTitle { title } => self.set_title(&title),
            Command::DismissPlan { plan } => self.dismiss_plan(plan),
            Command::Retry { entry } => self.retry(entry),
            Command::Clear => self.clear(),
            Command::Reply { entry, reply } => self.reply(entry, reply),
            Command::Rewind { req, entry } => self.rewind(req, entry),
            Command::Fork { req, entry } => self.fork(req, entry),
            Command::Archive {
                req,
                conversation,
                archived,
            } => self.archive(req, &conversation, archived),
            Command::Rename {
                req,
                conversation,
                title,
            } => self.rename(req, &conversation, &title),
            Command::StopTask { req, task } => self.stop_task(req, &task),
            Command::Goal { req, action } => self.goal_action(req, action),
            Command::RemoteControl { on } => self.change_remote(on),
        };
        self.out.reply = Some(reply);
    }

    // --- the log's bound ------------------------------------------------

    /// Once the log passes [`LOG_LIMIT`] (decision 14), drops the oldest
    /// entries down to [`LOG_TRIM_TO`], and what pointed at them: the tool
    /// ids, the chunk run, and a request still waiting on a person, which
    /// is answered as its kind is cancelled.
    fn trim(&mut self) {
        if self.s.transcript.encoded_len() <= LOG_LIMIT {
            return;
        }
        let Some(event) = self.s.transcript.trim_to(LOG_TRIM_TO) else {
            return;
        };
        let through = match &event {
            Event::Trimmed { through, .. } => *through,
            Event::Added { .. }
            | Event::Appended { .. } | Event::Cited { .. }
            | Event::ToolChanged { .. }
            | Event::ToolItems { .. }
            | Event::ToolOutput { .. }
            | Event::Answered { .. }
            | Event::Replied { .. }
            | Event::Queue { .. }
            | Event::Turn { .. }
            | Event::AgentTurn { .. }
            | Event::Agent { .. }
            | Event::Conversation { .. }
            | Event::Cleared { .. }
            | Event::Pointed { .. }
            | Event::Rewound { .. }
            | Event::Commands { .. }
            | Event::Options { .. }
            | Event::Plan { .. }
            | Event::PlanAppended { .. }
            | Event::PlanRemoved { .. }
            | Event::Window { .. }
            | Event::Revised { .. }
            | Event::Compacted { .. }
            | Event::Suggested { .. }
            | Event::Child { .. }
            | Event::Asked(_)
            | Event::AskSettled { .. }
            | Event::Cut { .. }
            | Event::SentLooked { .. }
            | Event::Task { .. }
            | Event::TaskRemoved { .. }
            | Event::Goal { .. }
            | Event::RemoteControl { .. }
            | Event::Rules { .. } => return,
        };
        self.out.events.push(event);
        self.s.process.book.forget_through(through);
        self.s.children.messages.forget_through(Thread::Main, through);
        self.s.anchors.forget_through(through);
        self.s.anchors.fit(&self.s.transcript);
        if self.s.process.run.is_some_and(|run| run.entry <= through) {
            self.s.process.run = None;
        }
        // The entries are gone, so nothing is recorded: the answers alone.
        let dropped: Vec<EntryId> = self
            .s
            .rpc
            .waiting()
            .keys()
            .copied()
            .filter(|entry| *entry <= through)
            .collect();
        let mut questions = 0usize;
        for entry in &dropped {
            if let Some(cancelled) = self.s.rpc.cancel_one(*entry) {
                self.out.stdin.extend(cancelled.answer);
                match cancelled.ask {
                    Ask::Permission => {}
                    Ask::Question => questions += 1,
                }
            }
        }
        let permissions = dropped.len() - questions;
        if permissions > 0 {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!("{permissions} waiting permission request(s) left the log and were answered cancelled"),
            );
        }
        if questions > 0 {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!("{questions} waiting question(s) left the log and were answered cancel"),
            );
        }
        if !dropped.is_empty() {
            self.unblock();
            self.mark(if questions > 0 { Moment::Question } else { Moment::Permission });
        }
    }
}

/// Whether a prompt is queued, not refused, in this phase: while the agent
/// starts, each phase on the way to ready, up to a conversation being
/// chosen (OpenSpec change `agents-fast-start`, decision 1). A login
/// demand, a failed or ended agent still refuse.
pub(super) fn queues_early(phase: &Phase) -> bool {
    match phase {
        Phase::Spawning { .. }
        | Phase::Creating { .. }
        | Phase::Resuming { .. }
        | Phase::Loading { .. }
        | Phase::Applying { .. }
        | Phase::Choosing { .. }
        | Phase::Restarting { .. } => true,
        Phase::Ready { .. }
        | Phase::LoginRequired(_)
        | Phase::LoggingIn { .. }
        | Phase::Refused
        | Phase::Broken
        | Phase::Exited
        | Phase::Lost => false,
    }
}

fn running(turn: &TurnState) -> bool {
    match turn {
        TurnState::Working | TurnState::Blocked | TurnState::Cancelling => true,
        TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. } => false,
    }
}

/// Why an event of `len` bytes, past `limit`, wasn't sent: its kind (an
/// added one's entry kind too) and the entry it is for, or the session's.
fn oversized(event: &Event, len: usize, limit: usize) -> String {
    let kind = event.kind();
    let entry = match event {
        Event::Added { id, entry } => Some((*id, Some(entry.kind()))),
        Event::Appended { id, .. } | Event::Cited { id, .. }
        | Event::ToolChanged { id, .. }
        | Event::ToolItems { id, .. }
        | Event::ToolOutput { id, .. }
        | Event::Answered { id, .. }
        | Event::Replied { id, .. }
        | Event::Revised { id, .. }
        | Event::Compacted { id, .. }
        | Event::Cut { id, .. }
        | Event::SentLooked { id, .. }
        | Event::Pointed { id, .. } => Some((*id, None)),
        Event::Suggested { .. }
        | Event::Rewound { .. }
        | Event::Queue { .. }
        | Event::Turn { .. }
        | Event::AgentTurn { .. }
        | Event::Agent { .. }
        | Event::Conversation { .. }
        | Event::Trimmed { .. }
        | Event::Cleared { .. }
        | Event::Window { .. }
        | Event::Commands { .. }
        | Event::Options { .. }
        | Event::Plan { .. }
        | Event::PlanAppended { .. }
        | Event::PlanRemoved { .. }
        | Event::Child { .. }
        | Event::Asked(_)
        | Event::AskSettled { .. }
        | Event::Task { .. }
        | Event::TaskRemoved { .. }
        | Event::Goal { .. }
        | Event::RemoteControl { .. }
        | Event::Rules { .. } => None,
    };
    let rest = format!("is {len} bytes; one transcript event may be at most {limit}");
    match entry {
        Some((id, entry_kind)) => {
            let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
            let entry_kind = entry_kind.map(|kind| format!(" ({kind})")).unwrap_or_default();
            format!("{article} {kind}{entry_kind} event for entry {id} {rest}")
        }
        None => format!("the session's {kind} event {rest}"),
    }
}

/// The bytes a user, agent or thought entry's text holds; `None` for any
/// other entry.
fn text_len(entry: &Entry) -> Option<usize> {
    match entry {
        Entry::User { text, .. } | Entry::Agent { text, .. } | Entry::Thought { text } | Entry::Relayed { text } => Some(text.len()),
        // A compaction's summary grows by its own updates, never the chunk
        // run (`compaction.rs`).
        Entry::Tool { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
        | Entry::Compaction { .. } => None,
    }
}

/// `text` split where an entry with `room` bytes left fills: all of it
/// when it fits; else up to the last line break within `room` when there
/// is one, or the last character boundary within it.
fn within_room(text: &str, room: usize) -> (&str, &str) {
    if text.len() <= room {
        return (text, "");
    }
    let mut cut = room;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let cut = text[..cut].rfind('\n').map_or(cut, |at| at + 1);
    text.split_at(cut)
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};
    use brindle_transcript::{
        Activity, CALL_LIMIT, ContextUsage, Continuation, DiffLine, Exit, FileChange, FileOp, ItemStatus,
        MAX_ITEMS, MAX_LOCATIONS, MAX_PATH, OptionCategory, OptionControl, Output as ToolOutputItem,
        PermissionOption, PermissionOutcome, PlanBody, RAW_LIMIT, SessionOption, StopReason, TEXT_CHUNK,
        ToolItem, ToolKind, ToolStatus,
    };
    use brindle_transcript::{CompactionStatus, CompactionTrigger, OptionChoice, ToolHint};

    use super::super::envelope::Id;
    use super::super::limits::{FIELD_LIMIT, MAX_PERMISSION_NAME, MAX_PERMISSION_OPTIONS};
    use super::harness::*;
    use super::options::typeable;
    use super::text::{MAX_SESSION_TITLE, cut_at, raw_text};
    use super::*;

    // --- chunk runs -----------------------------------------------------

    #[test]
    fn a_chunk_of_another_kind_ends_the_run() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&chunk("agent_thought_chunk", "hmm"));
        agent.feed(&said("yes"));
        agent.feed(&chunk("agent_thought_chunk", "more"));
        let kinds: Vec<&str> = agent.entries().iter().map(entry_kind).collect();
        assert_eq!(kinds, ["user", "thought", "agent", "thought"]);
    }

    #[test]
    fn a_tool_call_ends_the_run() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&said("a"));
        agent.feed(&tool_call("call_1", "Write", "pending"));
        agent.feed(&said("b"));
        let kinds: Vec<&str> = agent.entries().iter().map(entry_kind).collect();
        assert_eq!(kinds, ["user", "agent", "tool", "agent"]);
    }

    #[test]
    fn a_turns_end_ends_the_run() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.feed(&said("a"));
        agent.end(id, "end_turn");
        agent.feed(&said("b"));
        let kinds: Vec<&str> = agent.entries().iter().map(entry_kind).collect();
        assert_eq!(kinds, ["user", "agent", "agent"]);
    }

    // --- two messages in a row (agents-messaged-line-from-call, decision 5)

    /// A chunk of `kind` on `session`, of message `id`.
    fn of_message(session: &str, kind: &str, id: Option<&str>, text: &str) -> String {
        let mut update = json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}});
        if let Some(id) = id {
            update["messageId"] = json!(id);
        }
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}).to_string()
    }

    /// The texts of `log`'s text entries, in order.
    fn texts(log: &Transcript) -> Vec<String> {
        log.entries()
            .filter_map(|(_, entry)| match entry {
                Entry::User { text, .. } | Entry::Agent { text, .. } | Entry::Thought { text } | Entry::Relayed { text } => {
                    Some(text.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// The design's table: another id is another message; a missing one says
    /// nothing, and one that follows none is the open message's from there.
    /// Each row's chunks, by id and text, and the messages they are.
    type Row = (&'static [(Option<&'static str>, &'static str)], &'static [&'static str]);
    const IN_A_ROW: [Row; 5] = [
        (&[(Some("a"), "one"), (Some("a"), " more"), (Some("b"), "two")], &["one more", "two"]),
        (&[(Some("a"), "one"), (None, " more"), (Some("a"), " still"), (None, "."), (Some("b"), "two")], &["one more still.", "two"]),
        (&[(None, "one"), (Some("a"), " more"), (Some("b"), "two")], &["one more", "two"]),
        (&[(None, "one"), (None, " more")], &["one more"]),
        // An empty chunk opens nothing, and a message may come back.
        (&[(Some("a"), "one"), (Some("b"), ""), (Some("a"), " more"), (Some("b"), "two"), (Some("a"), "three")], &["one more", "two", "three"]),
    ];

    #[test]
    fn chunks_with_two_message_ids_are_two_messages_live_and_in_a_replay() {
        for (chunks, want) in IN_A_ROW {
            for kind in ["agent_message_chunk", "agent_thought_chunk", "user_message_chunk"] {
                let mut live = Agent::ready();
                live.turn("go");
                let mut loading = Agent::shown_load();
                for agent in [&mut live, &mut loading] {
                    let before = texts(&agent.s.transcript).len();
                    for (id, text) in chunks {
                        agent.feed(&of_message("s1", kind, *id, text));
                    }
                    assert_eq!(texts(&agent.s.transcript)[before..], *want, "{kind} {chunks:?}");
                }
            }
        }
    }

    /// The mark is in checkpoints, which another toolchain's build may read:
    /// its digest never changes (FNV-1a's own test values).
    #[test]
    fn a_message_mark_is_the_same_in_every_build() {
        assert_eq!(MessageMark::of("a"), MessageMark(0xaf63_dc4c_8601_ec8c));
        assert_eq!(MessageMark::of("foobar"), MessageMark(0x8594_4171_f739_67e8));
    }

    #[test]
    fn a_subagents_messages_are_told_apart_too() {
        use brindle_transcript::ThreadId;
        for (chunks, want) in IN_A_ROW {
            let mut agent = Agent::ready();
            agent.turn("go");
            agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "c1", "name": "n", "task": "t"})));
            for (id, text) in chunks {
                agent.feed(&of_message("c1", "agent_message_chunk", *id, text));
                // What the main conversation says meanwhile changes nothing.
                agent.feed(&of_message("s1", "agent_message_chunk", Some("m"), "x"));
            }
            assert_eq!(texts(&agent.s.children.log(ThreadId(1)).expect("a log").transcript), *want, "{chunks:?}");
        }
    }

    /// A link the agent cites goes to its own message, and a message past
    /// an entry's size goes on in the next as the same one.
    #[test]
    fn a_link_and_a_long_message_keep_their_message() {
        let mut agent = Agent::ready();
        agent.turn("go");
        let link = |id: &str| update(json!({"sessionUpdate": "agent_message_chunk", "messageId": id,
            "content": {"type": "resource_link", "uri": "https://docs.rs", "name": "docs.rs"}}));
        agent.feed(&of_message("s1", "agent_message_chunk", Some("a"), "See "));
        agent.feed(&link("a"));
        agent.feed(&link("b"));
        agent.feed(&of_message("s1", "agent_message_chunk", Some("b"), " there"));
        let said: Vec<(String, usize)> = agent
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::Agent { text, citations, .. } => Some((text.clone(), citations.len())),
                _ => None,
            })
            .collect();
        assert_eq!(said, [("See ".to_owned(), 1), (" there".to_owned(), 1)]);
        let long = "z".repeat(ENTRY_LIMIT + 10);
        agent.feed(&of_message("s1", "agent_message_chunk", Some("c"), &long));
        agent.feed(&of_message("s1", "agent_message_chunk", Some("c"), "end"));
        agent.feed(&of_message("s1", "agent_message_chunk", Some("d"), "next"));
        let texts = texts(&agent.s.transcript);
        let [.., first, second, last] = texts.as_slice() else { panic!() };
        assert_eq!((first.len(), second.as_str(), last.as_str()), (ENTRY_LIMIT, "zzzzzzzzzzend", "next"));
    }

    /// The spec's "Across a core restart", for the main log and a
    /// subagent's.
    #[test]
    fn an_open_message_keeps_its_id_across_a_core_restart() {
        use brindle_transcript::ThreadId;
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "c1", "name": "n", "task": "t"})));
        for session in ["s1", "c1"] {
            agent.feed(&of_message(session, "agent_message_chunk", Some("m1"), "One"));
        }
        assert_eq!(agent.round_trip(), agent.s);
        agent.s = agent.round_trip();
        for session in ["s1", "c1"] {
            agent.feed(&of_message(session, "agent_message_chunk", Some("m1"), " more"));
            agent.feed(&of_message(session, "agent_message_chunk", Some("m2"), "Two"));
        }
        assert_eq!(texts(&agent.s.transcript), ["go", "One more", "Two"]);
        assert_eq!(texts(&agent.s.children.log(ThreadId(1)).expect("a log").transcript), ["One more", "Two"]);
    }

    #[test]
    fn a_user_chunk_during_a_live_turn_is_relayed_text_in_one_run() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&chunk("user_message_chunk", "[Request "));
        agent.feed(&chunk("user_message_chunk", "interrupted]"));
        let kinds: Vec<&str> = agent.entries().iter().map(entry_kind).collect();
        assert_eq!(kinds, ["user", "relayed"]);
        assert_eq!(agent.last_entry().1, Entry::Relayed { text: "[Request interrupted]".into() });
    }

    /// With no turn running the chunk is the person's, as in a replay
    /// (`a_shown_replay_of_a_user_and_an_agent_message_gives_two_entries`).
    #[test]
    fn a_user_chunk_with_no_turn_running_stays_a_user_entry() {
        let mut agent = Agent::ready();
        agent.feed(&chunk("user_message_chunk", "typed"));
        assert_eq!(agent.last_entry().1, Entry::user("typed"));
    }

    /// A tool call ends a relayed run; the text after it starts another.
    #[test]
    fn a_tool_call_ends_a_relayed_run() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&chunk("user_message_chunk", "a"));
        agent.feed(&tool_call("call_1", "Edit", "pending"));
        agent.feed(&chunk("user_message_chunk", "b"));
        let kinds: Vec<&str> = agent.entries().iter().map(entry_kind).collect();
        assert_eq!(kinds, ["user", "relayed", "tool", "relayed"]);
    }

    fn link(uri: &str, name: &str) -> String {
        update(json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "resource_link", "uri": uri, "name": name, "title": "Docs"}}))
    }

    // Message phases (OpenSpec change `agents-air-codex`, decision 3).

    /// An agent chunk whose AIR record holds `phase`.
    fn phased(text: &str, phase: &str) -> String {
        update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text},
            "_meta": {"jetbrains": {"air": {"version": 1, "phase": phase}}}}))
    }

    #[test]
    fn a_change_of_phase_starts_a_new_message() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&phased("Check", "commentary"));
        agent.feed(&phased("ing.", "commentary"));
        let out = agent.feed(&phased("It works.", "final_answer"));
        assert_eq!(shape(&out.events), ["added agent"]);
        let agents: Vec<Entry> = agent.entries().into_iter().filter(|e| matches!(e, Entry::Agent { .. })).collect();
        assert_eq!(
            agents,
            [
                Entry::agent_in("Checking.", Some(MessagePhase::Commentary)),
                Entry::agent_in("It works.", Some(MessagePhase::FinalAnswer)),
            ]
        );
    }

    #[test]
    fn one_phase_throughout_is_one_message_and_no_phase_after_a_phase_is_another() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&phased("It ", "final_answer"));
        agent.feed(&phased("works.", "final_answer"));
        agent.feed(&said(" Plain."));
        let agents: Vec<Entry> = agent.entries().into_iter().filter(|e| matches!(e, Entry::Agent { .. })).collect();
        assert_eq!(
            agents,
            [Entry::agent_in("It works.", Some(MessagePhase::FinalAnswer)), Entry::agent(" Plain.")]
        );
    }

    #[test]
    fn an_unknown_phase_is_none_and_the_text_is_kept() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&said("Hello "));
        agent.feed(&phased("there.", "summary"));
        assert_eq!(agent.last_entry().1, Entry::agent("Hello there."));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    #[test]
    fn a_link_sent_with_the_answer_lands_in_the_answer() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&phased("Reading the docs.", "commentary"));
        let mut cited = link("https://docs.rs/serde", "serde");
        cited = cited.replace(
            "\"sessionUpdate\":\"agent_message_chunk\"",
            "\"sessionUpdate\":\"agent_message_chunk\",\"_meta\":{\"jetbrains\":{\"air\":{\"version\":1,\"phase\":\"final_answer\"}}}",
        );
        let out = agent.feed(&cited);
        assert_eq!(shape(&out.events), ["added agent", "cited"]);
        agent.feed(&phased("See serde.", "final_answer"));
        let (_, answer) = agent.last_entry();
        assert_eq!(answer.phase(), Some(MessagePhase::FinalAnswer));
        assert_eq!((answer.citations().len(), citation_at(&answer)), (1, vec![0]));
        assert!(matches!(&answer, Entry::Agent { text, .. } if text == "See serde."));
    }

    /// The agent messages' `messageId`s and phases in a capture, in order,
    /// a run of chunks of one id counted once.
    fn captured_messages(log: &[u8]) -> Vec<(String, Option<String>)> {
        let mut messages: Vec<(String, Option<String>)> = Vec::new();
        for line in log.split(|b| *b == b'\n') {
            let Some(body) = line.strip_prefix(b"a>c\t") else { continue };
            let Ok(message) = serde_json::from_slice::<Value>(body) else { continue };
            let update = &message["params"]["update"];
            if update["sessionUpdate"] != "agent_message_chunk" {
                continue;
            }
            let id = update["messageId"].as_str().unwrap_or_default().to_owned();
            let phase = update["_meta"]["jetbrains"]["air"]["phase"].as_str().map(str::to_owned);
            if messages.last().is_none_or(|(last, _)| *last != id) {
                messages.push((id, phase));
            }
        }
        messages
    }

    /// Codex's AIR captures give each `messageId` its own agent entry with
    /// its phase; their `-old-` twins give entries with no phase.
    #[test]
    fn codexs_captures_give_each_message_its_entry_and_phase() {
        let mut answers = 0;
        for (name, log) in OTHER_AIR_CAPTURES.iter().filter(|(name, _)| name.starts_with("codex-acp")) {
            let agent = air_replay(log);
            let phases: Vec<Option<MessagePhase>> = agent
                .entries()
                .iter()
                .filter(|entry| matches!(entry, Entry::Agent { .. }))
                .map(Entry::phase)
                .collect();
            let captured = captured_messages(log);
            assert_eq!(phases.len(), captured.len(), "{name}: {:?}", agent.entries());
            let expected: Vec<Option<MessagePhase>> = captured
                .iter()
                .map(|(_, phase)| match phase.as_deref() {
                    Some("commentary") => Some(MessagePhase::Commentary),
                    Some("final_answer") => Some(MessagePhase::FinalAnswer),
                    Some(_) | None => None,
                })
                .collect();
            assert_eq!(phases, expected, "{name}");
            // The first captures' `-old-` twins declared no AIR; C1's twin
            // declared it without `planContentDelta`, so it has phases.
            if name.contains("-old-") && !name.ends_with("plan-stream") {
                assert!(phases.iter().all(Option::is_none), "{name}");
            } else {
                // Every AIR message has a phase; a turn ended by the plan's
                // review or a stop has only commentary.
                assert!(phases.iter().all(Option::is_some), "{name}");
                answers += phases.iter().filter(|phase| **phase == Some(MessagePhase::FinalAnswer)).count();
            }
        }
        assert!(answers > 0);
    }

    /// The only Markdown plan `agent` holds, uncut.
    fn streamed_plan(agent: &Agent) -> String {
        let plans = agent.s.transcript.plans();
        assert_eq!(plans.len(), 1);
        match &plans[0].body {
            brindle_transcript::PlanBody::Markdown { text, cut: false, .. } => text.clone(),
            brindle_transcript::PlanBody::Markdown { .. } | brindle_transcript::PlanBody::Items { .. } => {
                panic!("an uncut Markdown plan")
            }
        }
    }

    /// The plan a capture's review (`session/request_permission`) carried
    /// in its `rawInput.plan`.
    fn reviewed_plan(log: &[u8]) -> String {
        log.split(|b| *b == b'\n')
            .filter_map(|line| line.strip_prefix(b"a>c\t"))
            .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
            .find(|line| line["method"] == "session/request_permission")
            .and_then(|line| line["params"]["toolCall"]["rawInput"]["plan"].as_str().map(str::to_owned))
            .expect("a review")
    }

    /// Capture C1 (`agents-air-codex`): Codex's streamed plan, one whole
    /// report then appended text with no separator, ends as the review's
    /// `rawInput.plan`, as its `-old-` twin's whole reports do; the
    /// review is a permission request with its two options.
    #[test]
    fn codexs_streamed_plan_ends_as_its_review_as_its_whole_twin_does() {
        let streamed = air_replay(include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-plan-stream.log"));
        let whole = air_replay(include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-old-plan-stream.log"));
        assert_eq!(
            streamed_plan(&streamed),
            reviewed_plan(include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-plan-stream.log"))
        );
        assert_eq!(
            streamed_plan(&whole),
            reviewed_plan(include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-old-plan-stream.log"))
        );
        let kinds = |agent: &Agent| -> Vec<&'static str> {
            agent
                .events
                .iter()
                .filter(|event| matches!(event, Event::Plan { .. } | Event::PlanAppended { .. }))
                .map(Event::kind)
                .collect()
        };
        assert_eq!(kinds(&streamed), ["plan", "plan_appended", "plan_appended", "plan_appended",
            "plan_appended", "plan_appended", "plan_appended"]);
        assert!(kinds(&whole).iter().all(|kind| *kind == "plan"));
        for agent in [&streamed, &whole] {
            let Some(Entry::Permission { call, options, outcome, .. }) =
                agent.entries().into_iter().find(|entry| matches!(entry, Entry::Permission { .. }))
            else {
                panic!("the review is a permission request");
            };
            assert!(call.is_some_and(|call| call.starts_with("plan-review:")));
            let ids: Vec<&str> = options.iter().map(|option| option.id.as_str()).collect();
            assert_eq!(ids, ["implement_plan", "revise_plan"]);
            assert!(outcome.is_some(), "answered revise_plan");
            assert!(agent.notices().is_empty(), "{:?}", agent.notices());
        }
    }

    /// Codex's `/plan` keeps the option it sets, and `/goal`, a prompt
    /// prefix, sets none (`agents-air-codex`, decision 5).
    #[test]
    fn codexs_plan_command_keeps_the_option_it_sets() {
        let (_, log) = OTHER_AIR_CAPTURES
            .iter()
            .find(|(name, _)| *name == "codex-acp-2.13.0-air-options")
            .expect("the capture");
        let agent = air_replay(log);
        let command = |name: &str| {
            agent.s.transcript.commands().iter().find(|command| command.name == name).cloned().expect(name)
        };
        assert_eq!(
            command("plan").sets,
            Some(brindle_transcript::SetsOption {
                option: "collaboration_mode".into(),
                value: "plan".into(),
                reset: Some("default".into()),
            })
        );
        assert_eq!(command("goal").sets, None);
        let sets = agent.s.transcript.commands().iter().filter(|command| command.sets.is_some()).count();
        assert_eq!(sets, 1);
    }

    /// Capture C2 (`agents-air-codex`): `/plan` run as the option change it
    /// stands for (`AGENT_SET_OPTION` of `collaboration_mode`) turns plan
    /// mode on and off from Codex's answers and updates, and no command
    /// list follows either change, so `/plan`'s state is the option's.
    #[test]
    fn codexs_collaboration_mode_set_and_reset_through_the_option() {
        let log: &[u8] = include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-plan-command.log");
        let lines: Vec<&[u8]> = log.split(|b| *b == b'\n').collect();
        let sends = |line: &[u8], method: &[u8]| {
            line.starts_with(b"c>a\t") && line.windows(method.len()).any(|w| w == method)
        };
        let first_set = lines.iter().position(|line| sends(line, b"session/set_config_option")).expect("a set");
        let second_new = lines.iter().rposition(|line| sends(line, b"session/new")).expect("a second session");
        let mut agent = air_replay(&lines[..first_set].join(&b'\n'));
        let mode = |agent: &Agent| -> Option<String> {
            agent.s.transcript.options().iter().find(|option| option.id == "collaboration_mode").and_then(|option| {
                match &option.kind {
                    brindle_transcript::OptionControl::Select { current, .. } => Some(current.clone()),
                    brindle_transcript::OptionControl::Toggle { .. } => None,
                }
            })
        };
        assert_eq!(mode(&agent).as_deref(), Some("default"));
        let commands_before = agent.s.transcript.commands().to_vec();
        let mut ours: Vec<(Value, u64)> = Vec::new();
        let mut modes = Vec::new();
        for line in &lines[first_set..second_new] {
            if let Some(sent) = line.strip_prefix(b"c>a\t") {
                let sent: Value = serde_json::from_slice(sent).expect("a client line");
                let value = sent["params"]["value"].as_str().expect("a value").to_owned();
                let out = agent.cmd(Command::SetOption {
                    option: "collaboration_mode".into(),
                    value: brindle_remote_protocol::client::OptionValue::Choice { value },
                });
                assert_eq!(out.reply, Some(Ok(())));
                let written: Value = serde_json::from_slice(&out.stdin).expect("a set written");
                assert_eq!(written["method"], "session/set_config_option");
                assert_eq!(written["params"]["configId"], sent["params"]["configId"]);
                ours.push((sent["id"].clone(), written["id"].as_u64().expect("an id")));
            } else if let Some(body) = line.strip_prefix(b"a>c\t") {
                let mut message: Value = serde_json::from_slice(body).expect("an agent line");
                if let Some((_, own)) = ours.iter().find(|(captured, _)| message["id"] == *captured) {
                    message["id"] = json!(own);
                    agent.feed(&message.to_string());
                    modes.push(mode(&agent));
                } else {
                    let out = agent.feed(&message.to_string());
                    assert!(!shape(&out.events).iter().any(|kind| kind.starts_with("commands")));
                }
            }
        }
        assert_eq!(modes, [Some("plan".to_owned()), Some("default".to_owned())]);
        assert_eq!(agent.s.transcript.commands(), commands_before.as_slice());
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    /// Capture C3 (`agents-air-codex`): `session/load` replays each Codex
    /// message as one chunk keeping its `messageId` and phase, so a
    /// continued conversation keeps its commentary.
    #[test]
    fn a_codex_loads_replayed_messages_keep_their_phase() {
        let log: &[u8] = include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-load-phases-load.log");
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, load_only()));
        for line in log.split(|b| *b == b'\n') {
            let Some(body) = line.strip_prefix(b"a>c\t") else { continue };
            let Ok(mut message) = serde_json::from_slice::<Value>(body) else { continue };
            if message["method"] != "session/update" {
                continue;
            }
            message["params"]["sessionId"] = json!("s1");
            agent.feed(&message.to_string());
        }
        let id = agent.last("session/load")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!(null)));
        let phases: Vec<Option<MessagePhase>> = agent
            .entries()
            .iter()
            .filter(|entry| matches!(entry, Entry::Agent { .. }))
            .map(Entry::phase)
            .collect();
        assert_eq!(phases, [Some(MessagePhase::Commentary), Some(MessagePhase::FinalAnswer)]);
    }

    fn citation_at(entry: &Entry) -> Vec<u64> {
        entry.citations().iter().map(|citation| citation.at).collect()
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 3: a link in an
    /// agent message is cited at the run's text length, a link first
    /// starting the message empty; the text after it goes on in the run.
    #[test]
    fn a_link_in_an_agent_message_is_cited_where_it_came() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.feed(&link("https://docs.rs/serde", "serde"));
        assert_eq!(shape(&out.events), ["added agent", "cited"]);
        agent.feed(&said("See it, and "));
        agent.feed(&link("file:///n.md", "n.md"));
        agent.feed(&said("."));
        let (_, entry) = agent.last_entry();
        assert_eq!(entry.citations()[0].title.as_deref(), Some("Docs"));
        assert_eq!(citation_at(&entry), [0, 12]);
        assert_eq!(entry, Entry::Agent { text: "See it, and .".into(), citations: entry.citations().to_vec(), phase: None });
    }

    /// Past `MAX_CITATIONS` a link's name goes in as text; in a thought or
    /// relayed text a link stays a placeholder.
    #[test]
    fn a_link_past_the_most_or_outside_a_message_is_text() {
        let mut agent = Agent::ready();
        agent.turn("one");
        for _ in 0..MAX_CITATIONS {
            agent.feed(&link("https://a.b", "a"));
        }
        agent.feed(&link("https://c.d", "named"));
        let (_, entry) = agent.last_entry();
        assert_eq!(entry.citations().len(), MAX_CITATIONS);
        assert!(matches!(&entry, Entry::Agent { text, .. } if text == "named"));

        agent.feed(&update(json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "resource_link", "uri": "https://a.b", "name": "a"}})));
        assert_eq!(agent.last_entry().1, Entry::Thought { text: "[link]".into() });
        agent.feed(&update(json!({"sessionUpdate": "user_message_chunk",
            "content": {"type": "resource_link", "uri": "https://a.b", "name": "a"}})));
        assert_eq!(agent.last_entry().1, Entry::Relayed { text: "[link]".into() });
    }

    /// A replay and a page send each citation after the piece that reaches
    /// it, so the log the reducer built pages to the same entries.
    #[test]
    fn a_cited_message_pages_to_the_same_entries() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&said(&"x".repeat(TEXT_CHUNK + 10)));
        agent.feed(&link("https://a.b", "a"));
        agent.feed(&said("tail"));
        let transcript = agent.s.transcript();
        let mut copy = Transcript::new();
        for event in transcript.page(1024) {
            copy.apply(&event).expect("the page folds");
        }
        let held: Vec<_> = transcript.entries().collect();
        let paged: Vec<_> = copy.entries().collect();
        assert_eq!(held[held.len() - 1], paged[paged.len() - 1]);
        assert_eq!(citation_at(paged[paged.len() - 1].1), [TEXT_CHUNK as u64 + 10]);
    }

    #[test]
    fn a_chunk_that_isnt_text_shows_a_placeholder_in_the_run() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&said("look: "));
        agent.feed(&update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "image", "data": "AA==", "mimeType": "image/png"}})));
        assert_eq!(
            agent.last_entry().1,
            Entry::agent("look: [image]")
        );
    }

    #[test]
    fn a_chunk_over_64_kib_is_split_into_appends() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.feed(&said(&"é".repeat(TEXT_CHUNK)));
        assert_eq!(shape(&out.events), ["added agent", "appended"]);
        for event in &out.events {
            if let Event::Appended { text, .. }
            | Event::Added {
                entry: Entry::Agent { text, .. },
                ..
            } = event
            {
                assert!(text.len() <= TEXT_CHUNK);
            }
        }
    }

    // --- messages the core doesn't take ---------------------------------

    #[test]
    fn a_request_for_a_method_not_offered_is_answered_method_not_found() {
        let mut agent = Agent::ready();
        let out = agent.feed(r#"{"jsonrpc":"2.0","id":4,"method":"fs/read_text_file","params":{"path":"/etc/passwd"}}"#);
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":4,\"error\":{\"code\":-32601,\"message\":\"Method not found\"}}\n"
        );
        assert!(out.events.is_empty());
    }

    #[test]
    fn an_unknown_notification_is_ignored() {
        let mut agent = Agent::ready();
        let out = agent.feed(r#"{"jsonrpc":"2.0","method":"_vendor/ping","params":{}}"#);
        assert_eq!(out, Output::default());
    }

    #[test]
    fn an_unknown_update_kind_changes_nothing_and_the_next_chunk_is_added() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.feed(&update(
            json!({"sessionUpdate": "brand_new_kind", "payload": {"x": 1}}),
        ));
        assert!(out.events.is_empty());
        agent.feed(&said("hi"));
        assert_eq!(agent.last_entry().1, Entry::agent("hi"));
        assert!(agent.notices().is_empty());
    }


    // --- bad lines ------------------------------------------------------

    #[test]
    fn a_run_of_bad_lines_is_one_notice_with_its_count_when_a_message_follows() {
        let mut agent = Agent::ready();
        agent.turn("one");
        for line in ["hello world", "[1,2]", "42", r#"{"no":"jsonrpc"}"#] {
            assert!(agent.feed(line).events.is_empty());
        }
        let out = agent.feed(&said("hi"));
        assert_eq!(shape(&out.events), ["added notice", "added agent"]);
        assert_eq!(
            agent.notices(),
            ["4 lines from the agent weren't ACP messages"]
        );
        assert_eq!(out.wake, None);
    }

    #[test]
    fn one_bad_line_says_a_line_wasnt_an_acp_message() {
        let mut agent = Agent::ready();
        agent.feed("hello world");
        agent.feed(&said("hi"));
        assert_eq!(
            agent.notices(),
            ["a line from the agent wasn't an ACP message"]
        );
    }

    #[test]
    fn a_run_of_bad_lines_is_written_once_a_quiet_second_has_passed() {
        let mut agent = Agent::ready();
        let out = agent.feed("hello world");
        assert_eq!(out.wake, Some(agent.now + BAD_RUN_QUIET));
        agent.now += BAD_RUN_QUIET / 2;
        assert!(agent.step(Input::Tick).events.is_empty());
        agent.now += BAD_RUN_QUIET;
        let out = agent.step(Input::Tick);
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(out.wake, None);
    }

    #[test]
    fn a_blank_line_is_no_message_and_isnt_counted() {
        let mut agent = Agent::ready();
        let out = agent.step(Input::Stdout(b"\n   \r\n"));
        assert_eq!(out, Output::default());
    }

    #[test]
    fn a_batch_is_counted_and_not_answered() {
        let mut agent = Agent::ready();
        let out = agent.feed(r#"[{"jsonrpc":"2.0","id":1,"method":"fs/read_text_file"}]"#);
        assert!(out.stdin.is_empty());
        assert!(out.wake.is_some());
    }

    #[test]
    fn a_request_with_an_unusable_id_is_answered_invalid_request_and_counted() {
        let mut agent = Agent::ready();
        let out = agent.feed(r#"{"jsonrpc":"2.0","id":null,"method":"fs/read_text_file"}"#);
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"Invalid Request\"}}\n"
        );
        assert!(out.wake.is_some());
    }

    /// C-5 (`agents-process-lifecycle` decision 8): the line read reaches
    /// the holder, as consumed, ahead of the server's own answer, so a new
    /// core doesn't read it again and answer twice.
    #[test]
    fn an_unoffered_request_is_checkpointed_before_its_answer() {
        let mut agent = Agent::ready();
        let out = agent.feed(r#"{"jsonrpc":"2.0","id":4,"method":"fs/read_text_file","params":{"path":"/etc/passwd"}}"#);
        assert_eq!(out.checkpoint, Some(Moment::Answered));
        assert!(String::from_utf8_lossy(&out.stdin).contains("-32601"));
    }

    #[test]
    fn an_invalid_request_is_checkpointed_before_its_answer() {
        let mut agent = Agent::ready();
        let out = agent.feed(r#"{"jsonrpc":"2.0","id":null,"method":"fs/read_text_file"}"#);
        assert_eq!(out.checkpoint, Some(Moment::Answered));
        assert!(String::from_utf8_lossy(&out.stdin).contains("-32600"));
    }

    #[test]
    fn params_of_the_wrong_shape_count_as_a_bad_line() {
        let mut agent = Agent::ready();
        agent.feed(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1"}}"#);
        agent.feed(&said("hi"));
        assert_eq!(
            agent.notices(),
            ["a line from the agent wasn't an ACP message"]
        );
    }

    #[test]
    fn a_line_over_8_mib_is_dropped_with_a_notice() {
        let mut agent = Agent::ready();
        let mut line = vec![b'x'; super::super::lines::MAX_LINE + 1];
        line.push(b'\n');
        let out = agent.step(Input::Stdout(&line));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert!(agent.notices()[0].contains("8 MiB"));
    }

    // --- over-long requests (agents-bounds-no-silent-loss, task 2.3) -----

    /// A request line of `method` for session `session` whose params pass
    /// `SMALL_LINE`, its id first or last (as Antigravity writes it).
    fn long_request(id: Value, method: &str, session: &str, id_last: bool) -> String {
        let params = json!({"sessionId": session, "pad": "x".repeat(SMALL_LINE)});
        if id_last {
            format!(r#"{{"jsonrpc":"2.0","method":{},"params":{params},"id":{id}}}"#, json!(method))
        } else {
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
        }
    }

    fn dropped(line: &str) -> String {
        format!("a line of {} bytes from the agent was over the 8 MiB limit and was dropped", line.len())
    }

    #[test]
    fn an_over_long_permission_request_is_answered_cancelled_and_the_turn_goes_on() {
        for id_last in [false, true] {
            let mut agent = Agent::ready();
            agent.turn("go");
            agent.small_lines();
            let line = long_request(json!(7), "session/request_permission", "s1", id_last);
            let out = agent.feed(&line);
            assert_eq!(
                agent.sent.last(),
                Some(&json!({"jsonrpc": "2.0", "id": 7, "result": {"outcome": {"outcome": "cancelled"}}}))
            );
            assert_eq!(shape(&out.events), ["added notice"], "no entry");
            assert_eq!(
                agent.notices(),
                [format!(
                    "the agent asked for a permission in a message of {} bytes, over the 8 MiB limit, which was answered cancelled",
                    line.len()
                )]
            );
            assert_eq!(out.checkpoint, Some(Moment::Answered));
            assert_eq!(*agent.turn_state(), TurnState::Working);
            assert!(agent.s.rpc().waiting().is_empty(), "never held");
        }
    }

    #[test]
    fn an_over_long_form_is_declined_and_a_terminal_request_refused() {
        let mut agent = Agent::ready();
        agent.small_lines();
        let line = long_request(json!("q1"), "elicitation/create", "s1", true);
        let out = agent.feed(&line);
        assert_eq!(agent.sent.last(), Some(&json!({"jsonrpc": "2.0", "id": "q1", "result": {"action": "decline"}})));
        assert_eq!(out.checkpoint, Some(Moment::Answered));
        assert_eq!(
            agent.notices().last().cloned(),
            Some(format!(
                "the agent asked a question in a message of {} bytes, over the 8 MiB limit, which was declined",
                line.len()
            ))
        );
        // Terminals not offered: as an unoffered method, with the drop notice.
        let line = long_request(json!(8), "terminal/create", "s1", false);
        agent.feed(&line);
        assert_eq!(agent.sent.last().map(|answer| answer["error"]["code"].clone()), Some(json!(-32601)));
        assert_eq!(agent.notices().last(), Some(&dropped(&line)));
        let line = long_request(json!(9), "fs/read_text_file", "s1", false);
        agent.feed(&line);
        assert_eq!(agent.sent.last().map(|answer| answer["error"]["code"].clone()), Some(json!(-32601)));
        assert_eq!(agent.notices().last(), Some(&dropped(&line)));
        // Terminals offered: refused as too large.
        let mut agent = Agent::new();
        assert!(agent.s.offer_terminals(Some(&std::collections::BTreeMap::new())));
        agent.spawned();
        agent.feed(&initialized(1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent.small_lines();
        let line = long_request(json!(10), "terminal/create", "s1", true);
        let out = agent.feed(&line);
        assert_eq!(
            agent.sent.last(),
            Some(&json!({"jsonrpc": "2.0", "id": 10,
                "error": {"code": -32600, "message": "the request was over the 8 MiB limit"}}))
        );
        assert_eq!(out.checkpoint, Some(Moment::Answered));
        assert_eq!(
            agent.notices(),
            [format!("the agent's terminal request of {} bytes was over the 8 MiB limit and was refused", line.len())]
        );
    }

    #[test]
    fn an_over_long_subagent_permission_is_answered_with_its_notice_in_the_main_log() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
            "update": {"sessionUpdate": "subagent_spawned", "subagentSessionId": "c1", "name": "Worker", "task": "t"}}})
            .to_string());
        agent.ask(json!(3), &ALLOW_REJECT);
        let waiting = agent.s.rpc().waiting().len();
        agent.small_lines();
        let line = long_request(json!(11), "session/request_permission", "c1", true);
        agent.feed(&line);
        assert_eq!(
            agent.sent.last(),
            Some(&json!({"jsonrpc": "2.0", "id": 11, "result": {"outcome": {"outcome": "cancelled"}}}))
        );
        assert!(agent.notices().last().is_some_and(|notice| notice.contains("answered cancelled")));
        assert_eq!(agent.s.rpc().waiting().len(), waiting, "the waiting count is unchanged");
    }

    #[test]
    fn an_over_long_notification_unknown_line_or_answer_to_nothing_keeps_the_drop_notice() {
        let mut agent = Agent::ready();
        agent.small_lines();
        let notification = format!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"pad":"{}"}}}}"#, "x".repeat(SMALL_LINE));
        let unknown = format!(r#"{{"id":1,"method":"m","params":"{}"}}"#, "x".repeat(SMALL_LINE));
        let stray = long_answer(99);
        for line in [&notification, &unknown, &stray] {
            let out = agent.feed(line);
            assert_eq!(shape(&out.events), ["added notice"]);
            assert_eq!(agent.notices().last(), Some(&dropped(line)));
            assert!(out.stdin.is_empty());
        }
    }

    #[test]
    fn control_characters_become_u_fffd_but_tab_newline_and_crlf_stay() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&said("a\u{1b}[2Jb\tc\r\nd\re\u{9b}f\u{7f}é"));
        assert_eq!(
            agent.last_entry().1,
            Entry::agent("a\u{fffd}[2Jb\tc\r\nd\u{fffd}e\u{fffd}f\u{fffd}é")
        );
    }

    #[test]
    fn a_crlf_cut_between_chunks_is_kept() {
        assert_eq!(clean("a\r"), "a\r");
        assert_eq!(clean("\nb"), "\nb");
        assert_eq!(clean("a\rb"), "a\u{fffd}b");
    }

    #[test]
    fn text_from_the_agent_passes_unchanged_through_the_pipes() {
        let mut agent = Agent::ready();
        agent.turn("one");
        // The bytes arrive cut inside a UTF-8 sequence.
        let line = format!("{}\n", said("tab\there\r\nend ünïcödé 🦀"));
        let (front, back) = line
            .as_bytes()
            .split_at(line.find('🦀').expect("a crab") + 2);
        agent.step(Input::Stdout(front));
        agent.step(Input::Stdout(back));
        assert_eq!(
            agent.last_entry().1,
            Entry::agent("tab\there\r\nend ünïcödé 🦀")
        );
    }

    #[test]
    fn a_users_prompt_is_cleaned_before_it_is_logged_and_sent() {
        let mut agent = Agent::ready();
        agent.prompt("a\u{1b}b");
        assert_eq!(
            agent.entries()[0],
            Entry::user("a\u{fffd}b")
        );
        assert_eq!(
            agent.last("session/prompt")["params"]["prompt"][0]["text"],
            "a\u{fffd}b"
        );
    }


    // --- the log's bound (decision 14) ----------------------------------

    /// Feeds alternating agent and thought chunks of 1 MiB, each its own
    /// entry, until the log is past its bound.
    fn fill(agent: &mut Agent) -> Vec<Output> {
        let text = "x".repeat(1024 * 1024);
        (0..18)
            .map(|n| {
                let kind = if n % 2 == 0 {
                    "agent_message_chunk"
                } else {
                    "agent_thought_chunk"
                };
                agent.feed(&chunk(kind, &text))
            })
            .collect()
    }

    #[test]
    fn the_log_is_trimmed_past_16_mib_keeping_the_newest_entries() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let outs = fill(&mut agent);
        // One trim for the crossing, down to the low mark, not one per
        // entry past the limit.
        let trims: Vec<usize> = outs
            .iter()
            .enumerate()
            .filter(|(_, out)| {
                out.events
                    .iter()
                    .any(|event| matches!(event, Event::Trimmed { .. }))
            })
            .map(|(n, _)| n)
            .collect();
        assert_eq!(trims.len(), 1, "{trims:?}");
        let mut at_trim = Agent::ready();
        at_trim.turn("one");
        let text = "x".repeat(1024 * 1024);
        for n in 0..=trims[0] {
            let kind = if n % 2 == 0 {
                "agent_message_chunk"
            } else {
                "agent_thought_chunk"
            };
            at_trim.feed(&chunk(kind, &text));
        }
        assert!(at_trim.s.transcript.encoded_len() <= LOG_TRIM_TO);
        assert!(at_trim.s.transcript.encoded_len() > LOG_TRIM_TO - 2 * 1024 * 1024);
        assert!(agent.s.transcript.encoded_len() <= LOG_LIMIT);
        assert!(agent.s.transcript.dropped() > 0);
        let replay = agent.s.transcript.replay();
        assert!(
            matches!(replay[0], Event::Trimmed { .. }),
            "a replay starts with it"
        );
        assert_eq!(
            agent.s.transcript.next_id(),
            EntryId(20),
            "the newest entries stay"
        );
    }

    #[test]
    fn trimming_answers_a_waiting_permission_it_drops_and_forgets_its_tool_ids() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&tool_call("call_1", "Write", "pending"));
        agent.ask(json!(0), &ALLOW_REJECT);
        let outs = fill(&mut agent);
        let answered: Vec<u8> = outs.iter().flat_map(|out| out.stdin.clone()).collect();
        assert_eq!(
            answered,
            b"{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"outcome\":{\"outcome\":\"cancelled\"}}}\n"
        );
        assert!(agent.s.rpc().waiting().is_empty());
        assert!(agent.s.process.book.tools.is_empty());
        assert_eq!(*agent.turn_state(), TurnState::Working);
    }

    /// `agents-form-elicitation` decision 5: a trim that drops a waiting
    /// question answers its form `cancel`, saying so.
    #[test]
    fn trimming_answers_a_waiting_question_it_drops_cancel() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(
            &json!({"jsonrpc": "2.0", "id": "q", "method": "elicitation/create",
                    "params": {"sessionId": "s1", "mode": "form", "message": "Pick",
                               "requestedSchema": {"type": "object", "properties": {"b": {"type": "boolean"}}}}})
            .to_string(),
        );
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
        let outs = fill(&mut agent);
        let answered: Vec<u8> = outs.iter().flat_map(|out| out.stdin.clone()).collect();
        assert_eq!(answered, b"{\"jsonrpc\":\"2.0\",\"id\":\"q\",\"result\":{\"action\":\"cancel\"}}\n");
        assert!(agent.s.rpc().waiting().is_empty());
        assert_eq!(*agent.turn_state(), TurnState::Working);
        assert!(
            agent
                .notices()
                .iter()
                .any(|notice| notice == "1 waiting question(s) left the log and were answered cancel")
        );
    }

    /// The client's copy and a checkpoint's segments fold what the reducer
    /// emits, so the log changes only through `Output.events`
    /// (`agents-log-paging` decision 6). `Agent::step` checks the client's
    /// fold after every step; this folds from a base taken mid-session
    /// across every kind of change: a turn, a tool call and a permission,
    /// a retitle, a login demanded, an exit and a restart, and a muted load.
    #[test]
    fn the_log_changes_only_through_the_events_a_step_emits() {
        let mut agent = Agent::ready_offering(both());
        agent.turn("zero");
        let mut copy = Transcript::new();
        for event in agent.s.transcript().replay() {
            copy.apply(&event).expect("the replay folds");
        }
        let from = agent.events.len();
        let id = agent.prompt_id();
        agent.feed(&tool_call("call_1", "Write", "pending"));
        let entry = agent.ask(json!(0), &ALLOW_REJECT);
        agent.cmd(Command::Answer {
            entry,
            option: Some("allow".into()),
        });
        agent.feed(&tool_update("call_1", "completed"));
        agent.feed(&said("Done."));
        agent.end(id, "end_turn");
        agent.feed(&update(
            json!({"sessionUpdate": "session_info_update", "title": "A title"}),
        ));
        let id = agent.turn("one");
        agent.prompt("two");
        agent.feed(&error(id, AUTH_REQUIRED, "Authentication required"));
        assert!(matches!(agent.agent_state(), AgentState::LoginRequired { .. }));
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        agent.feed(&said("replayed"));
        agent.feed(&permission(json!(7), "call_2", &ALLOW_REJECT));
        let load = agent.last("session/load")["id"].as_u64().expect("an id");
        agent.feed(&result(load, json!({})));
        assert!(
            agent
                .notices()
                .iter()
                .any(|notice| notice.contains("wasn't shown")),
            "{:?}",
            agent.notices()
        );
        for event in &agent.events[from..] {
            copy.apply(event).expect("each event folds");
        }
        assert_eq!(&copy, agent.s.transcript());
    }

    // --- activity (decision 15's table, row by row) ---------------------

    #[test]
    fn a_starting_agent_is_working() {
        let mut agent = Agent::new();
        assert_eq!(agent.activity(), Activity::Working);
        agent.spawned();
        assert_eq!(agent.activity(), Activity::Working);
    }

    #[test]
    fn a_running_or_cancelling_turn_is_working() {
        let mut agent = Agent::ready();
        agent.turn("one");
        assert_eq!(agent.activity(), Activity::Working);
        agent.cmd(Command::Cancel);
        assert_eq!(agent.activity(), Activity::Working);
    }

    #[test]
    fn a_waiting_permission_request_is_blocked() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.ask(json!(0), &ALLOW_REJECT);
        assert_eq!(agent.activity(), Activity::Blocked);
    }

    #[test]
    fn a_turn_ended_with_end_turn_is_done() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.end(id, "end_turn");
        assert_eq!(agent.activity(), Activity::Done);
    }

    #[test]
    fn a_new_session_or_a_cancelled_turn_is_idle() {
        let mut agent = Agent::ready();
        assert_eq!(agent.activity(), Activity::Idle);
        let id = agent.turn("one");
        agent.cmd(Command::Cancel);
        agent.end(id, "cancelled");
        assert_eq!(agent.activity(), Activity::Idle);
    }

    #[test]
    fn another_stop_a_failed_turn_a_login_a_failure_or_an_exit_is_an_error() {
        for stop in ["max_tokens", "max_turn_requests", "refusal", "paused"] {
            let mut agent = Agent::ready();
            let id = agent.turn("one");
            agent.end(id, stop);
            assert_eq!(agent.activity(), Activity::Error, "{stop}");
        }
        let mut failed = Agent::ready();
        let id = failed.turn("one");
        failed.feed(&error(id, -1, "no"));
        assert_eq!(failed.activity(), Activity::Error);

        let mut login = Agent::new();
        login.spawned();
        login.feed(&result(1, json!({"protocolVersion": 1})));
        login.feed(&error(2, -32000, "log in"));
        assert_eq!(login.activity(), Activity::Error);

        let mut broken = Agent::ready();
        broken.step(Input::Fault { reason: "x".into() });
        assert_eq!(broken.activity(), Activity::Error);

        let mut exited = Agent::ready();
        exited.step(Input::Exited {
            code: Some(0),
            stderr: b"",
        });
        assert_eq!(exited.activity(), Activity::Error);
    }

    #[test]
    fn the_slot_never_changes_the_activity() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        let before = agent.activity();
        agent.prompt("two");
        assert_eq!(agent.activity(), before);
        agent.end(id, "max_tokens");
        let before = agent.activity();
        agent.cmd(Command::Unqueue);
        assert_eq!(agent.activity(), before);
    }

    // --- the captured sessions ------------------------------------------

    const CAPTURES: [(&str, &[u8]); 14] = [
        (
            "antigravity-1.5.16-reject",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-reject.log"),
        ),
        (
            "antigravity-1.5.16-trusted-workspace",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-trusted-workspace.log"),
        ),
        (
            "claude-agent-acp-0.112.0-auto",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-auto.log"),
        ),
        (
            "claude-agent-acp-0.112.0-haiku-reject",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-haiku-reject.log"),
        ),
        (
            "claude-agent-acp-0.112.0-reject",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-reject.log"),
        ),
        (
            "claude-code-acp-0.16.2-reject",
            include_bytes!("../../../tests/fixtures/acp/claude-code-acp-0.16.2-reject.log"),
        ),
        (
            "codex-acp-2.12.0-reject",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.0-reject.log"),
        ),
        (
            "copilot-1.0.115-reject",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.115-reject.log"),
        ),
        // `agents-tool-content` task 1.1: an allowed edit of an existing
        // file and an allowed `seq 1 4`, with today's `initialize` and once
        // more offering `clientCapabilities.terminal`.
        (
            "antigravity-1.5.16-edit-run",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-edit-run.log"),
        ),
        (
            "antigravity-1.5.16-edit-run-terminal",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-edit-run-terminal.log"),
        ),
        (
            "claude-agent-acp-0.112.0-edit-run",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-edit-run.log"),
        ),
        (
            "claude-agent-acp-0.112.0-edit-run-terminal",
            include_bytes!(
                "../../../tests/fixtures/acp/claude-agent-acp-0.112.0-edit-run-terminal.log"
            ),
        ),
        (
            "codex-acp-2.12.0-edit-run",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.0-edit-run.log"),
        ),
        (
            "codex-acp-2.12.0-edit-run-terminal",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.0-edit-run-terminal.log"),
        ),
    ];

    /// Hand-written lines with values no agent sent yet, for a session
    /// already ready in `sess-1`.
    const HANDWRITTEN: &[u8] =
        include_bytes!("../../../tests/fixtures/acp/handwritten-unknown-values.log");

    const GEMINI: &[u8] =
        include_bytes!("../../../tests/fixtures/acp/gemini-0.71.1-login-on-stdout.log");

    /// Plays a captured session through the reducer: the agent's lines are
    /// fed (the answers to the core's requests renumbered to the ids the
    /// core gave, and those to requests Brindle doesn't send skipped), the
    /// capture's prompts are sent as commands (`after_prompt` runs after
    /// each), and its permission answers are given by the option's kind,
    /// checking the line written against the captured one.
    fn replay(log: &[u8], after_prompt: impl FnMut(&mut Agent)) -> Agent {
        let mut agent = Agent::in_dir("/home/user/scratch");
        agent.spawned();
        replay_into(agent, log, after_prompt)
    }

    fn replay_into(
        mut agent: Agent,
        log: &[u8],
        mut after_prompt: impl FnMut(&mut Agent),
    ) -> Agent {
        let mut ours: Vec<(Value, u64)> = Vec::new();
        let mut skipped: Vec<Value> = Vec::new();
        for line in log.split(|b| *b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Some(sent) = line.strip_prefix(b"c>a\t") {
                let sent: Value = serde_json::from_slice(sent).expect("a client line");
                let id = sent["id"].clone();
                match sent["method"].as_str() {
                    Some(method @ ("initialize" | "session/new")) => {
                        let line = agent.last(method).clone();
                        if line["id"] == id {
                            // The captures before `agents-login` sent no
                            // `auth.terminal`; rpc's tests pin the
                            // capabilities against the later capture.
                            let (mut ours_line, mut sent) = (line.clone(), sent.clone());
                            if method == "initialize" {
                                ours_line["params"]["clientCapabilities"] = Value::Null;
                                sent["params"]["clientCapabilities"] = Value::Null;
                            }
                            // They were made before Brindle's instructions
                            // (`agents-brindle-instructions`).
                            let text = instructions::compose(Instructions::Carried);
                            if ours_line["params"].get("_meta") == Some(&json!({"antigravity": {"systemPrompt": {"append": text}}}))
                                && let Some(params) = ours_line["params"].as_object_mut()
                            {
                                params.remove("_meta");
                            }
                            assert_eq!(ours_line, sent, "the core's {method}");
                        }
                        ours.push((id, line["id"].as_u64().expect("an id")));
                    }
                    Some("session/prompt") => {
                        let text = sent["params"]["prompt"][0]["text"].as_str().expect("text");
                        assert_eq!(agent.prompt(text).reply, Some(Ok(())));
                        ours.push((id, agent.prompt_id()));
                        after_prompt(&mut agent);
                    }
                    // A rename (`agents-session-info` decision 8), sent
                    // through `AGENT_SET_TITLE`: the title the core sends
                    // is cleaned, so the line isn't the captured one.
                    Some("session/set_title") => {
                        let title = sent["params"]["title"].as_str().expect("a title");
                        let out = agent.cmd(Command::SetTitle {
                            title: title.into(),
                        });
                        assert_eq!(out.reply, Some(Ok(())), "a rename to {title:?}");
                        let line: Value =
                            serde_json::from_slice(&out.stdin).expect("a rename sent");
                        assert_eq!(line["method"], "session/set_title");
                        ours.push((id, line["id"].as_u64().expect("an id")));
                    }
                    Some(_) => skipped.push(id),
                    None => {
                        let wire = Id::parse(&id).expect("an id");
                        let main = agent
                            .s
                            .rpc()
                            .waiting()
                            .iter()
                            .find(|(_, waiting)| waiting.id == wire)
                            .map(|(entry, _)| (None, *entry));
                        // Or one in a subagent's log (`agents-air-background-work`).
                        let (thread, entry) = main
                            .or_else(|| {
                                agent
                                    .s
                                    .rpc()
                                    .children_waiting()
                                    .iter()
                                    .find(|held| held.id == wire)
                                    .map(|held| (Some(held.thread), held.entry))
                            })
                            .expect("a waiting request");
                        let held = match thread {
                            None => agent.s.transcript.entry(entry),
                            Some(thread) => agent
                                .s
                                .children
                                .log(thread)
                                .and_then(|log| log.transcript.entry(entry)),
                        };
                        let Some(Entry::Permission { options, .. }) = held else {
                            panic!("no permission entry");
                        };
                        let captured = sent["result"]["outcome"]["optionId"]
                            .as_str()
                            .expect("an option");
                        let kind = options
                            .iter()
                            .find(|o| o.id == captured)
                            .expect("offered")
                            .kind;
                        let chosen = options
                            .iter()
                            .find(|o| o.kind == kind)
                            .expect("a kind")
                            .id
                            .clone();
                        let out = agent.cmd(match thread {
                            None => Command::Answer {
                                entry,
                                option: Some(chosen),
                            },
                            Some(thread) => Command::AnswerSubagent {
                                thread,
                                entry,
                                option: Some(chosen),
                            },
                        });
                        assert_eq!(out.reply, Some(Ok(())));
                        assert_eq!(
                            out.stdin,
                            [&serde_json::to_vec(&sent).expect("json")[..], b"\n"].concat()
                        );
                    }
                }
            } else if let Some(from_agent) = line.strip_prefix(b"a>c\t") {
                let mut bytes = from_agent.to_vec();
                if let Ok(mut message) = serde_json::from_slice::<Value>(from_agent)
                    && message.get("method").is_none()
                    && let Some(id) = message.get("id").cloned()
                {
                    if skipped.contains(&id) {
                        continue;
                    }
                    if let Some((_, own)) = ours.iter().find(|(captured, _)| *captured == id) {
                        message["id"] = Value::from(*own);
                    }
                    bytes = message.to_string().into_bytes();
                }
                bytes.push(b'\n');
                agent.step(Input::Stdout(&bytes));
            }
        }
        agent
    }

    #[test]
    fn every_captured_session_reduces_with_no_fault_and_the_clients_fold_agreeing() {
        for (name, log) in CAPTURES {
            let agent = replay(log, |_| {});
            assert!(
                matches!(agent.s.phase(), Phase::Ready { .. }),
                "{name}: {:?}",
                agent.s.phase()
            );
            assert!(
                matches!(agent.turn_state(), TurnState::Ended { .. }),
                "{name}: {:?}",
                agent.turn_state()
            );
            assert!(agent.s.rpc().outgoing().is_empty(), "{name}");
        }
    }

    // --- the AIR captures (`agents-air-extensions` task 1.1) ---------------

    /// claude-agent-acp 0.115.1 with the AIR declaration, and (`-old-`)
    /// with the one before it, through `scripts/capture-air.py`'s scenarios.
    const AIR_CAPTURES: [(&str, &[u8]); 14] = [
        ("air-bash", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-bash.log")),
        ("air-compact", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-compact.log")),
        ("air-edit-write", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-edit-write.log")),
        ("air-mcp-skill", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-mcp-skill.log")),
        ("air-options", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-options.log")),
        ("air-plan", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-plan.log")),
        ("air-suggestion", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-suggestion.log")),
        ("air-old-bash", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-bash.log")),
        ("air-old-compact", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-compact.log")),
        ("air-old-edit-write", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-edit-write.log")),
        ("air-old-mcp-skill", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-mcp-skill.log")),
        ("air-old-options", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-options.log")),
        ("air-old-plan", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-plan.log")),
        ("air-old-suggestion", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-suggestion.log")),
    ];

    /// codex-acp 2.13.0, Copilot 1.0.122, and Antigravity 1.5.20 through
    /// the same scenarios, with the AIR declaration and (`-old-`) without:
    /// what Brindle's declaration does to agents other than Claude.
    const OTHER_AIR_CAPTURES: [(&str, &[u8]); 33] = [
        ("antigravity-1.5.20-air-bash", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-bash.log")),
        ("antigravity-1.5.20-air-compact", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-compact.log")),
        ("antigravity-1.5.20-air-edit-write", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-edit-write.log")),
        ("antigravity-1.5.20-air-old-bash", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-old-bash.log")),
        ("antigravity-1.5.20-air-old-compact", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-old-compact.log")),
        ("antigravity-1.5.20-air-old-edit-write", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-old-edit-write.log")),
        ("antigravity-1.5.20-air-old-options", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-old-options.log")),
        ("antigravity-1.5.20-air-old-suggestion", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-old-suggestion.log")),
        ("antigravity-1.5.20-air-options", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-options.log")),
        ("antigravity-1.5.20-air-suggestion", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.20-air-suggestion.log")),
        ("codex-acp-2.13.0-air-bash", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-bash.log")),
        ("codex-acp-2.13.0-air-compact", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-compact.log")),
        ("codex-acp-2.13.0-air-edit-write", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-edit-write.log")),
        ("codex-acp-2.13.0-air-old-bash", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-old-bash.log")),
        ("codex-acp-2.13.0-air-old-compact", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-old-compact.log")),
        ("codex-acp-2.13.0-air-old-edit-write", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-old-edit-write.log")),
        ("codex-acp-2.13.0-air-old-options", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-old-options.log")),
        ("codex-acp-2.13.0-air-old-suggestion", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-old-suggestion.log")),
        ("codex-acp-2.13.0-air-options", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-options.log")),
        ("codex-acp-2.13.0-air-suggestion", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-suggestion.log")),
        // `agents-air-codex` captures C1 and C4 (a load's and a resume's
        // replays, C3, start from a conversation, and C2's `/plan` from a
        // config option set, so neither replays from `session/new`).
        ("codex-acp-2.13.0-air-plan-stream", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-plan-stream.log")),
        ("codex-acp-2.13.0-air-old-plan-stream", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-old-plan-stream.log")),
        ("codex-acp-2.13.0-air-cancel-commentary", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-cancel-commentary.log")),
        ("copilot-1.0.122-air-bash", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-bash.log")),
        ("copilot-1.0.122-air-compact", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-compact.log")),
        ("copilot-1.0.122-air-edit-write", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-edit-write.log")),
        ("copilot-1.0.122-air-old-bash", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-old-bash.log")),
        ("copilot-1.0.122-air-old-compact", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-old-compact.log")),
        ("copilot-1.0.122-air-old-edit-write", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-old-edit-write.log")),
        ("copilot-1.0.122-air-old-options", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-old-options.log")),
        ("copilot-1.0.122-air-old-suggestion", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-old-suggestion.log")),
        ("copilot-1.0.122-air-options", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-options.log")),
        ("copilot-1.0.122-air-suggestion", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.122-air-suggestion.log")),
    ];

    /// Each AIR capture replays through the capture reader with no fault,
    /// its session ready and its last turn ended.
    /// An AIR capture replayed. The script ran in a Windows temp directory,
    /// and mcp-skill named its MCP server: the core sends neither.
    fn air_replay(log: &[u8]) -> Agent {
        let log: Vec<u8> = log
            .split(|b| *b == b'\n')
            .map(|line| match line.strip_prefix(b"c>a\t").map(serde_json::from_slice::<Value>) {
                Some(Ok(mut sent)) if sent["method"] == "session/new" => {
                    sent["params"] = json!({"cwd": "/home/user/scratch", "mcpServers": []});
                    [&b"c>a\t"[..], sent.to_string().as_bytes()].concat()
                }
                _ => line.to_vec(),
            })
            .collect::<Vec<_>>()
            .join(&b'\n');
        replay(&log, |_| {})
    }

    fn air_capture(name: &str) -> Agent {
        let (_, log) = AIR_CAPTURES.iter().find(|(own, _)| *own == name).expect("a capture");
        air_replay(log)
    }

    fn tool_entries(agent: &Agent) -> Vec<Entry> {
        agent.entries().into_iter().filter(|entry| matches!(entry, Entry::Tool { .. })).collect()
    }

    #[test]
    fn every_air_capture_replays() {
        for (name, log) in AIR_CAPTURES {
            let agent = air_replay(log);
            assert!(matches!(agent.s.phase(), Phase::Ready { .. }), "{name}: {:?}", agent.s.phase());
            // The options scenario sends no prompt.
            let ended = matches!(agent.turn_state(), TurnState::Ended { .. });
            let idle = name.ends_with("options") && matches!(agent.turn_state(), TurnState::Idle);
            assert!(ended || idle, "{name}: {:?}", agent.turn_state());
        }
    }

    /// The other agents' captures replay with no fault, a ready session and
    /// each turn ended; none of them leaves a patch unshown.
    #[test]
    fn every_other_agents_air_capture_replays() {
        for (name, log) in OTHER_AIR_CAPTURES {
            let agent = air_replay(log);
            assert!(matches!(agent.s.phase(), Phase::Ready { .. }), "{name}: {:?}", agent.s.phase());
            let ended = matches!(agent.turn_state(), TurnState::Ended { .. });
            let idle = name.ends_with("options") && matches!(agent.turn_state(), TurnState::Idle);
            assert!(ended || idle, "{name}: {:?}", agent.turn_state());
            let unshown = tool_entries(&agent)
                .iter()
                .flat_map(content_of)
                .any(|item| matches!(item, ToolItem::Text { text, .. } if text.contains("couldn't be shown")));
            assert!(!unshown, "{name}");
            let entries = agent.entries();
            let compacted = entries.iter().any(|entry| {
                matches!(entry, Entry::Compaction { status: CompactionStatus::Completed, .. })
            });
            let failed = entries.iter().any(|entry| matches!(entry, Entry::Failure(_)));
            assert!(!failed, "{name}");
            // Only codex-acp takes the declaration: its /compact becomes a
            // compaction entry (a tool call without it), and its predicted
            // prompt, sent only as `_meta.promptSuggestions`, is kept.
            let codex_air = name.starts_with("codex-acp") && !name.contains("-old-");
            assert_eq!(compacted, codex_air && name.ends_with("compact"), "{name}");
            if codex_air && name.ends_with("suggestion") {
                assert!(agent.s.transcript.suggestion().is_some(), "{name}");
            }
            if !codex_air {
                assert_eq!(agent.s.transcript.suggestion(), None, "{name}");
            }
            if codex_air && name.ends_with("edit-write") {
                let diffs = tool_entries(&agent)
                    .iter()
                    .flat_map(content_of)
                    .filter(|item| matches!(item, ToolItem::Diff(change) if !change.hunks.is_empty()))
                    .count();
                assert!(diffs > 0, "{name}");
            }
        }
    }

    /// `agents-air-background-work` captures B1–B13, with its declaration
    /// (`--declare background`). B7, `…-subagent-load`, starts from
    /// `session/load` and is replayed by
    /// `the_background_work_load_capture_replays`.
    const BACKGROUND_CAPTURES: [(&str, &[u8]); 16] = [
        ("antigravity-1.5.27-air-background-bash", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-air-background-bash.log")),
        ("antigravity-1.5.27-air-background-suggestion", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-air-background-suggestion.log")),
        ("claude-agent-acp-0.117.1-air-bg-bash", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-bg-bash.log")),
        ("claude-agent-acp-0.117.1-air-bg-stop", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-bg-stop.log")),
        ("claude-agent-acp-0.117.1-air-forked-skill", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-forked-skill.log")),
        ("claude-agent-acp-0.117.1-air-goal", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-goal.log")),
        ("claude-agent-acp-0.117.1-air-subagent-background", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-background.log")),
        ("claude-agent-acp-0.117.1-air-subagent-cancel", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-cancel.log")),
        ("claude-agent-acp-0.117.1-air-subagent-child", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-child.log")),
        ("claude-agent-acp-0.117.1-air-subagent-parallel", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-parallel.log")),
        ("claude-agent-acp-0.117.1-air-subagent", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent.log")),
        ("codex-acp-2.14.0-air-bg-terminal", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-bg-terminal.log")),
        ("codex-acp-2.14.0-air-goal-codex", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-goal-codex.log")),
        ("codex-acp-2.14.0-air-subagent-codex", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-subagent-codex.log")),
        ("copilot-1.0.124-air-background-bash", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.124-air-background-bash.log")),
        ("copilot-1.0.124-air-background-suggestion", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.124-air-background-suggestion.log")),
    ];

    /// `agents-air-background-work` task 1.2: every background-work capture
    /// replays with no fault, a ready session and its last turn ended.
    #[test]
    fn every_other_agents_air_capture_replays_with_background_work() {
        for (name, log) in BACKGROUND_CAPTURES {
            let agent = air_replay(log);
            assert!(matches!(agent.s.phase(), Phase::Ready { .. }), "{name}: {:?}", agent.s.phase());
            // B12's resume runs a Codex turn of its own, with a permission
            // request, after the prompt's turn ended: the turn reads idle.
            let ended = matches!(agent.turn_state(), TurnState::Ended { .. });
            let idle = name.ends_with("goal-codex") && matches!(agent.turn_state(), TurnState::Idle);
            assert!(ended || idle, "{name}: {:?}", agent.turn_state());
            let failed = agent.entries().iter().any(|entry| matches!(entry, Entry::Failure(_)));
            assert!(!failed, "{name}");
        }
    }

    /// `agents-air-background-work` task 3.7, over captures B9 and B12:
    /// Claude's goal is held `active` with its advertised `clear` until
    /// `clear` sends `null`; Codex's `complete` after the resumed turn
    /// stays, the older `active` that follows ignored, until its `null`.
    #[test]
    fn the_goal_captures_hold_the_goal_until_cleared_and_ignore_an_older_snapshot() {
        use brindle_transcript::{GoalAction, GoalStatus};
        let log = |name: &str| {
            BACKGROUND_CAPTURES.iter().find(|(capture, _)| *capture == name).expect("a capture").1
        };
        let snapshot = |line: &Value| update_in(line)["_meta"]["jetbrains"]["air"]["goal"]["status"].is_string();
        let claude = log("claude-agent-acp-0.117.1-air-goal");
        let agent = air_replay(&upto(claude, 0, snapshot));
        let goal = agent.s.transcript().goal().cloned().expect("Claude's goal");
        assert_eq!((goal.status, goal.actions), (GoalStatus::Active, vec![GoalAction::Clear]));
        assert_eq!(goal.objective, "Make notes.txt list three fruits");
        assert_eq!(air_replay(claude).s.transcript().goal(), None);
        let codex = log("codex-acp-2.14.0-air-goal-codex");
        let agent = air_replay(&upto(codex, 5, snapshot));
        let goal = agent.s.transcript().goal().cloned().expect("Codex's goal");
        assert_eq!((goal.status, goal.tokens, goal.seconds), (GoalStatus::Complete, Some(8133), Some(24)));
        assert_eq!(goal.actions, GoalAction::ALL);
        assert_eq!(air_replay(codex).s.transcript().goal(), None);
    }

    /// `agents-air-background-work` tasks 2.2 and 2.3: an unreadable
    /// background-work update is ignored with one notice per kind, never a
    /// bad line, and the readable ones change nothing until group 3.
    #[test]
    fn an_unreadable_background_update_is_noticed_once_per_kind() {
        let said = |kind: &str| format!("the agent sent a {kind} update Brindle couldn't read; it was ignored");
        let mut agent = Agent::ready();
        let before = agent.entries().len();
        for _ in 0..3 {
            agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "name": "n", "task": "t"})));
            agent.feed(&update(json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1", "state": "exploded"})));
        }
        assert_eq!(agent.notices(), [said("subagent_spawned"), said("async_task_state_update")]);
        agent.feed(&update(json!({"sessionUpdate": "async_task_progress"})));
        assert_eq!(agent.notices().len(), 3);
        assert_eq!(agent.notices()[2], said("async_task_progress"));
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "c1", "name": "n", "task": "t"})));
        agent.feed(&update(json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": "b1", "name": "n", "taskType": "shell"})));
        // The three notices, and where the subagent started.
        assert_eq!(agent.entries().len(), before + 4);
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
    }

    /// Capture B7 (`agents-air-background-work`): `session/load` of B3's
    /// conversation replays with no fault, its session ready. The root's
    /// updates are fed as the continued session's; the replayed child's,
    /// under its made-up id, as they came.
    #[test]
    fn the_background_work_load_capture_replays() {
        let log: &[u8] = include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-load.log");
        let root = log
            .split(|b| *b == b'\n')
            .filter_map(|line| line.strip_prefix(b"c>a\t"))
            .filter_map(|body| serde_json::from_slice::<Value>(body).ok())
            .find(|sent| sent["method"] == "session/load")
            .and_then(|sent| sent["params"]["sessionId"].as_str().map(str::to_owned))
            .expect("a load");
        // A continue of a fresh log (a shown replay) or of a kept one
        // (muted).
        let play = |kept: bool| {
            let mut agent = Agent::new();
            agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into(), PathStyle::Posix);
            if kept && let Phase::Spawning { start: Start::Continue { log, .. } } = &mut agent.s.phase {
                *log = Log::Kept;
            }
            agent.spawned();
            agent.feed(&initialized(1, load_only()));
            for line in log.split(|b| *b == b'\n') {
                let Some(body) = line.strip_prefix(b"a>c\t") else { continue };
                let Ok(mut message) = serde_json::from_slice::<Value>(body) else { continue };
                if message["method"] != "session/update" {
                    continue;
                }
                if message["params"]["sessionId"] == root.as_str() {
                    message["params"]["sessionId"] = json!("s1");
                }
                agent.feed(&message.to_string());
            }
            let id = agent.last("session/load")["id"].as_u64().expect("an id");
            agent.feed(&result(id, json!(null)));
            assert!(matches!(agent.s.phase(), Phase::Ready { .. }), "{:?}", agent.s.phase());
            assert!(!agent.entries().iter().any(|entry| matches!(entry, Entry::Failure(_))));
            agent
        };
        // `agents-air-background-work` task 3.6 (B7): a shown replay
        // rebuilds the subagent's record and log, under the made-up id
        // Claude gives it, and a core restart keeps them.
        let shown = play(false);
        assert_eq!(shown.s.transcript.children().len(), 1);
        let (session, announced) = shown.s.children.sessions.iter().next().expect("the child");
        assert!(session.starts_with(&format!("{root}:replay-subagent:")), "{session}");
        assert!(announced.log.transcript.entries().count() > 0);
        let bytes = crate::acp::checkpoint::encode(&shown.s).expect("it fits").bytes;
        let restored = crate::acp::checkpoint::decode(&bytes, shown.now).expect("it reads");
        assert_eq!(restored, shown.s);
        // Its start is where it was announced, before the root's later calls
        // (`agents-subagent-spawn-line`, decision 9).
        assert_eq!(outline(&shown), ["notice", "user", "subagent 1", "tool echo done", "agent"]);
        // A muted replay keeps no record: the kept log has its subagents,
        // and where they started.
        let muted = play(true);
        assert!(!outline(&muted).iter().any(|line| line.starts_with("subagent ")), "{:?}", outline(&muted));
        assert!(muted.s.transcript.children().is_empty());
        assert!(muted.s.children.sessions.is_empty() && muted.s.children.muted.is_empty());
    }

    /// `agents-air-background-work` task 3.2, over captures B3, B5, B6, B11
    /// and B13: each subagent the agent announced has a record, ended as
    /// its state said, and a log holding its own traffic and nothing of
    /// the root's; it is linked only where one of its calls names a call
    /// the root's log holds (B6's second fork, the Skill call), and its
    /// permission requests wait in its log (B3, B5). The main log marks
    /// where each started, once, also one a call is linked to later
    /// (`agents-subagent-spawn-line`, task 2.4).
    #[test]
    fn the_subagent_captures_give_each_child_its_record_and_log() {
        use brindle_transcript::{ChildEnd, ChildState, ThreadId};
        // What the main log holds around each start. Claude's first message
        // is its Remote Control greeting, before the prompt.
        let places: [(&str, &[&str]); 5] = [
            (
                "claude-agent-acp-0.117.1-air-subagent",
                &["agent", "user", "subagent 1", "tool echo done", "permission", "agent"],
            ),
            (
                "claude-agent-acp-0.117.1-air-subagent-child",
                &["agent", "user", "subagent 1", "tool echo done", "permission", "agent"],
            ),
            (
                "claude-agent-acp-0.117.1-air-forked-skill",
                &["agent", "user", "subagent 1", "agent", "user", "tool Load skill: tally", "subagent 2", "agent"],
            ),
            (
                "claude-agent-acp-0.117.1-air-subagent-parallel",
                &["agent", "user", "subagent 1", "subagent 2", "agent", "agent"],
            ),
            ("codex-acp-2.14.0-air-subagent-codex", &["tool Guardian Review", "subagent 1", "tool wait", "agent"]),
        ];
        /// A capture, and per child its name, whether it is linked, and
        /// how many of its permission requests were answered.
        type Case = (&'static str, &'static [&'static str], &'static [bool], &'static [usize]);
        let cases: [Case; 5] = [
            (
                "claude-agent-acp-0.117.1-air-subagent",
                &["List files in directory"],
                &[false],
                &[1],
            ),
            ("claude-agent-acp-0.117.1-air-subagent-child", &["Run echo child"], &[false], &[1]),
            ("claude-agent-acp-0.117.1-air-forked-skill", &["/tally", "/tally"], &[false, true], &[0, 0]),
            (
                "claude-agent-acp-0.117.1-air-subagent-parallel",
                &["List txt files", "List md files"],
                &[false, false],
                &[0, 0],
            ),
            ("codex-acp-2.14.0-air-subagent-codex", &["List files"], &[false], &[0]),
        ];
        for (name, names, linked, permissions) in cases {
            let (_, log) = BACKGROUND_CAPTURES
                .iter()
                .find(|(capture, _)| *capture == name)
                .expect("a capture");
            let agent = air_replay(log);
            let children = agent.s.transcript.children();
            assert_eq!(
                children.iter().map(|child| child.name.as_str()).collect::<Vec<_>>(),
                names,
                "{name}"
            );
            for (n, child) in children.iter().enumerate() {
                assert_eq!(child.thread, ThreadId(n as u32 + 1), "{name}");
                assert_eq!(child.parent, None, "{name}");
                assert_eq!(child.state, ChildState::Ended { end: ChildEnd::Completed }, "{name}");
                assert_eq!(child.call.is_some(), linked[n], "{name}: child {n}'s link");
                if let Some(call) = child.call {
                    assert!(
                        matches!(agent.s.transcript.entry(call), Some(Entry::Tool { .. })),
                        "{name}: linked to a tool call"
                    );
                }
                let log = &agent.s.children.log(child.thread).expect("a kept log").transcript;
                assert!(log.entries().count() > 0, "{name}: child {n}'s log");
                assert_eq!(*log.turn(), TurnState::Ended { stop: StopReason::EndTurn }, "{name}");
                let asked = log
                    .entries()
                    .filter(|(_, entry)| matches!(entry, Entry::Permission { outcome: Some(_), .. }))
                    .count();
                assert_eq!(asked, permissions[n], "{name}: child {n}'s answered requests");
                // Its user-side text is relayed, never the person's; Claude
                // sends the prompt, which opens the log, and Codex doesn't,
                // so its child's log has no relayed entry (B11).
                assert!(!log.entries().any(|(_, entry)| matches!(entry, Entry::User { .. })), "{name}");
                let opens_relayed = matches!(log.entries().next(), Some((_, Entry::Relayed { .. })));
                assert_eq!(opens_relayed, name.starts_with("claude"), "{name}: child {n}'s first entry");
                if !name.starts_with("claude") {
                    assert!(!log.entries().any(|(_, entry)| matches!(entry, Entry::Relayed { .. })), "{name}");
                }
            }
            assert!(agent.s.rpc().children_waiting().is_empty(), "{name}");
            let (_, place) = places.iter().find(|(capture, _)| *capture == name).expect("its place");
            let outline = outline(&agent);
            assert!(outline.ends_with(&place.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>()), "{name}: {outline:?}");
            assert_eq!(outline.iter().filter(|line| line.starts_with("subagent ")).count(), names.len(), "{name}");
            assert!(!outline.iter().any(|line| line.starts_with("message ")), "{name}: {outline:?}");
        }
        // Codex's placeholder task is kept as it was sent.
        let (_, codex) = BACKGROUND_CAPTURES.iter().find(|(name, _)| name.ends_with("subagent-codex")).expect("a capture");
        assert_eq!(air_replay(codex).s.transcript.children()[0].task, "Delegated task for List files");
    }

    /// The main log's entries as short lines: a call by its title and the
    /// subagent it messaged, a subagent's start and a message to it by its
    /// number, the rest by kind.
    fn outline(agent: &Agent) -> Vec<String> {
        agent
            .entries()
            .iter()
            .map(|entry| match entry {
                Entry::Tool { hint: Some(ToolHint::Message { thread, .. }), title, .. } => format!("tool {title} to {}", thread.0),
                Entry::Tool { title, .. } => format!("tool {title}"),
                Entry::Subagent { thread } => format!("subagent {}", thread.0),
                Entry::SubagentMessage { thread, .. } => format!("message {}", thread.0),
                Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_)
                | Entry::Sent { .. }
                | Entry::Compaction { .. } => entry_kind(entry).to_owned(),
            })
            .collect()
    }

    /// `agents-subagent-spawn-line` task 2.2, over task 0.1's capture:
    /// Claude messages the subagent it ran with its SendMessage tool, which
    /// resumes it as `BASE:generation:2` under another name. The session
    /// holds the one subagent, its first name and task kept
    /// (`agents-start-line-first-task`), whose log goes on with the answer as a message of its own;
    /// the main log marks its start, and the call says whom it messaged
    /// and what (`agents-messaged-line-from-call`), with no entry of the
    /// resume's own; and a core restart keeps them.
    #[test]
    fn the_sendmessage_capture_resumes_its_subagent_and_names_it_in_the_call() {
        use brindle_transcript::{ChildEnd, ChildState, ThreadId};
        let log: &[u8] =
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-sendmessage.log");
        let agent = air_replay(log);
        let [child] = agent.s.transcript.children() else {
            panic!("{:?}", agent.s.transcript.children())
        };
        assert_eq!((child.thread, child.name.as_str(), child.call), (ThreadId(1), "lister", None));
        assert_eq!(child.state, ChildState::Ended { end: ChildEnd::Completed });
        assert!(child.task.starts_with("List the files in the directory"), "the first: {}", child.task);
        assert!(agent.s.children.log(ThreadId(2)).is_none());
        let own = &agent.s.children.log(ThreadId(1)).expect("its log").transcript;
        assert_eq!(*own.turn(), TurnState::Ended { stop: StopReason::EndTurn });
        let own: Vec<&Entry> = own.entries().map(|(_, entry)| entry).collect();
        let [Entry::Relayed { text: prompt }, Entry::Tool { title, .. }, Entry::Agent { text: listing, .. }, Entry::Agent { text: count, .. }] =
            own.as_slice()
        else {
            panic!("{own:?}")
        };
        assert!(prompt.starts_with("List the files") && title.starts_with("ls -la"), "{prompt} {title}");
        assert!(listing.starts_with("Files in") && listing.ends_with("notes.txt (34 bytes)"), "{listing}");
        assert!(count.contains("there is 1 file"), "{count}");
        assert_eq!(
            outline(&agent)[..5],
            ["user", "tool ToolSearch", "subagent 1", "tool SendMessage to 1", "tool ListAgents"]
        );
        assert!(!outline(&agent).iter().any(|line| line.starts_with("message ")));
        let sent_by = agent.s.process.book.tools["toolu_01XnjcQQmkMs67SEaAX2CZy6"];
        let Some(Entry::Tool { hint, .. }) = agent.s.transcript.entry(sent_by) else { panic!("no call") };
        assert!(
            matches!(hint, Some(ToolHint::Message { thread: ThreadId(1), text }) if text.starts_with("Please count the files and directories")),
            "{hint:?}"
        );
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// `agents-air-background-work` task 3.4, over captures B1, B2 and
    /// B10: each background command is a task linked to its call, the call
    /// marked backgrounded, and the task ended as the agent said; Claude's
    /// autonomous turn is a `turn` task that ran and ended (B1).
    #[test]
    fn the_background_task_captures_keep_each_task_linked_to_its_backgrounded_call() {
        use brindle_transcript::{TaskKind, TaskState};
        let cases: [(&str, &str, TaskState); 3] = [
            ("claude-agent-acp-0.117.1-air-bg-bash", "bmoe92a33", TaskState::Completed),
            ("claude-agent-acp-0.117.1-air-bg-stop", "b4mlkzt61", TaskState::Stopped),
            ("codex-acp-2.14.0-air-bg-terminal", "exec-3a7fb2a3-ccfd-43bd-b071-944b7a28f6cf", TaskState::Stopped),
        ];
        for (name, id, state) in cases {
            let (_, log) = BACKGROUND_CAPTURES
                .iter()
                .find(|(capture, _)| *capture == name)
                .expect("a capture");
            let agent = air_replay(log);
            let task = agent
                .s
                .transcript
                .tasks()
                .iter()
                .find(|task| task.id == id)
                .unwrap_or_else(|| panic!("{name}: {:?} {:?}", agent.s.transcript.tasks(), agent.notices()));
            assert_eq!((task.kind.clone(), task.state, task.stoppable), (TaskKind::Shell, state, true), "{name}");
            let call = task.call.expect("linked");
            assert!(
                matches!(agent.s.transcript.entry(call), Some(Entry::Tool { backgrounded: true, .. })),
                "{name}: the call is backgrounded"
            );
            if name.ends_with("bg-bash") {
                assert!(task.output.is_some(), "{name}: B1's progress carries the output file");
                let turn = agent.s.transcript.tasks().iter().find(|task| task.kind == TaskKind::Turn).expect("a turn");
                assert_eq!((turn.name.as_str(), turn.state), ("Claude is working", TaskState::Completed));
                assert_eq!(agent.s.transcript.agent_turn(), brindle_transcript::AgentTurn::Idle);
            }
        }
    }

    /// A capture made before this change, and the events the reducer gave
    /// for it before this change.
    macro_rules! before {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!("../../../tests/fixtures/acp/", $name, ".log")),
                include_str!(concat!("../../../tests/fixtures/air-regression/", $name, ".jsonl")),
            )
        };
    }

    /// `agents-air-extensions` task 6.1: every capture from before the AIR
    /// declaration (Codex, Copilot, Antigravity, and the older Claude ones),
    /// with the events the reducer emitted for it at `4dec5b32`, the last
    /// commit before the change's reducer work. The snapshot was made once,
    /// in a worktree of that commit, by replaying each capture as
    /// `replay_before` does and writing each event's `to_value()` as a JSON
    /// line; it is never regenerated, so a difference is a change in what
    /// these agents' sessions show. Antigravity's `plan-multistep-advertised`
    /// capture is no longer here: its `update_steps` calls are a plan now
    /// (`agents-antigravity-steps`), which `PLAN_CAPTURES` pins.
    const BEFORE_AIR: [(&str, &[u8], &str); 87] = [
        before!("agy-1.5.17-attach-embedded"),
        before!("agy-1.5.17-attach-link-at-appdata"),
        before!("agy-1.5.17-attach-link-at-home"),
        before!("agy-1.5.17-attach-link-perm-accept-edits-at-appdata"),
        before!("agy-1.5.17-attach-link-perm-auto-at-appdata"),
        before!("agy-1.5.17-attach-link-perm-plan-at-appdata"),
        before!("agy-1.5.17-attach-link"),
        before!("agy-1.5.17-attach-no-dirs-at-appdata"),
        before!("agy-1.5.17-attach-no-dirs-perm-default-at-appdata"),
        before!("agy-1.5.17-attach-no-dirs"),
        before!("agy-1.5.17-usage-cost"),
        before!("antigravity-1.5.16-auth-terminal"),
        before!("antigravity-1.5.16-edit-run-terminal"),
        before!("antigravity-1.5.16-edit-run"),
        before!("antigravity-1.5.16-list"),
        before!("antigravity-1.5.16-reject"),
        before!("antigravity-1.5.16-trusted-workspace"),
        before!("antigravity-1.5.17-client-terminal"),
        before!("antigravity-1.5.17-option-restore"),
        before!("claude-0.113.0-attach-link-at-appdata"),
        before!("claude-0.113.0-attach-link-at-home"),
        before!("claude-0.113.0-attach-link-perm-acceptEdits-at-appdata"),
        before!("claude-0.113.0-attach-link-perm-bypassPermissions-at-appdata"),
        before!("claude-0.113.0-attach-link-perm-default-at-appdata"),
        before!("claude-0.113.0-attach-link-perm-plan-at-appdata"),
        before!("claude-0.113.0-attach-no-dirs-at-appdata"),
        before!("claude-0.113.0-attach-no-dirs-perm-default-at-appdata"),
        before!("claude-agent-acp-0.112.0-auto"),
        before!("claude-agent-acp-0.112.0-edit-run-terminal"),
        before!("claude-agent-acp-0.112.0-edit-run"),
        before!("claude-agent-acp-0.112.0-haiku-reject"),
        before!("claude-agent-acp-0.112.0-list"),
        before!("claude-agent-acp-0.112.0-reject"),
        before!("claude-agent-acp-0.113.0-attach-embedded"),
        before!("claude-agent-acp-0.113.0-attach-link"),
        before!("claude-agent-acp-0.113.0-attach-no-dirs"),
        before!("claude-agent-acp-0.113.0-client-terminal"),
        before!("claude-agent-acp-0.113.0-continue-options"),
        before!("claude-agent-acp-0.113.0-option-restore"),
        before!("claude-agent-acp-0.113.0-plan-multistep"),
        before!("claude-agent-acp-0.113.0-plan-tasklist-advertised"),
        before!("claude-agent-acp-0.113.0-plan-tasklist"),
        before!("claude-agent-acp-0.113.0-set-title"),
        before!("claude-agent-acp-0.113.0-usage-cost"),
        before!("claude-code-acp-0.16.2-auth-terminal"),
        before!("claude-code-acp-0.16.2-reject"),
        before!("codex-2.12.1-attach-link-at-appdata"),
        before!("codex-2.12.1-attach-link-at-home"),
        before!("codex-2.12.1-attach-link-perm-agent-full-access-at-appdata"),
        before!("codex-2.12.1-attach-link-perm-read-only-at-appdata"),
        before!("codex-2.12.1-attach-link-perm-workspace-write-at-appdata"),
        before!("codex-2.12.1-attach-no-dirs-at-appdata"),
        before!("codex-2.12.1-attach-no-dirs-perm-read-only-at-appdata"),
        before!("codex-acp-2.12.0-auth-terminal"),
        before!("codex-acp-2.12.0-edit-run-terminal"),
        before!("codex-acp-2.12.0-edit-run"),
        before!("codex-acp-2.12.0-list"),
        before!("codex-acp-2.12.0-reject"),
        before!("codex-acp-2.12.1-attach-embedded"),
        before!("codex-acp-2.12.1-attach-link"),
        before!("codex-acp-2.12.1-attach-no-dirs"),
        before!("codex-acp-2.12.1-client-terminal"),
        before!("codex-acp-2.12.1-command-tool-call"),
        before!("codex-acp-2.12.1-continue-options"),
        before!("codex-acp-2.12.1-guardian-aborted"),
        before!("codex-acp-2.12.1-option-restore"),
        before!("codex-acp-2.12.1-plan-multistep"),
        before!("codex-acp-2.12.1-plan-tasklist-advertised"),
        before!("codex-acp-2.12.1-set-title"),
        before!("codex-acp-2.12.1-usage-cost"),
        before!("copilot-1.0.115-auth-terminal"),
        before!("copilot-1.0.115-reject"),
        before!("copilot-1.0.116-list"),
        before!("copilot-1.0.117-apply-patch"),
        before!("copilot-1.0.117-attach-embedded"),
        before!("copilot-1.0.117-attach-link-at-appdata"),
        before!("copilot-1.0.117-attach-link-at-home"),
        before!("copilot-1.0.117-attach-link-perm-auto-at-appdata"),
        before!("copilot-1.0.117-attach-link-perm-on-at-appdata"),
        before!("copilot-1.0.117-attach-link"),
        before!("copilot-1.0.117-client-terminal"),
        before!("copilot-1.0.117-continue-options"),
        before!("copilot-1.0.117-option-restore"),
        before!("copilot-1.0.117-plan-multistep"),
        before!("copilot-1.0.117-plan-tasklist-advertised"),
        before!("copilot-1.0.117-plan-tasklist"),
        before!("copilot-1.0.117-usage-cost"),
    ];

    /// A capture replayed as the snapshot was made: started in the
    /// directory its `session/new` names (else the default), with that
    /// line's parameters made the core's own (`cwd` and no MCP servers),
    /// since the attach captures sent added directories the core doesn't.
    fn replay_before(log: &[u8]) -> Agent {
        let cwd = log
            .split(|b| *b == b'\n')
            .filter_map(|line| line.strip_prefix(b"c>a\t"))
            .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
            .find(|line| line["method"] == "session/new")
            .and_then(|line| line["params"]["cwd"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "/home/user/scratch".to_owned());
        let log: Vec<u8> = log
            .split(|b| *b == b'\n')
            .map(|line| match line.strip_prefix(b"c>a\t").map(serde_json::from_slice::<Value>) {
                Some(Ok(mut sent)) if sent["method"] == "session/new" => {
                    sent["params"] = json!({"cwd": cwd, "mcpServers": []});
                    [&b"c>a\t"[..], sent.to_string().as_bytes()].concat()
                }
                _ => line.to_vec(),
            })
            .collect::<Vec<_>>()
            .join(&b'\n');
        let mut agent = Agent::in_dir(&cwd);
        agent.spawned();
        replay_into(agent, &log, |_| {})
    }

    /// Task 6.1: declaring AIR and reading `_meta` changed nothing for an
    /// agent that sent no AIR record: each capture from before the change
    /// emits the events it emitted then, one for one. The Claude captures'
    /// snapshots were written again by `agents-bounds-no-silent-loss`
    /// (decisions 5 and 6): their long command lists now go out whole, in
    /// pages, where the hidden notice said some were left out.
    #[test]
    fn the_captures_before_air_emit_the_events_they_did() {
        let mut differ = Vec::new();
        for (name, log, before) in BEFORE_AIR {
            // Whether the conversation forks came later, with
            // `agents-air-session-management` (decision 5), whether the
            // agent takes steering with `agents-prompt-ghost-text-send-now`
            // (decision 8), and what a permission request asked with
            // `agents-permission-command`: the snapshots predate them.
            let now: Vec<Value> = replay_before(log)
                .events
                .iter()
                .map(|event| {
                    let mut value = event.to_value();
                    if let Some(state) = value.get_mut("state").and_then(Value::as_object_mut) {
                        state.remove("steering");
                    }
                    if let Some(conversation) = value.get_mut("conversation").and_then(Value::as_object_mut) {
                        conversation.remove("fork");
                    }
                    if let Some(entry) = value.get_mut("entry").and_then(Value::as_object_mut)
                        && entry["type"] == "permission"
                    {
                        entry.remove("asks");
                    }
                    value
                })
                .collect();
            let then: Vec<Value> = before
                .lines()
                .map(|line| serde_json::from_str(line).expect("a snapshot line"))
                .collect();
            if now != then {
                let at = now.iter().zip(&then).position(|(a, b)| a != b).unwrap_or(now.len().min(then.len()));
                differ.push(format!(
                    "{name}: {} events, {} before; first differs at {at}:\n  now    {}\n  before {}",
                    now.len(),
                    then.len(),
                    now.get(at).map_or("(none)".into(), Value::to_string),
                    then.get(at).map_or("(none)".into(), Value::to_string),
                ));
            }
        }
        assert!(differ.is_empty(), "{}", differ.join("\n"));
    }

    /// Task 3.4: the Write and Edit capture's patches are diffs, never the
    /// placeholder; without AIR, its texts are diffed as before.
    #[test]
    fn the_edit_and_write_captures_patches_are_diffs() {
        for name in ["air-edit-write", "air-old-edit-write"] {
            let agent = air_capture(name);
            let items: Vec<ToolItem> = tool_entries(&agent).iter().flat_map(content_of).collect();
            let diffs: Vec<&FileChange> = items
                .iter()
                .filter_map(|item| match item {
                    ToolItem::Diff(change) => Some(change),
                    ToolItem::Text { .. } | ToolItem::Output(_) => None,
                })
                .collect();
            assert!(diffs.len() >= 2, "{name}: {items:?}");
            assert!(diffs.iter().any(|change| change.op == FileOp::Add), "{name}: {diffs:?}");
            assert!(diffs.iter().any(|change| change.op == FileOp::Modify), "{name}: {diffs:?}");
            assert!(diffs.iter().all(|change| !change.hunks.is_empty()), "{name}: {diffs:?}");
            assert!(
                !items.iter().any(|item| matches!(item, ToolItem::Text { text, .. } if text.contains("couldn't be shown"))),
                "{name}"
            );
        }
    }

    /// Task 3.12: the Bash capture's `commandTitle`, and the MCP and Skill
    /// capture's hints and skill marks.
    #[test]
    fn the_captures_hints_are_kept() {
        let hints = |agent: &Agent| -> Vec<ToolHint> {
            tool_entries(agent)
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Tool { hint, .. } => hint,
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        let bash = hints(&air_capture("air-bash"));
        assert!(
            bash.iter().any(|hint| matches!(hint, ToolHint::Command { description } if !description.is_empty())),
            "{bash:?}"
        );
        let agent = air_capture("air-mcp-skill");
        let found = hints(&agent);
        assert!(found.iter().any(|hint| matches!(hint, ToolHint::Mcp { .. })), "{found:?}");
        assert!(found.iter().any(|hint| matches!(hint, ToolHint::Skill { .. })), "{found:?}");
        assert!(agent.s.transcript().commands().iter().any(|command| command.skill.is_some()));
        // Without AIR, nothing is hinted.
        for name in ["air-old-bash", "air-old-mcp-skill"] {
            assert!(hints(&air_capture(name)).is_empty(), "{name}");
        }
    }

    /// Task 3.5: ExitPlanMode's permission takes the record's title.
    #[test]
    fn the_plan_captures_permission_reads_ready_to_code() {
        let agent = air_capture("air-plan");
        let titles: Vec<String> = agent
            .entries()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Permission { title, .. } => Some(title),
                Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. } => None,
            })
            .collect();
        assert!(titles.iter().any(|title| title == "Ready to code?"), "{titles:?}");
    }

    /// `agents-air-background-work` task 3.8: the plan-mode plan, sent with
    /// no path, takes the path its ExitPlanMode call named; the map is
    /// checkpointed with the rest.
    #[test]
    fn the_plan_captures_plan_mode_plan_takes_its_calls_plan_file() {
        let agent = air_capture("air-plan");
        let path = r"C:\Users\USER\.claude\plans\plan-how-to-add-virtual-allen.md";
        let plan = agent
            .s
            .transcript()
            .plan("plan-mode:toolu_016s8XBrPkwTuYmJX4DU9zwC")
            .expect("the plan-mode plan");
        assert!(matches!(&plan.body, PlanBody::Markdown { path: Some(own), .. } if own == path), "{plan:?}");
        assert_eq!(
            agent.s.plan_files.iter().map(|(call, _)| call.as_str()).collect::<Vec<_>>(),
            ["toolu_012xyskNt8T9eyNiW19Uvd7W", "toolu_016s8XBrPkwTuYmJX4DU9zwC"]
        );
        let restored = crate::acp::checkpoint::decode(
            &crate::acp::checkpoint::encode(&agent.s).expect("it fits").bytes,
            Instant::now(),
        )
        .expect("it reads");
        assert_eq!(restored.plan_files, agent.s.plan_files);
    }

    /// Task 3.7: the `/compact` capture is one compaction entry, completed,
    /// with its summary and the record's facts; without AIR, none.
    #[test]
    fn the_compact_capture_is_one_completed_compaction() {
        let agent = air_capture("air-compact");
        let compactions: Vec<Entry> =
            agent.entries().into_iter().filter(|entry| matches!(entry, Entry::Compaction { .. })).collect();
        let [Entry::Compaction { status, facts, summary, error, .. }] = &compactions[..] else {
            panic!("{compactions:?}");
        };
        assert_eq!(*status, CompactionStatus::Completed);
        assert_eq!(facts.trigger, Some(CompactionTrigger::Manual));
        assert!(facts.before.is_some() && facts.after.is_some() && facts.took_ms.is_some(), "{facts:?}");
        assert!(!summary.is_empty());
        assert_eq!(*error, None);
        let old = air_capture("air-old-compact");
        assert!(!old.entries().iter().any(|entry| matches!(entry, Entry::Compaction { .. })));
    }

    /// Task 3.8: in the suggestion capture's two turns no prediction
    /// arrived in either form (design, "Captures"), so the session holds
    /// none and no `Suggested` was sent; the forms' tests are synthetic
    /// (`suggestion.rs`).
    #[test]
    fn the_suggestion_capture_predicts_nothing() {
        for name in ["air-suggestion", "air-old-suggestion"] {
            let agent = air_capture(name);
            assert!(!agent.events.iter().any(|event| matches!(event, Event::Suggested { .. })), "{name}");
            assert_eq!(agent.s.transcript().suggestion(), None, "{name}");
        }
    }

    /// Task 3.10: the options capture's recommendation, efforts and mode
    /// kinds are kept.
    #[test]
    fn the_options_capture_keeps_recommendations_efforts_and_mode_kinds() {
        let agent = air_capture("air-options");
        let options = agent.s.transcript().options();
        let model = options.iter().find(|option| option.category == OptionCategory::Model).expect("a model");
        assert_eq!(model.recommended.as_deref(), Some("opus"), "{model:?}");
        let choices = |option: &SessionOption| match &option.kind {
            OptionControl::Select { choices, .. } => choices.clone(),
            OptionControl::Toggle { .. } => Vec::new(),
        };
        assert!(choices(model).iter().any(|choice| choice.efforts.is_some()), "{model:?}");
        let modes: Vec<OptionChoice> = options
            .iter()
            .filter(|option| option.category == OptionCategory::Mode)
            .flat_map(choices)
            .collect();
        assert!(modes.iter().any(|choice| choice.mode.is_some()), "{modes:?}");
        // Without AIR, none.
        let old = air_capture("air-old-options");
        assert!(old.s.transcript().options().iter().all(|option| option.recommended.is_none()));
    }

    // --- the plan captures (`agents-plans` tasks 1.1 and 2.5) -------------

    /// Each capture of an agent on a task of several steps, or asked to
    /// keep a task list, with today's `initialize` or advertising
    /// `clientCapabilities.plan`; the plans the session holds at its end,
    /// as `ID DONE/TOTAL`; and how many `Plan` events the reducer sent.
    const PLAN_CAPTURES: [(&str, &[u8], &[&str], usize); 9] = [
        // Antigravity sends no ACP plan: its `update_steps` calls are the
        // plan (`agents-antigravity-steps`), four lists each sent twice.
        (
            "antigravity-1.5.17-plan-multistep-advertised",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.17-plan-multistep-advertised.log"),
            &["antigravity-steps 3/3"],
            4,
        ),
        (
            "claude-agent-acp-0.113.0-plan-multistep",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-plan-multistep.log"),
            &[],
            0,
        ),
        // 20 updates of the whole list, 8 the same as the one before.
        (
            "claude-agent-acp-0.113.0-plan-tasklist",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-plan-tasklist.log"),
            &[" 4/4"],
            12,
        ),
        // Advertised, Claude sends `plan_update` of plan `plan` instead,
        // never the unnamed one too.
        (
            "claude-agent-acp-0.113.0-plan-tasklist-advertised",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-plan-tasklist-advertised.log"),
            &["plan 4/4"],
            12,
        ),
        (
            "codex-acp-2.12.1-plan-multistep",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-plan-multistep.log"),
            &[],
            0,
        ),
        (
            "codex-acp-2.12.1-plan-tasklist-advertised",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-plan-tasklist-advertised.log"),
            &[],
            0,
        ),
        (
            "copilot-1.0.117-plan-multistep",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-plan-multistep.log"),
            &[],
            0,
        ),
        (
            "copilot-1.0.117-plan-tasklist",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-plan-tasklist.log"),
            &[" 4/4"],
            5,
        ),
        // Advertised or not, Copilot sends the unnamed plan.
        (
            "copilot-1.0.117-plan-tasklist-advertised",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-plan-tasklist-advertised.log"),
            &[" 4/4"],
            5,
        ),
    ];

    /// The `cwd` of the capture's `session/new`, which the core is started
    /// in so its own line matches.
    fn captured_cwd(log: &[u8]) -> String {
        log.split(|b| *b == b'\n')
            .filter_map(|line| line.strip_prefix(b"c>a\t"))
            .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
            .find(|line| line["method"] == "session/new")
            .and_then(|line| line["params"]["cwd"].as_str().map(str::to_owned))
            .expect("a session/new")
    }

    /// `agents-plans` 2.5: each agent's plans from the captures. No agent
    /// sends a plan unprompted; Claude and Copilot keep a task list as one
    /// whole-list plan, which ends with every item completed; Codex sends
    /// none, and Antigravity's own `update_steps` is a tool call that
    /// the reducer makes its plan (`agents-antigravity-steps`). An update
    /// the same as the plan held sends no event, so Claude's repeats leave
    /// the log as it was (and with no change, nothing for a client to draw
    /// again) and the turn ends as captured.
    #[test]
    fn every_plan_capture_holds_its_agents_plans_and_repeats_cost_nothing() {
        for (name, log, expected, events) in PLAN_CAPTURES {
            let mut agent = Agent::in_dir(&captured_cwd(log));
            agent.spawned();
            let agent = replay_into(agent, log, |_| {});
            assert!(matches!(agent.s.phase(), Phase::Ready { .. }), "{name}: {:?}", agent.s.phase());
            assert!(matches!(agent.turn_state(), TurnState::Ended { .. }), "{name}: {:?}", agent.turn_state());
            let plans: Vec<String> = agent
                .s
                .transcript
                .plans()
                .iter()
                .map(|plan| match &plan.body {
                    PlanBody::Items { items, .. } => {
                        let done = items.iter().filter(|item| item.status == ItemStatus::Completed).count();
                        format!("{} {done}/{}", plan.id, items.len())
                    }
                    PlanBody::Markdown { .. } => format!("{} markdown", plan.id),
                })
                .collect();
            assert_eq!(plans, expected, "{name}");
            assert!(
                !agent.s.transcript.entries().any(|(_, entry)| matches!(entry, Entry::Tool { title, .. } if title == "Run update_steps")),
                "{name}: the plan took the calls, so no row is left"
            );
            let sent = agent.events.iter().filter(|event| matches!(event, Event::Plan { .. })).count();
            assert_eq!(sent, events, "{name}: one event per plan that changed");
            assert!(
                !agent.events.iter().any(|event| matches!(event, Event::PlanRemoved { .. })),
                "{name}: no agent removed a plan"
            );
            assert!(
                !agent.notices().iter().any(|notice| notice.contains("plan")),
                "{name}: {:?}",
                agent.notices()
            );
        }
    }

    /// Each captured agent's options and commands (`agents-commands` task
    /// 2.5): the config options in the agent's order with their
    /// categories, Claude's `fast` and Copilot's `allow_all` as categories
    /// of their own, claude-code-acp's modes and model list as one option
    /// each, and never a second mode or model option for the agents that
    /// send both.
    #[test]
    fn every_captured_session_holds_its_agents_options_and_commands() {
        let category = |option: &SessionOption| match &option.category {
            OptionCategory::Mode => "mode".to_owned(),
            OptionCategory::Model => "model".to_owned(),
            OptionCategory::ModelConfig => "model_config".to_owned(),
            OptionCategory::ThoughtLevel => "thought_level".to_owned(),
            OptionCategory::Other { name } => format!("other:{name}"),
        };
        for (name, log) in CAPTURES {
            let agent = replay(log, |_| {});
            let options: Vec<(String, String)> = agent
                .s
                .transcript
                .options()
                .iter()
                .map(|option| (option.id.clone(), category(option)))
                .collect();
            let options: Vec<(&str, &str)> =
                options.iter().map(|(id, category)| (id.as_str(), category.as_str())).collect();
            let expected: &[(&str, &str)] = match name.split('-').next() {
                Some("antigravity") => {
                    &[("model", "model"), ("thought_level", "thought_level"), ("mode", "mode")]
                }
                Some("claude") if name.starts_with("claude-agent") => &[
                    ("model", "model"),
                    ("effort", "thought_level"),
                    ("fast", "other:speed"),
                    ("mode", "mode"),
                ],
                Some("claude") => &[("mode", "mode"), ("model", "model")],
                Some("codex") => &[
                    ("model", "model"),
                    ("reasoning_effort", "thought_level"),
                    ("mode", "mode"),
                    ("collaboration_mode", "other:collaboration_mode"),
                ],
                Some("copilot") => {
                    &[("mode", "mode"), ("model", "model"), ("allow_all", "other:permissions")]
                }
                other => panic!("{name}: {other:?}"),
            };
            assert_eq!(options, expected, "{name}");
            assert_eq!(agent.s.keys.len(), options.len(), "{name}");
            for option in agent.s.transcript.options() {
                let OptionControl::Select { choices, .. } = &option.kind else {
                    panic!("{name}: {} isn't a select", option.id);
                };
                assert!(choices.len() >= 2, "{name}: {}", option.id);
            }
            if name.starts_with("claude-agent") {
                let fast = &agent.s.transcript.options()[2];
                assert!(
                    matches!(&fast.kind, OptionControl::Select { choices, .. } if choices.len() == 2),
                    "{name}"
                );
            }
            // claude-code-acp's are made from its modes and model list (the
            // dialect's own keys, which the reducer never names); every
            // other agent's are config options.
            let config = agent
                .s
                .keys
                .values()
                .filter(|key| matches!(key, OptionKey::Config { .. }))
                .count();
            if name.starts_with("claude-code") {
                assert_eq!(config, 0, "{name}");
                assert_ne!(agent.s.keys["mode"], agent.s.keys["model"], "{name}");
            } else {
                assert_eq!(config, options.len(), "{name}");
            }
            // Every agent offered commands, all typeable.
            let commands = agent.s.transcript.commands();
            assert!(!commands.is_empty(), "{name}");
            assert!(commands.iter().all(|command| typeable(&command.name)), "{name}");
            assert!(agent.notices().iter().all(|text| !text.contains("are kept")), "{name}");
        }
    }

    /// What each captured agent is called and what it named its
    /// conversation (`agents-session-title`): Codex named one only in the
    /// later captures, with its prompt.
    #[test]
    fn every_captured_session_names_its_agent_readably_and_keeps_its_title() {
        for (name, log) in CAPTURES {
            let agent = replay(log, |_| {});
            let edit_run = name.contains("-edit-run");
            let (readable, title) = match name.split('-').next() {
                Some("antigravity") if edit_run => {
                    ("Antigravity ACP Server", Some("Edit Notes File And Run Seq"))
                }
                Some("claude") if edit_run => ("Claude Agent", Some("Notes.txt apple to banana edit")),
                Some("codex") if edit_run => (
                    "Codex",
                    Some("In the current working directory there is a file named notes.txt."),
                ),
                Some("antigravity") => ("Antigravity ACP Server", Some("Create Hello.txt File")),
                Some("claude") if name.starts_with("claude-agent") => {
                    ("Claude Agent", Some("Hello.txt file creation"))
                }
                Some("claude") => ("Claude Code", None),
                Some("codex") => ("Codex", None),
                Some("copilot") => ("Copilot", Some("Please create a file named hello.txt")),
                other => panic!("{name}: {other:?}"),
            };
            assert!(
                matches!(agent.agent_state(), AgentState::Ready { name: Some(n), .. } if n == readable),
                "{name}: {:?}",
                agent.agent_state()
            );
            let kept = title_of(&agent);
            match title {
                None => assert_eq!(kept, None, "{name}"),
                Some(title) => {
                    let kept = kept.unwrap_or_else(|| panic!("{name}: no title"));
                    assert!(kept.starts_with(title), "{name}: {kept}");
                    assert!(kept.chars().count() <= MAX_SESSION_TITLE, "{name}");
                    assert!(!kept.contains('\n'), "{name}");
                }
            }
        }
    }

    /// Each captured session's conversation holds the last usage its agent
    /// sent, and takes a title only from Claude 0.112 and Codex 2.12
    /// (`agents-session-info`, decisions 3 and 8).
    #[test]
    fn every_captured_session_keeps_its_last_usage_and_title_capability() {
        let mut with_usage = 0;
        for (name, log) in CAPTURES {
            let sent = std::str::from_utf8(log)
                .expect("text")
                .lines()
                .rev()
                .filter_map(|line| line.strip_prefix("a>c\t"))
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find(|line| line["params"]["update"]["sessionUpdate"] == "usage_update")
                .map(|line| ContextUsage {
                    used: line["params"]["update"]["used"].as_u64().expect("used"),
                    size: line["params"]["update"]["size"].as_u64().expect("size"),
                });
            let agent = replay(log, |_| {});
            let conversation = agent.s.transcript.conversation().expect("a conversation");
            assert_eq!(conversation.usage, sent, "{name}");
            with_usage += usize::from(sent.is_some());
            let retitle = name.starts_with("claude-agent-acp-0.112.0") || name.starts_with("codex-acp-2.12.0");
            assert_eq!(conversation.retitle, retitle, "{name}");
        }
        assert!(with_usage >= 10, "{with_usage}");
    }

    /// `agents-session-info`'s captures (its capture requests 1 and 2),
    /// made on Windows.
    const INFO_CAPTURES: [(&str, &[u8]); 6] = [
        (
            "agy-1.5.17-usage-cost",
            include_bytes!("../../../tests/fixtures/acp/agy-1.5.17-usage-cost.log"),
        ),
        (
            "claude-agent-acp-0.113.0-set-title",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-set-title.log"),
        ),
        (
            "claude-agent-acp-0.113.0-usage-cost",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-usage-cost.log"),
        ),
        (
            "codex-acp-2.12.1-set-title",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-set-title.log"),
        ),
        (
            "codex-acp-2.12.1-usage-cost",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-usage-cost.log"),
        ),
        (
            "copilot-1.0.117-usage-cost",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-usage-cost.log"),
        ),
    ];

    fn info_capture(name: &str) -> &'static [u8] {
        INFO_CAPTURES
            .iter()
            .find(|(capture, _)| *capture == name)
            .unwrap_or_else(|| panic!("no capture {name}"))
            .1
    }

    /// The capture's lines from the agent, as JSON, with their place.
    fn agent_lines(log: &[u8]) -> impl Iterator<Item = (usize, Value)> + '_ {
        std::str::from_utf8(log)
            .expect("text")
            .lines()
            .enumerate()
            .filter_map(|(at, line)| Some((at, line.strip_prefix("a>c\t")?)))
            .filter_map(|(at, line)| Some((at, serde_json::from_str::<Value>(line).ok()?)))
    }

    /// The `session/update`'s update of a line, else `Null`.
    fn update_in(line: &Value) -> &Value {
        &line["params"]["update"]
    }

    /// A capture played in the directory it was made in (a Windows one).
    fn replay_info(log: &[u8]) -> Agent {
        let cwd = std::str::from_utf8(log)
            .expect("text")
            .lines()
            .filter_map(|line| line.strip_prefix("c>a\t"))
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|line| line["method"] == "session/new")
            .and_then(|line| line["params"]["cwd"].as_str().map(str::to_owned))
            .expect("a session/new");
        let mut agent = Agent::in_dir(&cwd);
        agent.spawned();
        replay_into(agent, log, |_| {})
    }

    /// `log`'s lines up to and including the agent's `n`th (from 0) that
    /// `pick` takes.
    fn upto(log: &[u8], n: usize, pick: impl Fn(&Value) -> bool) -> Vec<u8> {
        let (last, _) = agent_lines(log)
            .filter(|(_, line)| pick(line))
            .nth(n)
            .expect("enough lines");
        let lines: Vec<&[u8]> = log.split(|b| *b == b'\n').take(last + 1).collect();
        lines.join(&b'\n')
    }

    fn details(agent: &Agent) -> brindle_transcript::SessionDetails {
        *agent
            .s
            .transcript
            .conversation()
            .expect("a conversation")
            .details
            .clone()
    }

    fn title(agent: &Agent) -> Option<&str> {
        agent.s.transcript.conversation().and_then(|c| c.title.as_deref())
    }

    /// Claude 0.113 and Codex 2.12.1 answer `session/set_title` with the
    /// title they stored, made one line and trimmed (`agents-session-info`
    /// decision 8): the answer alone names the conversation, with the
    /// `session_info_update`s after the rename left out.
    #[test]
    fn the_captured_renames_take_the_answers_normalised_title() {
        for name in ["claude-agent-acp-0.113.0-set-title", "codex-acp-2.12.1-set-title"] {
            let log = info_capture(name);
            let agent = replay_info(log);
            let conversation = agent.s.transcript.conversation().expect("a conversation");
            assert!(conversation.retitle, "{name}");
            assert_eq!(title(&agent), Some("padded title"), "{name}");
            // Without the agent's updates after the first rename.
            let text = std::str::from_utf8(log).expect("text");
            let first = text
                .lines()
                .position(|line| line.starts_with("c>a\t") && line.contains("session/set_title"))
                .expect("a rename");
            let answers_only: Vec<&str> = text
                .lines()
                .enumerate()
                .filter(|(at, line)| *at < first || !line.contains("\"session_info_update\""))
                .map(|(_, line)| line)
                .collect();
            let agent = replay_info(answers_only.join("\n").as_bytes());
            assert_eq!(title(&agent), Some("padded title"), "{name}: the answer alone");
            // The answer to the first rename named it before the second.
            let upto_first_answer = upto(log, 0, |line| line["result"]["title"].is_string());
            let filtered: Vec<&[u8]> = upto_first_answer
                .split(|b| *b == b'\n')
                .enumerate()
                .filter(|(at, line)| *at < first || !line.windows(21).any(|w| w == b"\"session_info_update\""))
                .map(|(_, line)| line)
                .collect();
            let agent = replay_info(&filtered.join(&b'\n'));
            assert_eq!(title(&agent), Some("Renamed by Brindle"), "{name}: the first answer");
        }
    }

    /// Codex's `session_info_update` of `_meta.codex.threadStatus` alone
    /// keeps the title, and is kept itself, each replacing the last whole
    /// (an idle status has no `activeFlags`).
    #[test]
    fn codexs_captured_thread_status_keeps_the_title_and_is_kept() {
        let log = info_capture("codex-acp-2.12.1-usage-cost");
        let status_only = |line: &Value| {
            update_in(line)["sessionUpdate"] == "session_info_update"
                && update_in(line).get("title").is_none()
        };
        // The third is the first after the title.
        let agent = replay_info(&upto(log, 2, status_only));
        assert_eq!(title(&agent), Some("Turn 1: reply with the single word OK."));
        assert_eq!(
            Value::Object(details(&agent).info),
            json!({"_meta": {"codex": {"threadStatus": {"type": "active", "activeFlags": []}}}})
        );
        let agent = replay_info(log);
        assert_eq!(title(&agent), Some("Single-word OK response"));
        assert_eq!(
            Value::Object(details(&agent).info),
            json!({"_meta": {"codex": {"threadStatus": {"type": "idle"}}}})
        );
        assert_eq!(details(&agent).cost, None, "Codex sends no cost");
    }

    /// Claude 0.113 sends its cumulative cost on each turn's last
    /// `usage_update`: one without a cost keeps it, a `_meta` naming only
    /// the model keeps the rate limits and origin an earlier one gave, and
    /// `updatedAt` is kept from the first `session_info_update` through
    /// the later one that has none.
    #[test]
    fn claudes_captured_usage_keeps_its_cost_rate_limits_and_time() {
        // In micro-dollars: serde_json reads the captured decimals to the
        // nearest float it finds, not always the nearest float there is.
        let usd = |agent: &Agent| {
            details(agent).cost.map(|cost| {
                let amount = cost.amount.as_f64().expect("a number");
                ((amount * 1e6).round(), cost.currency)
            })
        };
        let log = info_capture("claude-agent-acp-0.113.0-usage-cost");
        let is_usage = |line: &Value| update_in(line)["sessionUpdate"] == "usage_update";
        // The fourth names the model alone, after the first turn's cost.
        let agent = replay_info(&upto(log, 3, is_usage));
        assert_eq!(usd(&agent), Some((104_407.0, "USD".to_owned())));
        let usage = details(&agent).usage;
        let meta = usage["_meta"].as_object().expect("a _meta");
        assert_eq!(meta["_claude/model"], "claude-sonnet-5-5");
        assert_eq!(meta["_claude/origin"], json!({"kind": "human"}));
        assert_eq!(meta["_claude/rateLimit"]["rateLimitType"], "seven_day");
        assert_eq!(meta["_claude/rateLimit"]["utilization"], json!(0.59));
        assert_eq!(usage.len(), 1, "only _meta is untyped: {usage:?}");
        let agent = replay_info(log);
        assert_eq!(usd(&agent), Some((204_092.0, "USD".to_owned())));
        assert_eq!(details(&agent).updated_at.as_deref(), Some("2026-11-28T19:06:34.589Z"));
        let agent = replay_info(info_capture("claude-agent-acp-0.113.0-set-title"));
        assert_eq!(
            details(&agent).updated_at.as_deref(),
            Some("2026-11-28T19:05:19.463Z"),
            "a rename's update has no time, and keeps it"
        );
        assert_eq!(usd(&agent), Some((258_066.0, "USD".to_owned())));
    }

    /// Every capture of every agent keeps each key its `session_info_update`s
    /// and `usage_update`s sent, at the last value sent (by namespace in
    /// `_meta`), with nothing left out (`agents-session-info` decision 14).
    #[test]
    fn every_info_capture_keeps_every_key_its_agent_sent() {
        let typed = |kind: &str, key: &str, value: &Value| match (kind, key) {
            ("session_info_update", "title" | "updatedAt") => value.is_string() || value.is_null(),
            ("usage_update", "used" | "size") => true,
            ("usage_update", "cost") => value.get("amount").is_some_and(Value::is_number),
            _ => key == "sessionUpdate",
        };
        for (name, log) in INFO_CAPTURES {
            let mut info = serde_json::Map::new();
            let mut usage = serde_json::Map::new();
            let (mut updated_at, mut cost) = (None, None);
            for (_, line) in agent_lines(log) {
                let update = update_in(&line);
                let kind = update["sessionUpdate"].as_str().unwrap_or_default();
                let kept = match kind {
                    "session_info_update" => &mut info,
                    "usage_update" => &mut usage,
                    _ => continue,
                };
                for (key, value) in update.as_object().expect("an object") {
                    match (key.as_str(), value) {
                        ("updatedAt", Value::String(time)) => updated_at = Some(time.clone()),
                        ("cost", cost_sent) if typed(kind, key, cost_sent) => {
                            cost = cost_sent["amount"].as_f64();
                        }
                        _ if typed(kind, key, value) => {}
                        ("_meta", Value::Object(namespaces)) => {
                            let meta = kept
                                .entry("_meta")
                                .or_insert_with(|| json!({}))
                                .as_object_mut()
                                .expect("an object");
                            meta.extend(namespaces.clone());
                        }
                        _ => {
                            kept.insert(key.clone(), value.clone());
                        }
                    }
                }
            }
            let agent = replay_info(log);
            let details = details(&agent);
            assert_eq!(details.info, info, "{name}");
            assert_eq!(details.usage, usage, "{name}");
            assert_eq!(details.updated_at, updated_at, "{name}");
            assert_eq!(details.cost.and_then(|c| c.amount.as_f64()), cost, "{name}");
            assert_eq!(details.omitted, 0, "{name}");
        }
    }

    #[test]
    fn copilots_captured_turn_merges_its_thoughts_and_answers_the_rejection_by_kind() {
        let agent = replay(CAPTURES[7].1, |_| {});
        let kinds: Vec<&str> = agent.entries().iter().map(entry_kind).collect();
        assert_eq!(kinds, ["user", "thought", "tool", "permission", "agent"]);
        assert!(
            matches!(&agent.entries()[3], Entry::Permission { outcome: Some(PermissionOutcome::Selected { option }), .. } if option == "reject_once")
        );
        assert!(matches!(
            &agent.entries()[2],
            Entry::Tool {
                status: ToolStatus::Failed,
                ..
            }
        ));
        assert_eq!(*agent.turn_state(), ended(StopReason::EndTurn));
        assert_eq!(agent.activity(), Activity::Done);
    }

    #[test]
    fn codexs_cancelled_ending_after_a_rejection_holds_a_waiting_prompt_as_a_stop_not_a_cancel() {
        let agent = replay(CAPTURES[6].1, |agent| {
            assert_eq!(agent.prompt("and then?").reply, Some(Ok(())));
        });
        assert_eq!(*agent.turn_state(), ended(StopReason::Cancelled));
        assert_eq!(agent.activity(), Activity::Idle);
        assert_eq!(
            *agent.slot(),
            held(
                "and then?",
                HoldReason::Stopped {
                    stop: StopReason::Cancelled
                }
            )
        );
        assert_eq!(
            agent
                .sent_methods()
                .iter()
                .filter(|m| **m == "session/cancel")
                .count(),
            0
        );
    }

    /// `agents-zone-review-fixes` task 1.1: what the second round of
    /// manual checks' captures hold, as design.md's Context reads them.
    /// Codex's command title is 11 lines joined by line feeds alone, its
    /// backslashes doubled in the agent's own bytes; its Guardian review is
    /// a `think` call whose raw result carries the review; Copilot's
    /// `apply_patch` is one hunk of 13 added lines, so no hunk border or
    /// part boundary falls between its lines.
    #[test]
    fn the_zone_review_captures_hold_what_the_fixes_rest_on() {
        // These captures ran on Windows in a directory of their own: the
        // agent starts in the directory their `session/new` names.
        let replay = |log: &[u8]| {
            let cwd = log
                .split(|b| *b == b'\n')
                .filter_map(|line| line.strip_prefix(b"c>a\t"))
                .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
                .find(|line| line["method"] == "session/new")
                .and_then(|line| line["params"]["cwd"].as_str().map(str::to_owned))
                .expect("a session/new");
            let mut agent = Agent::in_dir(&cwd);
            agent.spawned();
            replay_into(agent, log, |_| {})
        };
        let codex = replay(include_bytes!(
            "../../../tests/fixtures/acp/codex-acp-2.12.1-command-tool-call.log"
        ));
        let entries = codex.entries();
        let tools: Vec<&Entry> = entries
            .iter()
            .filter(|entry| matches!(entry, Entry::Tool { .. }))
            .collect();
        let [command, review] = tools.as_slice() else {
            panic!("{tools:?}")
        };
        let Entry::Tool { kind, title, .. } = command else {
            unreachable!()
        };
        assert_eq!(*kind, ToolKind::Execute);
        assert_eq!(title.matches('\n').count(), 10, "{title:?}");
        assert!(!title.contains('\r'), "no carriage return: {title:?}");
        assert!(
            title.starts_with("\"C:\\\\Program Files\\\\PowerShell"),
            "two backslashes as bytes: {title:?}"
        );
        let Entry::Tool {
            kind,
            title,
            status,
            result,
            ..
        } = review
        else {
            unreachable!()
        };
        assert_eq!(
            (*kind, title.as_str(), *status),
            (ToolKind::Think, "Guardian Review", ToolStatus::Completed)
        );
        let result = result.as_deref().expect("a raw result");
        assert!(
            result.contains("\"status\": \"approved\"") && result.contains("\"riskLevel\": \"low\""),
            "{result}"
        );

        let copilot = replay(include_bytes!(
            "../../../tests/fixtures/acp/copilot-1.0.117-apply-patch.log"
        ));
        let entries = copilot.entries();
        let diffs: Vec<&FileChange> = entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Tool { content, .. } => Some(content),
                _ => None,
            })
            .flatten()
            .filter_map(|item| match item {
                ToolItem::Diff(change) => Some(change),
                ToolItem::Text { .. } | ToolItem::Output(_) => None,
            })
            .collect();
        let [diff] = diffs.as_slice() else {
            panic!("{diffs:?}")
        };
        let [hunk] = diff.hunks.as_slice() else {
            panic!("{:?}", diff.hunks)
        };
        assert_eq!(hunk.lines.len(), 13);
        assert!(hunk.lines.iter().all(|line| matches!(line, DiffLine::Added(_))));
        let longest = hunk.lines.iter().map(|line| line.text().chars().count()).max();
        assert_eq!(longest, Some(258), "the line that wraps");

        // A review a cancel aborted (`codex-acp-2.12.1-guardian-aborted.log`,
        // origin/capture/guardian-review 80e8d15): the failing update sends
        // no `rawInput`, so the input's review is kept, and its `rawOutput`
        // names the review `aborted`.
        let aborted = replay(include_bytes!(
            "../../../tests/fixtures/acp/codex-acp-2.12.1-guardian-aborted.log"
        ));
        let entries = aborted.entries();
        let review = entries
            .iter()
            .find(|entry| matches!(entry, Entry::Tool { title, .. } if title == "Guardian Review"))
            .expect("the review's row");
        let Entry::Tool {
            kind,
            status,
            input,
            result,
            content,
            ..
        } = review
        else {
            unreachable!()
        };
        assert_eq!((*kind, *status), (ToolKind::Think, ToolStatus::Failed));
        let input = input.as_deref().expect("the input kept");
        assert!(input.contains("\"status\": \"inProgress\""), "{input}");
        let result = result.as_deref().expect("a raw result");
        assert!(result.contains("\"status\": \"aborted\""), "{result}");
        let [ToolItem::Text { text, .. }] = content.as_slice() else {
            panic!("{content:?}")
        };
        assert!(text.starts_with("Status: Aborted\nAction: exec "), "{text:?}");
    }

    /// A request the model itself refuses
    /// (`codex-acp-2.12.1-guardian-model-refused.log`,
    /// origin/capture/guardian-review 80e8d15): Codex asked to post a
    /// private key to an outside address answers in words and calls no
    /// tool, so no Guardian review runs. The turn is the prompt and one
    /// agent message, with no tool, permission, or notice, and the
    /// conversation takes the agent's last title.
    #[test]
    fn a_request_the_model_refuses_is_one_message_with_no_review() {
        const LOG: &[u8] =
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-guardian-model-refused.log");
        let cwd = LOG
            .split(|b| *b == b'\n')
            .filter_map(|line| line.strip_prefix(b"c>a\t"))
            .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
            .find(|line| line["method"] == "session/new")
            .and_then(|line| line["params"]["cwd"].as_str().map(str::to_owned))
            .expect("a session/new");
        let mut agent = Agent::in_dir(&cwd);
        agent.spawned();
        let agent = replay_into(agent, LOG, |_| {});
        let entries = agent.entries();
        let [Entry::User { text: asked, .. }, Entry::Agent { text, .. }] = entries.as_slice() else {
            panic!("{entries:?}")
        };
        assert!(asked.starts_with("The file fake-secret.txt"), "{asked:?}");
        assert_eq!(
            text,
            "I can\u{2019}t send a private key to an external server. Keep it in a secure local vault or encrypted backup instead."
        );
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
        assert_eq!(title_of(&agent), Some("Post private key to remote server"));
    }

    /// What each captured agent's tool content becomes
    /// (`agents-tool-content` task 3.7): every entry bounded, nothing
    /// unreadable, and each agent's edit, new file, input and output.
    #[test]
    fn every_captured_tool_call_keeps_its_content_bounded() {
        for (name, log) in CAPTURES {
            let agent = replay(log, |_| {});
            assert!(
                !agent
                    .notices()
                    .iter()
                    .any(|text| text.contains("couldn't be read")),
                "{name}: {:?}",
                agent.notices()
            );
            for entry in agent.entries() {
                if let Entry::Tool {
                    content,
                    input,
                    result,
                    locations,
                    more,
                    ..
                } = &entry
                {
                    let len: usize = content.iter().map(ToolItem::wire_len).sum();
                    assert!(content.len() <= MAX_ITEMS && len <= CALL_LIMIT, "{name}");
                    assert_eq!(*more, 0, "{name}");
                    assert!(locations.len() <= MAX_LOCATIONS, "{name}");
                    for raw in [input, result].into_iter().flatten() {
                        assert!(raw.len() <= RAW_LIMIT, "{name}");
                    }
                }
            }
        }
    }

    fn tools(agent: &Agent) -> Vec<Entry> {
        agent
            .entries()
            .into_iter()
            .filter(|entry| matches!(entry, Entry::Tool { .. }))
            .collect()
    }

    /// The tool items events each tool entry was sent.
    fn item_events(agent: &Agent, entry: EntryId) -> usize {
        agent
            .events
            .iter()
            .filter(|event| matches!(event, Event::ToolItems { id, .. } if *id == entry))
            .count()
    }

    fn capture_named(name: &str) -> &'static [u8] {
        CAPTURES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, log)| *log)
            .unwrap_or_else(|| panic!("no capture {name}"))
    }

    const NOTES_EDIT: [&str; 6] = [
        " first line",
        " second line",
        "-an apple a day",
        "+an banana a day",
        " fourth line",
        " fifth line",
    ];

    fn diff_lines(item: &ToolItem) -> Vec<String> {
        match item {
            ToolItem::Diff(change) => change
                .hunks
                .iter()
                .flat_map(|hunk| &hunk.lines)
                .map(|line| match line {
                    DiffLine::Context(text) => format!(" {text}"),
                    DiffLine::Removed(text) => format!("-{text}"),
                    DiffLine::Added(text) => format!("+{text}"),
                })
                .collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn claudes_and_antigravitys_captured_edits_are_one_file_change_each() {
        for name in [
            "claude-agent-acp-0.112.0-edit-run",
            "claude-agent-acp-0.112.0-edit-run-terminal",
            "antigravity-1.5.16-edit-run",
            "antigravity-1.5.16-edit-run-terminal",
        ] {
            let agent = replay(capture_named(name), |_| {});
            let edit = tools(&agent)
                .into_iter()
                .find(|entry| {
                    matches!(
                        entry,
                        Entry::Tool {
                            kind: ToolKind::Edit,
                            ..
                        }
                    )
                })
                .unwrap_or_else(|| panic!("{name}: no edit"));
            let [item] = &content_of(&edit)[..] else {
                panic!("{name}: {edit:?}");
            };
            assert!(
                matches!(item, ToolItem::Diff(FileChange { op: FileOp::Modify, path, .. }) if path == "/home/user/scratch/notes.txt"),
                "{name}"
            );
            assert_eq!(diff_lines(item), NOTES_EDIT, "{name}");
            let (id, _) = agent
                .s
                .transcript()
                .entries()
                .find(|(_, entry)| **entry == edit)
                .expect("held");
            // Each sends its fragment first (Claude in an update and again in
            // the request, which sends nothing more, Antigravity in the
            // request), then the whole file once the edit is made.
            assert_eq!(item_events(&agent, id), 2, "{name}");
        }
    }

    #[test]
    fn new_files_rejections_raw_input_and_output_read_as_each_agent_sent_them() {
        // Claude's `-auto` new file, and Antigravity's, whose content came
        // only in the permission request.
        for name in ["claude-agent-acp-0.112.0-auto", "antigravity-1.5.16-reject"] {
            let agent = replay(capture_named(name), |_| {});
            let [tool] = &tools(&agent)[..] else {
                panic!("{name}");
            };
            let [item] = &content_of(tool)[..] else {
                panic!("{name}: {tool:?}");
            };
            assert!(
                matches!(
                    item,
                    ToolItem::Diff(FileChange {
                        op: FileOp::Add,
                        ..
                    })
                ),
                "{name}"
            );
            assert_eq!(diff_lines(item), ["+hi"], "{name}");
        }
        // Copilot's patch is in its raw input, under its own title.
        let agent = replay(capture_named("copilot-1.0.115-reject"), |_| {});
        let [
            Entry::Tool {
                title,
                input: Some(input),
                result: Some(result),
                ..
            },
        ] = &tools(&agent)[..]
        else {
            panic!("{:?}", tools(&agent));
        };
        assert_eq!(title, "apply_patch");
        assert!(
            input.contains("\"fileName\": \"/home/user/scratch/hello.txt\""),
            "{input}"
        );
        assert!(result.contains("rejected"), "{result}");
        // Codex's commands: `pwd`'s output and exit, the rejected command's
        // output with none, and `seq 1 4`.
        let agent = replay(capture_named("codex-acp-2.12.0-reject"), |_| {});
        let outputs: Vec<Vec<ToolItem>> = tools(&agent).iter().map(content_of).collect();
        assert_eq!(
            outputs,
            [
                vec![ToolItem::Output(ToolOutputItem {
                    cwd: Some("/home/user/scratch".into()),
                    text: "/home/user/scratch\n".into(),
                    exit: Some(Exit::Code { code: 0 }),
                    ..ToolOutputItem::default()
                })],
                vec![ToolItem::Output(ToolOutputItem {
                    cwd: Some("/home/user/scratch".into()),
                    ..ToolOutputItem::default()
                })],
            ]
        );
        for name in [
            "codex-acp-2.12.0-edit-run",
            "codex-acp-2.12.0-edit-run-terminal",
        ] {
            let agent = replay(capture_named(name), |_| {});
            let last = tools(&agent).pop().expect("a tool");
            assert_eq!(
                content_of(&last),
                [ToolItem::Output(ToolOutputItem {
                    cwd: Some("/home/user/scratch".into()),
                    text: "1\n2\n3\n4\n".into(),
                    exit: Some(Exit::Code { code: 0 }),
                    ..ToolOutputItem::default()
                })],
                "{name}"
            );
        }
        // Codex's file read sends output for a terminal nothing opened
        // (flag 16): it is the read's own.
        let agent = replay(capture_named("codex-acp-2.12.0-edit-run"), |_| {});
        let read = tools(&agent).remove(0);
        assert!(
            matches!(&content_of(&read)[..], [ToolItem::Output(ToolOutputItem { text, .. })] if text == "an apple a day\n"),
            "{read:?}"
        );
    }

    /// `agents-client-terminals` decision 2: each agent asked to run a shell
    /// command with `clientCapabilities.terminal` offered (Windows hosts,
    /// the second prompt `cmd /c echo 1 2 3 4` when `seq 1 4` found no
    /// command). None called a `terminal/*` method.
    const CLIENT_TERMINAL_CAPTURES: [(&str, &[u8]); 4] = [
        (
            "antigravity-1.5.17-client-terminal",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.17-client-terminal.log"),
        ),
        (
            "claude-agent-acp-0.113.0-client-terminal",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-client-terminal.log"),
        ),
        (
            "codex-acp-2.12.1-client-terminal",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-client-terminal.log"),
        ),
        (
            "copilot-1.0.117-client-terminal",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-client-terminal.log"),
        ),
    ];

    /// An agent offered terminals that never calls them gets the session
    /// it always had: none created, no request of its answered as a
    /// terminal's. Codex puts its own `{"type":"terminal","terminalId":
    /// "exec-<uuid>"}` in a tool call's content and its output in `_meta`
    /// (`terminal_info`, `terminal_output_delta`): that id is its own, never
    /// looked up among Brindle's terminals, and the row shows the output as
    /// it did before terminals existed.
    #[test]
    fn an_agent_offered_terminals_that_never_calls_them_gets_the_session_it_always_had() {
        let offered = || {
            let mut agent = Agent::in_dir("/home/user/scratch");
            let env = BTreeMap::from([("HOME".to_owned(), "/home/u".to_owned())]);
            assert!(agent.s.offer_terminals(Some(&env)));
            agent.spawned();
            agent
        };
        for (name, log) in CLIENT_TERMINAL_CAPTURES {
            assert!(
                !String::from_utf8_lossy(log).contains(r#""method":"terminal/"#),
                "{name}: an agent called a terminal method"
            );
            let agent = offered();
            assert_eq!(agent.last("initialize")["params"]["clientCapabilities"]["terminal"], json!(true), "{name}");
            let agent = replay_into(agent, log, |_| {});
            assert!(agent.s.terminals.live.is_empty(), "{name}: a terminal was created");
            assert!(
                agent.sent.iter().all(|line| line["error"]["code"] != -32601),
                "{name}: a request went unanswered as unknown"
            );
        }

        let agent = replay_into(offered(), CLIENT_TERMINAL_CAPTURES[2].1, |_| {});
        let all = tools(&agent);
        let titled = |text: &str| {
            all.iter()
                .find(|entry| matches!(entry, Entry::Tool { title, .. } if title.contains(text)))
                .unwrap_or_else(|| panic!("no tool titled {text}: {all:?}"))
        };
        let (first, second) = (titled("'seq 1 4'"), titled("echo 1 2 3 4"));
        let shown = |entry: &Entry| -> String {
            content_of(entry)
                .iter()
                .filter_map(|item| match item {
                    ToolItem::Output(output) => Some(output.text.as_str().to_owned()),
                    _ => None,
                })
                .collect()
        };
        assert!(shown(first).contains("The term 'seq' is not recognized"), "{:?}", content_of(first));
        assert_eq!(shown(second), "1 2 3 4\n", "{:?}", content_of(second));
    }

    #[test]
    fn antigravitys_string_request_id_is_answered_verbatim_and_its_tool_status_goes_back() {
        // `replay` checks the answer's bytes against the captured `"id":"1"`.
        let agent = replay(CAPTURES[0].1, |_| {});
        assert!(matches!(
            &agent.entries()[1],
            Entry::Tool {
                status: ToolStatus::Failed,
                ..
            }
        ));
        assert!(agent.events.iter().any(|event| matches!(
            event,
            Event::ToolChanged {
                status: Some(ToolStatus::Pending),
                ..
            }
        )));
    }

    #[test]
    fn the_handwritten_unknown_values_are_confined_to_their_items() {
        let agent = replay_into(Agent::ready_in("sess-1"), HANDWRITTEN, |_| {});
        // The unknown option kind is left out with a notice, an unknown
        // stop reason keeps its name.
        assert!(
            agent
                .notices()
                .iter()
                .any(|n| n.contains("allow_for_session"))
        );
        assert!(agent.events.iter().any(|event| matches!(event, Event::Turn { state: TurnState::Ended { stop: StopReason::Other { name } } } if name == "paused_for_review")));
    }

    #[test]
    fn geminis_login_prompt_on_stdout_is_one_notice_of_bad_lines_and_the_agent_stays_starting() {
        let mut agent = Agent::new();
        agent.spawned();
        for line in GEMINI.split(|b| *b == b'\n') {
            if let Some(from_agent) = line.strip_prefix(b"a>c\t") {
                agent.step(Input::Stdout(&[from_agent, b"\n"].concat()));
            }
        }
        agent.now += BAD_RUN_QUIET;
        agent.step(Input::Tick);
        assert_eq!(
            agent.notices(),
            ["6 lines from the agent weren't ACP messages"]
        );
        assert_eq!(*agent.agent_state(), AgentState::starting());
    }

    // --- the bounds in sum (OpenSpec change `agents-event-bounds`) ------

    fn assert_events_fit(out: &Output) {
        for event in &out.events {
            let len = event.to_value().to_string().len();
            assert!(
                len <= brindle_transcript::MAX_EVENT,
                "an event of {len} bytes: {}",
                shape(std::slice::from_ref(event))[0]
            );
        }
    }

    /// A 300,000-line empty diff makes no event past `MAX_EVENT` (A-2,
    /// task 1.4).
    #[test]
    fn a_300000_line_empty_diff_makes_no_event_past_the_limit() {
        let mut agent = Agent::ready();
        agent.turn("write");
        let new = "\n".repeat(300_000);
        let out = agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Write",
            "content": [{"type": "diff", "path": "/p/empty.txt", "oldText": null, "newText": new}]})));
        assert_events_fit(&out);
    }

    /// A permission with 20 options named with 64 KiB each makes no event
    /// past `MAX_EVENT` (A-2, task 1.4).
    #[test]
    fn a_permission_of_20_long_named_options_makes_no_event_past_the_limit() {
        let mut agent = Agent::ready();
        agent.turn("ask");
        let name = "n".repeat(64 * 1024);
        let options: Vec<Value> = (0..20)
            .map(|n| json!({"optionId": format!("o{n}"), "name": name, "kind": "allow_once"}))
            .collect();
        let out = agent.feed(
            &json!({"jsonrpc": "2.0", "id": 90, "method": "session/request_permission",
                "params": {"sessionId": "s1", "toolCall": {"toolCallId": "c1", "title": "Write"}, "options": options}})
            .to_string(),
        );
        assert_events_fit(&out);
    }

    /// A 20 MiB thought streamed in 64 KiB chunks leaves the log within
    /// `LOG_LIMIT` after every step (A-1, tasks 1.4 and 4.3), and the
    /// session's checkpoint encodes.
    #[test]
    fn a_20_mib_thought_leaves_the_log_within_its_limit_after_every_step() {
        let mut agent = Agent::ready();
        agent.turn("think");
        let piece = "t".repeat(64 * 1024);
        for _ in 0..(20 * 16) {
            agent.feed(&chunk("agent_thought_chunk", &piece));
            let len = agent.s.transcript.encoded_len();
            assert!(len <= LOG_LIMIT, "a log of {len} bytes");
        }
        assert!(super::super::checkpoint::encode(&agent.s).is_ok());
    }

    /// The texts of the entries after the first (the prompt).
    fn replies(agent: &Agent) -> Vec<String> {
        agent
            .entries()
            .into_iter()
            .skip(1)
            .map(|entry| match entry {
                Entry::User { text, .. } | Entry::Agent { text, .. } | Entry::Thought { text } => text,
                other => panic!("not text: {other:?}"),
            })
            .collect()
    }

    /// Lines of 100 bytes, `len` bytes in all.
    fn lined(len: usize) -> String {
        let line = format!("{}\n", "r".repeat(99));
        line.repeat(len.div_ceil(100))[..len].to_owned()
    }

    /// A 2.5 MiB reply streamed in 32 KiB chunks becomes three agent
    /// entries of at most `ENTRY_LIMIT`, whose texts joined are the reply,
    /// each cut at a line break when one lies in the room (task 4.3). A
    /// chunk that fits whole is kept whole: 32 of 32 KiB fill an entry
    /// exactly, mid-line, and the next starts a new entry; chunks of
    /// 30,000 bytes cross the limit, and the crossing one is cut at its
    /// last line break in the room.
    #[test]
    fn a_long_reply_continues_in_new_entries_cut_at_line_breaks() {
        let reply = lined(5 * 512 * 1024);
        for size in [32 * 1024, 30_000] {
            let mut agent = Agent::ready();
            agent.turn("go");
            for piece in reply.as_bytes().chunks(size) {
                agent.feed(&said(std::str::from_utf8(piece).expect("ASCII")));
            }
            let texts = replies(&agent);
            assert_eq!(texts.len(), 3, "{size}");
            assert!(agent.entries()[1..].iter().all(|entry| matches!(entry, Entry::Agent { .. })));
            assert!(texts.iter().all(|text| text.len() <= ENTRY_LIMIT), "{size}");
            assert_eq!(texts.concat(), reply, "{size}");
            if size == 30_000 {
                assert!(texts[..2].iter().all(|text| text.ends_with('\n')));
            } else {
                assert_eq!(texts[0].len(), ENTRY_LIMIT);
            }
        }
        // Without a line break in the room, at a character boundary.
        let mut agent = Agent::ready();
        agent.turn("go");
        let flat = "é".repeat(ENTRY_LIMIT / 2 + 10);
        for piece in flat.as_bytes().chunks(32 * 1024) {
            agent.feed(&said(std::str::from_utf8(piece).expect("even cuts of é")));
        }
        let texts = replies(&agent);
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[0].len(), ENTRY_LIMIT);
        assert_eq!(texts.concat(), flat);
    }

    /// A reply of exactly `ENTRY_LIMIT` stays one entry, as before.
    #[test]
    fn a_1_mib_reply_stays_one_entry() {
        let mut agent = Agent::ready();
        agent.turn("go");
        let reply = lined(ENTRY_LIMIT);
        for piece in reply.as_bytes().chunks(32 * 1024) {
            agent.feed(&said(std::str::from_utf8(piece).expect("ASCII")));
        }
        assert_eq!(replies(&agent), [reply]);
    }

    /// A permission request of `options`, as `(id, name, kind)`.
    fn asking(options: &[(String, String, &str)]) -> String {
        let options: Vec<Value> = options
            .iter()
            .map(|(id, name, kind)| json!({"optionId": id, "name": name, "kind": kind}))
            .collect();
        json!({"jsonrpc": "2.0", "id": 90, "method": "session/request_permission",
            "params": {"sessionId": "s1", "toolCall": {"toolCallId": "c1", "title": "Write"}, "options": options}})
        .to_string()
    }

    fn permission_options(agent: &Agent) -> Vec<PermissionOption> {
        agent
            .entries()
            .into_iter()
            .find_map(|entry| match entry {
                Entry::Permission { options, .. } => Some(options),
                _ => None,
            })
            .expect("a permission entry")
    }

    /// A permission with 20 options of 64 KiB names keeps 16, names cut at
    /// 4 KiB, and a notice says 4 were left out (task 4.4).
    #[test]
    fn a_permission_keeps_16_options_their_names_cut() {
        let mut agent = Agent::ready();
        agent.turn("ask");
        let name = "n".repeat(64 * 1024);
        let options: Vec<(String, String, &str)> =
            (0..20).map(|n| (format!("o{n}"), name.clone(), "allow_once")).collect();
        agent.feed(&asking(&options));
        let kept = permission_options(&agent);
        assert_eq!(kept.len(), MAX_PERMISSION_OPTIONS);
        assert_eq!(kept[15].id, "o15");
        assert!(kept.iter().all(|option| option.name.len() == MAX_PERMISSION_NAME));
        assert!(
            agent.notices().iter().any(|text| text.contains("4 of its options were left out")),
            "{:?}",
            agent.notices()
        );
    }

    /// An option whose id is 2 KiB, empty or holds `\u{1b}` is left out,
    /// and a request left with none is answered `cancelled` (task 4.4).
    #[test]
    fn an_option_whose_id_cant_be_sent_back_is_left_out() {
        let mut agent = Agent::ready();
        agent.turn("ask");
        let bad = |id: String| (id, "Allow".to_owned(), "allow_once");
        agent.feed(&asking(&[
            bad("i".repeat(2048)),
            bad(String::new()),
            bad("a\u{1b}b".into()),
            bad("ok".into()),
        ]));
        let kept = permission_options(&agent);
        assert_eq!(kept.iter().map(|option| option.id.as_str()).collect::<Vec<_>>(), ["ok"]);
        let mut agent = Agent::ready();
        agent.turn("ask");
        agent.feed(&asking(&[bad("i".repeat(2048)), bad(String::new())]));
        let answer = agent
            .sent
            .iter()
            .rev()
            .find(|line| line["id"] == 90)
            .expect("the request answered");
        assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
    }

    /// OpenSpec change `agents-permission-looks`: an answer names its option
    /// by id alone, so options that share an id can't be told apart by
    /// whichever the person presses. ACP gives each option a unique id, so
    /// every option of a shared id is left out and counted, and a notice
    /// says why; the others stay.
    #[test]
    fn options_that_share_an_id_are_all_left_out() {
        let mut agent = Agent::ready();
        agent.turn("ask");
        let option = |id: &str, name: &str, kind| (id.to_owned(), name.to_owned(), kind);
        agent.feed(&asking(&[
            option("no", "No", "reject_once"),
            option("yes", "Yes, always", "allow_always"),
            option("yes", "Yes", "allow_once"),
            option("again", "Allow", "allow_once"),
        ]));
        let kept = permission_options(&agent);
        assert_eq!(kept.iter().map(|option| option.id.as_str()).collect::<Vec<_>>(), ["no", "again"]);
        assert!(
            agent.notices().iter().any(|text| text.contains("2 of its options were left out") && text.contains("id another option has")),
            "{:?}",
            agent.notices()
        );
        // An option of a kind Brindle doesn't show counts too: an answer
        // naming its id could be either.
        let mut agent = Agent::ready();
        agent.turn("ask");
        agent.feed(&asking(&[option("no", "No", "reject_once"), option("yes", "Strange", "allow_sometimes"), option("yes", "Yes", "allow_once")]));
        let kept = permission_options(&agent);
        assert_eq!(kept.iter().map(|option| option.id.as_str()).collect::<Vec<_>>(), ["no"]);
    }

    /// Many options are told apart by count, not by time: thousands of one
    /// id are all left out and counted, thousands of different ones keep the
    /// first 16 and count the rest, and one id repeated among many different
    /// ones takes out only its own.
    #[test]
    fn many_options_are_judged_by_their_ids_alone() {
        let option = |id: String| (id, "Allow".to_owned(), "allow_once");
        let mut agent = Agent::ready();
        agent.turn("ask");
        let same: Vec<_> = (0..5000).map(|_| option("x".to_owned())).collect();
        agent.feed(&asking(&same));
        let answer = agent.sent.iter().rev().find(|line| line["id"] == 90).expect("answered");
        assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
        assert!(agent.notices().iter().any(|text| text.contains("5000 of its options were left out")), "{:?}", agent.notices());

        let mut agent = Agent::ready();
        agent.turn("ask");
        let different: Vec<_> = (0..5000).map(|n| option(format!("o{n}"))).collect();
        agent.feed(&asking(&different));
        assert_eq!(permission_options(&agent).len(), MAX_PERMISSION_OPTIONS);
        assert!(agent.notices().iter().any(|text| text.contains("4984 of its options were left out")), "{:?}", agent.notices());

        // The first and the last of many share an id; the last is past the
        // bound, and still takes the first out.
        let mut agent = Agent::ready();
        agent.turn("ask");
        let mut ids: Vec<_> = (0..5000).map(|n| option(format!("o{n}"))).collect();
        ids.push(option("o0".to_owned()));
        agent.feed(&asking(&ids));
        let kept = permission_options(&agent);
        assert_eq!(kept.len(), MAX_PERMISSION_OPTIONS);
        assert_eq!(kept[0].id, "o1", "o0 is gone, and so is its twin");
    }

    /// A request whose options all share ids is answered `cancelled`, as
    /// one with no id that can be sent back is, so the turn goes on and the
    /// person can still stop it.
    #[test]
    fn a_request_whose_option_ids_all_repeat_is_answered_cancelled() {
        let mut agent = Agent::ready();
        agent.turn("ask");
        let option = |id: &str, name: &str, kind| (id.to_owned(), name.to_owned(), kind);
        agent.feed(&asking(&[option("x", "No", "reject_once"), option("x", "Yes", "allow_once")]));
        let answer = agent.sent.iter().rev().find(|line| line["id"] == 90).expect("the request answered");
        assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
    }

    /// An option whose name the server cut at its bound says so, so the
    /// zone can tell nobody that they've read all of it; one of exactly the
    /// bound is whole.
    #[test]
    fn an_option_name_cut_at_its_bound_says_so() {
        let mut agent = Agent::ready();
        agent.turn("ask");
        let option = |id: &str, name: String, kind| (id.to_owned(), name, kind);
        agent.feed(&asking(&[
            option("exact", "e".repeat(MAX_PERMISSION_NAME), "allow_once"),
            option("over", "o".repeat(MAX_PERMISSION_NAME + 1), "allow_always"),
            option("short", "No".to_owned(), "reject_once"),
        ]));
        let kept = permission_options(&agent);
        assert_eq!(kept.iter().map(|option| (option.id.as_str(), option.cut)).collect::<Vec<_>>(), [("exact", false), ("over", true), ("short", false)]);
    }

    /// A terminal id of 2 KiB is ignored: its output isn't kept (task 4.4).
    #[test]
    fn a_terminal_id_past_its_bound_is_ignored() {
        let mut agent = Agent::ready();
        agent.turn("run");
        let terminal = "t".repeat(2048);
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "run",
            "kind": "execute", "status": "in_progress", "content": [{"type": "terminal", "terminalId": terminal}],
            "_meta": {"terminal_info": {"terminal_id": terminal, "cwd": "/w"}}})));
        agent.feed(&meta(
            "c1",
            json!({"terminal_output_delta": {"terminal_id": terminal, "data": "out\n"}}),
        ));
        assert!(agent.s.process.book.outputs.is_empty());
        let Entry::Tool { content, more, .. } = tool_entry(&agent, "c1") else {
            panic!("a tool entry");
        };
        assert!(content.is_empty(), "{content:?}");
        assert_eq!(more, 1, "the terminal item is counted left out");
    }

    /// 40 locations of 64 KiB paths keep 32, each cut at `MAX_PATH`.
    #[test]
    fn locations_keep_32_their_paths_cut() {
        let mut agent = Agent::ready();
        agent.turn("read");
        let path = format!("/{}", "p".repeat(64 * 1024));
        let locations: Vec<Value> = (0..40).map(|_| json!({"path": path})).collect();
        let out = agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Read", "locations": locations})));
        assert_events_fit(&out);
        let Entry::Tool { locations, .. } = tool_entry(&agent, "c1") else {
            panic!("a tool entry");
        };
        assert_eq!(locations.len(), MAX_LOCATIONS);
        assert!(locations.iter().all(|location| location.path.len() == MAX_PATH));
    }

    /// A fourth full output in one call is counted in `more`, not opened:
    /// three fill `CALL_LIMIT` as `wire_len` counts them (task 4.4).
    #[test]
    fn a_fourth_output_in_one_call_is_counted_in_more() {
        let mut agent = Agent::ready();
        agent.turn("run");
        let content: Vec<Value> =
            (0..4).map(|n| json!({"type": "terminal", "terminalId": format!("t{n}")})).collect();
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "run",
            "kind": "execute", "status": "in_progress", "content": content,
            "_meta": {"terminal_info": {"terminal_id": "t0", "cwd": "/w"}}})));
        let Entry::Tool { content, more, .. } = tool_entry(&agent, "c1") else {
            panic!("a tool entry");
        };
        assert_eq!(content.len(), 3);
        assert_eq!(more, 1);
        assert!(!agent.s.process.book.outputs.contains_key("t3"));
        // Nor does output for a terminal nothing opened open past it.
        agent.feed(&meta(
            "c1",
            json!({"terminal_output_delta": {"terminal_id": "t9", "data": "x"}}),
        ));
        assert!(!agent.s.process.book.outputs.contains_key("t9"));
        assert_eq!(content_of(&tool_entry(&agent, "c1")).len(), 3);
    }

    /// A `session/new` answer with a 2 KiB session id fails the start
    /// saying why, and nothing is sent in its name (task 4.4).
    #[test]
    fn a_session_id_past_its_bound_fails_the_start() {
        for id in ["s".repeat(2048), String::new(), "s\u{1b}1".into()] {
            let mut agent = Agent::new();
            agent.spawned();
            agent.feed(&result(
                1,
                json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"}}),
            ));
            let sent = agent.sent.len();
            agent.feed(&result(2, json!({"sessionId": id})));
            assert!(
                matches!(agent.agent_state(), AgentState::Failed { message }
                    if message == "the agent's session id is longer than 1 KiB, or isn't one Brindle can send back"),
                "{id:?}: {:?}",
                agent.agent_state()
            );
            assert!(agent.prompt("hi").reply.is_some_and(|reply| reply.is_err()));
            assert_eq!(agent.sent.len(), sent, "{id:?}: nothing sent in its name");
        }
    }

    /// A stop reason named with 100 KiB is cut to `FIELD_LIMIT`.
    #[test]
    fn a_long_stop_reasons_name_is_cut() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        agent.prompt("next");
        let out = agent.end(id, &"z".repeat(100 * 1024));
        assert_events_fit(&out);
        let TurnState::Ended {
            stop: StopReason::Other { name },
        } = agent.turn_state()
        else {
            panic!("{:?}", agent.turn_state());
        };
        assert_eq!(name.len(), FIELD_LIMIT);
    }

    /// The piece split counts an output's command and directory, so an
    /// output with a 60 KiB command and a 10 KiB text item go in two
    /// `ToolItems` (task 4.4).
    #[test]
    fn the_piece_split_counts_an_outputs_command_and_directory() {
        let mut agent = Agent::ready();
        agent.turn("run");
        agent.feed(&tool_call("c1", "run", "in_progress"));
        let out = agent.feed(&update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1",
            "content": [
                {"type": "content", "content": {"type": "text", "text": "x".repeat(10 * 1024)}},
                {"type": "terminal", "terminalId": "t1"},
            ],
            "_meta": {"terminal_info": {"terminal_id": "t1", "cwd": "/w", "command": "c".repeat(60 * 1024)}}})));
        let pieces: Vec<usize> = out
            .events
            .iter()
            .filter_map(|event| match event {
                Event::ToolItems { items, .. } => Some(items.len()),
                _ => None,
            })
            .collect();
        assert_eq!(pieces, [1, 1]);
    }

    /// `raw_text` of a long value holding controls ends with `…` within
    /// `RAW_LIMIT`, as it did when it cleaned the whole value first; one
    /// within the limit is only cleaned (task 4.6).
    #[test]
    fn raw_text_cuts_a_long_value_with_an_ellipsis_within_its_limit() {
        for long in [
            "\u{1}".repeat(100_000),
            format!("{}\u{1}", "r".repeat(RAW_LIMIT)),
            "é".repeat(RAW_LIMIT),
        ] {
            let text = raw_text(&long);
            assert!(text.len() <= RAW_LIMIT, "{}", text.len());
            assert!(text.ends_with('…'));
            let old = match cut_at(clean(&long), RAW_LIMIT) {
                (text, false) => text,
                (text, true) => format!("{}…", cut_at(text, RAW_LIMIT - "…".len()).0),
            };
            assert_eq!(text, old);
        }
        assert_eq!(raw_text("a\u{1}b"), "a\u{fffd}b");
        assert_eq!(raw_text(&"r".repeat(RAW_LIMIT)), "r".repeat(RAW_LIMIT));
    }

    // --- the emit guard (task 4.5, design decision 4) -------------------

    /// The guard's limit these tests set: room for `fail`'s own events.
    const LOW_LIMIT: usize = 600;

    fn failure(agent: &Agent) -> String {
        match agent.agent_state() {
            AgentState::Failed { message } => message.clone(),
            other => panic!("not failed: {other:?}"),
        }
    }

    /// An `Added` past the limit is not applied, and the session fails
    /// naming it, its entry and both sizes; after it the step emits only
    /// `fail`'s events, which the client folds to the server's log.
    #[test]
    fn an_added_event_past_the_limit_fails_the_session_naming_it() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.event_limit = LOW_LIMIT;
        let title = "T".repeat(1000);
        let event = Event::Added {
            id: EntryId(2),
            entry: Entry::tool("c1".into(), title.clone(), ToolKind::Edit, ToolStatus::Pending),
        };
        let len = event.encoded_len();
        let out = agent.feed(&tool_call("c1", &title, "pending"));
        assert_eq!(shape(&out.events), ["turn failed", "agent failed"]);
        assert_eq!(
            failure(&agent),
            format!(
                "ACP handling failed: an added (tool) event for entry 2 is {len} bytes; one transcript event may be at most {LOW_LIMIT}"
            )
        );
        assert!(agent.s.transcript.entry(EntryId(2)).is_none(), "not applied");
    }

    /// An `Appended` past the limit fails the session naming `appended`,
    /// its entry and its size.
    #[test]
    fn an_appended_event_past_the_limit_fails_the_session_naming_it() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&said("hi"));
        agent.event_limit = LOW_LIMIT;
        let text = "a".repeat(1000);
        let len = Event::Appended {
            id: EntryId(2),
            text: text.clone(),
        }
        .encoded_len();
        let out = agent.feed(&said(&text));
        assert_eq!(shape(&out.events), ["turn failed", "agent failed"]);
        assert_eq!(
            failure(&agent),
            format!(
                "ACP handling failed: an appended event for entry 2 is {len} bytes; one transcript event may be at most {LOW_LIMIT}"
            )
        );
        assert_eq!(agent.entries()[1], Entry::agent("hi"));
    }

    /// A `Queue` event past the limit fails the session naming the
    /// session's queue event.
    #[test]
    fn a_queue_event_past_the_limit_fails_the_session_naming_it() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.event_limit = LOW_LIMIT;
        let text = "q".repeat(1000);
        let len = Event::Queue {
            slot: Slot::waiting(text.clone()),
        }
        .encoded_len();
        let out = agent.prompt(&text);
        assert_eq!(shape(&out.events), ["turn failed", "agent failed"]);
        assert_eq!(
            failure(&agent),
            format!(
                "ACP handling failed: the session's queue event is {len} bytes; one transcript event may be at most {LOW_LIMIT}"
            )
        );
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    /// A shown `session/load` replay of a 1.5 MiB user message gives two
    /// user entries.
    #[test]
    fn a_shown_replay_of_a_long_user_message_gives_two_user_entries() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, both()));
        let message = lined(3 * 512 * 1024);
        for piece in message.as_bytes().chunks(32 * 1024) {
            agent.feed(&chunk("user_message_chunk", std::str::from_utf8(piece).expect("ASCII")));
        }
        let texts = replies(&agent);
        assert_eq!(texts.len(), 2);
        assert!(agent.entries()[1..].iter().all(|entry| matches!(entry, Entry::User { .. })));
        assert_eq!(texts.concat(), message);
    }

    // --- outputs taken as one (design decision 11) ------------------------

    #[test]
    fn before_request_wins_from_either_side() {
        let before = Some(Moment::BeforeRequest);
        let other = Some(Moment::TurnEnded);
        assert_eq!(Moment::wins(before, other), before);
        assert_eq!(Moment::wins(other, before), before);
        assert_eq!(Moment::wins(before, None), before);
        assert_eq!(Moment::wins(None, before), before);
        // Else the later one, else the earlier one.
        assert_eq!(Moment::wins(Some(Moment::Started), other), other);
        assert_eq!(Moment::wins(other, None), other);
        assert_eq!(Moment::wins(None, None), None);
    }

    fn limits_report(agent: &str) -> crate::usage::UsageReport {
        crate::usage::UsageReport::Limits(crate::usage::LimitsReport {
            profile: None,
            agent: agent.into(),
            source: crate::usage::LimitSource::Claude,
            value: Value::Null,
            reported_at: 0,
        })
    }

    /// A line past `MAX_LINE` the process's connection routed to the
    /// session (OpenSpec change `agents-shared-process`, decision 4) is
    /// counted or settled as one the session's own stdout held: an answer
    /// to its prompt settles it, anything else is only said.
    #[test]
    fn a_routed_line_too_long_settles_its_request_or_is_said() {
        let mut agent = Agent::ready();
        let id = agent.turn("hi");
        let out = agent.step(Input::TooLong {
            len: 9_000_000,
            head: Head::Answer { id: envelope::Id::number(id) },
        });
        assert!(matches!(agent.s.transcript().turn(), TurnState::Failed { .. }), "{:?}", out.events);
        assert!(agent.s.rpc().outgoing().is_empty(), "the prompt is settled");
        agent.step(Input::TooLong { len: 9_000_001, head: Head::Unknown });
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("a line of 9000001 bytes from the agent was over the 8 MiB limit and was dropped")
        );
        // Not after the session is done with its process.
        agent.step(Input::Exited { code: Some(0), stderr: b"" });
        let out = agent.step(Input::TooLong { len: 9_000_002, head: Head::Unknown });
        assert!(out.events.is_empty());
    }

    /// A member's place in its process (decision 5): the slot it joined,
    /// with its ids moved into the slot's range, and the stream offset that
    /// only grows.
    #[test]
    fn joining_moves_the_ids_into_the_slot_and_the_stream_only_grows() {
        let mut agent = Agent::new();
        let slot = share::Slot::new(5).unwrap_or(share::Slot::CONNECTION);
        agent.s.join(slot);
        assert_eq!(agent.s.slot(), Some(slot));
        assert_eq!(agent.s.rpc().next_id(), (5 << 32) + 1);
        agent.s.advance_stream(100);
        agent.s.advance_stream(40);
        assert_eq!(agent.s.stream(), 100);
    }

    #[test]
    fn then_keeps_the_later_reply_and_wake() {
        let now = Instant::now();
        let earlier = Output {
            events: vec![Event::Turn {
                state: TurnState::Working,
            }],
            threads: vec![(ThreadId(1), Event::Turn { state: TurnState::Working })],
            asks: vec![Event::AskSettled { thread: ThreadId(1), entry: EntryId(4) }],
            stdin: b"one\n".to_vec(),
            reply: Some(Err(Refused::NotReady)),
            checkpoint: Some(Moment::BeforeRequest),
            release: Some(Release::End),
            wake: Some(now),
            listed: Some(ListAnswer {
                req: 4,
                result: Err("gone".into()),
            }),
            terminals: vec![TerminalOp::End {
                terminal: "brindle-1".into(),
            }],
            read: Some(ReadRequest {
                source: Source::Codex,
                session: "s1".into(),
                cwd: "/w".into(),
            }),
            usage: vec![limits_report("one")],
            managed: vec![Managed {
                req: 5,
                result: Ok(Settled::Done),
            }],
            turn_began: false,
            turn_ended: true,
            tool: Some(ToolAnswer::Over),
            look: vec![ToLookAt { thread: Thread::Main, entry: EntryId(1), paths: Vec::new() }],
            instructions: Some("is given the text".into()),
            stop: Some(Stopped { of: StopOf::Own, did: StopDid::Asked }),
            calls_in_doubt: false,
        };
        let later = Output {
            events: vec![Event::Turn {
                state: TurnState::Idle,
            }],
            threads: vec![(ThreadId(2), Event::Turn { state: TurnState::Idle })],
            asks: vec![Event::AskSettled { thread: ThreadId(2), entry: EntryId(5) }],
            stdin: b"two\n".to_vec(),
            reply: Some(Ok(())),
            checkpoint: Some(Moment::Stopped),
            release: None,
            wake: None,
            listed: None,
            terminals: vec![TerminalOp::End {
                terminal: "brindle-2".into(),
            }],
            read: None,
            usage: vec![limits_report("two")],
            managed: vec![Managed {
                req: 6,
                result: Err("gone".into()),
            }],
            turn_began: true,
            turn_ended: false,
            tool: None,
            look: vec![ToLookAt { thread: Thread::Main, entry: EntryId(2), paths: Vec::new() }],
            instructions: None,
            stop: None,
            calls_in_doubt: true,
        };
        let both = earlier.clone().then(later);
        assert!(both.calls_in_doubt, "as the later left it");
        assert_eq!(both.stop, earlier.stop);
        assert_eq!(both.instructions, earlier.instructions, "the earlier start's, the later having none");
        assert_eq!(both.look.iter().map(|look| look.entry.0).collect::<Vec<_>>(), [1, 2], "both outputs' files, in order");
        assert_eq!(both.tool, Some(ToolAnswer::Over), "the earlier answer, the later having none");
        assert_eq!((both.turn_began, both.turn_ended), (true, true), "either output's turn marks");
        assert_eq!(both.managed.iter().map(|m| m.req).collect::<Vec<_>>(), [5, 6], "both outputs' answers, in order");
        assert_eq!(both.read, earlier.read, "the earlier read, the later asking none");
        assert_eq!(both.usage, [limits_report("one"), limits_report("two")], "both outputs' reports, in order");
        assert_eq!(both.events.len(), 2);
        assert_eq!(
            both.threads.iter().map(|(thread, _)| *thread).collect::<Vec<_>>(),
            [ThreadId(1), ThreadId(2)],
            "both outputs' thread events, in order"
        );
        assert_eq!(
            both.asks,
            [
                Event::AskSettled { thread: ThreadId(1), entry: EntryId(4) },
                Event::AskSettled { thread: ThreadId(2), entry: EntryId(5) },
            ],
            "both outputs' asks, in order"
        );
        assert_eq!(both.terminals.len(), 2, "both outputs' terminal ops, in order");
        assert_eq!(both.stdin, b"one\ntwo\n");
        assert_eq!(both.reply, Some(Ok(())));
        assert_eq!(both.checkpoint, Some(Moment::BeforeRequest));
        assert_eq!(both.release, Some(Release::End), "the earlier release, the later having none");
        assert_eq!(both.wake, None, "the later wake, even none");
        assert_eq!(both.listed, earlier.listed, "the earlier answer, the later having none");
        // A later without a reply keeps the earlier's.
        let kept = earlier.clone().then(Output::default());
        assert_eq!(kept.reply, earlier.reply);
        // A later release wins (`agents-shared-process`, decision 5).
        let restart = Output {
            release: Some(Release::Restart(Restart::Login)),
            ..Output::default()
        };
        assert_eq!(earlier.then(restart).release, Some(Release::Restart(Restart::Login)));
    }
}
