//! What the reducer reads from an agent and asks to be written to it, in
//! Brindle's own closed types, whatever ACP version the session speaks
//! (`ports R14`): the session's dialect (`acp::dialect`) decodes each
//! message into these and encodes each [`Request`] as that version's line.
//! Plain data, with no ACP method or field name in it.

use std::collections::BTreeMap;

use brindle_remote_protocol::client::{OptionValue, Suggestions};
use brindle_remote_protocol::serde_json::{Map, Number, Value};
use brindle_transcript::{
    ChildEnd, CompactionFacts, CompactionStatus, ContextUsage, Continuation, Exit,
    Failure as FailureRecord, FieldKind, FormValue, GoalAction, ImageType, Location, LoginMethod, MessagePhase,
    NoticeLevel, PermissionKind, Plan, PlanItem, SessionOption, SlashCommand, StopReason, TaskKind, TaskState, ToolHint,
    ToolKind, ToolStatus,
};

use super::air::{AgentAir, AirRecord, CustomAnswer, GoalSnapshot, ListRow, Presentation};
use super::envelope::Id;

/// What an agent's error answer means to the core, whatever its version's
/// codes (`Dialect::failure`; the codes the core sends are `rpc`'s).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The agent needs a login first (decision 17).
    AuthRequired,
    /// `initialize` was refused for its version (decision 4), naming the
    /// versions the agent supports when it gave a readable list.
    VersionRefused { supported: Option<Vec<u16>> },
    /// The request's parameters were refused: for a rewind, a cursor the
    /// agent no longer holds (OpenSpec change `agents-air-session-management`,
    /// decision 4).
    InvalidParams,
    /// The agent refused the request at a usage limit (ACP's quota
    /// exceeded; OpenSpec change `agents-quota-status`, decision 5), naming
    /// the pool, the meter and when it resets (epoch seconds) when it said.
    QuotaExceeded { pool: Option<String>, meter: Option<String>, resets_at: Option<u64> },
    /// Any other failure, shown by its message.
    Other,
}

/// A request from the agent, by its method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    /// `session/request_permission`.
    Permission,
    /// One of the terminal methods (OpenSpec change
    /// `agents-client-terminals`): answered as the session's terminals say
    /// when it offered them, `-32601` otherwise.
    Terminal(TerminalMethod),
    /// `elicitation/create` (OpenSpec change `agents-form-elicitation`):
    /// a form held for a person, other modes and request scope refused.
    Elicitation,
    /// Anything the core didn't offer (`fs/*`, extensions): answered
    /// `-32601`.
    Unoffered,
}

/// An `elicitation/create` request's params, by its mode and scope
/// (`agents-form-elicitation`, decision 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Elicitation {
    /// A form for a session: shown whole, or declined whole.
    Form(AskedForm),
    /// URL mode, refused `-32602` ([`Refusal::FormOnly`]).
    Url,
    /// A mode ACP v1 doesn't name, kept as sent, refused as URL mode is.
    OtherMode { mode: String },
    /// A request scoped to a request rather than a session, in any mode:
    /// refused `-32601`, as before the change.
    RequestScoped,
}

/// A form an agent asked for, as sent: not yet bounded, checked or
/// cleaned, which the reducer does (`question::shown`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedForm {
    pub session_id: String,
    /// The tool call it asks for, when it names one.
    pub call: Option<String>,
    pub message: String,
    /// The schema's title and description.
    pub title: Option<String>,
    pub description: Option<String>,
    /// The schema's `required` list, as sent: a name that isn't a property
    /// is ignored.
    pub required: Vec<String>,
    /// The properties by key, in the line's order (ACP v1's schema type
    /// sorts them, so the decoder walks the line's object).
    pub properties: Vec<(String, AskedProperty)>,
}

/// One property of an asked form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedProperty {
    Known(KnownProperty),
    /// A type Brindle doesn't show, by its name: the form is declined.
    Unknown { kind: String },
}

/// A property of a type Brindle shows: its words, its kind with bounds,
/// choices (Claude's option previews among them) and default, and AIR's
/// mark when it is the custom answer of another field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownProperty {
    pub title: Option<String>,
    pub description: Option<String>,
    pub kind: FieldKind,
    pub custom: AirRecord<CustomAnswer>,
    /// Codex's `_meta.codex.isSecret` (decision 15): `true` alone marks
    /// it; absent or anything else doesn't.
    pub secret: bool,
}

/// A terminal method, by what it asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalMethod {
    Create,
    Output,
    Wait,
    Kill,
    Release,
}

/// A terminal request's params, in Brindle's own form (design decision 8
/// of `agents-client-terminals`). Ids and texts are as sent: the reducer
/// bounds them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalRequest {
    Create(CreateTerminal),
    Output { terminal: String },
    Wait { terminal: String },
    Kill { terminal: String },
    Release { terminal: String },
}

/// What a `terminal/create` asks to run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateTerminal {
    pub command: String,
    pub args: Vec<String>,
    /// The variables set over the agent's environment, in the request's
    /// order (a later one of the same name wins).
    pub env: Vec<(String, String)>,
    /// The directory, as sent; the reducer refuses a relative one.
    pub cwd: Option<String>,
    /// The most output bytes the agent wants kept.
    pub limit: Option<u64>,
}

/// How a command the server ran ended, as an answer says it: its exit
/// code, or none when the holder reported none (a signal, or its holder
/// lost), which the answer sends as no code and no signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandExit {
    pub code: Option<i32>,
}

/// Why a terminal request is refused; the dialect gives each its code and
/// message (`ports R14`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalRefusal<'a> {
    /// Params that don't read, or a relative directory: what was wrong.
    BadParams(&'a str),
    /// A terminal id the session doesn't hold (never created, released,
    /// or ended by a core restart).
    Unknown,
    /// The session holds `MAX_TERMINALS` already.
    TooMany,
    /// `MAX_TERMINAL_REQUESTS` of the agent's terminal requests wait
    /// already.
    Busy,
    /// The command couldn't start: the holder's reason.
    StartFailed(&'a str),
    /// A wait on a terminal the agent released.
    Released,
    /// The terminal server restarted and ended the command.
    Restarted,
}

/// What a session update says of tool calls (OpenSpec change
/// `agents-permission-rules`, decision 5), each by the ids it gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToldOfCalls {
    /// It tells of a call, or changes one, and is read unless it is malformed.
    Reads(Vec<String>),
    /// It names calls and is of no kind that is read as telling of one, so what
    /// it says of them is lost.
    Unread(Vec<String>),
    Nothing,
}

