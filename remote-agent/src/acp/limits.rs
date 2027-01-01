//! The bounds on what an agent session holds and sends, in one place
//! (OpenSpec change `agents-event-bounds`, design decision 1), and the two
//! invariants they add up to:
//!
//! - **I1.** Every transcript event the reducer emits, and every event of
//!   [`Transcript::replay`](brindle_transcript::Transcript::replay),
//!   `page` and `fetch` of a log the reducer built, encodes to at most
//!   [`MAX_EVENT`], so it fits a `TRANSCRIPT` or an `AGENT_PAGE` frame
//!   with its envelope (asserted below). The reducer measures each event
//!   before applying it, and one past the bound fails the session saying
//!   what it was (`Step::emit`): the bounds make that unreachable, and the
//!   guard makes a later mistake loud.
//! - **I2.** After every step the log is within [`LOG_LIMIT`], and a whole
//!   checkpoint of any session the reducer can reach encodes within
//!   [`MAX_CHECKPOINT_LEN`], so `checkpoint::TooLarge` is unreachable.
//!
//! **The derivation of I1** (design decision 1's table). Every string the
//! reducer emits is cleaned, so it encodes to at most twice its bytes
//! (`brindle_transcript::escaped_len`); a permission option's id is left
//! out when it holds a control character, so it does too; `refuse`'s
//! message is cut uncleaned, at most six times. With `F` = 128 bytes for an
//! event's tag, id and field names, and `T` = [`TEXT_CHUNK`]:
//!
//! | Event | Largest fields | At most (bytes) |
//! | --- | --- | --- |
//! | `Added` of text (a relayed entry too, an agent message's `phase` within F, `agents-air-codex`); `Appended` | one `chunks` piece | 2T + F |
//! | `Added` of a notice | a [`FIELD_LIMIT`] text | 2T + F |
//! | `Added` of a tool call; `ToolChanged` | call and title [`FIELD_LIMIT`], 32 locations of [`MAX_PATH`], raw input and result [`RAW_LIMIT`], a hint of at most two [`FIELD_LIMIT`] fields ([`HINT_LEN`], `agents-air-extensions`), or a subagent and the [`MAX_CHILD_TASK`] text sent to it (`agents-messaged-line-from-call`) | [`TOOL_HEADER_EVENT`] |
//! | `Added` of a failure; `Revised` | an incident, title, details and reason of [`FIELD_LIMIT`] each, three actions (`agents-air-extensions`) | [`FAILURE_EVENT`] |
//! | `Added` of a compaction; `Compacted` | one `chunks` piece of its summary, an id, error and two `Other` names of [`FIELD_LIMIT`], three counts | [`COMPACTION_EVENT`] |
//! | `Suggested` | a [`MAX_SUGGESTION`] prediction | [`SUGGESTED_EVENT`] |
//! | `Added` of sent files; `SentLooked` (`agents-mcp-server`, decision 9) | a [`MAX_SENT_CAPTION`] caption and [`MAX_SENT_FILES`] files of a [`MAX_SENT_NAME`] name, the [`MAX_PATH`] path given and the real one, a size and a time, and its copy's store, id and dimensions ([`SENT_COPY`], `agents-sent-files`) | [`SENT_EVENT`] |
//! | `ToolItems` | items of at most T of `wire_len` together, or one larger item alone (at most [`LARGEST_ITEM`]) | [`TOOL_ITEMS_EVENT`] |
//! | `ToolOutput` | a piece or the filter's held line, a [`SIGNAL_RESERVE`] name | 2T + 128 + F |
//! | `Added` of a permission | call, title, an AIR description and a command of [`FIELD_LIMIT`], its [`MAX_PATH`] directory, a raw input of [`RAW_LIMIT`],[`MAX_PERMISSION_OPTIONS`] options of [`MAX_PERMISSION_ID`] and [`MAX_PERMISSION_NAME`], and why no rule may allow it ([`BY_HAND`]) or the rules that decided it ([`RULED`]) (`agents-permission-rules`, `agents-rules-joined-commands`) | [`PERMISSION_EVENT`] |
//! | `Answered` | an option id, and in a replay up to [`MAX_RULED`] rules of [`RULE_REF`] each | 2 × [`MAX_PERMISSION_ID`] + [`RULED`] + F |
//! | `Rules` (`agents-permission-rules`, decision 8) | three counts, a flag, and two lists' names | [`RULES_EVENT`] |
//! | `Added` of a question (`agents-form-elicitation`, decision 6) | the entry measured within [`FORM_LIMIT`] (call, message of [`MAX_FORM_MESSAGE`], [`MAX_FORM_FIELDS`] fields of a [`MAX_FORM_KEY`] key, [`MAX_FORM_TITLE`] titles, [`MAX_FORM_DESCRIPTION`] descriptions, a [`MAX_FORM_PATTERN`] pattern, [`MAX_FORM_CHOICES`] options of a [`MAX_CHOICE_VALUE`] value and a [`MAX_FORM_PREVIEW`] preview), and in a replay its outcome: choice values within the form's encoding again, a [`MAX_ANSWER_TEXT`] typed value and its key a field | [`QUESTION_EVENT`] |
//! | `Replied` | an outcome as above | [`REPLIED_EVENT`] |
//! | `AgentTurn` (decision 14) | a state's name | [`AGENT_TURN_EVENT`] |
//! | `Cited` | a [`MAX_CITATION_URI`] URI and three [`MAX_CITATION_TEXT`] texts; at most [`MAX_CITATIONS`] an agent message, together [`CITATIONS_LEN`] (`agents-ui-reference-gaps`) | [`CITED_EVENT`] |
//! | `Queue` | a [`MAX_PROMPT`] prompt, a held slot's [`FIELD_LIMIT`] stop name (a sending one's `how` within F), its attachments | [`QUEUE_EVENT`] |
//! | `Added` of a prompt's user entry | one `chunks` piece, [`MAX_ATTACHMENTS`] attachments of a [`MAX_PATH`] path and a [`MAX_ATTACHMENT_NAME`] name ([`ATTACHMENTS_LEN`]), in a replay its point ([`POINT_LEN`], `agents-air-session-management`) | [`PROMPT_ADDED_EVENT`] |
//! | `Pointed` (`agents-air-session-management`, decision 13) | a point: a [`MAX_CURSOR_ID`] cursor and its uses | [`POINTED_EVENT`] |
//! | `Turn` | a failure message or stop name, and a refusal's limit: a pool and a meter of [`MAX_QUOTA_TEXT`] and a time (`agents-quota-status`) | 2T + F |
//! | `Agent` | `LoginRequired`'s message and `MAX_LOGIN_METHODS_LEN` of methods, or `refuse`'s 6T | 2T + `MAX_LOGIN_METHODS_LEN` + F |
//! | `Conversation` | a [`MAX_SESSION_ID`] id, the directory the agent was started in (at most 96 KiB as UTF-8), a 256-character title, the usage's two integers and `retitle`, and its details: three maps of at most [`DETAILS_LIMIT`] encoded (`info`, `usage`, and `files`, each of whose entries is at most [`MAX_FILES_ENTRY`]: `agents-usage-codex`), a [`MAX_UPDATED_AT`] time, a cost of a number and a [`MAX_CURRENCY`] code, a count (`agents-session-info`), and the agent's quota: [`MAX_QUOTA_POOLS`] pools of [`MAX_QUOTA_METERS`] meters, texts of [`MAX_QUOTA_TEXT`], at most [`MAX_QUOTA`] encoded (`agents-quota-status`), its login's three texts ([`LOGIN_LEN`]) and the conversation's total by payment and currency ([`SPENT_LEN`], `agents-billing-plan`) | [`CONVERSATION_EVENT`] |
//! | `Commands`, `Options` | a page (`agents-bounds-no-silent-loss`, decision 5): entries in order within T encoded (`list_pages`), a command never split (its skill path and its option, three ids of `MAX_OPTION_ID`, `agents-air-codex`), a select's choices continued on the next page in `more`, a choice never split (its efforts at most `MAX_EFFORTS` values of `MAX_OPTION_ID`); the list's pages within `LIST_LIMIT` together and at most `MAX_LIST_PAGES` | a page: T + F |
//! | `Plan` | a [`MAX_PLAN_ID`] id and [`MAX_PLAN_ITEMS`] items of a [`PLAN_ITEM_TEXT`] text and two [`MAX_PLAN_NAME`] names, or a [`PLAN_TEXT`] text and a [`MAX_PATH`] path (`agents-plans`) | [`PLAN_EVENT`] |
//! | `PlanAppended` | a [`MAX_PLAN_ID`] id and one `chunks` piece of appended text (`agents-air-codex`) | [`PLAN_APPENDED_EVENT`] |
//! | `PlanRemoved` | a [`MAX_PLAN_ID`] id | 2 × [`MAX_PLAN_ID`] + F |
//! | `Child` (`agents-air-background-work`, decision 4) | a [`MAX_CHILD_NAME`] name, a [`MAX_CHILD_TASK`] task, a [`MAX_OTHER_NAME`] end, three numbers | [`CHILD_EVENT`] |
//! | `Added` of a subagent's start (`agents-subagent-spawn-line`, decision 10) | one number | F |
//! | `Added` of a message to one | a [`MAX_CHILD_TASK`] task, one number | [`SUBAGENT_MESSAGE_EVENT`] |
//! | `Asked` (`agents-breadcrumb-menus`, decision 4) | a permission request as above, and its tool call cut to [`ASKED_CALL`] | `MAX_EVENT` |
//! | `AskSettled` | two integers | F |
//! | `Cut` (its decision 5) | an entry within its log's trim mark | [`CUT_EVENT`] |
//! | `Task` (decision 7) | a [`MAX_TASK_ID`] id, a [`MAX_TASK_NAME`] name, a description and a summary of [`MAX_TASK_TEXT`], a [`MAX_PATH`] output file, a [`MAX_OTHER_NAME`] kind | [`TASK_EVENT`] |
//! | `TaskRemoved` | a [`MAX_TASK_ID`] id | [`TASK_REMOVED_EVENT`] |
//! | `Goal` (decision 12) | a [`MAX_GOAL_OBJECTIVE`] objective, three numbers, three actions | [`GOAL_EVENT`] |
//! | `RemoteControl` (`agents-remote-control`, decision 2) | a [`MAX_REMOTE_LINK`] link | [`REMOTE_CONTROL_EVENT`] |
//! | `Trimmed`, `Window`; `Cleared` (`agents-clear-rename`), `Rewound` (`agents-air-session-management`) | two integers; one | F |
//!
//! A replay sends the same events: text in `chunks` pieces, a tool entry's
//! items grouped as the live split groups them (`item_pieces`), and the
//! state as its latest events.
//!
//! **The derivation of I2.** A trim at each step's end drops whole entries
//! down to [`LOG_TRIM_TO`], which it reaches when the newest entry alone is
//! within it: a text entry holds at most [`ENTRY_LIMIT`] (the reducer
//! starts a new one past it), and an agent message at most
//! [`MAX_CITATIONS`] citations besides, a compaction its fields
//! ([`COMPACTION_FIELDS`]) besides its summary of at most `ENTRY_LIMIT`,
//! so the largest entry, [`LARGEST_ENTRY`], is.
//! A stored log (its replay and the tools map) is at most twice its
//! measure, since the measure counts `ENTRY_FRAMING` an entry; the rest of
//! the state is the partial line ([`MAX_LINE`], or an over-long line's
//! scan, at most `MAX_ID_LEN` + `MAX_METHOD` + 64, escaped, counted in
//! [`STATE_PARTS`]), the login methods, the open outputs,
//! the plans held and dismissed (within `PLANS_LIMIT` together, counted
//! encoded), the held commands and options ([`LISTS_STATE`], each within
//! `LIST_LIMIT`) and [`STATE_PARTS`] for everything else, the counted sum
//! of `agents-bounds-no-silent-loss` decision 9's table. The anchors and
//! cursors maps (`agents-air-session-management`, decision 3) hold at most
//! one id per log entry plus 64 each (`acp::reduce::cursors::bound`), of
//! at most [`MAX_CURSOR_ID`] bytes, and at most [`ANCHORS_LIMIT`] together
//! (each id's bytes plus [`ANCHOR_OVERHEAD`]), so they encode to at most
//! twice that; they are trimmed with the log, cut with a rewind and
//! emptied by a clear.
//! A subagent's log (`agents-air-background-work`, decision 4, and
//! `agents-breadcrumb-menus`, decision 5) is trimmed the same way: a full
//! one from [`CHILD_LOG_LIMIT`] to [`CHILD_LOG_TRIM_TO`], its text entries
//! holding at most [`CHILD_ENTRY_LIMIT`], so its largest text entry
//! ([`CHILD_LARGEST_TEXT`]) is within its mark; a short one from
//! [`SHORT_LOG_LIMIT`] to [`SHORT_LOG_TRIM_TO`], its text entries holding
//! at most [`SHORT_ENTRY_LIMIT`]. A newest entry that alone passes the
//! mark is cut to it. At most [`MAX_FULL_LOGS`] are full and the rest of
//! the [`MAX_CHILDREN`] short, each with [`CHILD_LOG_STATE`] beside it
//! (an open output and [`CHILD_PLANS_LIMIT`] of plans); they, the
//! [`MAX_CHILDREN`] records, the
//! [`MAX_TASKS`] tasks, the goal and the plan files are
//! [`CHILDREN_CHECKPOINT`]. The starts of Brindle's own MCP server, their
//! tokens and last calls (`agents-mcp-server`, decision 5) are
//! [`TOOLS_STATE`], under 8 KiB, and the calls of its tool that are held
//! (decision 8) are [`OWN_CALLS_STATE`], under 1.5 MiB. What was heard of the
//! calls that run (`agents-permission-rules`, decision 5) is
//! [`HEARD_CALLS_STATE`], under 40 KiB. The store of the
//! files it sent (`agents-sent-files`) is a name and a number,
//! [`SENT_STORE_STATE`]; what an entry says of each copy is in the log's own
//! measure.
//! [`LARGEST_CHECKPOINT`] sums them.
//!
//! **Every other bound and its home**: `TEXT_CHUNK`, `ITEM_LIMIT`,
//! `MAX_ITEMS`, `CALL_LIMIT`, `RAW_LIMIT`, `MAX_LOCATIONS`, `MAX_PATH`,
//! `PAGE_BYTES`, `MAX_EVENT` and the framings (`brindle-transcript`);
//! `MAX_COMMANDS`, `MAX_OPTIONS`, `MAX_CHOICES`, `LIST_LIMIT` and
//! `MAX_LIST_PAGES` (transcript; a list's pages within `LIST_LIMIT`
//! together, `agents-bounds-no-silent-loss` decision 6) with
//! `MAX_OPTION_ID`, `MAX_OPTION_NAME`, `MAX_OPTION_DESCRIPTION`,
//! `MAX_EFFORTS`, `MAX_SESSION_TITLE`, `MAX_LISTED*`, `MAX_CURSOR`,
//! `MAX_LIST_CURSOR` (a client's list cursor wrapping a `MAX_CURSOR`
//! agent cursor, decision 10) and `MAX_OPEN_OUTPUTS` (`acp::reduce`);
//! the login methods' bounds
//! (`acp::forms`); `MAX_WAITING` (`acp::rpc`); `MAX_ID_LEN`
//! (`acp::envelope`); `MAX_METHOD` (`acp::scan`); `MAX_LINE`
//! (`acp::lines`); `MAX_DIFF_LINES` (`acp::diff`);
//! `MAX_PATCH` (`acp::patch`, which a line's `MAX_LINE` already bounds);
//! `plain::MAX_STRING`; and the frame, envelopes, checkpoint and tails
//! (`brindle-remote-protocol`). A new field an agent fills gets a bound
//! here or beside its decoder, a row above, and a generator in this
//! module's property test.
//!
//! The `const` assertions write the linear sums from the constants, so
//! raising a bound past them fails the build. [`STATE_PARTS`] is a counted
//! sum of the rows' bounds, pinned by a `const` assertion; the factor 2
//! isn't a constant of the code: the derivation test builds
//! each extreme, and the property test drives a session with adversarial
//! agent output and checks both invariants after every step.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_remote_protocol::MAX_FRAME_PAYLOAD_SIZE;
use brindle_remote_protocol::client::{AGENT_PAGE_ENVELOPE, TRANSCRIPT_ENVELOPE};
use brindle_remote_protocol::holder::MAX_CHECKPOINT_LEN;
use brindle_remote_protocol::client::{MAX_STARTING_OPTIONS, MAX_STARTING_TEXT};
use brindle_remote_protocol::tools::{MAX_SEND_CAPTION, MAX_SEND_FILES, MAX_SEND_PATH};
use brindle_transcript::{
    ENTRY_FRAMING, IMAGE_LIMIT, ITEM_LIMIT, LEAST_CUT, LIST_LIMIT, MAX_ATTACHMENT_NAME, MAX_ATTACHMENTS, MAX_EVENT,
    MAX_ITEMS, MAX_LIST_PAGES, MAX_LOCATIONS, MAX_OPTIONS, MAX_PATH, MAX_PLAN_ITEMS, MAX_REMOTE_LINK, MAX_RULED, PLAN_ITEM_TEXT,
    PLAN_TEXT, PLANS_LIMIT, MAX_CITATIONS, MAX_SENT_CAPTION, MAX_SENT_FILES, MAX_SENT_NAME, PROMPT_IMAGES, RAW_LIMIT,
    SIGNAL_RESERVE, TEXT_CHUNK,
};
pub use brindle_transcript::form::{MAX_ANSWER_TEXT, MAX_FORM_PATTERN};

use super::envelope::MAX_ID_LEN;
use super::forms::{MAX_LOGIN_ID, MAX_LOGIN_METHODS_LEN};
use super::lines::MAX_LINE;
use super::reduce::{MAX_OPTION_ID, MAX_OPTION_NAME};
use super::remote_control::MAX_SAID;
use super::rpc::MAX_WAITING;
use super::scan::MAX_METHOD;
use crate::usage::{MAX_SPENT, MAX_TEXT as USAGE_TEXT};
use super::reduce::{MAX_HEARD_CALLS, MAX_HEARD_ID, MAX_HEARD_MCP, MAX_LAST_CALLS, MAX_OPEN_OUTPUTS, MAX_OWN_CALL_ID, MAX_OWN_CALLS, MAX_SERVER_NAME};
use super::reduce::attach::EMBED_LIMIT;

/// The most the log keeps, measured (`agents-sessions` decision 14, each
/// entry with its `ENTRY_FRAMING`): past it the oldest entries are dropped
/// whole, with a `Trimmed` event, down to [`LOG_TRIM_TO`].
pub const LOG_LIMIT: usize = 16 * 1024 * 1024;

/// What a trim leaves the log at: a low mark below [`LOG_LIMIT`], so a long
/// conversation trims once per 4 MiB rather than once per entry, and each
/// trim's whole checkpoint is rare (OpenSpec change `agents-log-paging`,
/// decision 6).
pub const LOG_TRIM_TO: usize = 12 * 1024 * 1024;

/// The longest prompt taken: shared with Brindle, which measures a paste and
/// a launch's first prompt by it (OpenSpec change
/// `agents-prompt-paste-attachment`, decision 9).
pub use brindle_transcript::MAX_PROMPT;

/// The most text one user, agent or thought entry holds (design decision
/// 2): streamed text past it continues in a new entry of the same kind.
pub const ENTRY_LIMIT: usize = 1024 * 1024;

/// The most every other string field keeps, cut at a character boundary:
/// titles, call ids, commands, notices, messages, a stop reason's name.
pub const FIELD_LIMIT: usize = TEXT_CHUNK;

/// The longest predicted prompt kept, cut at a character boundary (OpenSpec
/// change `agents-air-extensions`, decision 8).
pub const MAX_SUGGESTION: usize = 4 * 1024;

/// The longest cited link's URI kept, cut at a character boundary (OpenSpec
/// change `agents-ui-reference-gaps`, decision 3): a path's bound, so an
/// agent message's [`MAX_CITATIONS`] citations stay within
/// [`CITATIONS_LEN`] and the largest entry within [`LOG_TRIM_TO`] (I2).
pub const MAX_CITATION_URI: usize = MAX_PATH;

/// The longest cited link's name, title or description kept.
pub const MAX_CITATION_TEXT: usize = 1024;

/// The most an agent message's citations add to its encoding: each field
/// at its bound, escaped, with the field names.
pub const CITATIONS_LEN: usize = MAX_CITATIONS * (2 * (MAX_CITATION_URI + 3 * MAX_CITATION_TEXT) + 128);

/// The most a `Cited` event encodes to.
pub const CITED_EVENT: usize = CITATIONS_LEN / MAX_CITATIONS + EVENT_FIELDS;

/// The most options a permission request keeps, in the agent's order.
pub const MAX_PERMISSION_OPTIONS: usize = 16;

/// The longest permission option id kept: an answer sends it back, so a
/// longer one (or an empty one, or one holding a control character) leaves
/// its option out rather than be cut.
pub const MAX_PERMISSION_ID: usize = 1024;

/// A permission option's name is cut at this many bytes.
pub const MAX_PERMISSION_NAME: usize = 4 * 1024;

/// A terminal id longer than this is ignored: its output isn't kept, since
/// a cut id could merge two terminals.
pub const MAX_TERMINAL_ID: usize = 1024;

/// The longest ACP session id taken from `session/new`: every later
/// request sends it back, so a longer one fails the start.
pub const MAX_SESSION_ID: usize = 1024;

/// The most a conversation's `session_info_update` and `usage_update` keys
/// beyond the typed ones keep, each map in [`SessionDetails`] measured
/// encoded (OpenSpec change `agents-session-info`, decision 14): a key
/// that would take its map past it is left out, and counted. The largest
/// real one, Claude's `_meta` with its rate limits, is under 1 KiB.
///
/// [`SessionDetails`]: brindle_transcript::SessionDetails
pub const DETAILS_LIMIT: usize = 16 * 1024;

/// The most one source's entry in a conversation's `files` (what the
/// server read beside the agent: Codex's `rate_limits` and time) keeps,
/// encoded (OpenSpec change `agents-usage-codex`, decision 6). An entry
/// past it is left out, the kept one staying, and counted in `omitted`.
/// Codex's real one is about 400 bytes. The whole map stays within
/// [`DETAILS_LIMIT`] as `info` and `usage` do.
pub const MAX_FILES_ENTRY: usize = 4 * 1024;

/// The longest `updatedAt` kept typed, in bytes, as the conversations
/// list's (`reduce::list::MAX_LISTED_TIME`); a longer one is kept raw.
pub const MAX_UPDATED_AT: usize = 64;

/// The longest cost currency kept typed, in bytes (ISO 4217's are 3); a
/// longer one keeps the whole cost raw.
pub const MAX_CURRENCY: usize = 16;

