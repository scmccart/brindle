//! The agent transcript that Brindle and its terminal server share: the
//! events the core sends over client protocol 4 and the fold both sides
//! apply them with. Pure as a crate (fcis R4): it takes values and returns
//! values, and does no IO and reads no clock.
//!
//! - **Events** ([`Event`]) are Brindle's own, never ACP's: the core's
//!   reducer turns the agent's messages into them, applies each to its log
//!   and sends it; a client applies the same events to its copy. They travel
//!   as JSON objects ([`Event::to_value`], [`Event::from_value`]) inside
//!   client protocol 4's `TRANSCRIPT`, which `brindle-remote-protocol`
//!   carries without reading.
//! - **The fold** ([`Transcript::apply`]) is the one way a log changes. An
//!   event it can't apply is a [`FoldError`], never a panic. A log rebuilt
//!   from [`Transcript::replay`] equals the log it came from.
//! - **Pages** (OpenSpec change `agents-log-paging`): an attach sends
//!   [`Transcript::page`], the newest whole entries within a byte budget
//!   behind an [`Event::Window`], and a client fetches older ones with
//!   [`Transcript::fetch`] and folds them in front with
//!   [`Transcript::prepend`]. The laws, pinned by property tests: a page
//!   folds to the log's suffix from its window, live events keep the copy
//!   equal to the server's suffix, and fetched pages folded in front until
//!   nothing more remains give the whole log.
//! - **Forms are frozen per client protocol version** (`process R5`): the
//!   event kinds and the values of every closed enum inside an event are
//!   protocol 4's, pinned by `tests/fixtures/v4/`. Protocol 4's forms
//!   freeze with the release that first ships it; until then the `agents-*`
//!   changes amend them in place (`agents-ui-reference-gaps`:
//!   [`Entry::Relayed`], [`Event::Cited`] with an agent entry's
//!   `citations`, and [`SessionOption`]'s `default`;
//!   `agents-air-extensions`, its design decision 14: [`Entry::Failure`]
//!   and [`Entry::Compaction`], [`Event::Revised`], [`Event::Compacted`]
//!   and [`Event::Suggested`], and the optional fields `description` on a
//!   permission, `hint` on a tool call and its change, `recommended` on an
//!   option, `efforts` and `mode` on a choice, and `skill` on a command;
//!   `agents-air-codex`, its design decision 7: the optional
//!   [`MessagePhase`] `phase` on an [`Entry::Agent`], the optional
//!   [`SetsOption`] `sets` on a command, and [`Event::PlanAppended`];
//!   `agents-usage-codex`, its design decision 6: the optional
//!   `files` map in a conversation's [`SessionDetails`];
//!   `agents-quota-status`, its design decisions 3 and 5: the optional
//!   [`QuotaSnapshot`] `quota` in a conversation's [`SessionDetails`] and
//!   the optional [`LimitHit`] `limit` on a failed turn, amending the
//!   released protocol 4 in place by the user's rule;
//!   `agents-billing-plan`, its design decisions 1 and 6: the optional
//!   [`Login`] `login` and list of [`SpentCost`] `spent` in a
//!   conversation's [`SessionDetails`], by the same rule;
//!   `agents-form-elicitation`, its design decision 7: [`Entry::Question`]
//!   and [`Event::Replied`], and, its decision 14, [`Event::AgentTurn`];
//!   `agents-air-session-management`, its design decision 13:
//!   the optional [`Point`] `point` on an [`Entry::User`], the optional
//!   `fork` on a [`Conversation`], and [`Event::Pointed`] and
//!   [`Event::Rewound`]; `agents-air-background-work`, its
//!   design decision 14: [`Event::Child`], [`Event::Task`],
//!   [`Event::TaskRemoved`] and [`Event::Goal`], [`ToolHint::Subagent`],
//!   and the optional `backgrounded` on a tool call and its change;
//!   `agents-prompt-ghost-text-send-now`, its design decisions 7 and 9:
//!   [`Slot::Sending`], [`HoldReason::Unconfirmed`], and the optional
//!   `steering` on a ready agent and `steered` on an [`Entry::User`];
//!   `agents-breadcrumb-menus`, its design decisions 4 and 5:
//!   [`Event::Asked`], [`Event::AskSettled`] and [`Event::Cut`], and a
//!   [`Child`] without the `log` it had, amending the released protocol 4
//!   in place by the user's rule;
//!   `agents-mcp-server`, its design decisions 8 and 9, by the same rule:
//!   [`Entry::Sent`] with [`Event::SentLooked`], and
//!   [`PermissionOutcome::AllowedByBrindle`];
//!   `agents-prompt-paste-attachment`, its design decision 6, by the same
//!   rule: the optional `at` on an [`Attachment`];
//!   `agents-subagent-spawn-line`, its design decision 11, by the same
//!   rule: [`Entry::Subagent`] and [`Entry::SubagentMessage`];
//!   `agents-messaged-line-from-call`, its design decisions 1 and 3, by
//!   the same rule: [`ToolHint::Message`], and a [`Entry::SubagentMessage`]
//!   without the name and call it had;
//!   `agents-remote-control`, its design decision 2, by the same rule:
//!   [`Event::RemoteControl`];
//!   `agents-permission-rules`, its design decisions 7 and 8, by the same
//!   rule: [`Event::Rules`], [`PermissionOutcome::Ruled`], and the optional
//!   `by_hand` on an [`Asked`];
//!   `agents-rules-joined-commands`, its design decision 9, by the same
//!   rule: the optional `also` of a [`RuledBy`]).
//!   Once shipped, an event may only gain
//!   optional fields, defaulted and omitted when unset;
//!   [`Event::from_value`] ignores fields it doesn't know, and an unknown
//!   kind or value is a [`DecodeError`], but for a [`ByHand`], whose unknown
//!   values read as one without a reason.
//!
//! The encoding: every enum that carries data is an object tagged by a
//! field of its own (`event`, `type` for an [`Entry`], `turn`, `agent`,
//! `slot`, `hold`, `reason`, `outcome`), and every enum that doesn't is a
//! `snake_case` string. An optional field is left out when unset.