/// A notification from the agent, by its method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    /// `session/update`.
    SessionUpdate,
    /// `$/cancel_request`: the agent withdraws one of its requests.
    CancelRequest,
    /// The agent's whole account limits, replacing the last (ACP's
    /// `quota/status_update`; OpenSpec change `agents-quota-status`): the
    /// process's, naming no session, read by its connection.
    Quota,
    /// How the agent's login is paid for, in ACP's form or the older one
    /// claude-agent-acp and codex-acp send beside it (OpenSpec change
    /// `agents-billing-plan`): the process's, read by its connection, or
    /// one session's when it names it. It carries the account's email and
    /// organization, so it is read into [`brindle_transcript::Login`],
    /// which has no place for them, and never logged.
    AuthStatus,
    /// Anything else: ignored, and never logged, since what it carries
    /// isn't known.
    Other,
}

/// What `initialize` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Initialized {
    /// The version the agent speaks; Brindle speaks 1.
    pub protocol_version: u16,
    /// `agentInfo`, when the agent gave a well-formed one.
    pub agent: Option<AgentInfo>,
    /// Whether the agent offers `session/load`
    /// (`agentCapabilities.loadSession`) and `session/resume`
    /// (`agentCapabilities.sessionCapabilities.resume`). A malformed
    /// capability reads as not offered.
    pub continuation: Continuation,
    /// Whether the agent lists its conversations
    /// (`agentCapabilities.sessionCapabilities.list`; OpenSpec change
    /// `agents-session-list`). A malformed capability reads as not offered.
    pub lists: bool,
    /// What the agent takes in a prompt (`agentCapabilities
    /// .promptCapabilities`; OpenSpec change `agents-prompt-context`).
    pub prompts: PromptSupport,
    /// Whether the agent takes more directories than its working one into
    /// a session's scope (`sessionCapabilities.additionalDirectories`).
    pub directories: bool,
    /// Whether the agent takes a title for a conversation
    /// (`agentCapabilities.sessionCapabilities.title`; OpenSpec change
    /// `agents-session-info`, decision 8). Anything but an object reads as
    /// not offered.
    pub retitle: bool,
    /// Whether the agent closes a conversation it is asked to
    /// (`agentCapabilities.sessionCapabilities.close`; OpenSpec change
    /// `agents-clear-rename`, decision 3). A malformed capability reads as
    /// not offered.
    pub closes: bool,
    /// What the agent declares of AIR's session management in the answer's
    /// own `_meta` (OpenSpec change `agents-air-session-management`,
    /// decision 2).
    pub air: AgentAir,
    /// Whether the agent forks a conversation
    /// (`agentCapabilities.sessionCapabilities.fork`, the same decision).
    /// Anything but an object reads as not offered.
    pub forks: bool,
    /// Whether the agent states its account's limits (`agentCapabilities
    /// .quota`; OpenSpec change `agents-quota-status`, decision 2), which
    /// the connection then asks for. Anything but an object reads as not
    /// offered.
    pub quota: bool,
    /// Whether the agent takes a message into its running turn
    /// (`_meta.steering.supported`; OpenSpec change
    /// `agents-prompt-ghost-text-send-now`). Anything but `true` reads as
    /// not offered.
    pub steering: bool,
    /// Whether the agent takes text added to its own instructions, in the
    /// form Antigravity advertises (`agentCapabilities._meta.antigravity
    /// .systemPrompt.append`; OpenSpec change `agents-brindle-instructions`).
    /// Anything but `true` reads as not offered.
    pub instructions: bool,
}

/// What a quota snapshot the agent sent came to (OpenSpec change
/// `agents-quota-status`, decision 2): read, a bad pool or meter left out
/// and counted, or unreadable whole, which changes nothing kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuotaRead {
    Read(brindle_transcript::QuotaSnapshot),
    Unreadable,
}

/// A page of the agent's conversations, as its answer to a list gave them,
/// in its order (`agents-session-list`, decision 2): each read on its own,
/// so a row that wasn't keeps its place as [`ListedRow::Unreadable`]. A
/// row's place is what a `ListCursor`'s `skip` counts
/// (`agents-bounds-no-silent-loss`, decision 10).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub rows: Vec<ListedRow>,
    /// The cursor for the next page, when the agent has more.
    pub next: Option<String>,
}

#[cfg(test)]
impl Listing {
    /// The rows that were read, in order.
    pub fn conversations(&self) -> impl Iterator<Item = &Listed> {
        self.rows.iter().filter_map(|row| match row {
            ListedRow::Read(listed) => Some(listed),
            ListedRow::Unreadable => None,
        })
    }

    /// How many rows weren't read.
    pub fn unreadable(&self) -> usize {
        self.rows.iter().filter(|row| matches!(row, ListedRow::Unreadable)).count()
    }
}

/// One row of the agent's answer to a list, in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListedRow {
    Read(Listed),
    /// A row without a readable id or directory.
    Unreadable,
}

/// One listed conversation, as sent (not yet bounded or cleaned).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// Its directory; the reducer keeps only the session's.
    pub cwd: String,
    pub title: Option<String>,
    /// When it was last active, in the agent's text.
    pub updated: Option<String>,
    /// What its AIR record says (`agents-air-session-management`, decision
    /// 8); all unknown when it has none, or one that can't be read.
    pub air: ListRow,
}

/// The agent's `agentInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInfo {
    pub name: String,
    pub title: Option<String>,
    pub version: String,
}

/// The most login methods kept from `initialize` (OpenSpec change
/// `agents-login`, design decision 3); the rest are left out.
pub const MAX_LOGIN_METHODS: usize = 16;
/// The longest method id and name kept, in bytes: a method with a longer
/// one is left out (an id can't be cut, since a login names it).
pub const MAX_LOGIN_ID: usize = 1024;
/// The longest method description kept, in bytes: a longer one is cut.
pub const MAX_LOGIN_DESCRIPTION: usize = 4 * 1024;
/// The most `args` and `env` entries a terminal method may have, and the
/// longest each argument, key and value may be, in bytes: past either, the
/// method is left out, since a cut argument would run something else.
pub const MAX_LOGIN_ARGS: usize = 32;
pub const MAX_LOGIN_ARG: usize = 4 * 1024;
/// The most the kept methods may take, encoded as the transcript sends
/// them: the methods past it are left out, so a `LoginRequired` event,
/// which carries them all, fits a frame (`pack_transcript`).
pub const MAX_LOGIN_METHODS_LEN: usize = 256 * 1024;