/// The most pools a quota snapshot keeps (OpenSpec change
/// `agents-quota-status`, decision 7): the first ones, the rest left out
/// and counted in its `omitted`. Claude sends three, Codex two.
pub const MAX_QUOTA_POOLS: usize = 16;

/// The most meters a pool of a quota snapshot keeps, as
/// [`MAX_QUOTA_POOLS`].
pub const MAX_QUOTA_METERS: usize = 16;

/// The longest text a quota snapshot keeps (an id, a label, a
/// description, a URL, a state, a status, a unit, a window), in bytes: a
/// longer optional one is left out and counted, and a longer id leaves
/// its pool or meter out.
pub const MAX_QUOTA_TEXT: usize = 256;

/// The most a quota snapshot encodes to (decision 7): the last pools go,
/// counted, until it fits. Claude's real one is under 1 KiB.
pub const MAX_QUOTA: usize = 16 * 1024;

/// The most a `Conversation` encodes to: its id, the directory the agent
/// was started in (at most 96 KiB as UTF-8) and a 256-character title,
/// each escaped; the usage's integers and `retitle`; its details' three
/// maps at [`DETAILS_LIMIT`], `updatedAt` and the cost escaped, the
/// count, the agent's quota at [`MAX_QUOTA`] (`agents-quota-status`), and
/// its login and the conversation's total (`agents-billing-plan`).
pub const CONVERSATION_EVENT: usize = 2 * (MAX_SESSION_ID + 96 * 1024 + 1024)
    + 64
    + 3 * DETAILS_LIMIT
    + 2 * MAX_UPDATED_AT
    + 2 * MAX_CURRENCY
    + MAX_QUOTA
    + LOGIN_LEN
    + SPENT_LEN
    + 128
    + EVENT_FIELDS;

/// The most a conversation's `login` encodes to (OpenSpec change
/// `agents-billing-plan`, decision 1): a kind, a plan and a label, each cut
/// as the ledger keeps a text and escaped.
pub const LOGIN_LEN: usize = 3 * 2 * USAGE_TEXT + 64;

/// The most a conversation's `spent` encodes to (decision 6): the ledger's
/// most costs, each a currency's code escaped, how it was paid for, and its
/// nanos.
pub const SPENT_LEN: usize = MAX_SPENT * (2 * MAX_CURRENCY + 96) + 16;

/// The most terminals an agent session holds, created and not released,
/// running or exited (OpenSpec change `agents-client-terminals`, design
/// decision 6): a `terminal/create` past them is refused.
pub const MAX_TERMINALS: usize = 8;

/// The most of a terminal's output kept for the agent to read back, and
/// what is kept when its `terminal/create` names no limit: a larger
/// `outputByteLimit` is clamped to it.
pub const TERMINAL_OUTPUT_LIMIT: usize = 1024 * 1024;

/// The most of the agent's terminal requests waiting for an answer at once
/// (creates before their command starts, waits before its exit): one past
/// them is refused at once.
pub const MAX_TERMINAL_REQUESTS: usize = 16;

/// The largest agent environment kept for its commands, as JSON: an agent
/// whose environment encodes larger isn't offered terminals, so the
/// checkpoint's `terminal_env` stays within it.
pub const MAX_TERMINAL_ENV: usize = 256 * 1024;

/// The longest terminal id the server gives (`brindle-` and a `u64`).
pub const MAX_TERMINAL_ID_LEN: usize = 32;

/// The most the checkpoint's `terminals` field encodes to: the next id,
/// the live terminals' ids with their field names, and the waiting
/// requests' ids (each at most `MAX_ID_LEN`, 1 KiB), with their
/// punctuation.
pub const TERMINALS_STATE: usize =
    MAX_TERMINALS * (MAX_TERMINAL_ID_LEN + 64) + MAX_TERMINAL_REQUESTS * (MAX_ID_LEN + 8) + 64;

/// What one id in the anchors or cursors map counts beside its bytes
/// (OpenSpec change `agents-air-session-management`, decision 13): its
/// entry's number, quotes, a colon and a comma, at most.
pub const ANCHOR_OVERHEAD: usize = 32;

/// The most the anchors and cursors maps hold together: each id's bytes
/// plus [`ANCHOR_OVERHEAD`] (chosen in implementation, beside the bound of
/// one id per log entry plus 64 in each map, which alone would let ids of
/// [`MAX_CURSOR_ID`] pass what a checkpoint holds). Past it a new id isn't
/// kept. The maps encode to at most twice it, since an id escapes to at
/// most twice its bytes.
pub const ANCHORS_LIMIT: usize = 1024 * 1024;

/// What the held commands and options take in a checkpoint (OpenSpec
/// change `agents-bounds-no-silent-loss`, decision 9): each list once
/// within [`LIST_LIMIT`], measured encoded, with a separator a page.
pub const LISTS_STATE: usize = 2 * (LIST_LIMIT + MAX_LIST_PAGES);

/// One kept option value in a checkpoint (`kept`, `restoring`, and a
/// clear's kept values): its id and value of [`MAX_OPTION_ID`], its name and
/// shown value of [`MAX_OPTION_NAME`], escaped, with its fields.
const KEPT_VALUE: usize = 2 * (2 * MAX_OPTION_ID + 2 * MAX_OPTION_NAME) + 128;

/// The largest `phase`: `logging_in` after a clear's restart, with a
/// greeting's name and version (each a `TEXT_CHUNK`), the login message, the
/// clear's old session id, its notice, and the method, escaped, and the
/// clear's [`MAX_OPTIONS`] kept values, with the fields.
const PHASE_STATE: usize =
    2 * (2 * TEXT_CHUNK + TEXT_CHUNK + MAX_SESSION_ID + TEXT_CHUNK + MAX_LOGIN_ID) + MAX_OPTIONS * KEPT_VALUE + 768;

/// What a whole checkpoint holds beside the log, the lists, the partial
/// line, the login methods, the open outputs, the terminals, the anchors,
/// the plans, and the children: design decision 9's table of
/// `agents-bounds-no-silent-loss`, each row at its bound and each string
/// escaped to twice its bytes. In order: the log's state events (`Queue`,
/// `Conversation`, `Turn`, `Agent` with its login methods, `Suggested`, and
/// four small ones), the phase, `kept` and `restoring`, `starting`,
/// `option_keys`, `modes`, the directory (96 KiB, measured), the waiting ids
/// with `next_id` and Brindle's nine checkpointed purposes, the store's and
/// the files' homes (three [`MAX_PATH`] paths each), the small fields (a
/// session id, two usage names, the version, the task ends), the keys,
/// flags, and the record's header, and the over-long line's scan.
pub const STATE_PARTS: usize = QUEUE_EVENT
    + CONVERSATION_EVENT
    + (2 * TEXT_CHUNK + EVENT_FIELDS)
    + (2 * TEXT_CHUNK + MAX_LOGIN_METHODS_LEN + EVENT_FIELDS)
    + SUGGESTED_EVENT
    + 4 * EVENT_FIELDS
    + PHASE_STATE
    + 2 * MAX_OPTIONS * KEPT_VALUE
    + MAX_STARTING_OPTIONS * (2 * 2 * MAX_STARTING_TEXT + 64)
    + MAX_OPTIONS * (2 * MAX_OPTION_ID + 2 * MAX_OPTION_ID + 32)
    + MAX_OPTIONS * (2 * MAX_OPTION_ID + 2 * MAX_OPTION_ID + 8)
    + (2 * 96 * 1024 + 2)
    + (MAX_WAITING * (2 * MAX_ID_LEN + 48) + 64 + 9 * 64)
    + (2 * 3 * 2 * MAX_PATH + 224)
    + (2 * MAX_SESSION_ID + 2 * 2 * USAGE_TEXT + MAX_TASKS * 10 + 40)
    + 2_250
    + MESSAGE_MARK
    + INSTRUCTIONS_STATE
    + REMOTE_CONTROL_EVENT
    + REMOTE_CONTROL_CHANGE
    + RULES_EVENT
    + (2 * (MAX_ID_LEN + MAX_METHOD) + 64)
    + MEMBER_STATE;

/// The mark of the message the open run is of (OpenSpec change
/// `agents-messaged-line-from-call`, decision 5): `,"message":` and a
/// `u64`'s 20 digits. A subagent's is within [`CHILD_LOG_STATE`].
const MESSAGE_MARK: usize = 11 + 20;

/// Whether starts carry Brindle's instructions (OpenSpec change
/// `agents-brindle-instructions`, decision 4): `,"instructions":` and the
/// longest value, `"left_out"`.
const INSTRUCTIONS_STATE: usize = 16 + 10;

/// The most a shared agent process's connection checkpoint (`BACN`,
/// OpenSpec change `agents-shared-process`, decision 14) encodes to: the
/// greeting's answer as it came (one line, at most `MAX_LINE`) written again
/// at most twice its size, [`MAX_FORKS`](super::share::MAX_FORKS) forks each
/// a [`MAX_SESSION_ID`] id and a [`MAX_PATH`] directory escaped to twice
/// their bytes, the line in progress (at most `MAX_LINE` + 1 bytes stored
/// raw, or an over-long line's scan, its captures written as hex), and the
/// counters, flags, keys, and header. A whole one is far under what a
/// holder stores, and so is each segment appended to it (OpenSpec change
/// `agents-checkpoint-partial-line`); the core keeps a base and its
/// segments within what a holder stores.
pub const CONNECTION_CHECKPOINT: usize = 2 * super::lines::MAX_LINE
    + super::share::MAX_FORKS * (2 * (MAX_SESSION_ID + MAX_PATH) + 16)
    + (super::lines::MAX_LINE + 1)
    + (2 * (MAX_ID_LEN + MAX_METHOD) + 64)
    + 1024;

/// A member's place in its agent process (OpenSpec change
/// `agents-shared-process`, decisions 5 and 14): `"slot"` and `"stream"`
/// with their keys, a slot under 2^21 and a 20-digit offset.
const MEMBER_STATE: usize = 64;

/// An event's tag, id and field names, at most.
const EVENT_FIELDS: usize = 128;

/// The most a tool call's AIR hint encodes to (`agents-air-extensions`,
/// decision 9): an MCP call's server and tool, the largest of the three,
/// each a [`FIELD_LIMIT`] field escaped (a command's title is one, a
/// skill's name one and its path a [`MAX_PATH`]).
pub const HINT_LEN: usize = 2 * 2 * FIELD_LIMIT + 64;

/// The most a tool entry's header event (`Added` without content, or
/// `ToolChanged`) encodes to.
pub const TOOL_HEADER_EVENT: usize = 2 * FIELD_LIMIT
    + 2 * FIELD_LIMIT
    + MAX_LOCATIONS * (2 * MAX_PATH + 40)
    + 2 * 2 * RAW_LIMIT
    + HINT_LEN
    + EVENT_FIELDS;

/// The most a failure's `Added` or `Revised` encodes to
/// (`agents-air-extensions`, decision 7): its incident, title, details
/// and reason, each a [`FIELD_LIMIT`] field escaped, a revision, its
/// category and severity, and three actions.
pub const FAILURE_EVENT: usize = 4 * 2 * FIELD_LIMIT + 3 * 16 + 96 + EVENT_FIELDS;

/// A compaction entry's fields besides its summary (decision 11): its id,
/// error and two `Other` names (status and trigger), each a
/// [`FIELD_LIMIT`] field escaped, and three counts with their names.
pub const COMPACTION_FIELDS: usize = 4 * 2 * FIELD_LIMIT + 3 * 40 + 128;

/// The most a compaction's `Added` (with one `chunks` piece of its
/// summary) or `Compacted` encodes to.
pub const COMPACTION_EVENT: usize = 2 * TEXT_CHUNK + COMPACTION_FIELDS + EVENT_FIELDS;

/// The most a `Suggested` encodes to (decision 8).
pub const SUGGESTED_EVENT: usize = 2 * MAX_SUGGESTION + EVENT_FIELDS;

/// The most a sent-files entry's `Added` or a `SentLooked` encodes to
/// (OpenSpec change `agents-mcp-server`, decision 9): its caption, and each
/// file's name, the path given and the real one, none of which holds a
/// control character, escaped, with a size, a time and the field names, and
/// its copy ([`SENT_COPY`]).
pub const SENT_EVENT: usize =
    2 * MAX_SENT_CAPTION + MAX_SENT_FILES * (2 * MAX_SENT_NAME + 2 * 2 * MAX_PATH + 192 + SENT_COPY) + EVENT_FIELDS;

/// The most a sent file's copy encodes to (OpenSpec change
/// `agents-sent-files`, decision 1): a store's 25-byte name, a 20-digit id,
/// a type, and two 10-digit dimensions, with their field names.
pub const SENT_COPY: usize = 160;

/// The largest one tool item measures (`ToolItem::wire_len`): an output's
/// text, command, directory and exit.
pub const LARGEST_ITEM: usize = ITEM_LIMIT + FIELD_LIMIT + MAX_PATH + SIGNAL_RESERVE;

/// The most a `ToolItems` event encodes to: a piece of at most `TEXT_CHUNK`
/// of `wire_len` or one item alone, escaped, with each item's own fields.
pub const TOOL_ITEMS_EVENT: usize = 2 * LARGEST_ITEM + MAX_ITEMS * 192 + EVENT_FIELDS;

/// The most a permission's `Added` encodes to: its call, title and AIR
/// description, what it asked (a command with its directory and two marks,
/// and a raw input), its options, and (in a replay) the option chosen.
pub const PERMISSION_EVENT: usize = 2 * FIELD_LIMIT
    + 2 * FIELD_LIMIT
    + 2 * FIELD_LIMIT
    + (2 * FIELD_LIMIT + 2 * MAX_PATH + 2 * RAW_LIMIT + 128)
    + MAX_PERMISSION_OPTIONS * (2 * MAX_PERMISSION_ID + 2 * MAX_PERMISSION_NAME + 48)
    + 2 * MAX_PERMISSION_ID
    + 48
    + BY_HAND
    + RULED
    + EVENT_FIELDS;

/// The most the rule that decided a request encodes to (OpenSpec change
/// `agents-permission-rules`, decision 7): a name of at most 80 characters,
/// a list, a number, and a decision, with their names.
pub const RULE_REF: usize = 80 * 4 + 160;

/// The most what decided a request encodes to: as many rules as can allow the
/// parts of one command (OpenSpec change `agents-rules-joined-commands`,
/// decision 9), and the name of their list.
pub const RULED: usize = MAX_RULED * RULE_REF + 16;

/// The most a request's `by_hand` encodes to (decision 11): a reason, and the
/// name of a field, of which 40 characters are kept, each written out as at
/// most `\u{10ffff}`, whose backslash JSON writes twice.
pub const BY_HAND: usize = 40 * 11 + 64;

/// The most a `Rules` event encodes to (decision 8).
pub const RULES_EVENT: usize = EVENT_FIELDS + 64;

const _: () = assert!(2 * MAX_PERMISSION_ID + RULED + EVENT_FIELDS <= MAX_EVENT);

/// The most fields a form shows, its custom-answer fields included
/// (OpenSpec change `agents-form-elicitation`, decision 6): past it the
/// form is declined. Each bound below declines the form whole, since a cut
/// title or option would draw a form the agent didn't ask.
pub const MAX_FORM_FIELDS: usize = 32;

/// The most options one select offers.
pub const MAX_FORM_CHOICES: usize = 32;

/// The longest property key: an answer sends it back, so it is never cut;
/// it must be non-empty and hold no control character.
pub const MAX_FORM_KEY: usize = 256;

/// The longest option value, sent back as a permission option's id is.
pub const MAX_CHOICE_VALUE: usize = MAX_PERMISSION_ID;

/// The longest title of the form, a field or an option.
pub const MAX_FORM_TITLE: usize = 1024;

/// The longest description, and a text field's default.
pub const MAX_FORM_DESCRIPTION: usize = 4 * 1024;

/// The longest message a form asks with.
pub const MAX_FORM_MESSAGE: usize = 16 * 1024;

/// The longest preview of one option (Claude's
/// `_claude/askUserQuestionOption`).
pub const MAX_FORM_PREVIEW: usize = 16 * 1024;

/// The most a question entry encodes to: its call, message and form,
/// measured encoded on the whole entry.
pub const FORM_LIMIT: usize = 192 * 1024;

/// What one answered field adds to an outcome at most: a typed value of
/// [`MAX_ANSWER_TEXT`] and its [`MAX_FORM_KEY`] key, each escaped, with
/// their punctuation. A choice's value is among the form's, so it is
/// counted in the form's own measure instead.
const ANSWER_FIELD: usize = 2 * MAX_ANSWER_TEXT + 2 * MAX_FORM_KEY + 64;

/// The most a question's `Added` encodes to (in a replay, its outcome
/// included): the entry within [`FORM_LIMIT`], its answer's choice values
/// within what the form's own encode to, and every field's typed answer.
pub const QUESTION_EVENT: usize = FORM_LIMIT + FORM_LIMIT + MAX_FORM_FIELDS * ANSWER_FIELD + EVENT_FIELDS;

/// The most a `Replied` encodes to: the choice values within what the form
/// encodes to, and every field's typed answer.
pub const REPLIED_EVENT: usize = FORM_LIMIT + MAX_FORM_FIELDS * ANSWER_FIELD + EVENT_FIELDS;

/// The most an `AgentTurn` encodes to (decision 14): a state's name.
pub const AGENT_TURN_EVENT: usize = EVENT_FIELDS;

/// The most a prompt's attachments encode to (OpenSpec change
/// `agents-prompt-context`): [`MAX_ATTACHMENTS`] links of a [`MAX_PATH`]
/// path and a [`MAX_ATTACHMENT_NAME`] name, escaped, with their fields (a
/// kept text's or image's reference is smaller: a name, an id, a type and
/// a size), each with a place in the text ([`PLACE_LEN`]).
pub const ATTACHMENTS_LEN: usize =
    MAX_ATTACHMENTS * (2 * MAX_PATH + 2 * MAX_ATTACHMENT_NAME + 64 + PLACE_LEN);

/// The most an attachment's place encodes to (OpenSpec change
/// `agents-prompt-paste-attachment`): `,"at":` and a `u64`'s 20 digits.
const PLACE_LEN: usize = 6 + 20;

/// What one more piece of a prompt's text adds to its line: a placed
/// attachment splits the text in two, and each piece is a part of its own,
/// `{"type":"text","text":""},`.
const TEXT_PART: usize = 32;

/// The most one `session/prompt` line, or one `_session/steering` line,
/// which holds the same parts and a fixed `_meta`
/// (`agents-prompt-ghost-text-send-now`), encodes to (OpenSpec change
/// `agents-prompt-images`, decision 4): its text escaped, a prompt's images
/// as base64, the rest of its attachments embedded texts of
/// [`EMBED_LIMIT`] (each byte at most three once cleaned) and every
/// attachment's URI and name, a store directory's path no longer than a
/// link's, with the piece of text after it when it has a place
/// ([`TEXT_PART`]). What the holder queues for a pipe session must hold it.
pub const LARGEST_PROMPT_LINE: usize = 2 * MAX_PROMPT
    + PROMPT_IMAGES.div_ceil(3) * 4
    + (MAX_ATTACHMENTS - PROMPT_IMAGES.div_ceil(IMAGE_LIMIT)) * 3 * EMBED_LIMIT as usize
    + MAX_ATTACHMENTS * (3 * MAX_PATH + 2 * MAX_ATTACHMENT_NAME + 128 + TEXT_PART)
    + 1024;

/// The most a `Queue` event encodes to: the largest of all.
pub const QUEUE_EVENT: usize = 2 * MAX_PROMPT + 2 * FIELD_LIMIT + ATTACHMENTS_LEN + EVENT_FIELDS;

/// The longest ACP cursor id kept (OpenSpec change
/// `agents-air-session-management`, design decision 13): a
/// `cursor_update` with a longer one is ignored, since a cut id would name
/// another cursor. Claude's are `before:` and a UUID; Codex's are shorter.
pub const MAX_CURSOR_ID: usize = FIELD_LIMIT;

/// The most a user entry's point encodes to: a [`MAX_CURSOR_ID`] cursor
/// escaped, its uses' name and the field names.
pub const POINT_LEN: usize = 2 * MAX_CURSOR_ID + 64;

/// The most a `Pointed` encodes to: an id and a point.
pub const POINTED_EVENT: usize = POINT_LEN + EVENT_FIELDS;

/// The most a prompt's user entry's `Added` encodes to: a first chunk of
/// its text, its attachments and, in a replay, its point.
pub const PROMPT_ADDED_EVENT: usize = 2 * TEXT_CHUNK + ATTACHMENTS_LEN + POINT_LEN + EVENT_FIELDS;

/// The largest entry the log can hold, measured: a text entry of
/// [`ENTRY_LIMIT`], escaped, an agent message's citations or a
/// compaction's fields, with its framing and its fields.
pub const LARGEST_ENTRY: usize = 2 * ENTRY_LIMIT
    + if CITATIONS_LEN > COMPACTION_FIELDS { CITATIONS_LEN } else { COMPACTION_FIELDS }
    + ENTRY_FRAMING
    + 64;

/// The longest plan id kept (OpenSpec change `agents-plans`, decision 12):
/// a dismissal names it, so a longer one (or one holding a control
/// character) leaves the plan out rather than be cut, as a permission
/// option's id does.
pub const MAX_PLAN_ID: usize = 1024;

/// The most plan ids remembered as warned about, appended text with
/// nowhere to go (OpenSpec change `agents-air-codex`, decision 6): each is
/// warned about once until a whole plan of that id is kept. Past it, an id
/// isn't remembered, so its later appends warn again, and the memory an
/// agent's ids take stays bounded. Not checkpointed.
pub const MAX_UNPLACED_PLANS: usize = 64;

/// The most bytes of a plan item's status or priority name Brindle doesn't
/// know (`ItemStatus::Other`, `Priority::Other`).
pub const MAX_PLAN_NAME: usize = 64;

/// The most a checklist plan's `Plan` event encodes to: its id and
/// [`MAX_PLAN_ITEMS`] items of a [`PLAN_ITEM_TEXT`] text and two names,
/// each escaped, with their fields.
const PLAN_ITEMS_EVENT: usize = 2 * MAX_PLAN_ID
    + MAX_PLAN_ITEMS * (2 * PLAN_ITEM_TEXT + 2 * 2 * MAX_PLAN_NAME + 128)
    + EVENT_FIELDS;

/// The most a Markdown plan's `Plan` event encodes to: its id, a
/// [`PLAN_TEXT`] text and a [`MAX_PATH`] path, each escaped.
const PLAN_MARKDOWN_EVENT: usize = 2 * MAX_PLAN_ID + 2 * PLAN_TEXT + 2 * MAX_PATH + EVENT_FIELDS;