// railway R3, types R2: no `_ =>` on one of Brindle's own enums. railway R5,
// R9: a decoder never panics on bytes from outside, and non-test code has no
// `unwrap` or `expect`. Non-test code only.
#![cfg_attr(not(test), warn(clippy::wildcard_enum_match_arm))]
#![cfg_attr(not(test), warn(clippy::unwrap_used, clippy::expect_used))]

use std::collections::VecDeque;

mod background;
mod billing;
mod blank;
mod cut;
mod event;
mod fold;
pub mod form;
mod list_pages;
mod output;
mod page;
mod picture;
mod quota;
mod remote;
mod rules;
mod sent;

#[cfg(test)]
mod fuzz;
#[cfg(test)]
mod harness;

pub use blank::draws_blank;
pub use event::{
    AgentState, AgentTurn, Asked, AskedCommand, AskedDir, AskedRun, StartStage, Attachment, AttachmentId, BadPlace, IMAGE_HEAD, IMAGE_LIMIT, ImageType, MAX_ATTACHMENT_NAME,
    MAX_ATTACHMENTS, MAX_PROMPT, PROMPT_IMAGES, UPLOAD_LIMIT, image_type,
    CALL_LIMIT, Citation, MAX_CITATIONS, OptionDefault, ContentBudget, ContextUsage, Continuation, Conversation, Cost, DecodeError, DiffLine,
    ENTRY_FRAMING, Entry, EntryId, Event, Exit, FileChange, FileOp, HUNK_FRAMING, HoldReason, Hunk,
    ITEM_LIMIT, ItemStatus, LINE_FRAMING, Location, LoginKind, LoginMethod, MAX_CHOICES,
    LIST_LIMIT, ListPage, MoreChoices, MAX_COMMANDS, MAX_EVENT, MAX_ITEMS, MAX_LIST_PAGES, MAX_LOCATIONS, MAX_OPTIONS, MAX_PATH,
    MAX_PLAN_ITEMS,
    NoticeLevel, NoticeWeight, OptionCategory, OptionChoice, OptionControl, PLAN_ITEM_TEXT, PLAN_TEXT,
    PLANS_LIMIT, PermissionKind, PermissionOption, PermissionOutcome, Plan, PlanBody, PlanItem,
    Priority, RAW_LIMIT,
    SIGNAL_RESERVE, SendingHow, SessionDetails, SessionOption, SlashCommand, Slot, StopReason, TEXT_CHUNK, ToolItem, ToolKind,
    ToolStatus, TurnState, clean, clean_placed, cleaned_len, is_place, item_pieces,
    ChoiceEfforts, CompactionFacts, CompactionStatus, CompactionTrigger, Failure, FailureAction,
    FailureCategory, ModeKind, Severity, SkillMark, ToolHint,
    MessagePhase, SetsOption,
    Choice, Field, FieldKind, Form, FormValue, OtherAnswer, QuestionOutcome, TextFormat,
    Point, PointUse,
    LimitHit,
};
pub use billing::{AccountKind, Billing, Login, SpentCost};
pub use quota::{
    Amounts, MeterStatus, Nano, PoolState, QuotaMeter, QuotaPool, QuotaSnapshot, QuotaSource, Share, Unit,
    WindowLength, parse_rfc3339,
};
pub use background::{
    Ask, BackgroundTask, Child, ChildEnd, ChildState, Goal, GoalAction, GoalStatus, TaskKind, TaskState, Thread,
    ThreadId,
};
pub use cut::{LEAST_CUT, kept_item};
pub use fold::{Activity, FoldError, Folded, chunks, escaped_len};
pub use list_pages::{LIST_PAGE_ROOM, command_pages, option_pages, pages_len};
pub use output::{Output, OutputText};
pub use page::{Fetched, PAGE_BYTES, ReplayRef, Window};
pub use picture::{MAX_PICTURE_PIXELS, PICTURE_HEAD, Picture, image_size};
pub use remote::{MAX_REMOTE_LINK, REMOTE_CONTROL_COMMAND, RemoteControl, RemoteLink, offers_remote_control};
pub use rules::{AllowedParts, ByHand, MAX_RULED, RuleDecision, RuleList, RuleRef, RuledBy, RulesState};
pub use sent::{
    MAX_SENT_BYTES, MAX_SENT_CAPTION, MAX_SENT_FILES, MAX_SENT_NAME, NotKept, NotShown, Original, SentCopy, SentFile,
    SentFiles, SentId, SentPath, SentState, StoreName, path_refusal, plain_path, sent_caption,
};