/// The login methods `initialize` advertised, as [`auth_methods`] read them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Methods {
    /// The methods kept, in the agent's order. Their name and description
    /// are as sent (bounded, not yet cleaned).
    pub methods: Vec<LoginMethod>,
    /// How many methods were left out: of a type Brindle doesn't run, a
    /// terminal one Brindle didn't advertise, malformed, past a bound, or
    /// past [`MAX_LOGIN_METHODS`] or [`MAX_LOGIN_METHODS_LEN`].
    pub dropped: usize,
    /// How many kept descriptions were cut to [`MAX_LOGIN_DESCRIPTION`].
    pub cut: usize,
}

/// What `session/new` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSession {
    /// The ACP session id every later request names.
    pub session_id: String,
    /// The options it offered (OpenSpec change `agents-commands`).
    pub offered: Offered,
}

/// The session options an agent offered, each with the key that sets it
/// (OpenSpec change `agents-commands`, design decision 3): from a start's
/// answer, a `config_option_update` or a set's answer. `unreadable` counts
/// the items left out because they couldn't be read. Not yet bounded or
/// cleaned: the reducer does both.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offered {
    pub options: Vec<OfferedOption>,
    pub unreadable: usize,
}

/// One offered option and the key its set goes by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedOption {
    pub option: SessionOption,
    pub key: OptionKey,
}

/// How an option is set, opaque outside the version modules: the reducer
/// keeps it beside its option, compares it whole and hands it back in
/// [`Request::SetOption`]; only a version's encoder reads it. `Modes` and
/// `Models` are v1's (session modes and the unstable model list), named
/// only here and in `acp/v1/` (`tests/architecture.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionKey {
    /// A config option, by the agent's id for it.
    Config { id: String },
    Modes,
    Models,
}

impl OptionKey {
    /// The key as a checkpoint stores it: `{"config": ID}`, `"modes"` or
    /// `"models"`.
    pub fn to_value(&self) -> Value {
        match self {
            Self::Config { id } => {
                let mut object = Map::new();
                object.insert("config".into(), Value::from(id.as_str()));
                Value::Object(object)
            }
            Self::Modes => Value::from("modes"),
            Self::Models => Value::from("models"),
        }
    }

    /// The key a checkpoint stored, or `None` for anything else.
    pub fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::String(name) => match name.as_str() {
                "modes" => Some(Self::Modes),
                "models" => Some(Self::Models),
                _ => None,
            },
            Value::Object(object) if object.len() == 1 => object
                .get("config")
                .and_then(Value::as_str)
                .map(|id| Self::Config { id: id.to_owned() }),
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::Array(_)
            | Value::Object(_) => None,
        }
    }
}

/// A `session/update` notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionUpdate {
    pub session_id: String,
    pub update: Update,
}

/// What a `session/update` says, by its `sessionUpdate` kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// `user_message_chunk`, with its `messageId` when it has a readable
    /// one (`agents-air-session-management`, decision 3), as the other two
    /// chunks have.
    UserChunk {
        content: Content,
        message: Option<String>,
    },
    /// `agent_message_chunk`, with the phase its AIR record gave it, if
    /// one Brindle reads (OpenSpec change `agents-air-codex`, decision 2).
    AgentChunk {
        content: Content,
        phase: Option<MessagePhase>,
        message: Option<String>,
    },
    /// `agent_thought_chunk`.
    ThoughtChunk {
        content: Content,
        message: Option<String>,
    },
    /// `cursor_update`, an ACP session cursor (`agents-air-session-management`,
    /// decision 3).
    Cursor(Cursor),
    /// `tool_call`: a new tool call.
    ToolCall(ToolCall),
    /// `tool_call_update`: the fields that arrived, in no assumed order.
    ToolChanged(ToolChange),
    /// `session_info_update`: what it says of the conversation (OpenSpec
    /// changes `agents-session-title`, decision 2, and
    /// `agents-session-info`, decision 14).
    SessionInfo(InfoUpdate),
    /// `available_commands_update`: the whole list, as sent (not yet
    /// bounded or cleaned), and how many entries couldn't be read
    /// (OpenSpec change `agents-commands`).
    Commands {
        commands: Vec<SlashCommand>,
        unreadable: usize,
    },
    /// `config_option_update`: the whole list.
    Options(Offered),
    /// The current value of the option set by `key` changed (v1's
    /// `current_mode_update`, keyed [`OptionKey::Modes`]); the reducer
    /// applies it to the held option whose key equals it.
    Current { key: OptionKey, value: String },
    /// `usage_update`: how full the context window is, and what else it
    /// says (OpenSpec change `agents-session-info`, decisions 2 and 14).
    Usage(UsageUpdate),
    /// v1's `plan`, `plan_update` and `plan_removed` (OpenSpec change
    /// `agents-plans`, decision 2).
    Plan(PlanChange),
    /// `compaction_update` (OpenSpec change `agents-air-extensions`,
    /// decision 11).
    Compaction(CompactionForm),
    /// `compaction_summary_chunk`: one block appended to compaction
    /// `compaction`'s summary.
    CompactionChunk { compaction: String, content: Content },
    /// The agent's predicted next prompt (`agents-air-extensions`, decision
    /// 8), in the form `from` names: the first suggestion that isn't blank,
    /// cut at `MAX_SUGGESTION`; `None` clears.
    Suggested {
        text: Option<String>,
        from: SuggestionForm,
    },
    /// AIR's `subagent_spawned` (OpenSpec change
    /// `agents-air-background-work`, decisions 2 to 4).
    SubagentSpawned(SpawnForm),
    /// AIR's `subagent_state_update`: the child session's end, an unknown
    /// state as `Other`, its name not yet bounded.
    SubagentState { child: String, end: ChildEnd },
    /// AIR's `async_task_spawned` (decision 7).
    TaskSpawned(TaskForm),
    /// AIR's `async_task_progress`: only the fields it carries.
    TaskProgress(ProgressForm),
    /// AIR's `async_task_state_update` with a state Brindle knows, and
    /// its summary when sent.
    TaskState {
        id: String,
        state: TaskState,
        summary: Option<String>,
    },
    /// One of the five above that doesn't read, or a task state Brindle
    /// doesn't know: ignored, with one notice per kind (decisions 7 and
    /// 14).
    Unreadable { kind: BackgroundKind },
    /// `notice` (ACP's session notices; OpenSpec change
    /// `agents-remote-control`, decision 1).
    Notice(AgentNotice),
    /// Any other kind, known or not.
    Ignored { kind: String },
}