/// The most one `Plan` event encodes to: the larger of the two kinds.
pub const PLAN_EVENT: usize = if PLAN_ITEMS_EVENT > PLAN_MARKDOWN_EVENT {
    PLAN_ITEMS_EVENT
} else {
    PLAN_MARKDOWN_EVENT
};

/// The most a `PlanAppended` encodes to (`agents-air-codex`, decision 6):
/// one [`TEXT_CHUNK`] piece of appended text and a [`MAX_PLAN_ID`] id,
/// each escaped.
pub const PLAN_APPENDED_EVENT: usize = 2 * TEXT_CHUNK + 2 * MAX_PLAN_ID + EVENT_FIELDS;

/// The most subagent records a session holds (OpenSpec change
/// `agents-air-background-work`, decision 4): past it a new subagent's
/// traffic is dropped, and the main log says so once.
pub const MAX_CHILDREN: usize = 64;

/// The most full subagent logs kept, in memory and in the checkpoint alike
/// (`agents-breadcrumb-menus`, decision 5, the user's answer to its
/// question 1); every other of the [`MAX_CHILDREN`] keeps a short one. A
/// fifth subagent makes the full log of the one that ended first short,
/// or, when every full log's subagent still runs, starts with a short one.
pub const MAX_FULL_LOGS: usize = 4;

/// The most a subagent's full log keeps, measured as the main log is: past
/// it the oldest entries are dropped whole down to [`CHILD_LOG_TRIM_TO`].
/// The user's "about 640 KiB", less what a log's open output and plans take
/// beside it ([`CHILD_LOG_STATE`]).
pub const CHILD_LOG_LIMIT: usize = 624 * 1024;

/// What a full subagent log's trim leaves it at, three quarters of
/// [`CHILD_LOG_LIMIT`] as the main log's mark is of [`LOG_LIMIT`]. A newest
/// entry that alone passes it (a tool call, a permission request, a
/// compaction or a cited message near every field's bound) is cut to it
/// (`Entry::cut_to`), so each subagent log is within its limit after every
/// step and none is ever dropped.
pub const CHILD_LOG_TRIM_TO: usize = 468 * 1024;

/// The most a subagent's short log keeps, past which it is trimmed as a
/// full one is, down to [`SHORT_LOG_TRIM_TO`].
pub const SHORT_LOG_LIMIT: usize = 64 * 1024;

/// What a short subagent log's trim leaves it at, and what its newest entry
/// is cut to: the end of every subagent's conversation that always
/// survives. At least `LEAST_CUT`, which any entry can be cut to.
pub const SHORT_LOG_TRIM_TO: usize = 48 * 1024;

/// The most outputs a subagent's log keeps open, appended to as its
/// terminals write (Codex's subagents run commands, B11): a newer one
/// closes the older, whose later output isn't appended.
pub const MAX_CHILD_OPEN_OUTPUTS: usize = 1;

/// The most a subagent's plans (its TodoWrite) take together, counted as
/// the main log's are within `PLANS_LIMIT`: a plan that would pass it
/// isn't kept, and the subagent's log says so.
pub const CHILD_PLANS_LIMIT: usize = 16 * 1024;

/// What a kept subagent log takes in a checkpoint beside its stored
/// entries: its open output (a terminal id, a held line and a partial
/// character, as the main log's [`MAX_OPEN_OUTPUTS`] count), its plans,
/// and its transcript's own state (its turn, its next id and its trim).
pub const CHILD_LOG_STATE: usize =
    MAX_CHILD_OPEN_OUTPUTS * (MAX_TERMINAL_ID + 2 * ITEM_LIMIT + 128) + CHILD_PLANS_LIMIT + 1024;

/// The most text one user, agent, thought or relayed entry of a full
/// subagent log holds: streamed text past it continues in a new entry, and
/// a relayed prompt is cut there.
pub const CHILD_ENTRY_LIMIT: usize = 128 * 1024;

/// [`CHILD_ENTRY_LIMIT`] of a short subagent log: escaped, still within
/// [`SHORT_LOG_TRIM_TO`].
pub const SHORT_ENTRY_LIMIT: usize = 16 * 1024;

/// The largest text entry a subagent's log holds, measured: a
/// [`CHILD_ENTRY_LIMIT`] text escaped, with its framing and its fields.
/// Under [`CHILD_LOG_TRIM_TO`], so a trim reaches its mark past one.
pub const CHILD_LARGEST_TEXT: usize = 2 * CHILD_ENTRY_LIMIT + ENTRY_FRAMING + 64;

/// The most a `Cut` encodes to: an entry within a full log's trim mark.
pub const CUT_EVENT: usize = CHILD_LOG_TRIM_TO + EVENT_FIELDS;

/// The most the tool call in an `Asked` measures, cut to it when larger
/// (`agents-breadcrumb-menus`, decision 4): what a permission request at
/// its bounds and the event's own fields leave of `MAX_EVENT`.
pub const ASKED_CALL: usize = MAX_EVENT - PERMISSION_EVENT - 2 * EVENT_FIELDS;

/// The longest subagent name kept, cut at a character boundary.
pub const MAX_CHILD_NAME: usize = 256;

/// The longest subagent task kept, cut at a character boundary.
pub const MAX_CHILD_TASK: usize = 1024;

/// The most calls that send a subagent a message held until its resume
/// comes (OpenSpec change `agents-messaged-line-from-call`, decision 2),
/// oldest out first, each a [`MAX_CHILD_NAME`] name or a [`MAX_SESSION_ID`]
/// id, and a [`MAX_CHILD_TASK`] text. Not checkpointed.
pub const MAX_MESSAGE_CALLS: usize = 64;

/// The longest name of a subagent's end or a task's kind Brindle doesn't
/// know (`ChildEnd::Other`, `TaskKind::Other`).
pub const MAX_OTHER_NAME: usize = 64;

/// The most a subagent's record encodes to: its name, task and an `Other`
/// end's name, escaped, its three numbers, its state's name and the field
/// names.
pub const CHILD_RECORD: usize = 2 * (MAX_CHILD_NAME + MAX_CHILD_TASK + MAX_OTHER_NAME) + 256;

/// The most a `Child` event encodes to.
pub const CHILD_EVENT: usize = CHILD_RECORD + EVENT_FIELDS;

/// The most a message to a subagent's `Added` encodes to (OpenSpec change
/// `agents-subagent-spawn-line`, decision 10): the task its resume sent,
/// escaped, its number, and the field names. A subagent's start is its
/// number alone, within `EVENT_FIELDS`. The log's own measure holds both,
/// so a checkpoint has no part for them.
pub const SUBAGENT_MESSAGE_EVENT: usize = 2 * MAX_CHILD_TASK + 64 + EVENT_FIELDS;

/// What one subagent takes in a checkpoint beside its log: its record,
/// its ACP session id (at most [`MAX_SESSION_ID`], escaped) and the
/// reducer's per-subagent state (its thread, open run and counts).
pub const CHILD_STATE: usize = CHILD_RECORD + 2 * MAX_SESSION_ID + 256;

/// The most background tasks kept (decision 7): past it the task that
/// ended first is removed, or, when none has ended, the new one is
/// dropped.
pub const MAX_TASKS: usize = 32;

/// The longest task id kept: a longer one leaves the task out rather than
/// be cut, since a stop names the task by it.
pub const MAX_TASK_ID: usize = 1024;

/// The longest task name kept, cut at a character boundary.
pub const MAX_TASK_NAME: usize = 256;

/// The longest task description or summary kept, each cut at a character
/// boundary.
pub const MAX_TASK_TEXT: usize = 1024;

/// The most a task encodes to: its id, name, description, summary, a
/// [`MAX_PATH`] output file and an `Other` kind's name, escaped, its
/// thread and call, its state's name and the field names.
pub const TASK_RECORD: usize =
    2 * (MAX_TASK_ID + MAX_TASK_NAME + 2 * MAX_TASK_TEXT + MAX_PATH + MAX_OTHER_NAME) + 256;

/// The most a `Task` event encodes to.
pub const TASK_EVENT: usize = TASK_RECORD + EVENT_FIELDS;

/// The most a `TaskRemoved` event encodes to: a task id, escaped.
pub const TASK_REMOVED_EVENT: usize = 2 * MAX_TASK_ID + EVENT_FIELDS;

/// The longest goal objective kept, cut at a character boundary
/// (decision 12).
pub const MAX_GOAL_OBJECTIVE: usize = 4 * 1024;

/// The most the goal encodes to: its objective escaped, its status, three
/// numbers, its three actions and the field names, and the reducer's kept
/// `updatedAt` beside it.
pub const GOAL_RECORD: usize = 2 * MAX_GOAL_OBJECTIVE + 384;

/// The most a `Goal` event encodes to.
pub const GOAL_EVENT: usize = GOAL_RECORD + EVENT_FIELDS;

/// The most a `RemoteControl` event encodes to (OpenSpec change
/// `agents-remote-control`, decision 2): a link, none of whose characters
/// is escaped.
pub const REMOTE_CONTROL_EVENT: usize = MAX_REMOTE_LINK + EVENT_FIELDS;

/// The most a change of Remote Control that is out takes in a checkpoint
/// (decision 6), beside its id and purpose: the link last heard, and what
/// the agent has said, escaped.
pub const REMOTE_CONTROL_CHANGE: usize = MAX_REMOTE_LINK + 2 * MAX_SAID + 128;

/// The most plan files the reducer keeps by tool call (decision 11),
/// oldest out first: ExitPlanMode's path waits for the plan update that
/// follows it.
pub const MAX_PLAN_FILES: usize = 8;

/// The most the plan files take in a checkpoint: each a call id of at most
/// [`MAX_PLAN_ID`] (a longer one couldn't be named by `plan-mode:<call>`)
/// and a [`MAX_PATH`] path, escaped, with their punctuation.
pub const PLAN_FILES_STATE: usize = MAX_PLAN_FILES * (2 * MAX_PLAN_ID + 2 * MAX_PATH + 32);

/// What the subagents, the tasks, the goal and the plan files add to a
/// whole checkpoint (decision 4): the full logs and the short ones
/// (`agents-breadcrumb-menus`, decision 6), each stored at twice its
/// measure as the main log is with its own state, every record with its
/// state, every task, the goal, the plan files and the next thread id.
/// The records, tasks and goal are held once, in the main transcript's
/// state. The requests the main conversation is told of are read from the
/// logs, so they add nothing.
pub const CHILDREN_CHECKPOINT: usize = MAX_FULL_LOGS * (2 * CHILD_LOG_LIMIT + CHILD_LOG_STATE)
    + (MAX_CHILDREN - MAX_FULL_LOGS) * (2 * SHORT_LOG_LIMIT + CHILD_LOG_STATE)
    + MAX_CHILDREN * CHILD_STATE
    + MAX_TASKS * TASK_RECORD
    + GOAL_RECORD
    + PLAN_FILES_STATE
    + 64;

/// The most a whole checkpoint of a reachable session encodes to (I2):
/// the log and the rest of the state, the plans, held and dismissed,
/// within [`PLANS_LIMIT`] together (`agents-plans`, decision 12), the
/// subagents, tasks, goal and plan files ([`CHILDREN_CHECKPOINT`]), and the
/// starts of Brindle's MCP server ([`TOOLS_STATE`]) with its tool's calls
/// that are held ([`OWN_CALLS_STATE`]), and where the files it sent are kept
/// ([`SENT_STORE_STATE`]).
pub const LARGEST_CHECKPOINT: u64 = (2 * LOG_LIMIT
    + PLANS_LIMIT
    + MAX_LINE
    + 1
    + MAX_LOGIN_METHODS_LEN
    + MAX_OPEN_OUTPUTS * (MAX_TERMINAL_ID + 2 * ITEM_LIMIT + 128)
    + MAX_TERMINAL_ENV
    + TERMINALS_STATE
    + 2 * ANCHORS_LIMIT
    + CHILDREN_CHECKPOINT
    + LISTS_STATE
    + TOOLS_STATE
    + OWN_CALLS_STATE
    + HEARD_CALLS_STATE
    + SENT_STORE_STATE
    + STATE_PARTS) as u64;

/// The most the state's `heard_calls` and `heard_lost` encode to (OpenSpec
/// change `agents-permission-rules`, decision 5): [`MAX_HEARD_CALLS`] calls,
/// each with its id and the names of its MCP server and tool, escaped, the name
/// of its agent's own tool, its thread, and four flags; and one mark.
pub const HEARD_CALLS_STATE: usize = MAX_HEARD_CALLS * (2 * (MAX_HEARD_ID + MAX_HEARD_MCP) + 128) + 64;

/// The most the state's `tools` encodes to (OpenSpec change
/// `agents-mcp-server`, decision 5): two starts, each with its token's 32
/// digits, its server's [`MAX_SERVER_NAME`] name escaped, two flags, and
/// [`MAX_LAST_CALLS`] calls of a 20-digit number and [`MAX_SEND_FILES`]
/// answers of at most 17 bytes with their quotes and comma.
pub const TOOLS_STATE: usize =
    2 * (32 + 2 * MAX_SERVER_NAME + 96 + MAX_LAST_CALLS * (MAX_SEND_FILES * 17 + 64)) + 64;

/// The most the state's `sent_store` encodes to (OpenSpec change
/// `agents-sent-files`, decision 2): a store's 25-byte name and a 20-digit
/// number, with their names.
pub const SENT_STORE_STATE: usize = 96;

/// The most the state's `own_calls` encodes to (the same change, decision
/// 8): [`MAX_OWN_CALLS`] calls, each with its id and its server's name, and
/// what a replayed one sent, whose texts hold no control character once
/// they are safe to show, so they at most double. A caption's line breaks do
/// too.
pub const OWN_CALLS_STATE: usize = MAX_OWN_CALLS
    * (2 * (MAX_OWN_CALL_ID + MAX_SERVER_NAME + MAX_SENT_CAPTION)
        + MAX_SENT_FILES * (2 * (MAX_SENT_NAME + MAX_PATH) + 32)
        + 128)
    + 32;