/// An entry the log keeps, with its measure: its encoded length and
/// [`ENTRY_FRAMING`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    id: EntryId,
    entry: Entry,
    size: usize,
}

/// A list whose pages are arriving: the next page's place, the list's
/// page count, and the entries so far.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending<T> {
    next: u16,
    count: u16,
    list: Vec<T>,
}

/// The entries trimmed so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Trim {
    through: EntryId,
    dropped: u64,
}

/// An agent session's log: its entries in id order, the queue slot, the
/// turn and the agent's state. It changes only through [`Transcript::apply`]
/// and, on a client's copy, [`Transcript::prepend`], so the core's log and
/// a client's copy fold the same events the same way.
///
/// A client's copy may hold only a suffix of the log (OpenSpec change
/// `agents-log-paging`, design decision 4): a page's [`Event::Window`]
/// sets a [`Window`], events for entries below it are ignored (a later
/// fetch brings them current), a `Trimmed` below it lowers its count, and
/// fetched pages folded in front with [`Transcript::prepend`] lower it
/// until it goes. The server's log never has a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    entries: VecDeque<Kept>,
    next: EntryId,
    slot: Slot,
    turn: TurnState,
    /// Set by [`Event::AgentTurn`], and back to idle by [`Event::Cleared`].
    agent_turn: AgentTurn,
    agent: AgentState,
    /// Set by [`Event::Conversation`]; `None` until the agent gave one.
    conversation: Option<Conversation>,
    trimmed: Option<Trim>,
    /// Set by [`Event::Cleared`]: the last entry of the conversation last
    /// cleared (OpenSpec change `agents-clear-rename`).
    cleared: Option<EntryId>,
    /// The kept entries' encoded length.
    size: usize,
    /// Set by [`Event::Window`]; `None` when every kept entry is held.
    window: Option<Window>,
    /// Set by [`Event::Commands`]: the agent's latest list.
    commands: Vec<SlashCommand>,
    /// Set by [`Event::Options`]: the agent's latest list.
    options: Vec<SessionOption>,
    /// The commands list whose pages are arriving, until its last one
    /// makes it `commands` (OpenSpec change `agents-bounds-no-silent-loss`,
    /// decision 5). Never left on the server's log after a step.
    pending_commands: Option<Pending<SlashCommand>>,
    /// The options list whose pages are arriving, as `pending_commands`.
    pending_options: Option<Pending<SessionOption>>,
    /// Set by [`Event::Plan`] and [`Event::PlanRemoved`]: the agent's
    /// plans, in the order they were first set, ids unique.
    plans: Vec<Plan>,
    /// Set by [`Event::Suggested`]: the agent's predicted next prompt.
    suggestion: Option<String>,
    /// Set by [`Event::Child`]: the session's subagents, in the order they
    /// were first set, threads unique (OpenSpec change
    /// `agents-air-background-work`, decision 4).
    children: Vec<Child>,
    /// Set by [`Event::Asked`] and [`Event::AskSettled`]: the subagents'
    /// requests that wait on a person, oldest first, each thread and entry
    /// once (OpenSpec change `agents-breadcrumb-menus`, decision 4). Always
    /// empty in the core's own log, which derives them from the subagents'.
    asks: Vec<Ask>,
    /// Set by [`Event::Task`] and [`Event::TaskRemoved`]: the agent's
    /// background tasks, in the order they were first set, ids unique
    /// (decision 7).
    tasks: Vec<BackgroundTask>,
    /// Set by [`Event::Goal`]: the agent's goal (decision 12).
    goal: Option<Goal>,
    /// Set by [`Event::RemoteControl`]: whether Remote Control is on
    /// (OpenSpec change `agents-remote-control`); `None` is not known.
    remote: Option<RemoteControl>,
    /// Set by [`Event::Rules`]: the session's permission rules (OpenSpec
    /// change `agents-permission-rules`); `None` when it has none. A clear
    /// and a rewind leave it.
    rules: Option<RulesState>,
}

impl Default for Transcript {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            next: EntryId::FIRST,
            slot: Slot::Empty,
            turn: TurnState::Idle,
            agent_turn: AgentTurn::Idle,
            agent: AgentState::starting(),
            conversation: None,
            trimmed: None,
            cleared: None,
            size: 0,
            window: None,
            commands: Vec::new(),
            options: Vec::new(),
            pending_commands: None,
            pending_options: None,
            plans: Vec::new(),
            suggestion: None,
            children: Vec::new(),
            asks: Vec::new(),
            tasks: Vec::new(),
            goal: None,
            remote: None,
            rules: None,
        }
    }
}