/// Something the agent tells the user that isn't of its conversation: at
/// the level its severity names, information for one Brindle doesn't know.
/// As sent: not yet bounded or cleaned, and one of its texts may be blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentNotice {
    pub level: NoticeLevel,
    pub title: String,
    pub description: Option<String>,
}

/// The agent's answer to `_session/async_task/stop`
/// (`agents-air-background-work`, decision 8): both adapters answer
/// `{"stopped": false}` for an id already stopped or never had (B2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopAnswer {
    Stopped,
    NotStopped,
}

/// The agent's answer to a message given to its running turn (OpenSpec
/// change `agents-prompt-ghost-text-send-now`, decision 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Steered {
    /// The running turn takes it: accepted, not yet read.
    Injected,
    /// No turn could take it, and the agent doesn't have it: it is to be
    /// sent as a prompt.
    PromptRequired,
}

/// AIR's background-work session update kinds
/// (`agents-air-background-work`), for the notice an unreadable one gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BackgroundKind {
    SubagentSpawned,
    SubagentState,
    TaskSpawned,
    TaskProgress,
    TaskState,
}

impl BackgroundKind {
    /// Its `sessionUpdate` name.
    pub fn name(self) -> &'static str {
        match self {
            Self::SubagentSpawned => "subagent_spawned",
            Self::SubagentState => "subagent_state_update",
            Self::TaskSpawned => "async_task_spawned",
            Self::TaskProgress => "async_task_progress",
            Self::TaskState => "async_task_state_update",
        }
    }
}

/// What a `subagent_spawned` says: the child's ACP session id, its name
/// and task, and the prompt its parent gave it when sent (Claude's live
/// children; decision 3). Not yet bounded or cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnForm {
    pub child: String,
    pub name: String,
    pub task: String,
    pub prompt: Option<String>,
}

/// What an `async_task_spawned` says (decision 7): the task's id, name
/// and kind, its description, output file and tool call id when sent,
/// and whether it can be stopped. `showInTranscript` is read and not
/// kept. Not yet bounded or cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskForm {
    pub id: String,
    pub name: String,
    pub kind: TaskKind,
    pub description: Option<String>,
    pub output: Option<String>,
    pub call: Option<String>,
    pub stoppable: bool,
}

/// What an `async_task_progress` says: each field it carries, `None` for
/// one it doesn't. `usage` and `lastToolName` are read and not kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressForm {
    pub id: String,
    pub description: Option<String>,
    pub summary: Option<String>,
    pub output: Option<String>,
    pub call: Option<String>,
}

/// Which conversations a list with AIR's index asks for
/// (`agents-air-session-management`, decision 8): Brindle never asks for
/// all of them at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListStage {
    Unarchived,
    Archived,
}

/// A `cursor_update` (ACP's session cursors RFD; OpenSpec change
/// `agents-air-session-management`, decision 3): its id, its anchor, and
/// what it allows. Its id is at most `MAX_CURSOR_ID` bytes with no control
/// character; one that isn't makes the update unreadable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub id: String,
    /// Where it sits; `None` when the update has none, which a cursor's
    /// first update needs, or one that can't be placed (another type or
    /// position, or no readable id).
    pub anchor: Option<Anchor>,
    /// Its capabilities: left out keeps the earlier ones, `null` clears
    /// them, and an object replaces them.
    pub uses: Patch<CursorUses>,
}

/// What a cursor's capabilities allow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CursorUses {
    pub fork: bool,
    pub rewind: bool,
}

/// A cursor's anchor: the ACP entity it sits beside, by its id, and on
/// which side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub kind: AnchorKind,
    pub id: String,
    pub position: Position,
}

/// The kinds of entity an anchor names: a `messageId` (the first four), a
/// `toolCallId` or a `compactionId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorKind {
    UserMessage,
    AgentMessage,
    AgentThought,
    SessionMessage,
    ToolCall,
    Compaction,
}

/// Which side of its entity a cursor sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Before,
    After,
}

/// Which form a predicted prompt came in (`agents-air-extensions`,
/// decision 8): ACP's own update, preferred once seen, or AIR's `_meta`
/// key on a session info update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionForm {
    Standard,
    Meta,
}

/// What a compaction update says (`agents-air-extensions`, decision 11):
/// its id and status, its summary (replaced whole when set, cleared by
/// `Clear`), its error, and the facts of AIR's `contextCompaction` record.
/// Not yet bounded or cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionForm {
    pub compaction: String,
    pub status: CompactionStatus,
    pub summary: Patch<Vec<Content>>,
    pub error: Patch<String>,
    pub facts: AirRecord<CompactionFacts>,
}

/// A prompt's answer (`agents-air-extensions`, decision 7): its stop
/// reason, the AIR failure record it carries, if any, and the usage it
/// reports (`agents-usage-ledger`, decision 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    pub stop: StopReason,
    pub failure: AirRecord<FailureRecord>,
    pub usage: AnswerUsage,
}

/// The most models of an answer's `_meta.quota.model_usage` kept; the rest
/// are counted in [`AnswerUsage::odd`].
pub const MAX_ANSWER_MODELS: usize = 16;

/// Tokens an agent reported, each a non-negative whole number as sent, or
/// absent: absent is not zero (`types R7`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    pub thinking: Option<u64>,
}