// I1: one event fits either frame with its envelope, and the largest of
// each row is within `MAX_EVENT`.
const _: () = assert!(MAX_EVENT + AGENT_PAGE_ENVELOPE <= MAX_FRAME_PAYLOAD_SIZE);
const _: () = assert!(AGENT_PAGE_ENVELOPE >= TRANSCRIPT_ENVELOPE);
const _: () = assert!(2 * TEXT_CHUNK + 128 + EVENT_FIELDS <= MAX_EVENT);
const _: () = assert!(TOOL_HEADER_EVENT <= MAX_EVENT);
const _: () = assert!(TOOL_ITEMS_EVENT <= MAX_EVENT);
const _: () = assert!(PERMISSION_EVENT <= MAX_EVENT);
const _: () = assert!(QUESTION_EVENT <= MAX_EVENT);
const _: () = assert!(REPLIED_EVENT <= MAX_EVENT);
const _: () = assert!(AGENT_TURN_EVENT <= MAX_EVENT);
// A form's fields at all their bounds pass `FORM_LIMIT`, so the entry is
// measured whole, not summed; a question is far below the largest entry
// (I2).
const _: () = assert!(FORM_LIMIT <= LARGEST_ENTRY);
const _: () = assert!(MAX_FORM_PATTERN <= MAX_FORM_DESCRIPTION);
const _: () = assert!(QUEUE_EVENT <= MAX_EVENT);
const _: () = assert!(PROMPT_ADDED_EVENT <= MAX_EVENT);
const _: () = assert!(POINTED_EVENT <= MAX_EVENT);
// A user entry's attachments and point are within what the largest entry
// allows an entry beside its text, so it stays the largest (I2).
const _: () = assert!(ATTACHMENTS_LEN + POINT_LEN <= CITATIONS_LEN || ATTACHMENTS_LEN + POINT_LEN <= COMPACTION_FIELDS);
const _: () = assert!(CONVERSATION_EVENT <= MAX_EVENT);
const _: () = assert!(MAX_FILES_ENTRY <= DETAILS_LIMIT);
const _: () = assert!(PLAN_EVENT <= MAX_EVENT);
const _: () = assert!(PLAN_APPENDED_EVENT <= MAX_EVENT);
const _: () = assert!(CITED_EVENT <= MAX_EVENT);
const _: () = assert!(FAILURE_EVENT <= MAX_EVENT);
const _: () = assert!(COMPACTION_EVENT <= MAX_EVENT);
const _: () = assert!(SUGGESTED_EVENT <= MAX_EVENT);
// Sent files are one event, and far under the largest entry (I2).
const _: () = assert!(SENT_EVENT <= MAX_EVENT && SENT_EVENT <= LARGEST_ENTRY);
// What the tool protocol lets through is what an entry holds: the two
// crates can't name each other.
const _: () = assert!(
    MAX_SEND_FILES == MAX_SENT_FILES && MAX_SEND_PATH == MAX_PATH && MAX_SEND_CAPTION == MAX_SENT_CAPTION
);
const _: () = assert!(CHILD_EVENT <= MAX_EVENT);
// A message to a subagent is no larger than a text entry, and no log's cut
// ever reaches one.
const _: () = assert!(SUBAGENT_MESSAGE_EVENT <= MAX_EVENT && SUBAGENT_MESSAGE_EVENT <= ENTRY_LIMIT);
const _: () = assert!(SUBAGENT_MESSAGE_EVENT + ENTRY_FRAMING <= LEAST_CUT);
const _: () = assert!(TASK_EVENT <= MAX_EVENT);
const _: () = assert!(TASK_REMOVED_EVENT <= MAX_EVENT);
const _: () = assert!(GOAL_EVENT <= MAX_EVENT);
const _: () = assert!(REMOTE_CONTROL_EVENT <= MAX_EVENT);
// A plan at its bounds is one event, so `PLANS_LIMIT` holds several.
const _: () = assert!(4 * PLAN_EVENT <= PLANS_LIMIT);
// A prompt at every bound is one line under 13 MiB (`agents-prompt-images`,
// decision 4).
const _: () = assert!(LARGEST_PROMPT_LINE < 13 * 1024 * 1024);
const _: () = assert!(6 * FIELD_LIMIT + EVENT_FIELDS <= MAX_EVENT);
const _: () = assert!(2 * FIELD_LIMIT + MAX_LOGIN_METHODS_LEN + EVENT_FIELDS <= MAX_EVENT);
// I2: every trim makes progress and ends within its mark, and a whole
// checkpoint fits what a holder stores.
const _: () = assert!(LARGEST_ENTRY <= LOG_TRIM_TO);
const _: () = assert!(TOOL_HEADER_EVENT + 2 * 256 * 1024 + MAX_ITEMS * 192 <= LOG_TRIM_TO);
const _: () = assert!(LOG_TRIM_TO < LOG_LIMIT);
// A subagent log's trim reaches its mark past its largest text entry, and
// its log is far smaller than the main one's; an entry of another kind that
// passes the mark can be cut to it, whole or short.
const _: () = assert!(CHILD_LARGEST_TEXT <= CHILD_LOG_TRIM_TO);
const _: () = assert!(CHILD_LOG_TRIM_TO < CHILD_LOG_LIMIT);
const _: () = assert!(CHILD_ENTRY_LIMIT <= ENTRY_LIMIT);
const _: () = assert!(2 * SHORT_ENTRY_LIMIT + ENTRY_FRAMING + 64 <= SHORT_LOG_TRIM_TO);
const _: () = assert!(SHORT_LOG_TRIM_TO < SHORT_LOG_LIMIT);
const _: () = assert!(SHORT_LOG_TRIM_TO >= LEAST_CUT);
const _: () = assert!(SHORT_LOG_LIMIT <= CHILD_LOG_LIMIT);
const _: () = assert!(MAX_FULL_LOGS <= MAX_CHILDREN);
const _: () = assert!(CUT_EVENT <= MAX_EVENT);
const _: () = assert!(ASKED_CALL >= LEAST_CUT);
const _: () = assert!(LARGEST_CHECKPOINT <= MAX_CHECKPOINT_LEN);
// The rest of the state at its parts' bounds is design decision 9's sum of
// `agents-bounds-no-silent-loss`: a change to a part changes the figure
// and the design with it.
// With a member's slot and stream (`agents-shared-process`), and the
// conversation's quota at `MAX_QUOTA` (`agents-quota-status`, decision 7),
// and its login and total with the session's billing setting
// (`agents-billing-plan`), and the message given to a turn
// (`agents-prompt-ghost-text-send-now`: the `steer` purpose), and the
// slot's attachments' places (`agents-prompt-paste-attachment`: 208 more),
// and the open message's mark (`agents-messaged-line-from-call`: 31 more),
// and whether starts carry Brindle's instructions
// (`agents-brindle-instructions`: 26 more), and Remote Control's state with
// a change of it that is out (`agents-remote-control`: 12,544 more), and the
// permission rules' state (`agents-permission-rules`: 192 more).
const _: () = assert!(STATE_PARTS == 3_262_477);
// A shared process's connection checkpoint (`agents-shared-process`,
// decision 14) is far under what a holder stores.
const _: () = assert!(CONNECTION_CHECKPOINT as u64 <= MAX_CHECKPOINT_LEN / 3);
const _: () = assert!(LISTS_STATE == 1_048_608);

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use brindle_remote_protocol::client::pack_transcript;
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{
        AgentState, Attachment, CALL_LIMIT, ContextUsage, Continuation, Conversation, Entry,
        EntryId, Event, Exit, HoldReason, ItemStatus, Location, LoginKind, LoginMethod, NoticeLevel,
        Output, PAGE_BYTES, Cost, Plan, PlanBody, PlanItem, Priority, SessionDetails,
        PermissionKind, PermissionOption, PermissionOutcome, Slot, StopReason, ToolItem, ToolKind,
        ToolStatus, Transcript, TurnState, CompactionFacts, CompactionStatus, CompactionTrigger,
        Failure, FailureAction, FailureCategory, Severity, ToolHint,
        Choice, Field, FieldKind, Form, FormValue, QuestionOutcome,
    };
    use brindle_remote_protocol::client::Reply;

    use super::super::checkpoint;
    use super::super::lines::{Lines, Partial};
    use super::super::remote_control::{Change, Heard};
    use super::super::plain;
    use super::super::envelope::Id;
    use super::super::reduce::{
        AgentSession, Command, CommandEvent, HeardCall, HeardCalls, Input, Instructions, LastCalls, Lost, Missing, OpenOutput, OwnCall, OwnCalls, OwnStage, Resent,
        SentStore, Starts, Terminal, Told, ToolStart, Tools, greeted, step,
    };
    use brindle_transcript::{SentPath, Thread, ThreadId};
    use super::*;
    use brindle_remote_protocol::tools::{FileAnswer, ToolToken};
    use brindle_term_core::shell_integration::PathStyle;
    use brindle_transcript::LimitHit;
    use std::collections::BTreeMap;

    /// `len` bytes of `"`, which escapes to twice its bytes.
    fn quotes(len: usize) -> String {
        "\"".repeat(len)
    }

    /// A point at its bound, of the longest uses name
    /// (`agents-air-session-management`, decision 13).
    fn largest_point() -> brindle_transcript::Point {
        brindle_transcript::Point {
            cursor: quotes(MAX_CURSOR_ID),
            uses: brindle_transcript::PointUse::ForkAndRewind,
        }
    }

    /// A citation with every field at its bound, each escaping to twice
    /// its bytes (OpenSpec change `agents-ui-reference-gaps`).
    fn largest_citation() -> brindle_transcript::Citation {
        brindle_transcript::Citation {
            at: u64::MAX,
            uri: quotes(MAX_CITATION_URI),
            name: quotes(MAX_CITATION_TEXT),
            title: Some(quotes(MAX_CITATION_TEXT)),
            description: Some(quotes(MAX_CITATION_TEXT)),
        }
    }

    /// An agent message of `ENTRY_LIMIT` escaping to twice its bytes, with
    /// `MAX_CITATIONS` citations at their bounds, measures within
    /// `LARGEST_ENTRY`, so I2's trim still reaches `LOG_TRIM_TO`.
    #[test]
    fn a_cited_message_at_its_bounds_is_within_the_largest_entry() {
        let mut log = Transcript::new();
        let id = log.next_id();
        log.apply(&Event::Added { id, entry: Entry::agent(String::new()) }).expect("an entry");
        for _ in 0..ENTRY_LIMIT / TEXT_CHUNK {
            log.apply(&Event::Appended { id, text: quotes(TEXT_CHUNK) }).expect("a piece");
        }
        for _ in 0..MAX_CITATIONS {
            let citation = brindle_transcript::Citation { at: ENTRY_LIMIT as u64, ..largest_citation() };
            log.apply(&Event::Cited { id, citation }).expect("a citation");
        }
        assert!(log.encoded_len() <= LARGEST_ENTRY, "{} measured", log.encoded_len());
        for event in log.replay() {
            assert_fits("a cited message's replay", &event);
        }
    }

    /// A subagent's text entry at [`CHILD_ENTRY_LIMIT`], escaping to twice
    /// its bytes, measures within `CHILD_LARGEST_TEXT`, so a subagent log's
    /// trim reaches `CHILD_LOG_TRIM_TO` past it (`agents-air-background-work`,
    /// decision 4); a relayed prompt at the bound does too.
    #[test]
    fn a_subagent_text_entry_at_its_bound_is_within_the_largest_child_text() {
        for entry in [Entry::agent(String::new()), Entry::Relayed { text: String::new() }] {
            let mut log = Transcript::new();
            let id = log.next_id();
            log.apply(&Event::Added { id, entry }).expect("an entry");
            for _ in 0..CHILD_ENTRY_LIMIT / TEXT_CHUNK {
                log.apply(&Event::Appended { id, text: quotes(TEXT_CHUNK) }).expect("a piece");
            }
            assert!(log.encoded_len() <= CHILD_LARGEST_TEXT, "{} measured", log.encoded_len());
            assert!(log.encoded_len() <= CHILD_LOG_TRIM_TO);
            for event in log.replay() {
                assert_fits("a subagent text entry's replay", &event);
            }
        }
    }

    /// The largest subagent record, task and goal (decisions 4, 7, 12):
    /// every string at its bound and escaping to twice its bytes, every
    /// number at its largest, encode within their rows as events and as
    /// the records a checkpoint holds.
    #[test]
    fn the_largest_child_task_and_goal_fit_their_rows() {
        use brindle_transcript::{
            BackgroundTask, Child, ChildEnd, ChildState, Goal, GoalAction, GoalStatus,
            TaskKind, TaskState, ThreadId,
        };
        macro_rules! encoded {
            ($value:expr) => {
                brindle_remote_protocol::serde_json::to_vec($value).map_or(usize::MAX, |bytes| bytes.len())
            };
        }
        let child = Child {
            thread: ThreadId(u32::MAX),
            parent: Some(ThreadId(u32::MAX)),
            name: quotes(MAX_CHILD_NAME),
            task: quotes(MAX_CHILD_TASK),
            call: Some(EntryId(u64::MAX)),
            state: ChildState::Ended { end: ChildEnd::Other { name: quotes(MAX_OTHER_NAME) } },
        };
        assert!(encoded!(&child) <= CHILD_RECORD, "{}", encoded!(&child));
        let event = Event::Child { child };
        assert_fits("child", &event);
        assert!(event.encoded_len() <= CHILD_EVENT, "{}", event.encoded_len());

        // Where it was started and messaged (`agents-subagent-spawn-line`).
        let start = Entry::Subagent { thread: ThreadId(u32::MAX) };
        let event = Event::Added { id: EntryId(u64::MAX), entry: start };
        assert!(event.encoded_len() <= EVENT_FIELDS, "{}", event.encoded_len());
        let messaged = Entry::SubagentMessage {
            thread: ThreadId(u32::MAX),
            task: Some(quotes(MAX_CHILD_TASK)),
        };
        assert_eq!(messaged.cut_to(LEAST_CUT), messaged, "never cut");
        let event = Event::Added { id: EntryId(u64::MAX), entry: messaged };
        assert_fits("subagent message", &event);
        assert!(event.encoded_len() <= SUBAGENT_MESSAGE_EVENT, "{}", event.encoded_len());
        let hint = brindle_transcript::ToolHint::Message { thread: ThreadId(u32::MAX), text: quotes(MAX_CHILD_TASK) };
        assert!(encoded!(&hint) <= HINT_LEN, "{}", encoded!(&hint));

        let task = BackgroundTask {
            id: quotes(MAX_TASK_ID),
            thread: Some(ThreadId(u32::MAX)),
            name: quotes(MAX_TASK_NAME),
            kind: TaskKind::Other { name: quotes(MAX_OTHER_NAME) },
            description: Some(quotes(MAX_TASK_TEXT)),
            summary: Some(quotes(MAX_TASK_TEXT)),
            output: Some(quotes(MAX_PATH)),
            call: Some(EntryId(u64::MAX)),
            state: TaskState::Completed,
            stoppable: true,
        };
        assert!(encoded!(&task) <= TASK_RECORD, "{}", encoded!(&task));
        let event = Event::Task { task };
        assert_fits("task", &event);
        assert!(event.encoded_len() <= TASK_EVENT, "{}", event.encoded_len());
        let removed = Event::TaskRemoved { id: quotes(MAX_TASK_ID) };
        assert_fits("task removed", &removed);
        assert!(removed.encoded_len() <= TASK_REMOVED_EVENT, "{}", removed.encoded_len());

        let goal = Goal {
            objective: quotes(MAX_GOAL_OBJECTIVE),
            status: GoalStatus::Complete,
            tokens: Some(u64::MAX),
            budget: Some(u64::MAX),
            seconds: Some(u64::MAX),
            actions: GoalAction::ALL.to_vec(),
        };
        // The reducer keeps the last snapshot's `updatedAt` beside it.
        assert!(encoded!(&goal) + 32 <= GOAL_RECORD, "{}", encoded!(&goal));
        let event = Event::Goal { goal: Some(goal) };
        assert_fits("goal", &event);
        assert!(event.encoded_len() <= GOAL_EVENT, "{}", event.encoded_len());

        // The largest link (`agents-remote-control`).
        let link = format!("https://claude.ai/{}", "a".repeat(MAX_REMOTE_LINK - 18));
        let link = brindle_transcript::RemoteLink::parse(&link);
        assert!(link.is_some());
        let event = Event::RemoteControl { state: Some(brindle_transcript::RemoteControl::On { link }) };
        assert_fits("remote control", &event);
        assert!(event.encoded_len() <= REMOTE_CONTROL_EVENT, "{}", event.encoded_len());

        // The rules' largest state, and the largest answer of one
        // (`agents-permission-rules`).
        let event = Event::Rules { state: Some(largest_rules_state()) };
        assert_fits("rules", &event);
        assert!(event.encoded_len() <= RULES_EVENT, "{}", event.encoded_len());
        let answered = Event::Answered { id: EntryId(u64::MAX), outcome: largest_ruled() };
        assert_fits("ruled", &answered);
        assert!(answered.encoded_len() <= 2 * MAX_PERMISSION_ID + RULED + EVENT_FIELDS, "{}", answered.encoded_len());
        assert!(brindle_remote_protocol::serde_json::to_vec(&largest_by_hand()).expect("a value").len() <= BY_HAND);
    }

    fn largest_rules_state() -> brindle_transcript::RulesState {
        use brindle_transcript::{RuleList, RulesState};
        RulesState { allow: u32::MAX, ask: u32::MAX, deny: u32::MAX, paused: true, broken: vec![RuleList::Global, RuleList::Profile] }
    }

    /// The answer of as many rules as there can be, with each part at its
    /// bound: a name of 80 characters that take the most bytes.
    fn largest_ruled() -> PermissionOutcome {
        use brindle_transcript::{AllowedParts, RuleDecision, RuleList, RuleRef, RuledBy};
        let name = Some("\u{10ffff}".repeat(brindle_rules::NAME));
        let rule = |before| RuleRef { list: RuleList::Profile, number: u32::MAX - before, name: name.clone(), decision: RuleDecision::Allow };
        let rules = AllowedParts::new((0..MAX_RULED as u32).map(rule).collect()).expect("rules that allow");
        PermissionOutcome::Ruled { option: quotes(MAX_PERMISSION_ID), by: RuledBy::Parts(rules) }
    }

    /// The name of a field as `brindle-rules` makes it, with the characters
    /// that take the most to write out.
    fn largest_by_hand() -> brindle_transcript::ByHand {
        brindle_transcript::ByHand::UnknownField { name: "\\u{10ffff}".repeat(40) }
    }

    /// What a request asked, at every bound (`agents-permission-command`).
    fn largest_asked() -> brindle_transcript::Asked {
        use brindle_transcript::{Asked, AskedCommand, AskedDir, AskedRun};
        Asked {
            run: Some(AskedRun::Command(AskedCommand {
                text: quotes(FIELD_LIMIT),
                cwd: Some(AskedDir { path: quotes(MAX_PATH), session: true }),
                cut: true,
            })),
            input: Some(quotes(RAW_LIMIT)),
            by_hand: Some(largest_by_hand()),
        }
    }

    /// `agents-breadcrumb-menus`, decisions 4 and 5: a request at every
    /// bound with a call cut to [`ASKED_CALL`] is one event, and an entry
    /// cut to a full log's mark is one, whatever it was.
    #[test]
    fn the_largest_ask_and_cut_fit_an_event() {
        use brindle_transcript::{Ask, ThreadId};
        let request = Entry::Permission {
            call: Some(quotes(FIELD_LIMIT)),
            title: quotes(FIELD_LIMIT),
            description: Some(quotes(FIELD_LIMIT)),
            asks: Some(largest_asked()),
            options: (0..MAX_PERMISSION_OPTIONS)
                .map(|_| PermissionOption {
                    id: quotes(MAX_PERMISSION_ID),
                    name: quotes(MAX_PERMISSION_NAME),
                    kind: PermissionKind::RejectAlways,
                    cut: false,
                })
                .collect(),
            outcome: None,
        };
        let call = Entry::Tool {
            call: quotes(FIELD_LIMIT),
            title: quotes(FIELD_LIMIT),
            kind: ToolKind::Execute,
            status: ToolStatus::InProgress,
            content: vec![ToolItem::Output(Output { text: quotes(ITEM_LIMIT).into(), ..Output::default() }); 4],
            more: u32::MAX,
            locations: vec![Location { path: quotes(MAX_PATH), line: Some(u32::MAX) }; MAX_LOCATIONS],
            input: Some(quotes(RAW_LIMIT)),
            result: Some(quotes(RAW_LIMIT)),
            hint: Some(largest_hint()),
            backgrounded: true,
        };
        let ask = Ask {
            thread: ThreadId(u32::MAX),
            entry: EntryId(u64::MAX),
            request: request.clone(),
            call: Some(call.cut_to(ASKED_CALL)),
        };
        assert_fits("asked", &Event::Asked(Box::new(ask)));
        assert_fits("settled", &Event::AskSettled { thread: ThreadId(u32::MAX), entry: EntryId(u64::MAX) });
        for entry in [request, call] {
            let cut = Event::Cut { id: EntryId(u64::MAX), entry: entry.cut_to(CHILD_LOG_TRIM_TO) };
            assert_fits("cut", &cut);
            assert!(cut.encoded_len() <= CUT_EVENT, "{}", cut.encoded_len());
        }
    }

    /// `agents-air-background-work` task 3.6: `session` given the most
    /// subagents, tasks, goal and plan files a checkpoint holds
    /// ([`CHILDREN_CHECKPOINT`]): [`MAX_CHILDREN`] records and child
    /// sessions at the longest ids, [`MAX_FULL_LOGS`] logs of
    /// [`CHILD_LOG_LIMIT`] and the rest of [`SHORT_LOG_LIMIT`]
    /// (`agents-breadcrumb-menus`, decision 6) in empty user entries at
    /// 20-digit ids, each with its run, an open output with a full held line
    /// and plans at [`CHILD_PLANS_LIMIT`], [`MAX_TASKS`] tasks at their
    /// bounds and all ended, the largest goal and [`MAX_PLAN_FILES`] plan
    /// files.
    fn largest_background(session: &mut AgentSession) {
        use brindle_transcript::{
            BackgroundTask, Child, ChildEnd, ChildState, Goal, GoalAction, GoalStatus, TaskKind,
            TaskState, ThreadId,
        };
        use crate::acp::reduce::{Announced, LogSize, MessageMark, Run, RunKind, ThreadLog, ToolBook};
        let thread = |n: usize| ThreadId(u32::MAX - 1 - n as u32);
        for n in 0..MAX_CHILDREN {
            let child = Child {
                thread: thread(n),
                parent: Some(ThreadId(u32::MAX)),
                name: quotes(MAX_CHILD_NAME),
                task: quotes(MAX_CHILD_TASK),
                call: Some(EntryId(u64::MAX)),
                state: ChildState::Ended { end: ChildEnd::Other { name: quotes(MAX_OTHER_NAME) } },
            };
            session.transcript.apply(&Event::Child { child }).expect("a child");
            let size = if n < MAX_FULL_LOGS { LogSize::Full } else { LogSize::Short };
            let log = {
                let mut transcript = brindle_transcript::Transcript::new();
                transcript
                    .apply(&Event::Trimmed { through: EntryId(10_000_000_000_000_000_000), dropped: 1 })
                    .expect("a trim on an empty log");
                let mut plans = 0;
                let mut k = 0;
                loop {
                    let plan = Plan {
                        id: format!("{k:\"<width$}", width = 64),
                        body: PlanBody::Markdown { text: quotes(1024), path: None, cut: false },
                    };
                    let len = Event::Plan { plan: plan.clone() }.encoded_len();
                    if plans + len > CHILD_PLANS_LIMIT {
                        break;
                    }
                    plans += len;
                    transcript.apply(&Event::Plan { plan }).expect("a plan");
                    k += 1;
                }
                while transcript.encoded_len() + 100 <= size.limit() {
                    let id = transcript.next_id();
                    transcript.apply(&Event::Added { id, entry: Entry::user("") }).expect("an entry");
                }
                let mut book = ToolBook::default();
                book.outputs.insert(
                    format!("{n:0>width$}", width = MAX_TERMINAL_ID),
                    OpenOutput {
                        entry: EntryId(u64::MAX),
                        item: u32::MAX,
                        filter: plain::State { line: quotes(ITEM_LIMIT), ..plain::State::default() },
                    },
                );
                ThreadLog {
                    size,
                    transcript,
                    run: Some(Run { kind: RunKind::Relayed, entry: EntryId(u64::MAX), message: Some(MessageMark(u64::MAX)) }),
                    book,
                }
            };
            let id = format!("{n}{}", "\"".repeat(MAX_SESSION_ID - 2));
            session.children.sessions.insert(id, Announced { thread: thread(n), log, ended: Some(u64::MAX - 1 - n as u64) });
        }
        session.children.next = ThreadId(u32::MAX);
        session.children.ends = u64::MAX;
        for n in 0..MAX_TASKS {
            let task = BackgroundTask {
                id: format!("{n}{}", "\"".repeat(MAX_TASK_ID - 2)),
                thread: Some(ThreadId(u32::MAX)),
                name: quotes(MAX_TASK_NAME),
                kind: TaskKind::Other { name: quotes(MAX_OTHER_NAME) },
                description: Some(quotes(MAX_TASK_TEXT)),
                summary: Some(quotes(MAX_TASK_TEXT)),
                output: Some(quotes(MAX_PATH)),
                call: Some(EntryId(u64::MAX)),
                state: TaskState::Completed,
                stoppable: true,
            };
            session.task_ends.push(task.id.clone());
            session.transcript.apply(&Event::Task { task }).expect("a task");
        }
        let goal = Goal {
            objective: quotes(MAX_GOAL_OBJECTIVE),
            status: GoalStatus::Complete,
            tokens: Some(u64::MAX),
            budget: Some(u64::MAX),
            seconds: Some(u64::MAX),
            actions: GoalAction::ALL.to_vec(),
        };
        session.transcript.apply(&Event::Goal { goal: Some(goal) }).expect("a goal");
        session.goal_updated = Some(u64::MAX);
        // A change of Remote Control that is out, with all it can hold.
        let link = brindle_transcript::RemoteLink::parse(&format!("https://claude.ai/{}", "a".repeat(MAX_REMOTE_LINK - 18)));
        let mut change = Change::new(false, Some(Heard::On { link }));
        change.hear(&quotes(MAX_SAID + 1));
        change.stopped = true;
        let state = brindle_transcript::RemoteControl::Changing { on: false };
        session.transcript.apply(&Event::RemoteControl { state: Some(state) }).expect("a state");
        session.rpc.change_remote_control("s", "/remote-control off", change, u64::MAX).expect("room");
        session.transcript.apply(&Event::Rules { state: Some(largest_rules_state()) }).expect("a state");
        for n in 0..MAX_PLAN_FILES {
            session.plan_files.push_back((format!("{n}{}", "\"".repeat(MAX_PLAN_ID - 2)), quotes(MAX_PATH)));
        }
    }

    /// `agents-bounds-no-silent-loss` task 3.6: `session` given both lists
    /// at their budget ([`LISTS_STATE`]: descriptions of quotes filling
    /// [`LIST_LIMIT`]) and every part of [`STATE_PARTS`] at its bound at
    /// once: a `LoginRequired` agent state with the session's methods and a
    /// full message, the largest suggestion, a clear's restart in
    /// `logging_in` with a full greeting, message, notice, and kept values,
    /// and full `kept`, `restoring`, `starting`, `option_keys`, and `modes`.
    fn largest_parts(session: &mut AgentSession) {
        use brindle_remote_protocol::client::{KeptOption, OptionValue, StartingOption, StartingValue};
        use brindle_transcript::{
            MAX_CHOICES, MAX_COMMANDS, OptionCategory, OptionChoice, OptionControl, SessionOption, SlashCommand,
            command_pages, option_pages, pages_len,
        };
        use crate::acp::forms::OptionKey;
        use crate::acp::reduce::{AfterLogin, Clearing, Greeting, Login, Phase, Start, Via};
        // A list of `count` entries of `per` descriptions of `len` quotes
        // each, in its pages, filled to the budget from its pages'
        // encoding with empty ones.
        fn filled<T>(
            make: impl Fn(usize) -> T,
            count: usize,
            per: usize,
            pages: impl Fn(&[T]) -> Vec<Event>,
        ) -> Vec<Event> {
            let list = |len: usize| pages(&(0..count).map(|_| make(len)).collect::<Vec<T>>());
            let mut len = (LIST_LIMIT - pages_len(&list(0))) / (2 * count * per);
            while pages_len(&list(len)) > LIST_LIMIT || list(len).len() > MAX_LIST_PAGES {
                len -= 1;
            }
            let full = list(len);
            let encoded = pages_len(&full);
            assert!(full.len() > 1 && encoded + 2 * 2 * count * per > LIST_LIMIT, "{encoded}");
            full
        }
        let commands = filled(
            |len| SlashCommand {
                name: "c".repeat(64),
                description: quotes(len),
                hint: None,
                skill: None,
                sets: None,
                prefix: false,
            },
            MAX_COMMANDS,
            1,
            command_pages,
        );
        let choices = MAX_CHOICES / 8;
        let options = filled(
            |len| SessionOption {
                id: "o".repeat(64),
                name: "O".repeat(64),
                description: None,
                category: OptionCategory::Model,
                kind: OptionControl::Select {
                    current: "v".into(),
                    choices: (0..choices)
                        .map(|_| OptionChoice {
                            value: "v".into(),
                            name: "V".into(),
                            description: Some(quotes(len)),
                            group: None,
                            efforts: None,
                            mode: None,
                        })
                        .collect(),
                },
                default: None,
                recommended: None,
            },
            MAX_OPTIONS,
            choices,
            option_pages,
        );
        for page in commands.iter().chain(&options) {
            session.transcript.apply(page).expect("a list's page");
        }
        let login = AgentState::LoginRequired { message: quotes(FIELD_LIMIT), methods: session.methods.clone() };
        session.transcript.apply(&Event::Agent { state: login }).expect("a login");
        session.transcript.apply(&Event::Suggested { text: Some(quotes(MAX_SUGGESTION)) }).expect("a suggestion");
        let id = |n: usize| format!("{n}{}", "\"".repeat(MAX_OPTION_ID - 2));
        let kept: Vec<KeptOption> = (0..MAX_OPTIONS)
            .map(|n| KeptOption {
                id: id(n),
                name: quotes(MAX_OPTION_NAME),
                value: OptionValue::Choice { value: quotes(MAX_OPTION_ID) },
                shown: quotes(MAX_OPTION_NAME),
            })
            .collect();
        let greeting = Greeting {
            name: Some(quotes(TEXT_CHUNK)),
            version: Some(quotes(TEXT_CHUNK)),
            continuation: Continuation::ResumeAndLoad,
            retitle: true,
            steering: true,
        };
        let clearing = Clearing {
            old: quotes(MAX_SESSION_ID),
            values: kept.clone(),
            via: Via::Restart,
            notice: Some(quotes(TEXT_CHUNK)),
        };
        session.phase = Phase::LoggingIn {
            login: Login { greeting, message: quotes(TEXT_CHUNK), then: AfterLogin::Start(Start::Clear(clearing)) },
            method: quotes(MAX_LOGIN_ID),
        };
        session.kept.clone_from(&kept);
        session.restoring = kept;
        session.starting = (0..MAX_STARTING_OPTIONS)
            .map(|n| StartingOption {
                option: format!("{n}{}", "\"".repeat(MAX_STARTING_TEXT - 2)),
                value: StartingValue::Text { text: quotes(MAX_STARTING_TEXT) },
            })
            .collect();
        session.keys = (0..MAX_OPTIONS).map(|n| (id(n), OptionKey::Config { id: id(n) })).collect();
        session.modes = (0..MAX_OPTIONS).map(|n| (id(n), quotes(MAX_OPTION_ID))).collect();
        session.tools = largest_tools();
        session.own_calls = largest_own_calls();
        session.heard_calls = largest_heard_calls();
        session.sent_store = Some(largest_sent_store());
        session.instructions = Instructions::LeftOut;
    }

    fn largest_sent_store() -> SentStore {
        let name = brindle_transcript::StoreName::new("99991231-ffffffffffffffff").expect("a store's name");
        SentStore { name, next: u64::MAX }
    }

    /// `agents-sent-files`, decision 2: where sent files are kept is within
    /// its part of the sum.
    #[test]
    fn the_largest_sent_store_fits_its_part() {
        let mut session = AgentSession::ready_for_test();
        let encoded = |session: &AgentSession| checkpoint::encode(session).expect("it fits").bytes;
        let without = encoded(&session).len();
        session.sent_store = Some(largest_sent_store());
        let with = encoded(&session);
        assert_eq!(checkpoint::decode(&with, Instant::now()).expect("it reads").sent_store(), session.sent_store());
        let added = with.len() - without;
        assert!(added <= SENT_STORE_STATE && added > SENT_STORE_STATE * 3 / 4, "{added}");
    }

    /// As many of its tool's calls as are held, each a replayed one with
    /// every field at its bound.
    fn largest_own_calls() -> OwnCalls {
        let call = |n: usize| OwnCall {
            thread: Thread::Child(ThreadId(u32::MAX)),
            call: format!("{n}{}", quotes(MAX_OWN_CALL_ID - 1)),
            server: quotes(MAX_SERVER_NAME),
            stage: OwnStage::Replayed {
                sent: Some(Resent {
                    caption: brindle_transcript::sent_caption(&quotes(2 * MAX_SENT_CAPTION)),
                    files: vec![SentPath::new(&quotes(2 * MAX_PATH)); MAX_SENT_FILES],
                }),
            },
        };
        OwnCalls((0..MAX_OWN_CALLS).map(call).collect())
    }

    /// As many of the calls that run as are held, each with every field at
    /// its bound.
    fn largest_heard_calls() -> HeardCalls {
        let call = |n: usize| HeardCall {
            thread: Thread::Child(ThreadId(u32::MAX)),
            call: format!("{n:02}{}", quotes(MAX_HEARD_ID - 2)),
            mcp: Some((quotes(MAX_HEARD_MCP / 2), quotes(MAX_HEARD_MCP / 2))),
            tool: super::super::dialect::Dialect::newest().own_tool("exec_command"),
            loose: true,
            doubt: true,
            asked: true,
            named: true,
        };
        HeardCalls { calls: (0..MAX_HEARD_CALLS).map(call).collect(), lost: Lost::Unheard }
    }

    /// `agents-permission-rules`, decision 5: as the test below, for them.
    #[test]
    fn the_largest_heard_calls_fit_their_part() {
        let mut session = AgentSession::ready_for_test();
        let encoded = |session: &AgentSession| checkpoint::encode(session).expect("it fits").bytes.len();
        let without = encoded(&session);
        session.heard_calls = largest_heard_calls();
        let added = encoded(&session) - without;
        assert!(added <= HEARD_CALLS_STATE && added > HEARD_CALLS_STATE * 3 / 4, "{added} of {HEARD_CALLS_STATE}");
    }

    /// `agents-mcp-server`, decision 8: as the test below, for the calls.
    #[test]
    fn the_largest_held_calls_fit_their_part() {
        let mut session = AgentSession::ready_for_test();
        let encoded = |session: &AgentSession| checkpoint::encode(session).expect("it fits").bytes.len();
        let without = encoded(&session);
        session.own_calls = largest_own_calls();
        let added = encoded(&session) - without;
        assert!(added <= OWN_CALLS_STATE && added > OWN_CALLS_STATE * 3 / 4, "{added} of {OWN_CALLS_STATE}");
    }

    /// Two starts of Brindle's MCP server with every field at its bound.
    fn largest_tools() -> Tools {
        let start = |n: u8| ToolStart {
            token: ToolToken::new([n; 16]),
            server: quotes(MAX_SERVER_NAME),
            seen: false,
            judged: false,
            calls: LastCalls(
                (0..MAX_LAST_CALLS as u64)
                    .map(|n| Told { call: u64::MAX - n, files: vec![FileAnswer::LinkTooLarge; MAX_SEND_FILES] })
                    .collect(),
            ),
        };
        Tools::On(Starts { now: Some(start(1)), next: Some(start(2)), missing: Missing::Unsaid })
    }

    /// `agents-mcp-server`, decision 5: the largest `tools` a session keeps
    /// is within its part of the sum, which isn't loose either.
    #[test]
    fn the_largest_tools_fit_their_part() {
        let mut session = AgentSession::ready_for_test();
        let encoded = |session: &AgentSession| checkpoint::encode(session).expect("it fits").bytes;
        let without = encoded(&session).len();
        session.tools = largest_tools();
        let with = encoded(&session);
        let back = checkpoint::decode(&with, Instant::now()).expect("it reads");
        assert_eq!(back.tools(), session.tools());
        let added = with.len() - without;
        assert!(added <= TOOLS_STATE && added > TOOLS_STATE * 3 / 4, "{added} of {TOOLS_STATE}");
    }

    /// The sums design decision 4 states, pinned so a change to a bound
    /// changes the design's figures with it (the user's answer to open
    /// question 8: four logs of about 640 KiB), and the largest checkpoint
    /// within H1's 96 MiB with the headroom `agents-bounds-no-silent-loss`
    /// decision 9 states.
    #[test]
    fn the_children_fit_the_checkpoint_headroom_the_design_states() {
        assert_eq!(CHILD_STATE, 5_248);
        assert_eq!(CHILD_LOG_STATE, 149_632);
        assert_eq!(PLAN_FILES_STATE, 82_176);
        // Sixty short logs more (`agents-breadcrumb-menus`, decision 6).
        assert_eq!(CHILDREN_CHECKPOINT, 6_624_448 + 16_842_240);
        assert_eq!(MAX_CHECKPOINT_LEN, 100_663_296);
        // With a member's slot and stream (`agents-shared-process`), and
        // the conversation's quota (`agents-quota-status`, 16 KiB more), and
        // its login and total (`agents-billing-plan`, under 6 KiB more),
        // and one more request out (`agents-prompt-ghost-text-send-now`):
        // 68,160,997 with four subagent logs, and sixty short ones more
        // (`agents-breadcrumb-menus`), and Brindle's MCP server's starts
        // (`agents-mcp-server`), with its tool's calls that are held.
        // Its answers grew, and the store of sent files came, with
        // `agents-sent-files`: 1,696 more. The slot's attachments' places
        // (`agents-prompt-paste-attachment`) are 208 more, and the open
        // message's mark (`agents-messaged-line-from-call`) 31, and whether
        // starts carry instructions (`agents-brindle-instructions`) 26, and
        // Remote Control with a change of it (`agents-remote-control`)
        // 12,544, and the permission rules' state
        // (`agents-permission-rules`) 192, with what was heard of the calls
        // that run.
        assert_eq!(TOOLS_STATE, 7_040);
        assert_eq!(OWN_CALLS_STATE, 1_469_472);
        assert_eq!(SENT_STORE_STATE, 96);
        assert_eq!(HEARD_CALLS_STATE, 36_928);
        assert_eq!(LARGEST_CHECKPOINT, 85_016_238 + 7_040 + 1_469_472 + 36_928 + 96);
        assert_eq!(MAX_CHECKPOINT_LEN - LARGEST_CHECKPOINT, 14_133_522);
    }

    /// OpenSpec change `agents-prompt-paste-attachment`, task 3.3: what a
    /// place adds to a prompt's attachments, its queue event and its line,
    /// and the queue event still the largest that fits.
    #[test]
    fn an_attachments_place_is_in_the_bounds() {
        let place = |at| {
            let link = Attachment::Link { path: String::new(), name: String::new(), at };
            brindle_remote_protocol::serde_json::to_string(&link).expect("encodes").len()
        };
        assert_eq!(place(Some(u64::MAX)) - place(None), PLACE_LEN);
        assert_eq!(ATTACHMENTS_LEN, 70_352);
        assert_eq!(QUEUE_EVENT, 725_840);
        assert_eq!(LARGEST_PROMPT_LINE, 12_993_452);
        assert!(r#"{"type":"text","text":""},"#.len() <= TEXT_PART);
    }

    /// The largest tool hint: an MCP call's two fields at their bound.
    fn largest_hint() -> ToolHint {
        ToolHint::Mcp {
            server: quotes(FIELD_LIMIT),
            tool: quotes(FIELD_LIMIT),
        }
    }

    /// A failure with every field at its bound (`agents-air-extensions`).
    fn largest_failure() -> Failure {
        Failure {
            incident: quotes(FIELD_LIMIT),
            revision: u64::MAX,
            category: FailureCategory::Connection,
            severity: Severity::Warning,
            title: quotes(FIELD_LIMIT),
            details: Some(quotes(FIELD_LIMIT)),
            reason: Some(quotes(FIELD_LIMIT)),
            actions: vec![FailureAction::NewSession, FailureAction::Retry, FailureAction::Login],
        }
    }

    /// A compaction's facts at their bounds.
    fn largest_facts() -> CompactionFacts {
        CompactionFacts {
            trigger: Some(CompactionTrigger::Other { name: quotes(FIELD_LIMIT) }),
            before: Some(u64::MAX),
            after: Some(u64::MAX),
            took_ms: Some(u64::MAX),
        }
    }

    /// A compaction entry with every field at its bound and `summary`.
    fn largest_compaction(summary: String) -> Entry {
        Entry::Compaction {
            compaction: quotes(FIELD_LIMIT),
            status: CompactionStatus::Other { name: quotes(FIELD_LIMIT) },
            facts: largest_facts(),
            error: Some(quotes(FIELD_LIMIT)),
            summary,
        }
    }

    /// A compaction whose summary reached `ENTRY_LIMIT`, escaping to twice
    /// its bytes, measures within `LARGEST_ENTRY` and replays in events
    /// that fit.
    #[test]
    fn a_compaction_at_its_bounds_is_within_the_largest_entry() {
        let mut log = Transcript::new();
        let id = log.next_id();
        log.apply(&Event::Added { id, entry: largest_compaction(String::new()) }).expect("an entry");
        for _ in 0..ENTRY_LIMIT / TEXT_CHUNK {
            log.apply(&Event::Appended { id, text: quotes(TEXT_CHUNK) }).expect("a piece");
        }
        assert!(log.encoded_len() <= LARGEST_ENTRY, "{} measured", log.encoded_len());
        for event in log.replay() {
            assert_fits("a compaction's replay", &event);
            assert!(event.encoded_len() <= COMPACTION_EVENT, "{} bytes", event.encoded_len());
        }
    }

    /// `agents-form-elicitation` task 2.3, the derivation's extremes: a
    /// question entry measured at [`FORM_LIMIT`] (every field's key at
    /// [`MAX_FORM_KEY`], half the fields text answered at
    /// [`MAX_ANSWER_TEXT`], half multi-selects answered with every choice,
    /// each escaping to twice its bytes) within [`QUESTION_EVENT`] in a
    /// replay, and its `Replied` within [`REPLIED_EVENT`].
    #[test]
    fn a_question_at_its_bounds_fits_its_rows() {
        let key = |n: usize| format!("{}{n:02}", quotes(MAX_FORM_KEY - 2));
        let fields: Vec<Field> = (0..MAX_FORM_FIELDS)
            .map(|n| Field {
                key: key(n),
                title: Some(quotes(64)),
                description: None,
                required: true,
                secret: true,
                kind: if n % 2 == 0 {
                    FieldKind::Text {
                        format: None,
                        min_length: None,
                        max_length: None,
                        pattern: None,
                        default: None,
                    }
                } else {
                    FieldKind::Multi {
                        choices: (0..MAX_FORM_CHOICES)
                            .map(|c| Choice {
                                value: format!("{}{c:02}", quotes(98)),
                                title: String::new(),
                                description: None,
                                preview: None,
                            })
                            .collect(),
                        min_items: None,
                        max_items: None,
                        default: Vec::new(),
                        other: None,
                    }
                },
            })
            .collect();
        let question = |message: String, form: Form, outcome| Entry::Question {
            call: Some(quotes(FIELD_LIMIT / 64)),
            message,
            form,
            outcome,
        };
        let form = Form {
            title: Some(quotes(MAX_FORM_TITLE)),
            description: Some(quotes(MAX_FORM_DESCRIPTION)),
            fields,
        };
        let measure = |entry: &Entry| brindle_remote_protocol::serde_json::to_vec(entry).map_or(usize::MAX, |e| e.len());
        // The message pads the entry to its bound.
        let bare = measure(&question(String::new(), form.clone(), None));
        assert!(bare < FORM_LIMIT, "{bare}");
        let message = quotes((FORM_LIMIT - bare) / 2);
        let entry = question(message.clone(), form.clone(), None);
        let measured = measure(&entry);
        assert!(measured <= FORM_LIMIT && measured + 2 > FORM_LIMIT, "{measured}");
        let values: BTreeMap<String, FormValue> = form
            .fields
            .iter()
            .map(|field| {
                let value = match &field.kind {
                    FieldKind::Multi { choices, .. } => {
                        FormValue::Many(choices.iter().map(|choice| choice.value.clone()).collect())
                    }
                    FieldKind::Text { .. }
                    | FieldKind::Number { .. }
                    | FieldKind::Integer { .. }
                    | FieldKind::Boolean { .. }
                    | FieldKind::Single { .. } => FormValue::Text(quotes(MAX_ANSWER_TEXT)),
                };
                (field.key.clone(), value)
            })
            .collect();
        let outcome = QuestionOutcome::Answered { values };
        let added = Event::Added {
            id: EntryId(u64::MAX),
            entry: question(message, form, Some(outcome.clone())),
        };
        assert_fits("question", &added);
        assert!(added.encoded_len() <= QUESTION_EVENT, "{}", added.encoded_len());
        let replied = Event::Replied {
            id: EntryId(u64::MAX),
            outcome,
        };
        assert_fits("replied", &replied);
        assert!(replied.encoded_len() <= REPLIED_EVENT, "{}", replied.encoded_len());
        let turn = Event::AgentTurn {
            state: brindle_transcript::AgentTurn::Stopping,
        };
        assert!(turn.encoded_len() <= AGENT_TURN_EVENT, "{}", turn.encoded_len());
    }

    fn assert_fits(name: &str, event: &Event) {
        let len = event.encoded_len();
        assert!(len <= MAX_EVENT, "{name}: {len} bytes");
        if let Event::Conversation { .. } = event {
            assert!(len <= CONVERSATION_EVENT, "{name}: {len} bytes");
        }
    }

    /// A details map at [`DETAILS_LIMIT`], encoded, as the reducer keeps at
    /// most: one key whose value is a string of quotes, each escaped.
    fn full_details() -> brindle_remote_protocol::serde_json::Map<String, Value> {
        let mut map = brindle_remote_protocol::serde_json::Map::new();
        // `{"k":"` and `"}` around the escaped quotes.
        map.insert("k".into(), Value::from(quotes((DETAILS_LIMIT - 8) / 2)));
        let len = brindle_remote_protocol::serde_json::to_vec(&map).map_or(0, |v| v.len());
        assert!(len <= DETAILS_LIMIT && len + 2 > DETAILS_LIMIT, "{len}");
        map
    }

    /// The largest quota snapshot the decoder keeps (OpenSpec change
    /// `agents-quota-status`, decision 7): more pools and meters than it
    /// keeps, every text at [`MAX_QUOTA_TEXT`] of quotes, each escaped, and
    /// an unknown key on each; what it keeps is at most [`MAX_QUOTA`].
    fn largest_quota() -> brindle_transcript::QuotaSnapshot {
        let text = quotes(MAX_QUOTA_TEXT);
        let meter = json!({
            "meterId": text, "label": text, "usedPercent": 1e300, "used": 1e15, "limit": 1e15,
            "remaining": 1e15, "unit": "USD", "window": "P1Y2M", "resetsAt": "9999-12-31T23:59:59Z",
            "status": text, "x": text,
        });
        let pool = json!({
            "poolId": text, "label": text, "description": text, "url": text, "state": text, "x": text,
            "meters": vec![meter; MAX_QUOTA_METERS + 4],
        });
        let params = json!({"pools": vec![pool; MAX_QUOTA_POOLS + 4], "_meta": {"x": text}});
        match super::super::dialect::Dialect::newest().quota_snapshot(&params, u64::MAX) {
            super::super::forms::QuotaRead::Read(snapshot) => {
                let len = brindle_remote_protocol::serde_json::to_vec(&snapshot).map_or(usize::MAX, |v| v.len());
                assert!(len <= MAX_QUOTA && len + 4 * 1024 > MAX_QUOTA, "{len}");
                assert!(snapshot.omitted > 0);
                snapshot
            }
            super::super::forms::QuotaRead::Unreadable => panic!("the largest snapshot reads"),
        }
    }

    /// Design decision 8's derivation test: each row of decision 1's table
    /// at its largest, every field at its bound and escaping to twice its
    /// bytes, within `MAX_EVENT`; the session of I2's sum encodes; and a
    /// log's stored form is at most twice its measure for each entry
    /// kind's smallest form.
    #[test]
    fn the_frame_and_checkpoint_bounds_follow_from_the_constants() {
        let id = EntryId(u64::MAX);
        let text = quotes(TEXT_CHUNK);
        let field = quotes(FIELD_LIMIT);
        let locations: Vec<Location> = (0..MAX_LOCATIONS)
            .map(|_| Location {
                path: quotes(MAX_PATH),
                line: Some(u32::MAX),
            })
            .collect();
        let tool = Entry::Tool {
            call: field.clone(),
            title: field.clone(),
            kind: ToolKind::Other,
            status: ToolStatus::InProgress,
            content: Vec::new(),
            more: u32::MAX,
            locations: locations.clone(),
            input: Some(quotes(RAW_LIMIT)),
            result: Some(quotes(RAW_LIMIT)),
            hint: Some(largest_hint()),
            backgrounded: true,
        };
        let output = ToolItem::Output(Output {
            command: Some(field.clone()),
            cwd: Some(quotes(MAX_PATH)),
            text: quotes(ITEM_LIMIT).into(),
            omitted: u64::MAX,
            partial: true,
            exit: Some(Exit::Signal {
                name: quotes(SIGNAL_RESERVE),
            }),
        });
        assert!(output.wire_len() <= LARGEST_ITEM);
        let small: Vec<ToolItem> = (0..MAX_ITEMS)
            .map(|_| ToolItem::Text {
                text: quotes(TEXT_CHUNK / MAX_ITEMS),
                cut: true,
            })
            .collect();
        assert_eq!(brindle_transcript::item_pieces(&small).len(), 1);
        let options: Vec<PermissionOption> = (0..MAX_PERMISSION_OPTIONS)
            .map(|_| PermissionOption {
                id: quotes(MAX_PERMISSION_ID),
                name: quotes(MAX_PERMISSION_NAME),
                kind: PermissionKind::RejectAlways,
                cut: false,
            })
            .collect();
        // The most attachments, each a link at its bounds, escaping to
        // twice its bytes (OpenSpec change `agents-prompt-context`).
        let attachments: Vec<Attachment> = (0..MAX_ATTACHMENTS)
            .map(|_| Attachment::Link {
                path: quotes(MAX_PATH),
                name: quotes(MAX_ATTACHMENT_NAME),
                at: Some(u64::MAX),
            })
            .collect();
        let events = [
            // With the longest phase (`agents-air-codex`), within F.
            ("agent text", Event::Added {
                id,
                entry: Entry::agent_in(text.clone(), Some(brindle_transcript::MessagePhase::FinalAnswer)),
            }),
            ("appended", Event::Appended { id, text: text.clone() }),
            ("notice", Event::Added { id, entry: Entry::Notice { level: NoticeLevel::Warning, weight: brindle_transcript::NoticeWeight::Normal, text: field.clone() } }),
            ("tool", Event::Added { id, entry: tool }),
            ("tool changed", Event::ToolChanged {
                id,
                title: Some(field.clone()),
                kind: Some(ToolKind::Other),
                status: Some(ToolStatus::InProgress),
                locations: Some(locations),
                input: Some(Some(quotes(RAW_LIMIT))),
                result: Some(Some(quotes(RAW_LIMIT))),
                more: Some(u32::MAX),
                hint: Some(largest_hint()),
                backgrounded: true,
            }),
            ("one output", Event::ToolItems { id, from: u32::MAX, items: vec![output] }),
            ("small items", Event::ToolItems { id, from: u32::MAX, items: small }),
            ("tool output", Event::ToolOutput {
                id,
                item: u32::MAX,
                text: quotes(ITEM_LIMIT),
                exit: Some(Exit::Signal { name: quotes(SIGNAL_RESERVE) }),
            }),
            ("permission", Event::Added {
                id,
                entry: Entry::Permission {
                    call: Some(field.clone()),
                    title: field.clone(),
                    description: Some(field.clone()),
                    asks: Some(largest_asked()),
                    options,
                    outcome: Some(PermissionOutcome::Selected { option: quotes(MAX_PERMISSION_ID) }),
                },
            }),
            ("answered", Event::Answered {
                id,
                outcome: PermissionOutcome::Selected { option: quotes(MAX_PERMISSION_ID) },
            }),
            ("queue", Event::Queue {
                slot: Slot::Held {
                    text: quotes(MAX_PROMPT),
                    reason: HoldReason::Stopped { stop: StopReason::Other { name: field.clone() } },
                    attachments: attachments.clone(),
                },
            }),
            ("queue sending", Event::Queue {
                slot: Slot::Sending {
                    text: quotes(MAX_PROMPT),
                    attachments: attachments.clone(),
                    how: brindle_transcript::SendingHow::Steering,
                },
            }),
            ("turn", Event::Turn {
                state: TurnState::Failed {
                    message: field.clone(),
                    limit: Some(LimitHit {
                        pool: Some("\u{1}".repeat(MAX_QUOTA_TEXT)),
                        meter: Some("\u{1}".repeat(MAX_QUOTA_TEXT)),
                        resets_at: Some(u64::MAX),
                    }),
                },
            }),
            ("refused", Event::Agent {
                state: AgentState::Failed { message: "\u{1}".repeat(FIELD_LIMIT) },
            }),
            ("conversation", Event::Conversation {
                conversation: Conversation {
                    id: quotes(MAX_SESSION_ID),
                    cwd: quotes(96 * 1024),
                    continuation: Continuation::ResumeAndLoad,
                    title: Some("\u{10ffff}".repeat(256)),
                    usage: Some(ContextUsage { used: u64::MAX, size: u64::MAX }),
                    retitle: true,
                    fork: true,
                    details: Box::new(SessionDetails {
                        updated_at: Some(quotes(MAX_UPDATED_AT)),
                        cost: Some(Cost {
                            amount: brindle_remote_protocol::serde_json::Number::from_f64(-1.234_567_890_123_456_7e-300)
                                .expect("finite"),
                            currency: quotes(MAX_CURRENCY),
                        }),
                        info: full_details(),
                        usage: full_details(),
                        files: full_details(),
                        omitted: u64::MAX,
                        quota: Some(largest_quota()),
                        login: Some(brindle_transcript::Login {
                            kind: brindle_transcript::AccountKind::Other(quotes(USAGE_TEXT)),
                            plan: Some(quotes(USAGE_TEXT)),
                            label: Some(quotes(USAGE_TEXT)),
                        }),
                        spent: vec![
                            brindle_transcript::SpentCost {
                                billing: brindle_transcript::Billing::Subscription,
                                currency: quotes(MAX_CURRENCY),
                                nano: brindle_transcript::Nano::new(u64::MAX),
                            };
                            MAX_SPENT
                        ],
                    }),
                },
            }),
            ("trimmed", Event::Trimmed { through: id, dropped: u64::MAX }),
            ("cleared", Event::Cleared { through: id, listed: true }),
            ("window", Event::Window { from: id, earlier: u64::MAX }),
            ("rewound", Event::Rewound { from: id }),
            ("pointed", Event::Pointed { id, point: Some(largest_point()) }),
            ("prompt", Event::Added {
                id,
                entry: Entry::User {
                    text: text.clone(),
                    attachments: attachments.clone(),
                    point: Some(largest_point()),
                    steered: true,
                },
            }),
            ("relayed", Event::Added { id, entry: Entry::Relayed { text: text.clone() } }),
            ("cited", Event::Cited { id, citation: largest_citation() }),
        ];
        for (name, event) in &events {
            assert_fits(name, event);
        }
        // AIR's entries and events (`agents-air-extensions`), each within
        // its row.
        let failure = largest_failure();
        let compaction = largest_compaction(text.clone());
        let compacted = Event::Compacted {
            id,
            status: CompactionStatus::Other { name: field.clone() },
            facts: largest_facts(),
            error: Some(field.clone()),
            clear_summary: true,
        };
        // Sent files at every bound (`agents-mcp-server`, decision 9): what
        // the producer's constructors make of the longest texts given.
        let sent = |n: usize| {
            let path = brindle_transcript::SentPath::new(&format!("{}/{n}{}", quotes(MAX_PATH - 300), quotes(400)));
            let original = brindle_transcript::Original {
                path: Some(quotes(MAX_PATH)),
                bytes: u64::MAX,
                modified: Some(i64::MIN),
            };
            let copy = brindle_transcript::SentCopy::Kept {
                store: brindle_transcript::StoreName::new("20261222-00ab34cd56ef7890").expect("a store's name"),
                id: brindle_transcript::SentId(u64::MAX),
                picture: brindle_transcript::Picture::new(brindle_transcript::ImageType::Jpeg, 1, 50_000_000),
            };
            brindle_transcript::SentFile::new(path, brindle_transcript::SentState::There { original, copy })
        };
        let sent: Vec<brindle_transcript::SentFile> = (0..MAX_SENT_FILES).map(sent).collect();
        assert!(sent.iter().all(|file| file.path.len() == MAX_PATH && file.name.len() > MAX_SENT_NAME - 4));
        let sent_entry = Entry::Sent {
            caption: brindle_transcript::sent_caption(&quotes(2 * MAX_SENT_CAPTION)),
            files: brindle_transcript::SentFiles::Looked { files: sent.clone() },
        };
        for (name, event) in [
            ("sent", Event::Added { id, entry: sent_entry.clone() }),
            ("sent looked", Event::SentLooked { id, files: sent }),
            ("sent cut", Event::Cut { id, entry: sent_entry.cut_to(SHORT_LOG_TRIM_TO) }),
        ] {
            assert_fits(name, &event);
            assert!(event.encoded_len() <= SENT_EVENT, "{name}: {} bytes", event.encoded_len());
        }
        let air: [(&str, Event, usize); 5] = [
            ("failure", Event::Added { id, entry: Entry::Failure(failure.clone()) }, FAILURE_EVENT),
            ("revised", Event::Revised { id, failure }, FAILURE_EVENT),
            ("compaction", Event::Added { id, entry: compaction }, COMPACTION_EVENT),
            ("compacted", compacted, COMPACTION_EVENT),
            ("suggested", Event::Suggested { text: Some(quotes(MAX_SUGGESTION)) }, SUGGESTED_EVENT),
        ];
        for (name, event, row) in &air {
            assert_fits(name, event);
            assert!(event.encoded_len() <= *row, "{name}: {} bytes", event.encoded_len());
        }
        for (name, event) in [("tool", &events[3].1), ("tool changed", &events[4].1)] {
            assert!(event.encoded_len() <= TOOL_HEADER_EVENT, "{name}: {} bytes", event.encoded_len());
        }
        assert!(events[8].1.encoded_len() <= PERMISSION_EVENT, "permission");
        // The largest plans (`agents-plans` decision 12): a checklist at
        // every bound and a Markdown text at its own, each one event.
        let name = || quotes(MAX_PLAN_NAME);
        let checklist = Event::Plan {
            plan: Plan {
                id: quotes(MAX_PLAN_ID),
                body: PlanBody::Items {
                    items: (0..MAX_PLAN_ITEMS)
                        .map(|_| PlanItem {
                            text: quotes(PLAN_ITEM_TEXT),
                            status: ItemStatus::Other { name: name() },
                            priority: Priority::Other { name: name() },
                        })
                        .collect(),
                    omitted: u32::MAX,
                },
            },
        };
        let markdown = |id: String| Plan {
            id,
            body: PlanBody::Markdown {
                text: quotes(PLAN_TEXT),
                path: Some(quotes(MAX_PATH)),
                cut: true,
            },
        };
        let removed = Event::PlanRemoved { id: quotes(MAX_PLAN_ID) };
        for (name, event) in [
            ("checklist", &checklist),
            ("markdown", &Event::Plan { plan: markdown(quotes(MAX_PLAN_ID)) }),
            ("plan removed", &removed),
        ] {
            assert_fits(name, event);
            assert!(event.encoded_len() <= PLAN_EVENT, "{name}");
        }
        // Appended plan text (`agents-air-codex`): one piece and an id.
        let appended = Event::PlanAppended { id: quotes(MAX_PLAN_ID), text: text.clone(), cut: true };
        assert_fits("plan appended", &appended);
        assert!(appended.encoded_len() <= PLAN_APPENDED_EVENT, "plan appended");
        // A command's option (`agents-air-codex`) is measured with the
        // command when the list is kept within T; one command at every
        // bound fits a list alone.
        let plan_command = brindle_transcript::SlashCommand {
            name: quotes(256),
            description: quotes(1024),
            hint: Some(quotes(256)),
            skill: Some(brindle_transcript::SkillMark { path: quotes(MAX_PATH) }),
            sets: Some(brindle_transcript::SetsOption {
                option: "o".repeat(1024),
                value: "v".repeat(1024),
                reset: Some("r".repeat(1024)),
            }),
            // Set, so its key is counted too.
            prefix: true,
        };
        assert!(Event::commands(vec![plan_command]).encoded_len() <= TEXT_CHUNK);
        // The largest login state: methods at their encoded bound beside a
        // full message.
        let method = |n: usize| LoginMethod {
            id: format!("m{n}"),
            name: quotes(1024),
            description: Some(quotes(4 * 1024)),
            kind: LoginKind::Agent,
        };
        let mut methods = Vec::new();
        while brindle_remote_protocol::serde_json::to_vec(&methods).map_or(0, |v| v.len())
            < MAX_LOGIN_METHODS_LEN - 11 * 1024
        {
            methods.push(method(methods.len()));
        }
        let login = Event::Agent {
            state: AgentState::LoginRequired {
                message: field.clone(),
                methods: methods.clone(),
            },
        };
        assert_fits("login required", &login);

        // I2's session: a log of `LOG_LIMIT` in empty user entries with
        // 20-digit ids, 64 open outputs with full held lines, full methods
        // and partial line, and the largest slot, conversation and agent
        // state.
        let mut session = AgentSession::new(quotes(96 * 1024), "0.3.0".into(), PathStyle::Posix);
        let log = &mut session.transcript;
        log.apply(&Event::Trimmed {
            through: EntryId(10_000_000_000_000_000_000),
            dropped: 1,
        })
        .expect("a trim on an empty log");
        while log.encoded_len() + 100 <= LOG_LIMIT {
            let id = log.next_id();
            log.apply(&Event::Added { id, entry: Entry::user("") })
                .expect("an entry");
        }
        for (name, event) in &events[10..14] {
            log.apply(event).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        for n in 0..MAX_OPEN_OUTPUTS {
            session.process.book.outputs.insert(
                format!("{n:0>width$}", width = MAX_TERMINAL_ID),
                OpenOutput {
                    entry: EntryId(u64::MAX),
                    item: u32::MAX,
                    filter: plain::State {
                        line: quotes(ITEM_LIMIT),
                        ..plain::State::default()
                    },
                },
            );
        }
        session.methods = methods;
        // Plans at `PLANS_LIMIT`, half of them held and half dismissed.
        let mut plans = 0;
        let mut n = 0;
        loop {
            let plan = markdown(format!("{n:\"<width$}", width = MAX_PLAN_ID));
            let len = Event::Plan { plan: plan.clone() }.encoded_len();
            if plans + len > PLANS_LIMIT {
                break;
            }
            plans += len;
            if n % 2 == 0 {
                session.transcript.apply(&Event::Plan { plan }).expect("a plan");
            } else {
                session.dismissed.insert(plan.id.clone(), plan);
            }
            n += 1;
        }
        assert!(n > 20, "{n}");
        // The largest terminals (`agents-client-terminals` decision 10): an
        // agent environment at its bound, every terminal at the longest id,
        // and every waiting request at the longest JSON-RPC id.
        let env = BTreeMap::from([("E".to_owned(), "\"".repeat(MAX_TERMINAL_ENV / 2 - 8))]);
        assert!(session.offer_terminals(Some(&env)));
        session.terminals.next = u64::MAX;
        let long_id = |n: usize| {
            let text = format!("{n:x>width$}", width = MAX_ID_LEN - 2);
            Id::parse(&Value::from(text)).expect("an id at the bound")
        };
        for n in 0..MAX_TERMINALS {
            let waits = (0..MAX_TERMINAL_REQUESTS / MAX_TERMINALS - 1)
                .map(|k| long_id(n * 100 + k))
                .collect();
            session.terminals.live.insert(
                format!("brindle-{}", u64::MAX - n as u64),
                Terminal::restored(Some(long_id(n * 100 + 99)), waits),
            );
        }
        session.process.lines = Lines::restore(Partial::Collecting(vec![b'"'; MAX_LINE + 1]), u64::MAX);
        // The anchors and cursors maps at their bound together
        // (`agents-air-session-management`, decision 13): ids of quotes,
        // escaping to twice their bytes, each naming the largest entry id.
        let mut weight = 0;
        let mut n = 0u64;
        loop {
            let id = format!("{n}{}", "\"".repeat(MAX_CURSOR_ID - 24));
            if weight + id.len() + ANCHOR_OVERHEAD > ANCHORS_LIMIT {
                break;
            }
            weight += id.len() + ANCHOR_OVERHEAD;
            let map = if n.is_multiple_of(2) { &mut session.anchors.messages } else { &mut session.anchors.cursors };
            map.insert(id, EntryId(u64::MAX));
            n += 1;
        }
        assert!(n > 8, "{n}");
        largest_background(&mut session);
        largest_parts(&mut session);
        let bytes = checkpoint::encode(&session).expect("the largest session fits").bytes;
        assert!(bytes.len() as u64 <= LARGEST_CHECKPOINT, "{}", bytes.len());

        // A stored log is at most twice its measure, for each entry kind's
        // smallest form (decision 1, I2's second fact), at 20-digit ids.
        let smallest = [
            Entry::user(""),
            Entry::agent(String::new()),
            Entry::Thought { text: String::new() },
            Entry::Relayed { text: String::new() },
            Entry::Notice { level: NoticeLevel::Info, weight: brindle_transcript::NoticeWeight::Normal, text: String::new() },
            Entry::tool(String::new(), String::new(), ToolKind::Other, ToolStatus::Pending),
            Entry::Tool {
                call: "c".into(),
                title: String::new(),
                kind: ToolKind::Other,
                status: ToolStatus::Pending,
                content: (0..MAX_ITEMS).map(|_| ToolItem::Text { text: String::new(), cut: false }).collect(),
                more: 0,
                locations: Vec::new(),
                input: None,
                result: None,
                hint: None,
                backgrounded: false,
            },
            Entry::Permission {
                call: None,
                title: String::new(),
                description: None,
                asks: None,
                options: Vec::new(),
                outcome: Some(PermissionOutcome::Cancelled),
            },
            Entry::Sent {
                caption: None,
                files: brindle_transcript::SentFiles::Looking {
                    files: vec![brindle_transcript::SentPath { name: String::new(), path: String::new() }],
                },
            },
            Entry::Subagent { thread: brindle_transcript::ThreadId(1) },
            Entry::SubagentMessage { thread: brindle_transcript::ThreadId(1), task: None },
        ];
        for entry in smallest {
            let mut log = Transcript::new();
            log.apply(&Event::Trimmed {
                through: EntryId(10_000_000_000_000_000_000),
                dropped: 1,
            })
            .expect("a trim");
            for _ in 0..100 {
                let id = log.next_id();
                log.apply(&Event::Added { id, entry: entry.clone() }).expect("an entry");
            }
            let stored: usize = log.replay().iter().map(Event::encoded_len).sum::<usize>()
                + log
                    .entries()
                    .map(|(_, entry)| match entry {
                        Entry::Tool { call, .. } => call.len() + 24,
                        Entry::User { .. }
                        | Entry::Agent { .. }
                        | Entry::Thought { .. } | Entry::Relayed { .. }
                        | Entry::Permission { .. }
                        | Entry::Question { .. }
                        | Entry::Notice { .. }
                        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                        | Entry::Compaction { .. } => 0,
                    })
                    .sum::<usize>();
            assert!(stored <= 2 * log.encoded_len(), "{entry:?}: {stored} stored, {} measured", log.encoded_len());
        }
    }

    // --- the adversarial property (design decision 8) -------------------

    /// A seeded XorShift, and whether this move is an extreme one, whose
    /// every size is its largest.
    struct XorShift(u64, bool);

    impl XorShift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }

        /// A count below `n`: in an extreme move `n - 1`.
        fn count(&mut self, n: usize) -> usize {
            if self.1 { n - 1 } else { self.below(n) }
        }

        /// A size: in an extreme move `large`, else mostly small and
        /// sometimes up to `large`.
        fn size(&mut self, large: usize) -> usize {
            if self.1 {
                return large;
            }
            match self.below(10) {
                0 => self.below(large),
                1..=3 => self.below(large.min(64 * 1024)),
                _ => self.below(1024),
            }
        }

        /// Quote-, backslash- and control-heavy text of `len` bytes or a
        /// little more, built from a repeated piece so it costs little.
        fn text(&mut self, len: usize) -> String {
            const CHARS: [&str; 10] = ["\"", "\\", "\u{1}", "\n", "é", "a", "\t", "\r", "\u{7f}", "\u{1b}"];
            let piece: String = (0..16).map(|_| CHARS[self.below(CHARS.len())]).collect();
            piece.repeat(len / piece.len() + 1)
        }

        /// [`Self::text`] of a [`Self::size`] up to `large`.
        fn sized(&mut self, large: usize) -> String {
            let len = self.size(large);
            self.text(len)
        }

        /// [`Self::text`] of up to `most` bytes.
        fn upto(&mut self, most: usize) -> String {
            let len = self.below(most);
            self.text(len)
        }
    }

    fn line(value: Value) -> Vec<u8> {
        let mut line = value.to_string().into_bytes();
        line.push(b'\n');
        line
    }

    fn update(update: Value) -> Vec<u8> {
        line(json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": "s1", "update": update}}))
    }

    /// One adversarial line from the agent, or a prompt, per decision 8's
    /// generators.
    enum Move {
        Line(Vec<u8>),
        Prompt(String),
        Answer(Value),
        /// What a command the server runs did (`agents-client-terminals`).
        Command(String, CommandMove),
        /// The waiting prompt sent now, or the agent's answer about one
        /// given to its turn: this result, or this error's message.
        Steer(Result<Value, String>),
    }

    enum CommandMove {
        Started,
        Output(Vec<u8>),
        Exited,
    }

    /// One of the session's terminal ids, or one it never gave.
    fn ours(rng: &mut XorShift) -> String {
        format!("brindle-{}", rng.below(12))
    }

    /// A terminal request with adversarial params.
    fn terminal_request(rng: &mut XorShift, asked: &mut u64) -> Vec<u8> {
        *asked += 1;
        let id = format!("t{asked}");
        let method = ["terminal/create", "terminal/output", "terminal/wait_for_exit", "terminal/kill",
            "terminal/release"][rng.below(5)];
        let params = if method == "terminal/create" {
            let env: Vec<Value> = (0..rng.count(9))
                .map(|_| json!({"name": rng.sized(64 * 1024), "value": rng.sized(64 * 1024)}))
                .collect();
            json!({"sessionId": "s1", "command": rng.sized(64 * 1024), "args": [rng.sized(64 * 1024)],
                "env": env, "cwd": if rng.below(2) == 0 { "/w".to_owned() } else { rng.sized(1024) },
                "outputByteLimit": rng.size(2 * 1024 * 1024)})
        } else {
            json!({"sessionId": "s1", "terminalId": ours(rng)})
        };
        line(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
    }

    fn terminal(rng: &mut XorShift) -> String {
        match rng.below(10) {
            0 => "t".repeat(64 * 1024),
            1 | 2 => ours(rng),
            _ => format!("t{}", rng.below(6)),
        }
    }

    fn content(rng: &mut XorShift) -> Value {
        let items: Vec<Value> = (0..rng.count(41))
            .map(|_| match rng.below(5) {
                0 => json!({"type": "content", "content": {"type": "text", "text": rng.sized(200 * 1024)}}),
                1 => json!({"type": "diff", "path": rng.sized(64 * 1024), "oldText": null,
                    "newText": "\n".repeat(rng.count(300_001))}),
                2 => {
                    let lines = super::super::diff::MAX_DIFF_LINES / 2 + 1;
                    json!({"type": "diff", "path": "/p", "oldText": "o\n".repeat(lines), "newText": "n\"\n".repeat(lines)})
                }
                _ => json!({"type": "terminal", "terminalId": terminal(rng)}),
            })
            .collect();
        Value::Array(items)
    }

    fn raw(rng: &mut XorShift) -> Value {
        let mut value = Value::Array(vec![json!(0); rng.count(20_001)]);
        for _ in 0..rng.count(101) {
            value = Value::Array(vec![value]);
        }
        if rng.below(2) == 0 {
            json!(rng.sized(1024 * 1024))
        } else {
            value
        }
    }

    /// With `air`, one move in three is one of AIR's records, and a
    /// prompt's answer may carry a failure record
    /// (`agents-air-extensions`); without, the moves are as they were.
    fn adversarial(rng: &mut XorShift, prompt: Option<u64>, asked: &mut u64, moves: Moves) -> Move {
        rng.1 = rng.below(8) == 0;
        let call = format!("c{}", rng.below(8));
        if moves == Moves::Forms && rng.below(3) == 0 {
            return form_move(rng, &call, asked);
        }
        if moves == Moves::Air && rng.below(3) == 0 {
            return air_move(rng, &call, asked);
        }
        if moves == Moves::Lists && rng.below(3) == 0 {
            return list_move(rng);
        }
        if moves == Moves::Subagents && rng.below(6) != 0 {
            return subagent_move(rng, asked);
        }
        if moves == Moves::Steers && rng.below(2) == 0 {
            return Move::Steer(match rng.below(4) {
                0 => Ok(json!({"outcome": "injected"})),
                1 => Ok(json!({"outcome": "promptRequired", "reason": rng.sized(64 * 1024)})),
                2 => Ok(json!({"outcome": rng.sized(64 * 1024)})),
                _ => Err(rng.sized(128 * 1024)),
            });
        }
        match rng.below(14) {
            0..=2 => {
                let kind = ["agent_message_chunk", "agent_thought_chunk", "user_message_chunk"][rng.below(3)];
                if rng.below(3) == 0 {
                    // A link at any size, cited in a message past
                    // `MAX_CITATIONS` too (`agents-ui-reference-gaps`).
                    return Move::Line(update(json!({"sessionUpdate": kind, "content": {"type": "resource_link",
                        "uri": rng.sized(64 * 1024), "name": rng.sized(64 * 1024),
                        "title": rng.sized(64 * 1024), "description": rng.sized(64 * 1024)}})));
                }
                let text = rng.sized(2 * 1024 * 1024);
                Move::Line(update(json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}})))
            }
            3 | 4 => {
                let kind = ["tool_call", "tool_call_update"][rng.below(2)];
                let locations: Vec<Value> = (0..rng.count(41))
                    .map(|_| json!({"path": rng.sized(64 * 1024), "line": rng.below(100)}))
                    .collect();
                Move::Line(update(json!({"sessionUpdate": kind, "toolCallId": call,
                    "title": rng.sized(100 * 1024), "kind": "execute", "status": "in_progress",
                    "content": content(rng), "locations": locations, "rawInput": raw(rng), "rawOutput": raw(rng)})))
            }
            5 | 6 => {
                let id = terminal(rng);
                let meta = match rng.below(3) {
                    0 => json!({"terminal_info": {"terminal_id": id, "cwd": rng.sized(64 * 1024),
                        "command": rng.sized(100 * 1024)}}),
                    1 => json!({"terminal_output_delta": {"terminal_id": id, "data": rng.sized(256 * 1024)}}),
                    _ => json!({"terminal_exit": {"terminal_id": id, "exit_code": null,
                        "signal": rng.sized(64 * 1024)}}),
                };
                Move::Line(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "_meta": meta})))
            }
            7 => {
                *asked += 1;
                let options: Vec<Value> = (0..rng.count(41))
                    .map(|n| {
                        // Mostly ids Brindle can send back, so the kept
                        // options reach their bound.
                        let id = match rng.below(8) {
                            0 => String::new(),
                            1 => "i".repeat(2048),
                            2 => format!("o{n}\u{1}"),
                            3 => format!("{n:0>1024}"),
                            _ => format!("o{n}"),
                        };
                        json!({"optionId": id, "name": rng.sized(64 * 1024), "kind": "allow_once"})
                    })
                    .collect();
                Move::Line(line(json!({"jsonrpc": "2.0", "id": format!("p{asked}"), "method": "session/request_permission",
                    "params": {"sessionId": "s1", "toolCall": {"toolCallId": call, "title": rng.sized(100 * 1024),
                            // Past both bounds; no draw, which would move
                            // every later one.
                            "rawInput": {"command": quotes(FIELD_LIMIT + 100), "cwd": quotes(2 * MAX_PATH)}},
                        "options": options}})))
            }
            8 | 9 => match prompt {
                Some(id) => {
                    let stop = if rng.below(2) == 0 { "end_turn".to_owned() } else { "z".repeat(rng.size(100 * 1024)) };
                    let mut result = json!({"stopReason": stop});
                    // AIR's failure record on the answer.
                    if moves == Moves::Air && rng.below(3) == 0 {
                        result["_meta"] = air_keys(json!({"sessionFailure": failure_record(rng)}));
                    }
                    Move::Answer(json!({"jsonrpc": "2.0", "id": id, "result": result}))
                }
                None => Move::Prompt(rng.upto(MAX_PROMPT / 2)),
            },
            // The plans (`agents-plans`): an unnamed or a named checklist
            // past its bounds, a Markdown text past its own, a removal.
            10 => {
                let id = format!("p{}", rng.below(40));
                let entries: Vec<Value> = (0..rng.count(300))
                    .map(|_| json!({"content": rng.sized(4 * 1024), "status": rng.upto(200), "priority": "high"}))
                    .collect();
                let sent = match rng.below(4) {
                    0 => json!({"sessionUpdate": "plan", "entries": entries}),
                    1 => json!({"sessionUpdate": "plan_update",
                        "plan": {"type": "items", "planId": id, "entries": entries}}),
                    2 => json!({"sessionUpdate": "plan_update", "plan": {"type": "markdown", "planId": id,
                        "content": rng.sized(256 * 1024), "path": rng.sized(16 * 1024)}}),
                    _ => json!({"sessionUpdate": "plan_removed", "planId": id}),
                };
                Move::Line(update(sent))
            }
            12 => Move::Line(terminal_request(rng, asked)),
            13 => {
                let terminal = ours(rng);
                let what = match rng.below(4) {
                    0 => CommandMove::Started,
                    1 => CommandMove::Exited,
                    _ => CommandMove::Output(rng.sized(256 * 1024).into_bytes()),
                };
                Move::Command(terminal, what)
            }
            _ => Move::Prompt(rng.upto(MAX_PROMPT / 2)),
        }
    }

    /// `value`'s keys in the AIR namespace.
    fn air_keys(value: Value) -> Value {
        let mut air = json!({"version": 1});
        if let (Some(air), Value::Object(keys)) = (air.as_object_mut(), value) {
            air.extend(keys);
        }
        json!({"jetbrains": {"air": air}})
    }

    /// One of `names`, or now and then a name Brindle doesn't know of up
    /// to `large` bytes.
    fn one_of(rng: &mut XorShift, names: &[&str], large: usize) -> String {
        match rng.below(names.len() + 1) {
            at if at < names.len() => names[at].to_owned(),
            _ => rng.sized(large),
        }
    }

    /// A `sessionFailure` record of one of a few incidents, its texts at
    /// any size (`agents-air-extensions` decision 7).
    fn failure_record(rng: &mut XorShift) -> Value {
        let incident = if rng.below(8) == 0 { rng.sized(128 * 1024) } else { format!("i{}", rng.below(4)) };
        let category = one_of(rng, &["service", "limit", "request", "connection"], 64 * 1024);
        let severity = ["warning", "error"][rng.below(2)];
        let actions = &["retry", "login", "new_session", "retry", "other"][..rng.below(6)];
        json!({"id": incident, "revision": rng.below(6) + 1, "category": category, "severity": severity,
            "title": rng.sized(128 * 1024), "details": rng.sized(128 * 1024), "reason": rng.sized(128 * 1024),
            "actions": actions})
    }

    /// One of AIR's records (`agents-air-extensions` task 2.3's leftover):
    /// a failure, a compaction update or chunk, a predicted prompt in
    /// either form, a tool call's hint, a permission's presentation.
    fn air_move(rng: &mut XorShift, call: &str, asked: &mut u64) -> Move {
        let compaction = if rng.below(8) == 0 { rng.sized(128 * 1024) } else { format!("k{}", rng.below(3)) };
        let sent = match rng.below(9) {
            // Codex's records (`agents-air-codex`): a phased agent chunk at
            // any size, a plan grown by appended text past its bound, and a
            // command that sets an option of any size.
            6 => {
                let phase = one_of(rng, &["commentary", "final_answer"], 64 * 1024);
                json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": rng.sized(2 * 1024 * 1024)},
                    "_meta": air_keys(json!({"phase": phase}))})
            }
            7 => {
                let id = format!("m{}", rng.below(3));
                match rng.below(3) {
                    0 => json!({"sessionUpdate": "plan_update", "plan": {"type": "markdown", "planId": id,
                        "content": rng.sized(96 * 1024)}}),
                    _ => json!({"sessionUpdate": "plan_update", "plan": {"type": "markdown", "planId": id, "content": ""},
                        "_meta": air_keys(json!({"contentDelta": rng.sized(96 * 1024)}))}),
                }
            }
            8 => {
                let commands: Vec<Value> = (0..rng.count(300))
                    .map(|n| json!({"name": format!("c{n}"), "description": rng.sized(4 * 1024),
                        "_meta": air_keys(json!({"commandAction": {"kind": "setConfigOption",
                            "configId": rng.sized(2 * 1024), "value": rng.sized(2 * 1024), "resetValue": rng.sized(2 * 1024)}}))}))
                    .collect();
                json!({"sessionUpdate": "available_commands_update", "availableCommands": commands})
            }
            0 => json!({"sessionUpdate": "session_info_update", "_meta": air_keys(json!({"sessionFailure": failure_record(rng)}))}),
            1 => {
                let blocks: Vec<Value> =
                    (0..rng.count(5)).map(|_| json!({"type": "text", "text": rng.sized(512 * 1024)})).collect();
                let status = one_of(rng, &["in_progress", "completed", "failed", "cancelled"], 64 * 1024);
                let trigger = one_of(rng, &["manual", "automatic"], 128 * 1024);
                let mut update = json!({"sessionUpdate": "compaction_update", "compactionId": compaction,
                    "status": status,
                    "_meta": air_keys(json!({"contextCompaction": {"version": 1,
                        "trigger": trigger,
                        "preTokens": rng.below(1 << 20), "postTokens": rng.below(1 << 20), "durationMs": rng.below(1 << 20)}}))});
                if rng.below(2) == 0 {
                    update["summary"] = Value::Array(blocks);
                }
                if rng.below(3) == 0 {
                    update["error"] = json!(rng.sized(128 * 1024));
                }
                update
            }
            2 => json!({"sessionUpdate": "compaction_summary_chunk", "compactionId": compaction,
                "content": {"type": "text", "text": rng.sized(2 * 1024 * 1024)}}),
            3 => {
                let suggestions: Vec<Value> = (0..rng.count(5))
                    .map(|_| json!({"prompt": [{"type": "text", "text": rng.sized(64 * 1024)}, {"type": "text", "text": rng.upto(64)}]}))
                    .collect();
                json!({"sessionUpdate": "prompt_suggestions_update", "suggestions": suggestions})
            }
            4 => json!({"sessionUpdate": "session_info_update",
                "_meta": {"promptSuggestions": {"suggestions": [{"text": rng.sized(64 * 1024)}]}}}),
            5 => {
                let hint = match rng.below(3) {
                    0 => json!({"commandTitle": rng.sized(128 * 1024)}),
                    1 => json!({"mcp": {"server": rng.sized(128 * 1024), "tool": rng.sized(128 * 1024)}}),
                    _ => json!({"skill": {"name": rng.sized(128 * 1024), "path": rng.sized(64 * 1024)}}),
                };
                let kind = ["tool_call", "tool_call_update"][rng.below(2)];
                json!({"sessionUpdate": kind, "toolCallId": call, "title": rng.sized(128 * 1024), "_meta": air_keys(hint)})
            }
            _ => {
                *asked += 1;
                return Move::Line(line(json!({"jsonrpc": "2.0", "id": format!("p{asked}"),
                    "method": "session/request_permission",
                    "params": {"sessionId": "s1", "toolCall": {"toolCallId": call, "title": rng.sized(100 * 1024)},
                        "options": [{"optionId": "a", "name": rng.sized(64 * 1024), "kind": "allow_once"}],
                        "_meta": air_keys(json!({"permission": {"version": 1, "title": rng.sized(128 * 1024),
                            "description": rng.sized(128 * 1024)}}))}})));
            }
        };
        Move::Line(update(sent))
    }

    /// Text an answer can send back (no control character), quote- and
    /// backslash-heavy, of `len` bytes or a little more.
    fn sendable(rng: &mut XorShift, len: usize) -> String {
        const CHARS: [&str; 4] = ["\"", "\\", "é", "a"];
        let piece: String = (0..8).map(|_| CHARS[rng.below(CHARS.len())]).collect();
        let mut text = piece.repeat(len / piece.len() + 1);
        let mut end = len.max(1).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text
    }

    /// A key or choice value up to `bound` bytes, now and then one past it
    /// or holding a control character.
    fn sent_back(rng: &mut XorShift, n: usize, bound: usize) -> String {
        match rng.below(12) {
            0 => sendable(rng, bound + 1),
            1 => format!("v{n}\u{1}"),
            2 => format!("{}{n}", sendable(rng, bound.saturating_sub(4))),
            _ => {
                let len = rng.below(64);
                format!("{}{n}", sendable(rng, len))
            }
        }
    }

    /// A select's options, as `oneOf` (or a multi-select's `anyOf`)
    /// entries with titles and Claude's previews, or as a plain `enum`.
    fn options(rng: &mut XorShift) -> (bool, Vec<Value>) {
        let titled = rng.below(2) == 0;
        let options = (0..rng.count(MAX_FORM_CHOICES + 2))
            .map(|n| {
                let value = sent_back(rng, n, MAX_CHOICE_VALUE);
                if titled {
                    json!({"const": value, "title": rng.sized(MAX_FORM_TITLE + 8),
                        "description": rng.sized(MAX_FORM_DESCRIPTION),
                        "_meta": {"_claude/askUserQuestionOption": {"preview": rng.sized(MAX_FORM_PREVIEW + 8)}}})
                } else {
                    json!(value)
                }
            })
            .collect();
        (titled, options)
    }

    /// An `elicitation/create` with adversarial params (OpenSpec change
    /// `agents-form-elicitation`, decision 6): every property kind at any
    /// size, a type Brindle doesn't show, contradicting bounds, custom
    /// answers in both shapes, other modes and request scope.
    fn form_move(rng: &mut XorShift, call: &str, asked: &mut u64) -> Move {
        // Codex's thread status, which starts and ends the agent's own
        // turn (decision 14).
        if rng.below(6) == 0 {
            let kind = ["active", "idle"][rng.below(2)];
            return Move::Line(update(json!({"sessionUpdate": "session_info_update",
                "_meta": {"codex": {"threadStatus": {"type": kind}}}})));
        }
        *asked += 1;
        let mut properties = brindle_remote_protocol::serde_json::Map::new();
        let mut selects: Vec<String> = Vec::new();
        for n in 0..rng.count(MAX_FORM_FIELDS + 2) {
            let key = if rng.below(10) == 0 { sent_back(rng, n, MAX_FORM_KEY) } else { format!("f{n}") };
            let mut property = match rng.below(9) {
                0 => json!({"type": "string", "maxLength": rng.below(MAX_ANSWER_TEXT * 2),
                    "pattern": if rng.below(4) == 0 { rng.sized(MAX_FORM_PATTERN + 8) } else { "^.*$".to_owned() },
                    "default": rng.sized(MAX_FORM_DESCRIPTION + 8)}),
                1 => json!({"type": "number", "minimum": -1.5, "maximum": rng.below(1 << 20), "default": 2.5}),
                2 => json!({"type": "integer", "minimum": rng.below(4), "maximum": rng.below(4), "default": 1}),
                3 => json!({"type": "boolean", "default": true}),
                4 => {
                    let kind = ["string", "color", "object"][rng.below(3)];
                    json!({"type": kind, "format": "colour"})
                }
                5 | 6 => {
                    let (titled, options) = options(rng);
                    selects.push(key.clone());
                    if titled { json!({"type": "string", "oneOf": options}) } else { json!({"type": "string", "enum": options}) }
                }
                7 => {
                    let (titled, options) = options(rng);
                    selects.push(key.clone());
                    let items = if titled { json!({"anyOf": options}) } else { json!({"type": "string", "enum": options}) };
                    json!({"type": "array", "items": items, "minItems": rng.below(3), "maxItems": rng.below(40)})
                }
                _ => {
                    // A custom answer for an earlier select, in either shape.
                    let question = selects.last().cloned().unwrap_or_else(|| "nobody".to_owned());
                    let meta = if rng.below(2) == 0 {
                        json!({"_askUserQuestionCustomAnswer": {"questionId": question, "isCustomAnswer": true}})
                    } else {
                        json!({"codex": {"questionId": question}, "jetbrains": {"air": {"version": 1, "customAnswer": true}}})
                    };
                    json!({"type": "string", "_meta": meta})
                }
            };
            property["title"] = json!(rng.sized(MAX_FORM_TITLE + 8));
            property["description"] = json!(rng.sized(MAX_FORM_DESCRIPTION + 8));
            properties.insert(key, property);
        }
        let required: Vec<&String> = properties.keys().filter(|_| rng.below(2) == 0).collect();
        let schema = json!({"type": "object", "title": rng.sized(MAX_FORM_TITLE + 8),
            "description": rng.sized(MAX_FORM_DESCRIPTION + 8), "properties": properties, "required": required});
        let params = match rng.below(12) {
            0 => json!({"sessionId": "s1", "mode": "url", "message": "m", "url": "https://x", "elicitationId": "e"}),
            1 => json!({"requestId": 1, "mode": "form", "message": "m", "requestedSchema": schema}),
            2 => json!({"sessionId": "s1", "mode": 7}),
            _ => json!({"sessionId": "s1", "mode": "form", "message": rng.sized(MAX_FORM_MESSAGE + 8),
                "toolCallId": call, "requestedSchema": schema}),
        };
        Move::Line(line(json!({"jsonrpc": "2.0", "id": format!("q{asked}"), "method": "elicitation/create",
            "params": params})))
    }

    /// The largest answer to `form` a person could send: every text at
    /// [`MAX_ANSWER_TEXT`], every choice of a multi-select, a single
    /// select's first choice, an "Other" answer beside each select.
    fn fullest_answer(form: &Form) -> BTreeMap<String, Value> {
        let text = "\"".repeat(MAX_ANSWER_TEXT);
        let mut values = BTreeMap::new();
        for field in &form.fields {
            let (own, other) = match &field.kind {
                FieldKind::Text { .. } => (Some(json!(text)), None),
                FieldKind::Number { minimum, .. } => (minimum.clone().map(Value::Number), None),
                FieldKind::Integer { minimum, .. } => (minimum.map(Value::from), None),
                FieldKind::Boolean { .. } => (Some(json!(true)), None),
                FieldKind::Single { choices, other, .. } => match other {
                    Some(other) => (None, Some(other.key.clone())),
                    None => (choices.first().map(|choice| json!(choice.value)), None),
                },
                FieldKind::Multi { choices, other, .. } => (
                    Some(Value::Array(choices.iter().map(|choice| json!(choice.value)).collect())),
                    other.as_ref().map(|other| other.key.clone()),
                ),
            };
            if let Some(own) = own {
                values.insert(field.key.clone(), own);
            }
            if let Some(other) = other {
                values.insert(other, json!(text));
            }
        }
        values
    }

    /// The tool entry an event may change.
    fn touched(event: &Event) -> Option<EntryId> {
        match event {
            Event::Added { id, .. }
            | Event::ToolChanged { id, .. }
            | Event::ToolItems { id, .. }
            | Event::Cut { id, .. }
            | Event::ToolOutput { id, .. } => Some(*id),
            Event::Asked(_) | Event::AskSettled { .. } => None,
            Event::SentLooked { .. }
            | Event::Appended { .. } | Event::Cited { .. }
            | Event::Answered { .. }
            | Event::Replied { .. }
            | Event::Queue { .. }
            | Event::Turn { .. }
            | Event::AgentTurn { .. }
            | Event::Agent { .. }
            | Event::Conversation { .. }
            | Event::Trimmed { .. }
            | Event::Cleared { .. }
            | Event::Pointed { .. }
            | Event::Rewound { .. }
            | Event::Window { .. }
            | Event::Commands { .. }
            | Event::Options { .. }
            | Event::Plan { .. }
            | Event::PlanAppended { .. }
            | Event::PlanRemoved { .. }
            | Event::Revised { .. }
            | Event::Compacted { .. }
            | Event::Suggested { .. }
            | Event::Child { .. }
            | Event::Task { .. }
            | Event::TaskRemoved { .. }
            | Event::Goal { .. }
            | Event::RemoteControl { .. }
            | Event::Rules { .. } => None,
        }
    }

    /// Every event of `events` encodes within `MAX_EVENT`.
    fn all_fit(what: &str, events: &[Event]) {
        for event in events {
            let len = event.encoded_len();
            assert!(len <= MAX_EVENT, "{what}: a {} event of {len} bytes", event.kind());
        }
    }

    /// How many steps [`every_event_fits_a_frame_over_adversarial_agent_output`]
    /// takes. Design decision 8 asks for 2,000, which took 110 s in a
    /// debug build (the reducer's own handling of the large lines alone
    /// about 51 s) before one move in eight became an extreme one, past
    /// the debug suite's 30 s (task 5.2), so it is cut to 300 (about 20 s
    /// alone): the log still passes `LOG_LIMIT` and is trimmed, which the
    /// test asserts.
    const STEPS: usize = 300;

    /// Design decision 8's property: [`STEPS`] seeded steps of
    /// adversarial agent output, each step's events within `MAX_EVENT`
    /// and packed, the log within `LOG_LIMIT`, the tool entries the step
    /// changed within the fold's bounds, every open output an output
    /// item, no fault; every 40 steps the replay, pages and a fetch within
    /// `MAX_EVENT` (each a walk of the whole log, about 0.4 s in a debug
    /// build, too slow for every step), and every 100 a whole checkpoint.
    /// A waiting permission is answered and a held prompt let go in place
    /// of a prompt, so turns keep coming. A long session id is `reduce`'s
    /// own test's (`a_session_id_past_its_bound_fails_the_start`), since
    /// it ends the session.
    #[test]
    fn every_event_fits_a_frame_over_adversarial_agent_output() {
        let kinds = adversarial_run(0xeb_0005_2000, STEPS, Moves::Plain);
        for kind in ["trimmed", "tool_items", "tool_output", "answered", "turn", "queue", "plan", "plan_removed"] {
            assert!(kinds.get(kind).is_some_and(|n| *n > 0), "no {kind} event in {kinds:?}");
        }
    }

    /// How many steps [`every_air_event_fits_a_frame_over_adversarial_agent_output`]
    /// takes: fewer, as the run above already reaches every other kind.
    const AIR_STEPS: usize = 160;

    /// The same property with AIR's records among the moves
    /// (`agents-air-extensions` task 2.3's leftover): failures on a
    /// session info update and on a prompt's answer, compaction updates
    /// and chunks, predicted prompts in both forms, tool call hints and a
    /// permission's presentation, at every size.
    #[test]
    fn every_air_event_fits_a_frame_over_adversarial_agent_output() {
        let kinds = adversarial_run(0x5eed_0a1e_0003, AIR_STEPS, Moves::Air);
        for kind in ["added", "revised", "compacted", "suggested", "tool_changed", "answered", "plan_appended", "commands"] {
            assert!(kinds.get(kind).is_some_and(|n| *n > 0), "no {kind} event in {kinds:?}");
        }
    }

    /// How many steps [`every_form_event_fits_a_frame_over_adversarial_agent_output`]
    /// takes.
    const FORM_STEPS: usize = 160;

    /// The same property with adversarial forms and Codex's thread status
    /// among the moves, and the fullest answers to them (OpenSpec change
    /// `agents-form-elicitation`, tasks 2.3 and 2.7): every question's
    /// `Added` within [`QUESTION_EVENT`], its
    /// entry within [`FORM_LIMIT`], every `Replied` within
    /// [`REPLIED_EVENT`], and at most [`MAX_WAITING`] waiting at once.
    #[test]
    fn every_form_event_fits_a_frame_over_adversarial_agent_output() {
        let kinds = adversarial_run(0xf0_4a5e_0007, FORM_STEPS, Moves::Forms);
        for kind in ["added", "replied", "replied answered", "answered", "agent_turn"] {
            assert!(kinds.get(kind).is_some_and(|n| *n > 0), "no {kind} event in {kinds:?}");
        }
    }

    /// How many steps [`every_list_event_fits_a_frame_over_adversarial_agent_output`]
    /// takes: each long list's bounding encodes it a few times.
    const LIST_STEPS: usize = 60;

    /// The same property with command and option lists past the list
    /// budget among the moves (OpenSpec change
    /// `agents-bounds-no-silent-loss`, task 4.4): every page within
    /// `MAX_EVENT` (within `TEXT_CHUNK`, the reducer's own tests say), and
    /// the checkpoint within `LARGEST_CHECKPOINT`.
    #[test]
    fn every_list_event_fits_a_frame_over_adversarial_agent_output() {
        let kinds = adversarial_run(0x115f_0b0d_0001, LIST_STEPS, Moves::Lists);
        for kind in ["commands", "options"] {
            assert!(kinds.get(kind).is_some_and(|n| *n > 1), "no paged {kind} in {kinds:?}");
        }
    }

    /// How many steps [`every_steering_event_fits_a_frame_over_adversarial_agent_output`]
    /// takes.
    const STEER_STEPS: usize = 160;

    /// The same property with an agent that takes a message into its
    /// running turn, waiting prompts sent now, and answers about them of any
    /// kind and size (OpenSpec change `agents-prompt-ghost-text-send-now`).
    #[test]
    fn every_steering_event_fits_a_frame_over_adversarial_agent_output() {
        let kinds = adversarial_run(0x57ee_2222_0001, STEER_STEPS, Moves::Steers);
        for kind in ["steering", "unconfirmed", "queue", "turn"] {
            assert!(kinds.get(kind).is_some_and(|n| *n > 0), "no {kind} event in {kinds:?}");
        }
    }

    /// How many steps [`every_subagent_event_fits_a_frame_over_adversarial_agent_output`]
    /// takes.
    const SUBAGENT_STEPS: usize = 300;

    /// The same property with subagents started, nested, messaged and
    /// resumed among the moves, by calls whose input comes late, reads or
    /// doesn't, by name and by id, in the conversation's log and a
    /// subagent's, with names and texts of any size (OpenSpec changes
    /// `agents-subagent-spawn-line`, task 2.6, and
    /// `agents-messaged-line-from-call`): each message's `Added` within
    /// [`SUBAGENT_MESSAGE_EVENT`], and what is stored read back.
    #[test]
    fn every_subagent_event_fits_a_frame_over_adversarial_agent_output() {
        let kinds = adversarial_run(0x5ab_a6e7_0001, SUBAGENT_STEPS, Moves::Subagents);
        for kind in ["child", "subagent", "subagent message", "message call", "thread subagent", "thread message call"] {
            assert!(kinds.get(kind).is_some_and(|n| *n > 0), "no {kind} event in {kinds:?}");
        }
    }

    /// Which moves beside the plain ones a run makes.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Moves {
        Plain,
        Air,
        Forms,
        Lists,
        Steers,
        Subagents,
    }

    /// One of four subagents started, some of them nested, resumed as a
    /// generation, or ended, or a SendMessage call of the conversation's
    /// or a subagent's opened, given its input, or settled; what they say mostly one of two
    /// short texts, so that resumes meet their calls.
    fn subagent_move(rng: &mut XorShift, asked: &mut u64) -> Move {
        const NAMES: [&str; 4] = ["lister", "sorter", "inner", "lister\u{1}"];
        let which = rng.below(4);
        let (child, parent) = (format!("a{which}"), if which == 2 { "a0" } else { "s1" });
        let said = |rng: &mut XorShift| match rng.below(6) {
            0 => rng.sized(512 * 1024),
            n => format!("t{}", n % 2),
        };
        let call = |rng: &mut XorShift, asked: u64| format!("m{}", asked.saturating_sub(rng.below(2) as u64));
        let from = if rng.below(4) == 0 { "a0" } else { "s1" };
        let (session, sent) = match rng.below(9) {
            0 => {
                let name = if rng.below(4) == 0 { rng.sized(64 * 1024) } else { NAMES[which].to_owned() };
                let (task, prompt) = (said(rng), said(rng));
                (parent, json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": child, "name": name,
                    "task": task, "prompt": prompt, "capabilities": {}}))
            }
            1..=3 => {
                let id = format!("{child}:generation:{}", 1 + rng.below(1 << 20));
                let (name, task) = (rng.sized(64 * 1024), said(rng));
                (parent, json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": id, "name": name,
                    "task": task, "capabilities": {}}))
            }
            4 | 5 => {
                *asked += 1;
                let input = match rng.below(4) {
                    0 => json!({}),
                    1 => json!({"to": child, "recipient_kind": "agent", "message": said(rng)}),
                    _ => json!({"to": NAMES[which], "message": said(rng)}),
                };
                (from, json!({"sessionUpdate": "tool_call", "toolCallId": format!("m{asked}"), "title": "SendMessage",
                    "kind": "other", "status": "pending", "rawInput": input,
                    "_meta": {"claudeCode": {"toolName": "SendMessage"}}}))
            }
            6 => {
                let recipient = if rng.below(4) == 0 { rng.sized(1024) } else { NAMES[which].to_owned() };
                let message = said(rng);
                (from, json!({"sessionUpdate": "tool_call_update", "toolCallId": call(rng, *asked),
                    "rawInput": {"to": NAMES[which], "recipient": recipient, "message": message}}))
            }
            7 => {
                let status = ["completed", "failed"][rng.below(2)];
                (from, json!({"sessionUpdate": "tool_call_update", "toolCallId": call(rng, *asked), "status": status}))
            }
            _ => ("s1", json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": child, "state": "completed"})),
        };
        Move::Line(line(json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": session, "update": sent}})))
    }

    /// A list past the budget: commands of any size, with option ids past
    /// their bound, or selects of up to 270 choices with efforts past their
    /// bound, each line within `MAX_LINE`.
    fn list_move(rng: &mut XorShift) -> Move {
        if rng.below(2) == 0 {
            let commands: Vec<Value> = (0..rng.count(300))
                .map(|n| json!({"name": format!("c{n}"), "description": rng.sized(4 * 1024),
                    "input": {"hint": rng.sized(512)}}))
                .collect();
            return Move::Line(update(json!({"sessionUpdate": "available_commands_update", "availableCommands": commands})));
        }
        let options: Vec<Value> = (0..rng.count(34))
            .map(|n| {
                let choices: Vec<Value> = (0..rng.count(270))
                    .map(|c| {
                        let efforts: Vec<String> = (0..rng.count(20)).map(|e| format!("e{e}")).collect();
                        json!({"value": format!("v{c}"), "name": rng.sized(64), "description": rng.sized(600),
                            "_meta": air_keys(json!({"reasoningEfforts": {"values": efforts, "recommended": "e0"}}))})
                    })
                    .collect();
                json!({"id": format!("o{n}"), "name": rng.sized(512), "description": rng.sized(4 * 1024),
                    "category": "model", "type": "select", "currentValue": "v0", "options": choices})
            })
            .collect();
        Move::Line(update(json!({"sessionUpdate": "config_option_update", "configOptions": options})))
    }

    /// [`STEPS`]-like seeded steps from `seed`, checked as
    /// [`every_event_fits_a_frame_over_adversarial_agent_output`] says;
    /// the events by kind.
    fn adversarial_run(seed: u64, steps: usize, moves: Moves) -> std::collections::BTreeMap<&'static str, usize> {
        let now = Instant::now();
        let mut s = AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        assert!(s.offer_terminals(Some(&BTreeMap::from([("HOME".to_owned(), "/h".to_owned())]))));
        let answer = json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"},
            "_meta": {"steering": {"supported": moves == Moves::Steers}}});
        greeted(&mut s, answer, now);
        step(&mut s, Input::Stdout(&line(json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s1"}}))), now);
        let mut rng = XorShift(seed, false);
        let mut prompt: Option<u64> = None;
        let mut asked = 0;
        // Events by kind, to show the run reached what it is for.
        let mut kinds = std::collections::BTreeMap::<&str, usize>::new();
        for at in 0..steps {
            let out = match adversarial(&mut rng, prompt, &mut asked, moves) {
                Move::Line(bytes) => step(&mut s, Input::Stdout(&bytes), now),
                Move::Answer(answer) => {
                    prompt = None;
                    step(&mut s, Input::Stdout(&line(answer)), now)
                }
                // A permission still waiting is answered, and a prompt
                // held by an unknown stop reason let go, so turns keep
                // coming.
                Move::Prompt(text) => {
                    // A waiting question is answered whole, or skipped
                    // when its fullest answer is refused.
                    let question = s.transcript().entries().find_map(|(id, entry)| match entry {
                        Entry::Question { form, outcome: None, .. } => Some((id, fullest_answer(form))),
                        Entry::User { .. }
                        | Entry::Agent { .. }
                        | Entry::Thought { .. } | Entry::Relayed { .. }
                        | Entry::Tool { .. }
                        | Entry::Permission { .. }
                        | Entry::Question { .. }
                        | Entry::Notice { .. }
                        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                        | Entry::Compaction { .. } => None,
                    });
                    let waiting = s.transcript().entries().find_map(|(id, entry)| match entry {
                        Entry::Permission { options, outcome: None, .. } => {
                            Some((id, options.first().map(|option| option.id.clone())))
                        }
                        Entry::User { .. }
                        | Entry::Agent { .. }
                        | Entry::Thought { .. } | Entry::Relayed { .. }
                        | Entry::Tool { .. }
                        | Entry::Permission { .. }
                        | Entry::Question { .. }
                        | Entry::Notice { .. }
                        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                        | Entry::Compaction { .. } => None,
                    });
                    let command = match (waiting, s.transcript().slot()) {
                        (Some((entry, option)), _) => Command::Answer { entry, option },
                        (None, Slot::Held { .. }) => Command::Unqueue,
                        (None, Slot::Empty | Slot::Waiting { .. } | Slot::Sending { .. }) => Command::prompt(text),
                    };
                    match question {
                        Some((entry, values)) => {
                            let reply = |reply| Input::Command(Command::Reply { entry, reply });
                            let out = step(&mut s, reply(Reply::Submit { values }), now);
                            let out = match out.reply {
                                Some(Ok(())) => out,
                                Some(Err(_)) | None => step(&mut s, reply(Reply::Skip), now),
                            };
                            assert_eq!(out.reply, Some(Ok(())), "step {at}");
                            out
                        }
                        None => step(&mut s, Input::Command(command), now),
                    }
                }
                Move::Steer(answer) => match s.rpc().steer_out() {
                    Some(id) => {
                        let answer = match answer {
                            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                            Err(message) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": message}}),
                        };
                        step(&mut s, Input::Stdout(&line(answer)), now)
                    }
                    None => step(&mut s, Input::Command(Command::SendNow), now),
                },
                Move::Command(terminal, what) => {
                    let event = match &what {
                        CommandMove::Started => CommandEvent::Started,
                        CommandMove::Output(bytes) => CommandEvent::Output { bytes },
                        CommandMove::Exited => CommandEvent::Exited { code: Some(1) },
                    };
                    step(&mut s, Input::Terminal { terminal: &terminal, event }, now)
                }
            };
            // The terminals stay within their bounds.
            assert!(s.terminals.live.len() <= MAX_TERMINALS, "step {at}");
            let waiting: usize = s.terminals.live.values().map(|t| t.waiting().len()).sum();
            assert!(waiting <= MAX_TERMINAL_REQUESTS, "step {at}");
            assert!(s.terminals.live.values().all(|t| t.text.text().len() <= TERMINAL_OUTPUT_LIMIT));
            for sent in out.stdin.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
                let sent: Value = brindle_remote_protocol::serde_json::from_slice(sent).expect("a JSON line");
                if sent["method"] == "session/prompt" {
                    prompt = sent["id"].as_u64();
                }
            }
            all_fit(&format!("step {at}"), &out.events);
            for (_, event) in &out.threads {
                all_fit(&format!("step {at}"), std::slice::from_ref(event));
                if let Event::Added { entry: Entry::Subagent { .. }, .. } = event {
                    *kinds.entry("thread subagent").or_default() += 1;
                }
                if let Event::ToolChanged { hint: Some(ToolHint::Message { .. }), .. } = event {
                    *kinds.entry("thread message call").or_default() += 1;
                }
            }
            // A step leaves no list pending (`agents-bounds-no-silent-loss`,
            // decision 5).
            assert!(!s.transcript().has_pending_list(), "step {at}");
            for event in &out.events {
                *kinds.entry(event.kind()).or_default() += 1;
                if let Event::Queue { slot } = event {
                    assert!(event.encoded_len() <= QUEUE_EVENT, "step {at}");
                    match slot {
                        Slot::Sending { .. } => *kinds.entry("steering").or_default() += 1,
                        Slot::Held { reason: HoldReason::Unconfirmed, .. } => {
                            *kinds.entry("unconfirmed").or_default() += 1;
                        }
                        Slot::Empty | Slot::Waiting { .. } | Slot::Held { .. } => {}
                    }
                }
                if let Event::Added { entry: entry @ Entry::Question { .. }, .. } = event {
                    assert!(event.encoded_len() <= QUESTION_EVENT, "step {at}");
                    let measured = brindle_remote_protocol::serde_json::to_vec(entry).map_or(usize::MAX, |e| e.len());
                    assert!(measured <= FORM_LIMIT, "step {at}: {measured}");
                }
                if let Event::Added { entry: Entry::Subagent { .. }, .. } = event {
                    assert!(event.encoded_len() <= EVENT_FIELDS, "step {at}");
                    *kinds.entry("subagent").or_default() += 1;
                }
                if let Event::Added { entry: Entry::SubagentMessage { .. }, .. } = event {
                    assert!(event.encoded_len() <= SUBAGENT_MESSAGE_EVENT, "step {at}");
                    *kinds.entry("subagent message").or_default() += 1;
                }
                if let Event::ToolChanged { hint: Some(ToolHint::Message { thread, text }), .. } = event {
                    assert!(s.transcript().child(*thread).is_some() && text.len() <= MAX_CHILD_TASK, "step {at}");
                    *kinds.entry("message call").or_default() += 1;
                }
                if let Event::Replied { outcome, .. } = event {
                    assert!(event.encoded_len() <= REPLIED_EVENT, "step {at}");
                    if let QuestionOutcome::Answered { .. } = outcome {
                        *kinds.entry("replied answered").or_default() += 1;
                    }
                }
            }
            assert!(s.rpc().waiting().len() <= super::super::rpc::MAX_WAITING, "step {at}");
            let values: Vec<Value> = out.events.iter().map(Event::to_value).collect();
            assert!(values.is_empty() || pack_transcript(1, values).is_ok(), "step {at}");
            let log = s.transcript();
            assert!(log.encoded_len() <= LOG_LIMIT, "step {at}: {}", log.encoded_len());
            assert!(!matches!(log.agent(), AgentState::Failed { .. }), "step {at}: {:?}", log.agent());
            // The plans, held and dismissed, within their bound together.
            let plans: usize = log
                .plans()
                .iter()
                .chain(s.dismissed.values())
                .map(|plan| Event::Plan { plan: plan.clone() }.encoded_len())
                .sum();
            assert!(plans <= PLANS_LIMIT, "step {at}: {plans}");
            // The entries this step changed; the others were checked when
            // they last changed.
            for id in out.events.iter().filter_map(touched) {
                if let Some(Entry::Tool { content, locations, input, result, .. }) = log.entry(id) {
                    assert!(content.len() <= MAX_ITEMS, "step {at}: {id}");
                    assert!(content.iter().map(ToolItem::wire_len).sum::<usize>() <= CALL_LIMIT, "step {at}: {id}");
                    for item in content {
                        let mut bounded = item.clone();
                        bounded.bound();
                        assert_eq!(&bounded, item, "step {at}: {id}");
                    }
                    assert!(locations.len() <= MAX_LOCATIONS);
                    assert!(locations.iter().all(|location| location.path.len() <= MAX_PATH));
                    assert!([input, result].into_iter().flatten().all(|raw| raw.len() <= RAW_LIMIT));
                }
            }
            for (terminal, open) in &s.process.book.outputs {
                assert!(terminal.len() <= MAX_TERMINAL_ID);
                assert!(
                    matches!(log.entry(open.entry), Some(Entry::Tool { content, .. })
                        if matches!(content.get(open.item as usize), Some(ToolItem::Output(_)))),
                    "step {at}: {terminal:.16} names no output"
                );
            }
            if at % 40 == 39 {
                all_fit("replay", &log.replay());
                for budget in [1, 16 * 1024, PAGE_BYTES] {
                    all_fit("page", &log.page(budget));
                }
                all_fit("fetch", &log.fetch(log.next_id(), PAGE_BYTES).events);
            }
            if at % 100 == 99 {
                let stored = checkpoint::encode(&s);
                assert!(stored.is_ok(), "step {at}");
                // What is written of subagents reads back.
                if let (Moves::Subagents, Ok(stored)) = (moves, stored) {
                    let read = checkpoint::decode(&stored.bytes, now).map(|read| read.children == s.children);
                    assert_eq!(read, Ok(true), "step {at}");
                }
            }
        }
        kinds
    }

    /// The line bound of [`every_request_is_answered_once_over_over_long_and_bad_lines`].
    const LINE_BOUND: usize = 4 * 1024;

    /// A line of `value` with `pad` bytes of quotes in its params (or
    /// result), its `id` moved last when `id_last`.
    fn padded(mut value: Value, pad: usize, id_last: bool) -> Vec<u8> {
        let body = if value.get("result").is_some() { "result" } else { "params" };
        value[body]["pad"] = json!("\"".repeat(pad));
        let id = value.as_object_mut().and_then(|object| object.remove("id"));
        let mut text = value.to_string();
        if let Some(id) = id {
            text.pop();
            let field = format!(r#""id":{id}"#);
            text = if id_last {
                format!("{text},{field}}}")
            } else {
                format!("{{{field},{}}}", &text[1..])
            };
        }
        let mut line = text.into_bytes();
        line.push(b'\n');
        line
    }

    /// `agents-bounds-no-silent-loss` task 2.5: over-long and bad-shaped
    /// lines among requests and answers, with lines bounded at
    /// [`LINE_BOUND`]: both invariants after every step, every request the
    /// generator wrote answered exactly once, and every prompt settled.
    #[test]
    fn every_request_is_answered_once_over_over_long_and_bad_lines() {
        let now = Instant::now();
        let mut s = AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        assert!(s.offer_terminals(Some(&BTreeMap::from([("HOME".to_owned(), "/h".to_owned())]))));
        greeted(&mut s, json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"}}), now);
        step(&mut s, Input::Stdout(&line(json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s1"}}))), now);
        s.process.lines = Lines::with_limit(LINE_BOUND);
        let mut rng = XorShift(0xb0d5_2025, false);
        let mut prompt: Option<u64> = None;
        let mut asked: Vec<String> = Vec::new();
        let mut answers = BTreeMap::<String, usize>::new();
        let (mut long, mut bad) = (0, 0);
        let count = |stdin: &[u8], answers: &mut BTreeMap<String, usize>, prompt: &mut Option<u64>| {
            for sent in stdin.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
                let sent: Value = brindle_remote_protocol::serde_json::from_slice(sent).expect("a JSON line");
                if sent["method"] == "session/prompt" {
                    *prompt = sent["id"].as_u64();
                }
                if sent.get("method").is_none()
                    && let Some(id) = sent["id"].as_str()
                {
                    *answers.entry(id.to_owned()).or_default() += 1;
                }
            }
        };
        for at in 0..300 {
            let pad = if rng.below(3) == 0 { LINE_BOUND + rng.below(LINE_BOUND) } else { rng.below(LINE_BOUND / 2) };
            let id_last = rng.below(2) == 0;
            let id = format!("r{at}");
            let request = |method: &str, params: Value| {
                json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
            };
            let bytes = match rng.below(9) {
                0 => {
                    asked.push(id.clone());
                    let options = json!([{"optionId": "a", "name": "Allow", "kind": "allow_once"}]);
                    padded(request("session/request_permission", json!({"sessionId": "s1",
                        "toolCall": {"toolCallId": "c1", "title": "Write"}, "options": options})), pad, id_last)
                }
                1 => {
                    asked.push(id.clone());
                    padded(request("elicitation/create", json!({"sessionId": "s1", "mode": "url",
                        "message": "m", "url": "https://x", "elicitationId": "e"})), pad, id_last)
                }
                2 => {
                    asked.push(id.clone());
                    padded(request("terminal/output", json!({"sessionId": "s1", "terminalId": "brindle-9"})), pad, id_last)
                }
                3 => {
                    asked.push(id.clone());
                    padded(request("fs/read_text_file", json!({"sessionId": "s1", "path": "/x"})), pad, id_last)
                }
                4 => match prompt.take() {
                    Some(id) => match rng.below(3) {
                        0 => padded(json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn"}}), pad, id_last),
                        1 => line(json!({"jsonrpc": "2.0", "id": id, "result": {}, "error": {"code": 1, "message": "m"}})),
                        _ => line(json!({"jsonrpc": "2.0", "id": id, "error": {"message": "no code"}})),
                    },
                    None => line(json!({"jsonrpc": "2.0", "id": 999_999, "result": {}, "error": {}})),
                },
                5 | 6 => padded(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
                    "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hi"}}}}), pad, false),
                _ => Vec::new(),
            };
            let out = if bytes.is_empty() {
                // A waiting permission answered, a held prompt let go, or
                // a prompt sent, so turns keep coming.
                let waiting = s.transcript().entries().find_map(|(entry, held)| match held {
                    Entry::Permission { options, outcome: None, .. } => {
                        Some((entry, options.first().map(|option| option.id.clone())))
                    }
                    Entry::User { .. }
                    | Entry::Agent { .. }
                    | Entry::Thought { .. } | Entry::Relayed { .. }
                    | Entry::Tool { .. }
                    | Entry::Permission { .. }
                    | Entry::Question { .. }
                    | Entry::Notice { .. }
                    | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                    | Entry::Compaction { .. } => None,
                });
                let command = match (waiting, s.transcript().slot()) {
                    (Some((entry, option)), _) => Command::Answer { entry, option },
                    (None, Slot::Held { .. }) => Command::Unqueue,
                    (None, Slot::Empty | Slot::Waiting { .. } | Slot::Sending { .. }) => {
                        Command::prompt(format!("p{at}"))
                    }
                };
                step(&mut s, Input::Command(command), now)
            } else {
                if bytes.len() > LINE_BOUND + 1 {
                    long += 1;
                } else if bytes.windows(8).any(|w| w == b"\"error\":") {
                    bad += 1;
                }
                step(&mut s, Input::Stdout(&bytes), now)
            };
            count(&out.stdin, &mut answers, &mut prompt);
            all_fit(&format!("step {at}"), &out.events);
            assert!(s.rpc().waiting().len() <= super::super::rpc::MAX_WAITING, "step {at}");
            assert!(s.transcript().encoded_len() <= LOG_LIMIT, "step {at}");
            assert!(!matches!(s.transcript().agent(), AgentState::Failed { .. }), "step {at}");
            // Every answer to the prompt settles it, read or not.
            assert_eq!(s.rpc().awaited(super::super::rpc::Purpose::Prompt), prompt, "step {at}");
            if at % 50 == 49 {
                assert!(checkpoint::encode(&s).is_ok(), "step {at}");
            }
        }
        // The permissions still waiting are answered.
        loop {
            let waiting = s.transcript().entries().find_map(|(entry, held)| {
                matches!(held, Entry::Permission { outcome: None, .. }).then_some(entry)
            });
            let Some(entry) = waiting else { break };
            let out = step(&mut s, Input::Command(Command::Answer { entry, option: Some("a".into()) }), now);
            count(&out.stdin, &mut answers, &mut prompt);
        }
        assert!(long > 20 && bad > 5, "{long} over-long, {bad} bad lines");
        for id in &asked {
            assert_eq!(answers.get(id), Some(&1), "request {id}: {answers:?}");
        }
        assert_eq!(answers.len(), asked.len(), "nothing answered that wasn't asked");
    }
}