/// The usage a prompt's answer reports (`agents-usage-ledger`, decision
/// 6): its `usage` (`None` when the answer has none), the turn's tokens
/// per model from `_meta.quota.model_usage` (empty when it has none), and
/// how many fields were there but not readable (a token count that isn't
/// a non-negative whole number, a model entry without a model). Not yet
/// bounded or cleaned.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnswerUsage {
    pub tokens: Option<Tokens>,
    pub models: Vec<(String, Tokens)>,
    pub odd: u64,
}

/// What an update says of one of the agent's plans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanChange {
    /// The plan as sent, not yet bounded or cleaned (its id empty for v1's
    /// unnamed plan), and how many of its entries couldn't be read.
    Set { plan: Plan, unreadable: usize },
    /// Text appended to the Markdown plan with this id (AIR's
    /// `contentDelta`; OpenSpec change `agents-air-codex`, decision 6), not
    /// yet bounded or cleaned.
    Append { id: String, text: String },
    /// The agent removed the plan with this id.
    Removed { id: String },
    /// A plan update Brindle can't read at all: what it lacked, for the
    /// notice ("its type \"graph\"", "it has no plan id").
    Unreadable { what: String },
}

/// What a `session_info_update` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoUpdate {
    /// The conversation's title.
    pub title: Patch<String>,
    /// When the conversation was last active, as sent (ISO 8601), not yet
    /// bounded.
    pub updated_at: Patch<String>,
    /// Every other key the update has, its `_meta` included, as sent; and
    /// a typed key whose value isn't that type, so nothing the agent said
    /// is lost (`agents-session-info` decision 14). The AIR keys read
    /// below are taken out of it (`agents-air-extensions`, decision 12).
    pub rest: Map<String, Value>,
    /// AIR's failure record (`agents-air-extensions`, decision 7).
    pub failure: AirRecord<FailureRecord>,
    /// AIR's end of a load's replay (decision 10).
    pub replay_end: AirRecord<()>,
    /// AIR's predicted prompt (decision 8): `Read(None)` clears.
    pub suggestion: AirRecord<Option<String>>,
    /// Whether the agent says it is working, from Codex's
    /// `_meta.codex.threadStatus` (OpenSpec change `agents-form-elicitation`,
    /// decision 14), which stays in `rest` too; `None` when absent or
    /// unreadable.
    pub activity: Option<Activity>,
    /// AIR's goal snapshot (OpenSpec change `agents-air-background-work`,
    /// decision 12), taken out of `rest`: `Read(None)` clears the goal.
    pub goal: AirRecord<Option<GoalSnapshot>>,
}

/// What an agent says of its own work, read from a session info update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Working (Codex's `active`).
    Active,
    /// Any other status (`idle` in every capture).
    Inactive,
}

/// What a `usage_update` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageUpdate {
    /// How full the context window is: always sent.
    pub usage: ContextUsage,
    /// The session's cumulative cost: an amount and a currency, not yet
    /// bounded. One of another shape is in `rest`.
    pub cost: Patch<CostForm>,
    /// The full id of the model the agent names as the one it ran, bounded,
    /// which `rest` holds as sent too; none when it names none that can be
    /// kept.
    pub model: Option<String>,
    /// Every other key, as [`InfoUpdate::rest`].
    pub rest: Map<String, Value>,
}

/// A cost as sent: a JSON number and a currency code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CostForm {
    pub amount: Number,
    pub currency: String,
}

/// What an update says of one optional field, ACP's "undefined, null or a
/// value" (`MaybeUndefined`): left out keeps it, `null` clears it, a value
/// sets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Patch<T> {
    Keep,
    Clear,
    Set(T),
}

impl<T> Patch<T> {
    /// `Set` for a value, `Keep` for none: a field a version can't clear.
    pub fn kept_or_set(value: Option<T>) -> Self {
        value.map_or(Self::Keep, Self::Set)
    }

    /// The value it sets, if it sets one.
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Set(value) => Some(value),
            Self::Keep | Self::Clear => None,
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Patch<U> {
        match self {
            Self::Keep => Patch::Keep,
            Self::Clear => Patch::Clear,
            Self::Set(value) => Patch::Set(f(value)),
        }
    }

    /// The field's new value, `reset` when it is cleared; `None` when it is
    /// kept.
    pub fn or_reset(self, reset: impl FnOnce() -> T) -> Option<T> {
        match self {
            Self::Keep => None,
            Self::Clear => Some(reset()),
            Self::Set(value) => Some(value),
        }
    }
}

/// A chunk's content block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    /// A `resource_link` with a URI (OpenSpec change
    /// `agents-ui-reference-gaps`, decision 3): each field cleaned and cut
    /// (the URI at `MAX_CITATION_URI`, the rest at `MAX_CITATION_TEXT`); its
    /// media type and size are dropped. One with no
    /// URI is `Other(ContentKind::ResourceLink)`.
    Link {
        uri: String,
        name: String,
        title: Option<String>,
        description: Option<String>,
    },
    /// A block that isn't text, by its kind; the reducer shows a placeholder.
    Other(ContentKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    Image,
    Audio,
    ResourceLink,
    Resource,
    /// A kind the schema crate added after 1.22.0 (it can't decode one yet).
    Unknown,
}

/// A new tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// The agent's id for it.
    pub call: String,
    pub title: String,
    pub kind: ToolKind,
    pub status: ToolStatus,
    /// Its content (set, empty when it sent none), locations, raw values
    /// and output.
    pub detail: ToolDetail,
}

/// What a tool call carries beyond its row (design decision 3 of
/// `agents-tool-content`), on a new call, an update or a permission
/// request's `toolCall`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDetail {
    /// The whole content list, which replaces the call's when set.
    pub content: Patch<Vec<ToolItemForm>>,
    /// Content items and locations left out because they couldn't be read.
    pub unreadable: u32,
    /// It has a field that no capture shows, at any depth, or one that is
    /// dropped as it is read, so what is here may not be all of it (OpenSpec
    /// change `agents-permission-rules`, decision 5).
    pub odd: bool,
    pub locations: Patch<Vec<Location>>,
    /// The raw input and result, as text: a JSON string as itself,
    /// anything else as indented JSON. Not yet bounded.
    pub input: Patch<String>,
    pub result: Patch<String>,
    /// Output for the call's terminals, in the order sent.
    pub outputs: Vec<OutputForm>,
    /// AIR's hint (`agents-air-extensions`, decision 9), when one was read:
    /// none keeps the call's (A2). Not yet bounded or cleaned.
    pub hint: Option<ToolHint>,
    /// AIR's `asyncTasks.backgrounded` (OpenSpec change
    /// `agents-air-background-work`, decision 7): the call went to the
    /// background. An unread marker is false.
    pub backgrounded: bool,
    /// Claude's `_meta.claudeCode.parentToolUseId` (decision 4): the call
    /// that launched the child session this call is in.
    pub parent: Option<String>,
    /// The call is of Claude's own tool that messages a subagent, by its
    /// `_meta.claudeCode.toolName` (OpenSpec change
    /// `agents-messaged-line-from-call`). An unread name is false.
    pub sends_message: bool,
    /// What its raw input would send with that tool: `Nothing` while it has
    /// no input, and `Unreadable` for the input of any other.
    pub message: Said<MessageForm>,
    /// ExitPlanMode's `rawInput.planFilePath` (decision 11).
    pub plan_file: Option<String>,
    /// What its raw input says it runs.
    pub command: InputCommand,
    /// The directory its raw input names, with a command or without one:
    /// `Clear` for one that isn't a text with something in it. Read from
    /// the whole input, which the log may cut.
    pub directory: Patch<String>,
    /// Antigravity's `update_steps` (OpenSpec change
    /// `agents-antigravity-steps`): the call's structured `name` is
    /// `update_steps` and `rawInput.steps` is a list of items that each
    /// have a non-empty string title and a status of `pending`,
    /// `in_progress` or `done`. The whole list, as sent, not yet bounded or
    /// cleaned; `None` for any other call, or one that differs in any way.
    pub steps: Option<Vec<PlanItem>>,
    /// What it says of an MCP tool, in each agent's way of saying it
    /// (OpenSpec change `agents-mcp-server`, decision 8).
    pub mcp: McpWays,
    /// The agent's own tool that it names (OpenSpec change
    /// `agents-permission-rules`, decision 5).
    pub tool: Option<OwnTool>,
}

/// One of the agents' own tools, and the kinds that a call of it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnTool {
    pub name: &'static str,
    pub kinds: &'static [ToolKind],
}

/// The MCP server and tool a call is of, whole as the agent's own program
/// wrote them (OpenSpec change `agents-mcp-server`, decision 8). Never read
/// from a title, which the model may word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpCall {
    pub server: String,
    pub tool: String,
}

/// What a call asks Brindle's `send_files` for: the tool's whole input, and
/// nothing beside it, within the tool's own bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendForm {
    pub files: Vec<String>,
    pub caption: Option<String>,
}

/// A message to a subagent as a call's input holds it (OpenSpec change
/// `agents-messaged-line-from-call`, decision 2): whom it is to, and its
/// text, a little past the reducer's bound and not yet cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageForm {
    pub to: Recipient,
    pub text: String,
}

/// How an agent names the subagent it messages, whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recipient {
    /// The first name the subagent was given.
    Name(String),
    /// The ACP child session id it was announced under.
    Session(String),
}

/// One thing a message may say. `Unreadable` is there and isn't it: of
/// another type, with a key too many, or at odds with itself. It is never
/// taken for nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Said<T> {
    #[default]
    Nothing,
    Unreadable,
    Is(T),
}

/// What a message says of the MCP tool its call is of, and of its input.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpSaid {
    pub call: Said<McpCall>,
    pub input: Said<SendForm>,
}

/// One message read as each agent whose way a capture pins would mean it.
/// Only the way of the agent that wrote it means anything: in another's
/// mouth the same field may be the model's own words (a tool's arguments).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpWays {
    pub claude: McpSaid,
    pub codex: McpSaid,
    pub antigravity: McpSaid,
    /// Whether a structured field of any of them has something of an MCP
    /// call in it, read or not (OpenSpec change `agents-permission-rules`,
    /// decision 5): one that can't be read is no plain call of another tool.
    pub marked: bool,
    /// Claude's joined name alone says which server and tool, and it could be
    /// split in another place, or has no name on one side.
    pub split_in_doubt: bool,
}

/// What a tool call's raw input says it runs (OpenSpec change
/// `agents-permission-command`, decision 1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum InputCommand {
    /// No raw input, or one that names nothing like a command.
    #[default]
    Absent,
    /// It holds something with no field to name it (a string, a list, or
    /// one cut in the log): a command, when the call runs one.
    Unnamed,
    /// It names a command in a form Brindle doesn't read as one text (an
    /// argument list, an unknown field, two fields).
    Unread,
    Read(CommandForm),
}

/// A command as the agent sent it: not yet bounded or cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandForm {
    /// Never blank.
    pub text: String,
    /// The directory it runs in, when the agent gave one.
    pub cwd: Option<String>,
}

impl Default for ToolDetail {
    /// Nothing said of any of it.
    fn default() -> Self {
        Self {
            content: Patch::Keep,
            unreadable: 0,
            odd: false,
            locations: Patch::Keep,
            input: Patch::Keep,
            result: Patch::Keep,
            outputs: Vec::new(),
            hint: None,
            backgrounded: false,
            parent: None,
            sends_message: false,
            message: Said::Nothing,
            plan_file: None,
            command: InputCommand::Absent,
            directory: Patch::Keep,
            steps: None,
            mcp: McpWays::default(),
            tool: None,
        }
    }
}

/// One content item of a tool call, as read; the reducer makes each a
/// transcript `ToolItem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolItemForm {
    /// A content block: text, or a placeholder for another kind.
    Content(Content),
    /// A file's old and new text; no old text is a new file.
    RawDiff {
        path: String,
        old: Option<String>,
        new: String,
    },
    /// A file's change as a Git patch (AIR's `diffPatch`;
    /// `agents-air-extensions`, decision 5), at most `MAX_PATCH`.
    Patched { path: String, patch: String },
    /// A file's change Brindle couldn't read: a patch record of another
    /// version or shape, or one past `MAX_PATCH`. Never its placeholder
    /// texts.
    Unavailable { path: String },
    /// A terminal's output, by the agent's terminal id.
    Terminal { terminal: String },
    /// An item of a kind Brindle doesn't show, by its type.
    Unknown { kind: String },
}

/// Output for one of a tool call's terminals, by the agent's terminal id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputForm {
    Opened {
        terminal: String,
        cwd: Option<String>,
        command: Option<String>,
    },
    /// The command wrote `bytes`, escape sequences and all.
    Appended { terminal: String, bytes: Vec<u8> },
    /// The command ended: by a code, a signal, or neither said.
    Exited {
        terminal: String,
        exit: Option<Exit>,
    },
}

/// A tool call's changed fields, each kept, cleared or set ([`Patch`]); the
/// reducer handles all three for every version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolChange {
    pub call: String,
    /// Cleared, the title becomes the call's id.
    pub title: Patch<String>,
    /// Cleared, the kind becomes `other`.
    pub kind: Patch<ToolKind>,
    /// Cleared, the status becomes `pending`.
    pub status: Patch<ToolStatus>,
    pub detail: ToolDetail,
}

/// A `session/request_permission` request's params.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRequest {
    pub session_id: String,
    /// The tool call it asks about; its title may differ from the
    /// `tool_call`'s (Copilot's does).
    pub call: RequestedCall,
    /// The options that are well-formed, in the agent's order.
    pub options: Vec<RequestedOption>,
    /// AIR's presentation record (`agents-air-extensions`, decision 6).
    pub presentation: AirRecord<Presentation>,
    /// It is of one call, its input, and its options, and carries nothing
    /// else (OpenSpec change `agents-mcp-server`, decision 8).
    pub bare: bool,
    /// Its call's raw input as it was sent, whether or not the call reads
    /// (OpenSpec change `agents-permission-rules`, decision 5): permission
    /// rules look at it before the log cuts it.
    pub raw_input: Option<Value>,
    /// Every field of the request, of its call, and of its options is one
    /// that is known, and could be read. What `call` counts as unreadable is
    /// beside it.
    pub whole: bool,
}

/// A permission request's `toolCall`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestedCall {
    /// None, or `null`.
    Absent,
    Read(Box<ToolChange>),
    /// One that doesn't decode (it names no `toolCallId`, say), as indented
    /// JSON, not yet bounded: the person is shown what was sent (OpenSpec
    /// change `agents-permission-row-order`, decision 3).
    Unread(String),
}

#[cfg(test)]
impl RequestedCall {
    pub fn read(self) -> Option<ToolChange> {
        match self {
            Self::Read(change) => Some(*change),
            Self::Absent | Self::Unread(_) => None,
        }
    }
}

/// One option a permission request offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestedOption {
    /// The agent's id for it, which the answer names. Ids vary between
    /// agents (`reject_once`, `deny`, `cancel`), so choose by `kind`.
    pub id: String,
    pub name: String,
    pub kind: OptionKind,
}

/// What choosing an option does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionKind {
    Known(PermissionKind),
    /// A kind ACP v1 doesn't name, kept as sent.
    Unknown {
        name: String,
    },
}

/// Which way a conversation is continued, as the reducer awaits it: its
/// answer is read by [`Continued`] (`agents-session-recovery`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Continued {
    /// Continued with no replay.
    Resume,
    /// Continued with the conversation replayed first.
    Load,
}

/// The JSON-RPC errors the core answers an agent's request with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `-32601`: a method the core didn't offer (`fs/*`, `terminal/*`, …).
    MethodNotFound,
    /// `-32600`: a request the core can't read, such as one with an id
    /// over 1 KiB, answered with a null id.
    InvalidRequest,
    /// `-32602`: an elicitation in a mode Brindle didn't declare (URL, or
    /// one it doesn't know): Brindle offers forms alone
    /// (`agents-form-elicitation`, decision 3).
    FormOnly,
    /// `-32602`: an elicitation whose params don't read.
    InvalidParams,
    /// `-32600`: a terminal request in a line over `MAX_LINE`, which was
    /// dropped unread (OpenSpec change `agents-bounds-no-silent-loss`,
    /// decision 2).
    TooLarge,
}

impl Refusal {
    pub fn code(self) -> i64 {
        match self {
            Self::MethodNotFound => -32601,
            Self::InvalidRequest | Self::TooLarge => -32600,
            Self::FormOnly | Self::InvalidParams => -32602,
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::MethodNotFound => "Method not found",
            Self::InvalidRequest => "Invalid Request",
            Self::FormOnly => "Brindle offers form elicitation only",
            Self::InvalidParams => "Invalid params",
            Self::TooLarge => "the request was over the 8 MiB limit",
        }
    }
}

/// How the person answered an elicitation: the checked values by field
/// key, declined (skipped, or a form Brindle can't show), or cancelled
/// (the turn was, or the agent withdrew it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer<'a> {
    Accept(&'a BTreeMap<String, FormValue>),
    Decline,
    Cancel,
}

/// What an agent takes in a prompt beside text, from `initialize`
/// (OpenSpec change `agents-prompt-context`, decision 6): embedded text
/// resources, and images (read for `agents-prompt-images`). A malformed
/// capability reads as not offered. Every agent takes text and links.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PromptSupport {
    pub embedded: bool,
    pub images: bool,
}

/// One part of a prompt (`agents-prompt-context`, decision 6): the user's
/// text, a link to a file by its `file://` URI, a text given whole with
/// the URI of the file that keeps it, or an image given whole, its bytes
/// as base64 (`agents-prompt-images`, decision 5), for an agent that takes
/// images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptPart<'a> {
    Text(&'a str),
    Link {
        uri: &'a str,
        name: &'a str,
    },
    Embedded {
        uri: &'a str,
        name: &'a str,
        text: &'a str,
    },
    Image {
        kind: ImageType,
        data: &'a str,
    },
}

/// The MCP server a session's start names (OpenSpec change
/// `agents-mcp-server`, decision 3): one the agent starts itself, over
/// stdio, as its child. Its environment holds the start's token, so `Debug`
/// prints the variables' names alone.
#[derive(Clone, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    /// An absolute path on the agent's host.
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl std::fmt::Debug for McpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { name, command, args, env } = self;
        let names: Vec<&str> = env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("McpServer")
            .field("name", name)
            .field("command", command)
            .field("args", args)
            .field("env", &names)
            .finish()
    }
}

/// A line the reducer asks to be written to the agent, which the session's
/// dialect encodes: one of the core's requests by its id (from `Rpc`), a
/// notification, or an answer to one of the agent's requests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Request<'a> {
    /// Asks for the dialect's version as Brindle at `version`, with the
    /// client capabilities `auth.terminal`, since a client runs an agent's
    /// terminal login methods (`agents-login`), boolean options, and
    /// `terminal` when `terminals` is set (`agents-client-terminals`).
    /// Never `fs`.
    Initialize {
        id: u64,
        version: &'a str,
        terminals: bool,
    },
    /// Logs in with the login method `method` (`agents-login`).
    Authenticate { id: u64, method: &'a str },
    /// A new conversation in `cwd` (already absolute), with no MCP server
    /// but Brindle's own, when `server` is it, and `directories` (absolute) as more roots of its file system scope
    /// when there are any: the session's attachments directory, for an
    /// agent that offers them (OpenSpec change `agents-prompt-context`,
    /// decision 6).
    /// With [`Suggestions::Off`], the agent is asked not to predict the
    /// next prompt (`agents-air-extensions`, decision 8). `instructions`
    /// are added to the agent's own, for one that takes them
    /// ([`Initialized::instructions`]).
    NewSession {
        id: u64,
        cwd: &'a str,
        directories: &'a [String],
        suggestions: Suggestions,
        server: Option<&'a McpServer>,
        instructions: Option<&'a str>,
    },
    /// Continues conversation `session` in `cwd` (its own directory), as
    /// [`Continued`] says, and `directories`, `suggestions`, `server`, and
    /// `instructions` as [`Request::NewSession`] has them.
    Continue {
        id: u64,
        how: Continued,
        session: &'a str,
        cwd: &'a str,
        directories: &'a [String],
        suggestions: Suggestions,
        server: Option<&'a McpServer>,
        instructions: Option<&'a str>,
    },
    /// A prompt for conversation `session`: its parts in order, the user's
    /// text first (`agents-prompt-context`, decision 6).
    Prompt {
        id: u64,
        session: &'a str,
        parts: &'a [PromptPart<'a>],
    },
    /// A message for conversation `session`'s running turn, its parts as a
    /// prompt's (OpenSpec change `agents-prompt-ghost-text-send-now`,
    /// decision 4). The agent never starts a turn for it: with none
    /// running, it answers [`Steered::PromptRequired`].
    Steer {
        id: u64,
        session: &'a str,
        parts: &'a [PromptPart<'a>],
    },
    /// A page of the agent's conversations in `cwd`, after `cursor`
    /// (`agents-session-list`), and, for an agent that serves AIR's index,
    /// the stage `index` names, a hundred at a time
    /// (`agents-air-session-management`, decision 8).
    List {
        id: u64,
        cwd: &'a str,
        cursor: Option<&'a str>,
        index: Option<ListStage>,
    },
    /// Rewinds conversation `session` to its cursor `cursor`
    /// (`agents-air-session-management`, decision 4).
    Rewind {
        id: u64,
        session: &'a str,
        cursor: &'a str,
    },
    /// Forks conversation `session` in `cwd` (its own directory) at its
    /// cursor `cursor`, or whole without one (decision 5).
    Fork {
        id: u64,
        session: &'a str,
        cwd: &'a str,
        cursor: Option<&'a str>,
    },
    /// Archives listed conversation `session`, or unarchives it when
    /// `archived` is false (decision 6).
    Archive {
        id: u64,
        session: &'a str,
        archived: bool,
    },
    /// Gives listed conversation `session` the title `title` (decision 7).
    Rename {
        id: u64,
        session: &'a str,
        title: &'a str,
    },
    /// Stops background task `task` on ACP session `session`, the one it
    /// was published on (OpenSpec change `agents-air-background-work`,
    /// decision 8).
    StopTask {
        id: u64,
        session: &'a str,
        task: &'a str,
    },
    /// Asks the agent to `action` conversation `session`'s goal
    /// (decision 12).
    Goal {
        id: u64,
        session: &'a str,
        action: GoalAction,
    },
    /// Sets the option `key` names in conversation `session` to `value`
    /// (OpenSpec change `agents-commands`).
    SetOption {
        id: u64,
        session: &'a str,
        key: &'a OptionKey,
        value: &'a OptionValue,
    },
    /// Gives conversation `session` the title `title` (OpenSpec change
    /// `agents-session-info`, decision 8).
    SetTitle {
        id: u64,
        session: &'a str,
        title: &'a str,
    },
    /// Closes conversation `session`, one a clear left (OpenSpec change
    /// `agents-clear-rename`, decision 3): the agent ends its work and
    /// frees it.
    CloseSession { id: u64, session: &'a str },
    /// Asks the agent for its account's limits (ACP's quota channel;
    /// OpenSpec change `agents-quota-status`, decision 4): sessionless,
    /// sent by the process's connection under slot 0.
    QuotaStatus { id: u64 },
    /// Cancels `session`'s turn, a notification.
    Cancel { session: &'a str },
    /// Cancels the core's own request `id` (a login the user cancelled), a
    /// notification. The agent may ignore it, but must still answer the
    /// request.
    Withdraw { id: u64 },
    /// Answers permission request `id`: the option chosen, or `cancelled`
    /// with none.
    PermissionAnswer { id: &'a Id, option: Option<&'a str> },
    /// Answers elicitation `id` (`agents-form-elicitation`): accepted with
    /// its values, declined, or cancelled.
    ElicitationAnswer { id: &'a Id, answer: Answer<'a> },
    /// An error answering request `id`, or a null id when the request's id
    /// couldn't be read.
    Error {
        id: Option<&'a Id>,
        refusal: Refusal,
    },
    /// Answers `terminal/create` `id` with the new terminal's id.
    TerminalCreated { id: &'a Id, terminal: &'a str },
    /// Answers `terminal/output` `id`: the text kept, whether the front of
    /// it was dropped, and the exit once the command has exited.
    TerminalOutput {
        id: &'a Id,
        output: &'a str,
        truncated: bool,
        exit: Option<CommandExit>,
    },
    /// Answers `terminal/wait_for_exit` `id` with the exit.
    TerminalExit { id: &'a Id, exit: CommandExit },
    /// Answers `terminal/kill` or `terminal/release` `id`: done.
    TerminalDone { id: &'a Id },
    /// Refuses terminal request `id`.
    TerminalRefused {
        id: &'a Id,
        refusal: TerminalRefusal<'a>,
    },
}
