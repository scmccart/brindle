//! The zone's blocks: each entry drawn as its parts, the splices an absorb
//! makes, the tool rows and their details, the thoughts' openness, and the
//! copy actions' text.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use brindle_ui::{Code, Inline, RichBlock, TableFormat, TraceStatus};
use gpui::SharedString;

use crate::agent::markdown::{self, Part};
use crate::agent::table_copy;
use crate::agent::asked::{self, Call, Heading, Pending, Says};
use crate::agent::tool::{self, DetailPart, HintIcon, MessageLine, RowState, SpawnLine};
use crate::agent::transcript::{
    Attachment, ByHand, Child, Citation, CompactionFacts, CompactionStatus, CompactionTrigger, Entry, EntryId, FileChange, MessagePhase,
    NoticeLevel, PermissionKind, PermissionOption, PermissionOutcome, RuledBy, SentFiles, Severity, ThreadId, ToolHint, ToolKind, ToolStatus,
};

use brindle_ui::TOKEN_CHAR;

use super::super::attach::{AttachedState, placed_label};
use super::super::failure::{ShownAction, shown_actions};
use super::facts::Rows;
use super::{ChatList, Context};
use super::super::question;
use super::super::rules::ruled_words;
use super::super::startup::{Step, StepState};
use super::steps::{self, Ask, Live, Role, SummaryTone};
use super::super::attention::WorkingRow;
use super::super::phase::SessionLife;
use super::change::Due;
use super::super::{AgentPhase, AgentState, TurnState};

/// One of a permission request's buttons, keyed by its entry and `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionButton {
    pub id: SharedString,
    pub name: SharedString,
    pub kind: PermissionKind,
    /// The end of `name` was dropped at the server's bound: what is shown
    /// of it is not all of it.
    pub cut: bool,
}

/// What a block draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockBody {
    /// A user message, plain and whole, as one bubble (OpenSpec change
    /// `agents-user-bubble-one-part`): its blank lines kept as they were
    /// sent, `text` what the bubble shows of its text (all of it, or up to
    /// where `shown` says it was cut, [`user_trim`]), and `attached` its
    /// attachments' rows under the text, in order (OpenSpec change
    /// `agents-prompt-context`, decision 9). An attachment with a place in
    /// the text is a chip there instead (`agents-prompt-paste-attachment`,
    /// decision 7): `text` holds a [`TOKEN_CHAR`] at its place, and `chips`
    /// the attachments, in the order of those characters; it is no row.
    UserText { text: SharedString, shown: UserShown, attached: Vec<AttachedRow>, chips: Vec<PlacedChip> },
    /// One top-level Markdown block of an agent message, or a run of a long
    /// table's rows or list's items that `continues` the part before it
    /// (OpenSpec change `agents-markdown-long-blocks`, decision 4).
    AgentPart { block: Arc<RichBlock>, continues: bool },
    /// A thought, whole: all its Markdown blocks.
    Thought { blocks: Arc<[Arc<RichBlock>]>, open: bool },
    /// A tool call's line: its summary ([`tool::summary`]) and how its row
    /// is drawn ([`tool::row_state`]): one line, its detail opening in the
    /// zone's sheet (OpenSpec change `agents-ui-reference-gaps`, decision
    /// 5). `summary` a review's words for a review (`review`, drawn with the
    /// review's icon; OpenSpec change `agents-zone-review-fixes`).
    /// `title` is [`tool::line_title`]'s (a command's description when the
    /// agent gave one), and `hint` the icon an MCP or skill call shows in
    /// its kind's place (OpenSpec change `agents-air-extensions`, decision
    /// 9).
    Tool {
        kind: ToolKind,
        title: SharedString,
        hint: Option<HintIcon>,
        status: ToolStatus,
        summary: Option<SharedString>,
        review: bool,
        /// Its last command that ended failed (`tool::last_exit_failed`).
        exit_failed: bool,
        state: RowState,
        /// An answered request's words before the summary (OpenSpec change
        /// `agents-ui-reference-gaps`, decision 2: [`answer_words`]).
        answer: Option<SharedString>,
        /// The words of the rules that decided it ([`ruled_words`]), which
        /// stand below the title (OpenSpec change
        /// `agents-rules-joined-commands`, decision 10).
        ruled: Option<SharedString>,
    },
    /// The buttons, reject kinds first, then allow kinds, each group in
    /// the agent's order. While pending, `detail` holds the parts of the
    /// tool entry `shows` (the one its call names), drawn inside the row
    /// above the buttons (OpenSpec change `agents-tool-content` decision
    /// 10, flag 25).
    /// `description`, while pending, is the agent's reason for the request
    /// and its call's summary joined ([`permission_description`]; OpenSpec
    /// change `agents-air-extensions`, decision 6).
    Permission {
        title: SharedString,
        description: Option<SharedString>,
        options: Vec<PermissionButton>,
        outcome: Option<PermissionOutcome>,
        /// The words of the rule that answered it ([`ruled_words`]).
        ruled: Option<SharedString>,
        detail: Arc<[ShownPart]>,
        /// While pending, how it says what it approves, and the directory
        /// its command runs in (OpenSpec change `agents-permission-command`,
        /// decision 2: [`asked::request`]).
        says: Says,
        directory: Option<SharedString>,
        /// Its command has other parameters, shown in the detail.
        parameters: bool,
        /// What the detail reads to a screen reader
        /// ([`asked::Request::spoken`]).
        spoken: Option<SharedString>,
        shows: Option<EntryId>,
        /// While pending, the kind of the call it shows and whether that is
        /// a review: the request's media is the call's icon (decision 2).
        call: Option<(ToolKind, bool)>,
        /// While pending, why no rule could allow it, as the server says
        /// (`agents-permission-rules`, decision 11).
        by_hand: Option<Box<ByHand>>,
        /// While pending, its command or its file's path, as the agent wrote
        /// it ([`asked::Request::subject`]): what a rule made from it is
        /// named after. One pointer wide, so this variant stays near the
        /// others' size.
        subject: Option<Arc<String>>,
    },
    Notice { level: NoticeLevel, text: SharedString },
    /// A question (OpenSpec change `agents-form-elicitation`, decision 10):
    /// while it waits (`summary` none) its card, whose form, draft,
    /// problems and previews the view reads from the model as it draws;
    /// once answered one row, the message over `summary`
    /// ([`super::super::question::summary_words`]).
    Question { message: SharedString, summary: Option<SharedString> },
    /// A failure the agent reported (OpenSpec change
    /// `agents-air-extensions`, decision 7), drawn as an alert at every
    /// transcript level: how bad it is, its title and details, and the
    /// buttons it shows now ([`super::super::shown_actions`]).
    Failure { severity: Severity, title: SharedString, details: Option<SharedString>, actions: Vec<ShownAction> },
    /// A compaction of the conversation (decision 11): one marker line
    /// ([`compaction_line`]) in its tone, a press opening its summary in
    /// the zone's sheet when it has one.
    Compaction { line: SharedString, tone: CompactionTone, summary: bool },
    /// Text the agent sent on the person's side (OpenSpec change
    /// `agents-ui-reference-gaps`, decision 1): one marker line, `line`
    /// ([`relayed_line`]), indented under entry `after`
    /// ([`relayed_parent`]); a press opens it whole in the zone's sheet.
    Relayed { line: SharedString, after: Option<EntryId> },
    /// A commentary message drawn as a step (OpenSpec change
    /// `agents-air-codex`, decision 4): its text on one `line`
    /// ([`relayed_line`]'s rule), a press opening it whole in the zone's
    /// sheet. Its place in the group is the block's [`Inset`].
    Commentary { line: SharedString },
    /// A step group's summary line (OpenSpec change `agents-tool-steps`,
    /// decisions 2 to 4), drawn before its first step: its words
    /// ([`super::steps::summary`]), how it is drawn, whether the group is
    /// open, and the group's key (its first entry), which a press toggles.
    Steps { title: SharedString, description: Option<SharedString>, tone: SummaryTone, open: bool, key: EntryId },
    /// Files an agent sent (OpenSpec change `agents-mcp-server`, decision
    /// 14): a line saying how many, the caption, and a row for each file.
    /// The rows ([`super::super::sent::rows`]) depend on where the agent
    /// runs, which the view knows, so the block holds the entry's own files.
    Sent { caption: Option<SharedString>, files: Arc<SentFiles> },
    /// A subagent's start line (OpenSpec change
    /// `agents-subagent-spawn-line`, decision 5), drawn while no call is
    /// linked to the subagent: its name, the task beneath it, the status
    /// and the state's words ([`tool::spawn_line`]). A press shows its
    /// conversation.
    Subagent {
        thread: ThreadId,
        name: SharedString,
        task: Option<SharedString>,
        status: TraceStatus,
        description: Option<SharedString>,
    },
    /// A line where a subagent was messaged and no call says so (OpenSpec
    /// change `agents-messaged-line-from-call`, decision 3): its name, the
    /// task the resume sent, and no state ([`tool::message_line`]). A press
    /// shows the subagent's conversation.
    SubagentMessage { thread: ThreadId, name: SharedString, task: Option<SharedString> },
}

/// A user message's attachment `index`, a row in its bubble under its text
/// (OpenSpec changes `agents-prompt-context`, decision 9, and
/// `agents-user-bubble-one-part`, decision 2): a link by its path, a kept
/// text or image as a row in `state`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedRow {
    pub index: usize,
    pub attachment: Attachment,
    pub state: AttachedState,
}

/// A user message's attachment that stands in its text (OpenSpec change
/// `agents-prompt-paste-attachment`, decision 7): which of its attachments,
/// and the chip's words ([`placed_label`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedChip {
    pub index: usize,
    pub label: SharedString,
}

/// How much of a user message its bubble shows (OpenSpec change
/// `agents-user-bubble-one-part`, decision 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserShown {
    /// All of it.
    Whole,
    /// Its start, up to byte `end` of its text, where the line that begins
    /// there is the first not shown; `more_lines` counts the lines from
    /// `end` on (a cut inside a line counts that line).
    Trimmed { end: usize, more_lines: usize },
}

/// The most lines a user message's bubble shows (decision 6).
pub const USER_TRIM_LINES: usize = 200;

/// The most bytes a user message's bubble shows (decision 6).
pub const USER_TRIM_BYTES: usize = 16 * 1024;

/// The lines in `text`: its line breaks, and a last line with no break
/// after it.
fn line_count(text: &str) -> usize {
    let breaks = text.bytes().filter(|byte| *byte == b'\n').count();
    breaks + usize::from(!text.is_empty() && !text.ends_with('\n'))
}

/// `count` with a comma between each three digits (`12,345`).
fn thousands(count: usize) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// What a trimmed bubble says of the lines it leaves out: `12,345 more
/// lines`, `1 more line`.
pub fn more_lines_words(lines: usize) -> String {
    format!("{} more {}", thousands(lines), if lines == 1 { "line" } else { "lines" })
}

/// A whole user message's size, the description of its sheet: `1,024 lines
/// · 64 KiB`.
pub fn message_size_words(text: &str) -> String {
    let lines = line_count(text);
    format!("{} {} \u{b7} {}", thousands(lines), if lines == 1 { "line" } else { "lines" }, super::super::size(text.len() as u64))
}

/// How much of user message `text` its bubble shows: all of it up to
/// [`USER_TRIM_LINES`] lines and [`USER_TRIM_BYTES`] bytes, else its start
/// up to the sooner of where the 201st line starts and the last line break
/// at or before 16 KiB (the last `char` boundary at or before it, in a
/// line longer than that).
pub fn user_trim(text: &str) -> UserShown {
    let by_lines = text
        .match_indices('\n')
        .nth(USER_TRIM_LINES - 1)
        .map(|(at, _)| at + 1)
        .filter(|start| *start < text.len());
    let by_bytes = (text.len() > USER_TRIM_BYTES).then(|| {
        let mut limit = USER_TRIM_BYTES;
        while !text.is_char_boundary(limit) {
            limit -= 1;
        }
        // A line break that leaves something to show before it.
        let line = text[..limit].rfind('\n').filter(|at| text.as_bytes()[..*at].iter().any(|byte| *byte != b'\n'));
        line.map_or(limit, |at| at + 1)
    });
    match by_lines.into_iter().chain(by_bytes).min() {
        Some(end) => UserShown::Trimmed { end, more_lines: line_count(&text[end..]) },
        None => UserShown::Whole,
    }
}

/// Rendered Markdown, shared between the cache and the blocks.
pub type Rich = Arc<[Arc<RichBlock>]>;

/// A detail part as drawn: the part, and a text item's rendered Markdown
/// (empty for the other parts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownPart {
    pub entry: EntryId,
    pub part: DetailPart,
    pub text: Rich,
}

/// A tool call's sheet ([`ChatList::tool_sheet`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSheet {
    pub title: SharedString,
    /// An `execute` call: its title in the code family.
    pub command: bool,
    pub description: Option<SharedString>,
    pub parts: Vec<ShownPart>,
}

/// What a tool entry's or a permission's blocks show beyond the entry
/// itself: a tool row's state; a permission's tool entry and that entry's
/// detail.
#[derive(Debug, Clone, Default)]
pub(in crate::agent::model) struct ToolDraw {
    state: Option<RowState>,
    detail: Vec<ShownPart>,
    /// A pending request's words ([`asked::request`]).
    says: Says,
    directory: Option<SharedString>,
    parameters: bool,
    spoken: Option<SharedString>,
    subject: Option<Arc<String>>,
    shows: Option<EntryId>,
    /// A user message's attachments' rows, in order.
    rows: Vec<AttachedState>,
    /// The entry a relayed text is nested under.
    after: Option<EntryId>,
    /// Where a tool call or a permission request is drawn (decision 2).
    place: Place,
    /// A pending request's call's kind, and whether it is a review: its
    /// media.
    call: Option<(ToolKind, bool)>,
    /// A pending request's call's summary, after the request's own
    /// description (OpenSpec change `agents-air-extensions`, decision 6).
    call_summary: Option<SharedString>,
    /// A failure's buttons now (decision 7).
    actions: Vec<ShownAction>,
    /// An agent message drawn as a commentary step (OpenSpec change
    /// `agents-air-codex`, decision 4).
    commentary: bool,
    /// A subagent's start line or a message line as it is drawn now, or
    /// none for the entry that draws nothing (`agents-subagent-spawn-line`).
    line: Option<BlockBody>,
}

/// A pending permission request's description (OpenSpec change
/// `agents-air-extensions`, decision 6; open question 5): the agent's
/// reason for it, then ` · `, then its call's summary (`Reason: … · +12
/// −3`), either alone, or none.
pub fn permission_description(reason: Option<&str>, summary: Option<&SharedString>) -> Option<SharedString> {
    let reason = reason.filter(|reason| !reason.trim().is_empty()).map(|reason| SharedString::from(reason.to_string()));
    line_summary(reason.as_ref(), summary)
}

/// How a compaction's marker is drawn: running (a spinner and shimmer),
/// plain, or in the destructive tone when it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionTone {
    Running,
    Plain,
    Destructive,
}

/// A duration in milliseconds as the compaction line reads it: seconds to
/// a tenth, a whole number without its `.0` (`5.3 s`, `12 s`).
fn seconds(ms: u64) -> String {
    let tenths = (ms + 50) / 100;
    if tenths.is_multiple_of(10) { format!("{} s", tenths / 10) } else { format!("{}.{} s", tenths / 10, tenths % 10) }
}

/// A compaction's marker line and tone (OpenSpec change
/// `agents-air-extensions`, decision 11): `Compacting conversation…`
/// while it runs; `Conversation compacted`, then what the agent said of it
/// (a trigger other than manual, the tokens before and after in the
/// context badge's format, how long it took), each left out when unknown,
/// once done; `Compaction failed: ERROR`, destructive; `Compaction
/// cancelled`; a status Brindle doesn't know by its name.
pub fn compaction_line(status: &CompactionStatus, facts: &CompactionFacts, error: Option<&str>) -> (String, CompactionTone) {
    match status {
        CompactionStatus::InProgress => ("Compacting conversation\u{2026}".into(), CompactionTone::Running),
        CompactionStatus::Completed => {
            let mut words = vec!["Conversation compacted".to_string()];
            match &facts.trigger {
                Some(CompactionTrigger::Automatic) => words.push("automatic".into()),
                Some(CompactionTrigger::Idle) => words.push("idle".into()),
                Some(CompactionTrigger::Other { name }) => words.push(name.clone()),
                Some(CompactionTrigger::Manual) | None => {}
            }
            match (facts.before, facts.after) {
                (Some(before), Some(after)) => {
                    words.push(format!("{} \u{2192} {} tokens", super::super::usage::tokens(before), super::super::usage::tokens(after)));
                }
                (None, Some(after)) => words.push(format!("{} tokens", super::super::usage::tokens(after))),
                (Some(_), None) | (None, None) => {}
            }
            words.extend(facts.took_ms.map(seconds));
            (words.join(" \u{b7} "), CompactionTone::Plain)
        }
        CompactionStatus::Failed => match error.filter(|error| !error.trim().is_empty()) {
            Some(error) => (format!("Compaction failed: {error}"), CompactionTone::Destructive),
            None => ("Compaction failed".into(), CompactionTone::Destructive),
        },
        CompactionStatus::Cancelled => ("Compaction cancelled".into(), CompactionTone::Plain),
        CompactionStatus::Other { name } => (format!("Compaction {name}"), CompactionTone::Plain),
    }
}

/// Where a tool call or a permission request is drawn (OpenSpec change
/// `agents-ui-reference-gaps`, decision 2): a request stands in its call's
/// place while it waits, and once answered the call's line carries the
/// answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::agent::model) enum Place {
    /// Its own line.
    #[default]
    Own,
    /// Nothing: a call whose request `by` waits, or an answered request
    /// whose call `by` carries its answer.
    Hidden { by: EntryId },
    /// A call's line, with what its requests came to; or a request that a
    /// rule answered and whose call isn't held.
    Answered(Answers),
}

/// What a call's line says of its answered requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::agent::model) struct Answers {
    /// The newest one's answer, first in the line's description, unless rules
    /// gave it ([`answer_words`]).
    chosen: Option<SharedString>,
    /// Every rule that decided one of them, below the title ([`ruled_words`]).
    ruled: Option<SharedString>,
}

impl Place {
    /// What the line says of answered requests: nothing but where it is
    /// `Answered`.
    fn answers(self) -> Answers {
        match self {
            Place::Answered(answers) => answers,
            Place::Own | Place::Hidden { .. } => Answers::default(),
        }
    }
}

/// A tool call line's description: an answer's words, then the summary
/// (`Allow once · +12 −3`), either alone, or none.
pub fn line_summary(answer: Option<&SharedString>, summary: Option<&SharedString>) -> Option<SharedString> {
    match (answer, summary) {
        (Some(answer), Some(summary)) => Some(format!("{answer} · {summary}").into()),
        (Some(one), None) | (None, Some(one)) => Some(one.clone()),
        (None, None) => None,
    }
}

/// What a request the server answered itself says in an option's place
/// (OpenSpec change `agents-mcp-server`, decision 8). It names the one tool
/// it answers for, in Brindle's own words: the title beside it is the
/// agent's, which may change it to anything after the answer.
pub const ALLOWED_BY_BRINDLE: &str = "Brindle allowed send_files";

/// What a call's line says of its `answered` requests, oldest first: the
/// newest one's answer, as [`answer_words`] has it, and every rule that
/// decided one, whatever came later. Nobody looked when a rule decided, so the
/// line is the one sign of it, and an agent can ask again and take that back.
/// A rule without a name goes by its list's, which for the session's profile's
/// is `profile`.
fn answers(answered: &[&Entry], profile: &str) -> Answers {
    let mut rulings: Vec<&RuledBy> = Vec::new();
    for entry in answered {
        if let Entry::Permission { outcome: Some(PermissionOutcome::Ruled { by, .. }), .. } = entry {
            rulings.push(by);
        }
    }
    Answers {
        chosen: answered.last().and_then(|newest| answer_words(newest)),
        ruled: ruled_words(&rulings, profile).map(Into::into),
    }
}

/// What an answered permission request's call line says first: the chosen
/// option's name (its id when the request lists none by it), or
/// `Cancelled`; `None` for a request not answered, and for one that rules
/// answered, whose words stand below the title ([`ruled_words`]).
pub(super) fn answer_words(entry: &Entry) -> Option<SharedString> {
    let Entry::Permission { options, outcome: Some(outcome), .. } = entry else { return None };
    match outcome {
        PermissionOutcome::Selected { option } => Some(match options.iter().find(|own| own.id == *option) {
            Some(chosen) => chosen.name.clone().into(),
            None => option.clone().into(),
        }),
        PermissionOutcome::Cancelled => Some("Cancelled".into()),
        PermissionOutcome::AllowedByBrindle { .. } => Some(ALLOWED_BY_BRINDLE.into()),
        PermissionOutcome::Ruled { .. } => None,
    }
}

/// The entry relayed text `id` is nested under (decision 1): the newest
/// tool call, permission or thought after its turn's user message, else
/// that user message; `None` when neither is held before it (the turn's
/// prompt is above the page).
pub(in crate::agent::model) fn relayed_parent(entries: &[(EntryId, Entry)], id: EntryId) -> Option<EntryId> {
    let before = entries.partition_point(|(own, _)| *own < id);
    entries[..before].iter().rev().find_map(|(own, entry)| match entry {
        Entry::Tool { .. } | Entry::Permission { .. } | Entry::Question { .. } | Entry::Thought { .. } | Entry::User { .. } => {
            Some(*own)
        }
        Entry::Agent { .. } | Entry::Relayed { .. } | Entry::Notice { .. } | Entry::Failure(_) | Entry::Sent { .. } | Entry::Compaction { .. }
        | Entry::Subagent { .. } | Entry::SubagentMessage { .. } => None,
    })
}

/// A relayed text on one line: each run of line breaks a space, the ends
/// trimmed. The view cuts it with an ellipsis at the line's width.
pub fn relayed_line(text: &str) -> String {
    text.trim().split(['\r', '\n']).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
}

/// One item of the conversation's list: an entry, or one part of a message
/// (`part` counts from 0; `start` is its first byte in the entry's text;
/// `last` is the entry's last part, where its bubble ends).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub entry: EntryId,
    pub part: usize,
    pub start: usize,
    pub last: bool,
    pub body: BlockBody,
    /// Where it sits in a step group (OpenSpec change `agents-tool-steps`,
    /// decision 5).
    pub inset: Inset,
}

/// Where a block sits in a step group (OpenSpec change `agents-tool-steps`,
/// decision 5): outside one, or one of an open group's steps, its first
/// and last set apart from the summary above and what follows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Inset {
    #[default]
    None,
    Step { first: bool, last: bool },
}

/// How a step of a grouped run is drawn: the group's summary when it is
/// the group's first drawn step, whether the group is open, and its inset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct StepDraw {
    summary: Option<BlockBody>,
    open: bool,
    inset: Inset,
}

/// The step groups as they are now ([`ChatList::step_draws`]).
#[derive(Debug, Default)]
struct StepsNow {
    draws: BTreeMap<EntryId, StepDraw>,
    heads: BTreeMap<EntryId, (bool, SharedString)>,
    live: bool,
    /// Some drawn group's summary spins: its run is `Live` or `Stopping`,
    /// whatever holds it live.
    moving: bool,
    /// The commentary messages that are steps (OpenSpec change
    /// `agents-air-codex`, decision 4).
    commentary: BTreeSet<EntryId>,
}

/// A change to the conversation's list, as the view's list state takes
/// it: the items in `range` replaced by `count` new ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Splice {
    pub range: Range<usize>,
    pub count: usize,
}

/// An item of the list after the blocks: the working row, or one of the
/// startup block's steps (OpenSpec change `agents-fast-start`, decision 8).
/// They never show together: the working row needs a ready agent, the steps
/// a starting one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TailItem {
    Working,
    Step(Step, StepState),
    /// A subagent's pending request, after the main conversation's last
    /// entry (OpenSpec change `agents-breadcrumb-menus`, decision 4): its
    /// subagent and entry, and how many times it changed, so a changed one
    /// is drawn again.
    Ask { thread: ThreadId, entry: EntryId, rev: u32 },
}

/// The list's change for the items after the model's `len` blocks (the
/// working row, OpenSpec change `agents-zone-attention` decision 2; the
/// startup steps): what the list held (`before`) against what it should
/// (`after`). An item that appears is inserted, one that goes is removed,
/// one whose kind or state changed is replaced from the first change on,
/// and nothing is spliced when only the words of a row changed.
/// `ChatModel::finish` puts it after the blocks' splices, which all fall
/// within the blocks (`agents-zone-focus-and-scroll`, decision 5).
pub(super) fn tail_splice(before: &[TailItem], after: &[TailItem], len: usize) -> Option<Splice> {
    let same = before.iter().zip(after).take_while(|(old, new)| old == new).count();
    (same < before.len() || same < after.len())
        .then(|| Splice { range: len + same..len + before.len(), count: after.len() - same })
}

fn is_allow(kind: PermissionKind) -> bool {
    match kind {
        PermissionKind::AllowOnce | PermissionKind::AllowAlways => true,
        PermissionKind::RejectOnce | PermissionKind::RejectAlways => false,
    }
}

/// A permission request's buttons: reject kinds first, then allow kinds,
/// each in the agent's order (OpenSpec change `agents-zone-attention`,
/// decision 4), so the keyboard reaches the safe answer first.
pub(in crate::agent::model) fn buttons(options: &[PermissionOption]) -> Vec<PermissionButton> {
    let reject = options.iter().filter(|o| !is_allow(o.kind));
    let allow = options.iter().filter(|o| is_allow(o.kind));
    reject
        .chain(allow)
        .map(|o| PermissionButton { id: o.id.clone().into(), name: asked::written_out(&o.name).into(), kind: o.kind, cut: o.cut })
        .collect()
}

/// The block user message `id` is drawn as (OpenSpec change
/// `agents-user-bubble-one-part`, decision 1): its whole text as sent, its
/// blank lines kept, or its start when it is long ([`user_trim`]), then its
/// attachments' rows. One bubble whatever its size.
pub(super) fn user_block(id: EntryId, text: &str, attachments: &[Attachment], rows: &[AttachedState]) -> Block {
    let shown = user_trim(text);
    let kept = match shown {
        UserShown::Whole => text,
        // A cut at a line break shows no blank line after its last line.
        UserShown::Trimmed { end, .. } => text[..end].strip_suffix('\n').unwrap_or(&text[..end]),
    };
    let (drawn, chips) = place_chips(kept, attachments);
    let attached = attachments
        .iter()
        .enumerate()
        .filter(|(index, _)| !chips.iter().any(|chip| chip.index == *index))
        .map(|(index, attachment)| AttachedRow {
            index,
            attachment: attachment.clone(),
            state: rows.get(index).cloned().unwrap_or(AttachedState::Closed),
        })
        .collect();
    Block {
        entry: id,
        part: 0,
        start: 0,
        last: true,
        body: BlockBody::UserText { text: drawn, shown, attached, chips },
        inset: Inset::None,
    }
}

/// `text`, the part of a user message its bubble shows, with a
/// [`TOKEN_CHAR`] at the place of each attachment that has one in it, and
/// those attachments as chips in the order of their characters (by place,
/// then by position in the list). An attachment whose place the text doesn't
/// reach (cut by the trim, or past it) has no chip, and stays a row. Text
/// that holds a token character of its own, which a chip would take for its
/// own, shows U+FFFD there when there are chips.
pub fn place_chips(text: &str, attachments: &[Attachment]) -> (SharedString, Vec<PlacedChip>) {
    let mut placed: Vec<(usize, usize)> = attachments
        .iter()
        .enumerate()
        .filter_map(|(index, attachment)| {
            let at = usize::try_from(attachment.at()?).ok()?;
            (at <= text.len() && text.is_char_boundary(at)).then_some((at, index))
        })
        .collect();
    if placed.is_empty() {
        return (text.to_string().into(), Vec::new());
    }
    placed.sort();
    let mut drawn = String::with_capacity(text.len() + placed.len() * TOKEN_CHAR.len_utf8());
    let mut from = 0;
    for (at, _) in &placed {
        drawn.push_str(&text[from..*at].replace(TOKEN_CHAR, "\u{FFFD}"));
        drawn.push(TOKEN_CHAR);
        from = *at;
    }
    drawn.push_str(&text[from..].replace(TOKEN_CHAR, "\u{FFFD}"));
    let chips = placed
        .into_iter()
        .map(|(_, index)| PlacedChip { index, label: placed_label(&attachments[index]).into() })
        .collect();
    (drawn.into(), chips)
}

/// A user message's `text` with each placed attachment's label in its
/// place, as a copy of the whole message gives it.
pub fn labelled_text(text: &str, attachments: &[Attachment]) -> String {
    let (drawn, chips) = place_chips(text, attachments);
    let mut labels = chips.iter().map(|chip| chip.label.as_ref());
    let mut out = String::with_capacity(drawn.len());
    for piece in drawn.split_inclusive(TOKEN_CHAR) {
        match piece.strip_suffix(TOKEN_CHAR) {
            Some(before) => {
                out.push_str(before);
                out.push_str(labels.next().unwrap_or_default());
            }
            None => out.push_str(piece),
        }
    }
    out
}

/// The block that stands for user message `id`'s whole text in the zone's
/// sheet (OpenSpec change `agents-user-bubble-one-part`, decision 6), which
/// a selection there reads as the conversation's blocks are read; `None`
/// when `whole` (the list's held sheet message) isn't `id`'s. It shares the
/// text, so a press or a drag on a pasted megabyte copies nothing.
pub(super) fn sheet_block(whole: Option<&(EntryId, SharedString)>, id: EntryId) -> Option<Block> {
    let (_, text) = whole.filter(|(held, _)| *held == id)?;
    Some(Block {
        entry: id,
        part: 0,
        start: 0,
        last: true,
        body: BlockBody::UserText { text: text.clone(), shown: UserShown::Whole, attached: Vec::new(), chips: Vec::new() },
        inset: Inset::None,
    })
}

/// The blocks an entry is drawn as: one for a user message
/// ([`user_block`]), one per rendered part of an agent message
/// (`rendered`), else one; a thought holds its `rendered` blocks and is
/// drawn open when `thought_open`.
pub(in crate::agent::model) fn blocks_of(id: EntryId, entry: &Entry, rendered: &[Part], thought_open: bool, draw: ToolDraw) -> Vec<Block> {
    let one = |body| vec![Block { entry: id, part: 0, start: 0, last: true, body, inset: Inset::None }];
    match entry {
        Entry::User { text, attachments, .. } => vec![user_block(id, text, attachments, &draw.rows)],
        // A commentary step: one line (OpenSpec change `agents-air-codex`,
        // decision 4).
        Entry::Agent { text, .. } if draw.commentary => one(BlockBody::Commentary { line: relayed_line(text).into() }),
        Entry::Agent { .. } => rendered
            .iter()
            .enumerate()
            .map(|(i, part)| Block {
                entry: id,
                part: i,
                start: part.range.start,
                last: i + 1 == rendered.len(),
                body: BlockBody::AgentPart { block: part.block.clone(), continues: part.continues },
                inset: Inset::None,
            })
            .collect(),
        Entry::Relayed { text } => one(BlockBody::Relayed { line: relayed_line(text).into(), after: draw.after }),
        Entry::Thought { .. } => {
            let blocks = rendered.iter().map(|part| part.block.clone()).collect();
            one(BlockBody::Thought { blocks, open: thought_open })
        }
        Entry::Tool { .. } | Entry::Permission { .. } if matches!(draw.place, Place::Hidden { .. }) => Vec::new(),
        Entry::Tool { kind, status, .. } => {
            let Answers { chosen, ruled } = draw.place.answers();
            let state = draw.state.unwrap_or(RowState::Nothing);
            let review = tool::review(entry);
            one(BlockBody::Tool {
                kind: *kind,
                title: tool::line_title(entry).into(),
                hint: tool::hint_icon(entry),
                status: *status,
                summary: review.as_ref().map(tool::review_words).or_else(|| tool::summary(entry)),
                review: review.is_some(),
                exit_failed: tool::last_exit_failed(entry),
                state,
                answer: chosen,
                ruled,
            })
        }
        Entry::Permission { title, options, outcome, description, asks, .. } => one(BlockBody::Permission {
            by_hand: asks.as_ref().filter(|_| outcome.is_none()).and_then(|asked| asked.by_hand.clone()).map(Box::new),
            title: asked::written_out(title).into(),
            says: draw.says,
            directory: draw.directory,
            parameters: draw.parameters,
            spoken: draw.spoken,
            description: if outcome.is_none() {
                permission_description(description.as_deref(), draw.call_summary.as_ref()).map(|words| asked::written_out(&words).into())
            } else {
                None
            },
            options: buttons(options),
            outcome: outcome.clone(),
            ruled: draw.place.answers().ruled,
            detail: if outcome.is_none() { draw.detail.into() } else { Arc::from([]) },
            shows: if outcome.is_none() { draw.shows } else { None },
            call: if outcome.is_none() { draw.call } else { None },
            subject: if outcome.is_none() { draw.subject } else { None },
        }),
        Entry::Notice { level, text, .. } => one(BlockBody::Notice { level: *level, text: text.clone().into() }),
        // A question's card while it waits, its summary row once answered
        // (OpenSpec change `agents-form-elicitation`, decision 10).
        Entry::Question { message, form, outcome, .. } => one(BlockBody::Question {
            message: message.clone().into(),
            summary: outcome.as_ref().map(|outcome| question::summary_words(&question::summary(form, outcome)).into()),
        }),
        Entry::Failure(failure) => one(BlockBody::Failure {
            severity: failure.severity,
            title: failure.title.clone().into(),
            details: failure.details.clone().map(Into::into),
            actions: draw.actions,
        }),
        Entry::Compaction { status, facts, error, summary, .. } => {
            let (line, tone) = compaction_line(status, facts, error.as_deref());
            one(BlockBody::Compaction { line: line.into(), tone, summary: !summary.is_empty() })
        }
        // Its rows are the view's, which knows where the agent runs.
        Entry::Sent { caption, files } => {
            one(BlockBody::Sent { caption: caption.clone().map(Into::into), files: Arc::new(files.clone()) })
        }
        // Decided with the records as they are now ([`ChatList::line_draw`]).
        Entry::Subagent { .. } | Entry::SubagentMessage { .. } => draw.line.into_iter().flat_map(one).collect(),
    }
}

/// An agent message's or thought's text rendered ([`markdown::render`]),
/// and whether the renderer panicked, when its text is shown as one plain
/// paragraph instead; `None` for the entries that aren't Markdown.
pub(in crate::agent::model) fn render_entry(entry: &Entry) -> Option<(Vec<Part>, bool)> {
    // A thought is one list item (a collapsible can't span items), so its
    // long tables and lists stay whole.
    // An agent message's citations are placed in it (OpenSpec change
    // `agents-ui-reference-gaps`, decision 3).
    let (text, citations, whole): (&String, &[Citation], bool) = match entry {
        Entry::Agent { text, citations, .. } => (text, citations, false),
        Entry::Thought { text } => (text, &[], true),
        // A compaction's summary shows in its sheet as plain text, never in
        // the list.
        Entry::User { .. }
        | Entry::Relayed { .. }
        | Entry::Tool { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
        | Entry::Compaction { .. } => return None,
    };
    let render = || if whole { markdown::render_whole(text) } else { markdown::render_cited(text, citations) };
    Some(match std::panic::catch_unwind(render) {
        Ok(parts) => (parts, false),
        Err(_) => {
            let block = RichBlock::Paragraph(Inline::plain(text.clone()));
            (vec![Part::plain(0..text.len(), block)], true)
        }
    })
}

impl ChatList {
    /// The conversation list's items: the blocks, then the working row
    /// while it shows (OpenSpec change `agents-zone-focus-and-scroll`,
    /// decision 5).
    pub(in crate::agent::model) fn item_count(&self, context: &Context) -> usize {
        self.blocks.len() + self.tail_now(context).len()
    }

    /// The items after the blocks as they should be now: the subagents'
    /// requests, then the working row, or the startup block's steps.
    pub(in crate::agent::model) fn tail_now(&self, context: &Context) -> Vec<TailItem> {
        // The subagents' requests come first, oldest first (decision 4);
        // the main turn may run on, so its working row comes after them.
        let mut tail: Vec<TailItem> =
            context.asked.iter().map(|row| TailItem::Ask { thread: row.thread, entry: row.entry, rev: row.rev }).collect();
        // A live step group's summary stands for the working row (OpenSpec
        // change `agents-tool-steps`, decision 3).
        if context.working(self.facts.asks()).is_some() {
            if !self.steps_live {
                tail.push(TailItem::Working);
            }
            return tail;
        }
        tail.extend(context.startup().iter().map(|row| TailItem::Step(row.step, row.state)));
        tail
    }

    /// Draws entry `id` again, splicing only the blocks that differ (a
    /// common start and end kept).
    pub(in crate::agent::model) fn redraw(&mut self, id: EntryId, context: &Context) -> Option<Splice> {
        let index = self.entries.binary_search_by_key(&id, |(own, _)| *own).ok()?;
        let entry = &self.entries[index].1;
        let fresh = self.draw_entry(id, entry, self.thought_open(id), context);
        let range = self.entry_blocks(id);
        self.splice_entry(range, fresh)
    }

    /// Replaces the blocks in `range` (one entry's) with `fresh`, splicing
    /// only those that differ.
    pub(super) fn splice_entry(&mut self, range: Range<usize>, fresh: Vec<Block>) -> Option<Splice> {
        let old = &self.blocks[range.clone()];
        let head = old.iter().zip(&fresh).take_while(|(old, new)| old == new).count();
        if head == old.len() && head == fresh.len() {
            return None;
        }
        let room = old.len().min(fresh.len()) - head;
        let tail = old.iter().rev().zip(fresh.iter().rev()).take(room).take_while(|(old, new)| old == new).count();
        let range = range.start + head..range.end - tail;
        let new: Vec<Block> = fresh[head..fresh.len() - tail].to_vec();
        let count = new.len();
        self.blocks.splice(range.clone(), new);
        Some(Splice { range, count })
    }

    /// How tool entry `id`'s row is drawn now.
    pub(in crate::agent::model) fn tool_state(&self, id: EntryId, entry: &Entry) -> RowState {
        let Entry::Tool { .. } = entry else { return RowState::Nothing };
        tool::row_state(entry, self.facts.shown_by_permission(id))
    }

    /// `parts` of tool entry `id` as drawn, its text items rendered.
    fn shown(&self, id: EntryId, parts: Vec<DetailPart>) -> Vec<ShownPart> {
        parts
            .into_iter()
            .map(|part| {
                let text = match &part {
                    DetailPart::Text { item } => self.texts.get(&(id, *item)).cloned().unwrap_or_else(|| Arc::from([])),
                    DetailPart::Title { .. }
                    | DetailPart::Report { .. }
                    | DetailPart::Diff { .. }
                    | DetailPart::Output { .. }
                    | DetailPart::Locations { .. }
                    | DetailPart::Raw { .. }
                    | DetailPart::Input { .. }
                    | DetailPart::InputLength { .. }
                    | DetailPart::FromRequest { .. }
                    | DetailPart::Mark { .. } => Arc::from([]),
                };
                ShownPart { entry: id, part, text }
            })
            .collect()
    }

    /// What tool entry or permission `id` shows beyond itself.
    fn tool_draw(&self, id: EntryId, entry: &Entry, context: &Context) -> ToolDraw {
        match entry {
            Entry::Tool { .. } => {
                ToolDraw { state: Some(self.tool_state(id, entry)), place: self.place(id, entry), ..ToolDraw::default() }
            }
            Entry::Permission { call: named, title, description, asks, .. } => {
                let place = self.place(id, entry);
                let Some(pending) = self.facts.pending.get(&id) else {
                    return ToolDraw { place, ..ToolDraw::default() };
                };
                let shown = pending.tool.and_then(|tool| Some((tool, self.held(tool)?)));
                let request = asked::request(Pending {
                    heading: Heading::Title,
                    title,
                    description: description.as_deref(),
                    asks: asks.as_ref(),
                    call: Call::of(named.as_deref(), shown.map(|(_, entry)| entry)),
                });
                let detail = self.shown(shown.map_or(id, |(tool, _)| tool), request.parts);
                let draw = ToolDraw {
                    detail,
                    says: request.says,
                    directory: request.directory,
                    parameters: request.parameters,
                    spoken: request.spoken,
                    subject: request.subject,
                    place,
                    ..ToolDraw::default()
                };
                let Some((tool, tool_entry)) = shown else { return draw };
                let call = match tool_entry {
                    Entry::Tool { kind, .. } => Some((*kind, tool::review(tool_entry).is_some())),
                    Entry::User { .. }
                    | Entry::Agent { .. }
                    | Entry::Thought { .. }
                    | Entry::Relayed { .. }
                    | Entry::Permission { .. }
                    | Entry::Question { .. }
                    | Entry::Notice { .. }
                    | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                    | Entry::Compaction { .. } => None,
                };
                let call_summary = tool::review(tool_entry).as_ref().map(tool::review_words).or_else(|| tool::summary(tool_entry));
                ToolDraw { shows: Some(tool), call, call_summary, ..draw }
            }
            Entry::Failure(_) => ToolDraw { actions: shown_actions(id, &self.entries, context.zone()), ..ToolDraw::default() },
            Entry::User { attachments, .. } => ToolDraw {
                rows: (0..attachments.len()).map(|index| self.row_state(id, index).clone()).collect(),
                ..ToolDraw::default()
            },
            Entry::Relayed { .. } => ToolDraw { after: relayed_parent(&self.entries, id), ..ToolDraw::default() },
            Entry::Agent { .. } => ToolDraw { commentary: self.commentary_steps.contains(&id), ..ToolDraw::default() },
            Entry::Subagent { .. } | Entry::SubagentMessage { .. } => {
                ToolDraw { line: self.line_draw(entry, context), ..ToolDraw::default() }
            }
            Entry::Thought { .. }
            | Entry::Notice { .. }
            | Entry::Compaction { .. }
            | Entry::Question { .. }
            | Entry::Sent { .. } => ToolDraw::default(),
        }
    }

    /// What a subagent's start entry or message entry draws now
    /// (`agents-subagent-spawn-line`, decisions 4 and 6): its line, or none
    /// for a start entry whose subagent a call is linked to, and for either
    /// whose subagent no record names. Read from the records as they are,
    /// so a record's change is a redraw of these entries
    /// ([`ChatList::background_moved`]).
    pub(in crate::agent::model) fn line_draw(&self, entry: &Entry, context: &Context) -> Option<BlockBody> {
        match entry {
            Entry::Subagent { thread } => match tool::spawn_line(context.thread, *thread, context.children, context.reports()) {
                SpawnLine::Shown { thread, name, task, status, description } => {
                    Some(BlockBody::Subagent { thread, name, task, status, description })
                }
                SpawnLine::Linked | SpawnLine::Unknown => None,
            },
            Entry::SubagentMessage { thread, task } => {
                let MessageLine { thread, name, task } = tool::message_line(*thread, task.as_deref(), context.children)?;
                Some(BlockBody::SubagentMessage { thread, name, task })
            }
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_)
            | Entry::Sent { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// Whether subagent entry `entry` draws a line, as [`Self::line_draw`]
    /// says, without building it.
    fn line_shows(&self, entry: &Entry, context: &Context) -> bool {
        match entry {
            Entry::Subagent { thread } => tool::spawn_shown(context.thread, *thread, context.children),
            Entry::SubagentMessage { thread, .. } => tool::message_shown(*thread, context.children),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_)
            | Entry::Sent { .. }
            | Entry::Compaction { .. } => false,
        }
    }

    /// The Messaged line tool entry `call` is drawn as (OpenSpec change
    /// `agents-messaged-line-from-call`, decision 4): when it says it
    /// messaged a subagent that a record names, and it completed. The
    /// call's own line is drawn otherwise, as nothing says that the message
    /// was sent: while it is at work or waits for approval, when its turn
    /// or the session ended first, when it failed, and when its newest
    /// request was refused or cancelled.
    pub(in crate::agent::model) fn call_message(&self, call: EntryId, children: &[Child]) -> Option<MessageLine> {
        let Entry::Tool { hint: Some(ToolHint::Message { thread, text }), status: ToolStatus::Completed, .. } = self.held(call)? else {
            return None;
        };
        let refused = |entry: &Entry| {
            matches!(entry, Entry::Permission { options, outcome: Some(outcome), .. } if outcome.refused(options))
        };
        if self.facts.answers_of(call).last().and_then(|request| self.held(request)).is_some_and(refused) {
            return None;
        }
        tool::message_line(*thread, Some(text), children)
    }

    /// Where tool call or permission request `id` is drawn now (decision
    /// 2): a call a pending request shows or a waiting question stands in
    /// for is hidden, as is an answered request whose call is held; a
    /// call's line carries the words of its answered requests ([`answers`]).
    pub(in crate::agent::model) fn place(&self, id: EntryId, entry: &Entry) -> Place {
        match entry {
            Entry::Tool { .. } => {
                if let Some(by) = self.facts.showing(id).first() {
                    return Place::Hidden { by: *by };
                }
                // A waiting question's card stands in for its call
                // (`agents-form-elicitation`, decision 9).
                if let Some(by) = self.facts.question_for(id) {
                    return Place::Hidden { by };
                }
                let answered: Vec<&Entry> = self.facts.answers_of(id).filter_map(|permission| self.held(permission)).collect();
                match answers(&answered, &self.profile) {
                    Answers { chosen: None, ruled: None } => Place::Own,
                    said => Place::Answered(said),
                }
            }
            Entry::Permission { outcome: Some(outcome), .. } => match (self.facts.answered.get(&id), outcome) {
                (Some(tool), _) if self.held(*tool).is_some() => Place::Hidden { by: *tool },
                // A row of its own names the rule too: it isn't an option.
                (Some(_) | None, PermissionOutcome::Ruled { .. }) => Place::Answered(answers(&[entry], &self.profile)),
                (
                    Some(_) | None,
                    PermissionOutcome::Selected { .. } | PermissionOutcome::Cancelled | PermissionOutcome::AllowedByBrindle { .. },
                ) => Place::Own,
            },
            Entry::Permission { outcome: None, .. }
            | Entry::Question { .. }
            | Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => Place::Own,
        }
    }

    /// Held entry `id`.
    pub(in crate::agent::model) fn held(&self, id: EntryId) -> Option<&Entry> {
        let index = self.entries.binary_search_by_key(&id, |(own, _)| *own).ok()?;
        Some(&self.entries[index].1)
    }

    /// Redraws each of `rows`' tool rows whose state isn't the one drawn,
    /// and each permission among them whose shown tool entry changed (a
    /// turn's end, a user message, a permission answered or added). A change names the rows it can move (OpenSpec
    /// change `agents-absorb-cost`, decision 7); the rest can't have.
    pub(super) fn refresh_rows(&mut self, rows: Rows, context: &Context) -> Vec<Splice> {
        let ids: Vec<EntryId> = match rows {
            Rows::All => self.entries.iter().map(|(id, _)| *id).collect(),
            Rows::Only(ids) => ids.into_iter().collect(),
        };
        // The calls that became, or stopped being, a Messaged line: their
        // rows change height whatever their blocks say.
        let flips: Vec<(EntryId, bool)> = ids
            .iter()
            .filter(|id| matches!(self.held(**id), Some(Entry::Tool { .. })))
            .filter_map(|id| {
                let now = self.call_message(*id, context.children).is_some();
                (now != self.messaged_drawn.contains(id)).then_some((*id, now))
            })
            .collect();
        for (id, now) in &flips {
            if *now {
                self.messaged_drawn.insert(*id);
            } else {
                self.messaged_drawn.remove(id);
            }
        }
        let stale: Vec<EntryId> = ids
            .into_iter()
            .filter_map(|id| self.held(id).map(|entry| (id, entry)))
            .filter(|(id, entry)| {
                // A closed step group's steps draw nothing whatever their
                // state; opening the group draws them as they are.
                if self.steps.get(id).is_some_and(|step| !step.open) {
                    return false;
                }
                // A subagent's line stands as its records say now: drawn
                // or not, and what it says (`agents-subagent-spawn-line`).
                if matches!(entry, Entry::Subagent { .. } | Entry::SubagentMessage { .. }) {
                    return self.own_block(*id).map(|(_, body)| body) != self.line_draw(entry, context).as_ref();
                }
                let drawn = self.own_block(*id).map(|(_, body)| body);
                let place = self.place(*id, entry);
                if drawn.is_none() != matches!(place, Place::Hidden { .. }) {
                    // Hidden and drawn, or shown and not (decision 2).
                    return matches!(entry, Entry::Tool { .. } | Entry::Permission { .. });
                }
                match (entry, drawn) {
                    (Entry::Tool { .. }, Some(BlockBody::Tool { state, answer, ruled, .. })) => {
                        let wanted = place.answers();
                        *state != self.tool_state(*id, entry) || (answer, ruled) != (&wanted.chosen, &wanted.ruled)
                    }
                    (Entry::Permission { outcome: None, .. }, Some(BlockBody::Permission { shows, .. })) => {
                        *shows != self.facts.pending.get(id).and_then(|pending| pending.tool)
                    }
                    (
                        Entry::Tool { .. }
                        | Entry::Permission { .. }
                        | Entry::Question { .. }
                        | Entry::User { .. }
                        | Entry::Agent { .. }
                        | Entry::Thought { .. } | Entry::Relayed { .. }
                        | Entry::Notice { .. }
                        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                        | Entry::Compaction { .. },
                        _,
                    ) => false,
                }
            })
            .map(|(id, _)| id)
            .collect();
        let mut splices: Vec<Splice> = stale.iter().filter_map(|id| self.redraw(*id, context)).collect();
        for (id, _) in flips {
            let range = self.entry_blocks(id);
            if !range.is_empty() && !stale.contains(&id) {
                splices.push(Splice { count: range.len(), range });
            }
        }
        splices
    }

    /// Redraws each failure alert whose drawn buttons aren't the ones it
    /// shows now (OpenSpec change `agents-air-extensions`, decision 7): a
    /// turn starting or ending, the agent's state, or a newer failure moves
    /// them.
    pub(super) fn refresh_failures(&mut self, context: &Context) -> Vec<Splice> {
        let zone = context.zone();
        let stale: Vec<EntryId> = self
            .facts
            .failures
            .iter()
            .copied()
            .filter(|id| {
                let range = self.entry_blocks(*id);
                match self.blocks.get(range.start).filter(|block| block.entry == *id).map(|block| &block.body) {
                    Some(BlockBody::Failure { actions, .. }) => *actions != shown_actions(*id, &self.entries, zone),
                    Some(_) | None => false,
                }
            })
            .collect();
        stale.into_iter().filter_map(|id| self.redraw(id, context)).collect()
    }

    /// Compaction entry `entry`'s summary, for its sheet; `None` when it
    /// has none.
    pub(in crate::agent::model) fn compaction_summary(&self, entry: EntryId) -> Option<&str> {
        match self.held(entry)? {
            Entry::Compaction { summary, .. } => Some(summary.as_str()).filter(|summary| !summary.is_empty()),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. } => None,
        }
    }

    /// Diff item `item` of tool entry `entry`, whole (a block draws all or
    /// the first lines of it; the highlighter reads all).
    pub(in crate::agent::model) fn tool_change(&self, entry: EntryId, item: usize) -> Option<&FileChange> {
        tool::change(self.held(entry)?, item)
    }

    /// What content item `item` of tool entry `entry` copies.
    pub(super) fn tool_copy_text(&self, entry: EntryId, item: usize) -> Option<String> {
        match self.held(entry)? {
            Entry::Tool { content, .. } => content.get(item).map(tool::copy_text),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// Tool entry `entry`'s sheet (OpenSpec change `agents-ui-reference-gaps`,
    /// decision 5): its title, in the code family for a command, the
    /// summary (else the kind's word) and its whole detail as drawn. A
    /// background task's call says what `task` says first, in the kind
    /// word's place (`agents-breadcrumb-menus`).
    pub(super) fn tool_sheet(&self, entry: EntryId, task: Option<String>) -> Option<ToolSheet> {
        let held = self.held(entry)?;
        let Entry::Tool { title, kind, content, .. } = held else { return None };
        let summary = tool::review(held).as_ref().map(tool::review_words).or_else(|| tool::summary(held));
        let description = match (task, summary) {
            (Some(task), Some(summary)) => Some(format!("{task} · {summary}").into()),
            (Some(task), None) => Some(task.into()),
            (None, Some(summary)) => Some(summary),
            (None, None) => super::super::attention::kind_word(*kind).map(SharedString::from),
        };
        // A pending request's `Show all` opens it: written out as the
        // request is (`agents-permission-command`).
        let (title, description, parts) = if self.facts.shown_by_permission(entry) {
            let parts = tool::sheet_detail(held).into_iter().map(|part| asked::spelled_text(part, content)).collect();
            (asked::written_out(title), description.map(|words: SharedString| asked::written_out(&words).into()), parts)
        } else {
            (title.clone(), description, tool::sheet_detail(held))
        };
        Some(ToolSheet {
            title: title.into(),
            command: matches!(kind, ToolKind::Execute),
            description,
            parts: self.shown(entry, parts),
        })
    }

    /// Commentary `entry`'s whole text, for its sheet (OpenSpec change
    /// `agents-air-codex`, decision 4).
    pub(super) fn commentary_text(&self, entry: EntryId) -> Option<&str> {
        match self.held(entry)? {
            Entry::Agent { text, phase: Some(MessagePhase::Commentary), .. } => Some(text),
            Entry::Agent { .. }
            | Entry::User { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// Relayed entry `entry`'s whole text, for its sheet (G18).
    pub(super) fn relayed_text(&self, entry: EntryId) -> Option<&str> {
        match self.held(entry)? {
            Entry::Relayed { text } => Some(text),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// Keeps entry `id`'s rendered parts (`None`: it has none), logging the
    /// renderer's first panic.
    pub(super) fn keep_render(&mut self, id: EntryId, render: Option<(Vec<Part>, bool)>) {
        match render {
            Some((parts, panicked)) => {
                if panicked && !self.render_failed {
                    self.render_failed = true;
                    log::warn!("the Markdown renderer panicked on agent entry {id}; showing its text plain");
                }
                self.rendered.insert(id, parts);
            }
            None => {
                self.rendered.remove(&id);
            }
        }
    }

    /// The blocks entry `id` is drawn as, from its cached parts.
    pub(in crate::agent::model) fn draw_entry(&self, id: EntryId, entry: &Entry, thought_open: bool, context: &Context) -> Vec<Block> {
        if context.hides(entry) {
            return Vec::new();
        }
        let draw = self.tool_draw(id, entry, context);
        let mut blocks = blocks_of(id, entry, self.rendered.get(&id).map_or(&[][..], Vec::as_slice), thought_open, draw);
        // A grouped step (OpenSpec change `agents-tool-steps`, decision 2):
        // the group's summary before its first step, no blocks while the
        // group is closed, else inset.
        let Some(step) = self.steps.get(&id) else { return blocks };
        if step.open {
            for block in &mut blocks {
                block.inset = step.inset;
            }
        } else {
            blocks.clear();
        }
        let summary =
            step.summary.clone().map(|body| Block { entry: id, part: 0, start: 0, last: true, body, inset: Inset::None });
        summary.into_iter().chain(blocks).collect()
    }

    /// Entry `id`'s own first block, past the step group's summary it may
    /// draw first, and its index.
    pub(in crate::agent::model) fn own_block(&self, id: EntryId) -> Option<(usize, &BlockBody)> {
        let range = self.entry_blocks(id);
        let start = range.start;
        self.blocks[range]
            .iter()
            .enumerate()
            .find(|(_, block)| !matches!(block.body, BlockBody::Steps { .. }))
            .map(|(index, block)| (start + index, &block.body))
    }

    /// What entry `id` is to a run of steps (OpenSpec change
    /// `agents-tool-steps`, decision 1): a tool call, permission request,
    /// question, thought or relayed text is a step, drawn unless its place
    /// is hidden, pending while a request or question waits; a notice the
    /// transcript level hides
    /// is passed over; anything else ends a run.
    /// A commentary message is a step when `commentary` holds it (OpenSpec
    /// change `agents-air-codex`, decision 4).
    fn step_role(&self, id: EntryId, entry: &Entry, commentary: &BTreeSet<EntryId>, context: &Context) -> Role {
        match entry {
            Entry::Tool { .. } | Entry::Permission { .. } => Role::Step {
                drawn: !matches!(self.place(id, entry), Place::Hidden { .. }),
                pending: self.facts.pending.contains_key(&id).then_some(Ask::Permission),
            },
            Entry::Thought { .. } | Entry::Relayed { .. } => Role::Step { drawn: true, pending: None },
            Entry::Agent { .. } if commentary.contains(&id) => Role::Step { drawn: true, pending: None },
            // A question is a step, as a permission request is, pending
            // while it waits (`agents-form-elicitation`, decision 9).
            Entry::Question { .. } => {
                Role::Step { drawn: true, pending: self.facts.questions.contains_key(&id).then_some(Ask::Question) }
            }
            Entry::Notice { .. } if context.hides(entry) => Role::Skip,
            // A subagent's line is a step while it is drawn; one that draws
            // nothing (a call is linked, no record) is passed over (`agents-subagent-spawn-line`,
            // decisions 4 and 8).
            Entry::Subagent { .. } | Entry::SubagentMessage { .. } if self.line_shows(entry, context) => {
                Role::Step { drawn: true, pending: None }
            }
            Entry::Subagent { .. } | Entry::SubagentMessage { .. } => Role::Skip,
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. }
            | Entry::Compaction { .. } => Role::Cut,
        }
    }

    /// What the turn is doing for the newest run (decision 3): working or
    /// stopping while the working row shows, working while a request
    /// blocks it, else over.
    fn steps_turn(&self, context: &Context) -> Live {
        match context.working(self.facts.asks()) {
            Some(WorkingRow::Working | WorkingRow::Agent { .. } | WorkingRow::Task { .. }) => Live::Working,
            Some(WorkingRow::Stopping) => Live::Stopping,
            None => {
                let session = context.session;
                let ready = matches!(session.phase(), AgentPhase::Live(AgentState::Ready { .. }))
                    && session.life() == SessionLife::Open;
                if ready && matches!(session.turn(), TurnState::Blocked) { Live::Working } else { Live::Over }
            }
        }
    }

    /// How each grouped step is drawn now, the groups' heads, and whether
    /// the newest group is live.
    fn step_draws(&self, context: &Context) -> StepsNow {
        let live = self.steps_turn(context);
        let commentary = steps::commentary_steps(&self.entries, live, |_, entry| context.hides(entry));
        let runs = steps::step_runs(
            &self.entries,
            |id, entry| self.step_role(id, entry, &commentary, context),
            live,
            |id| {
                context.child_runs(id)
                    || matches!(self.held(id), Some(Entry::Subagent { thread })
                        if context.reports() && tool::spawn_runs(context.thread, *thread, context.children))
            },
            |id| self.call_message(id, context.children).is_some(),
        );
        let mut now = StepsNow { commentary, ..StepsNow::default() };
        // The agent's own turn's summary reads as its working row does
        // (`agents-form-elicitation`, decision 14).
        let agent_row = context.working(self.facts.asks()).filter(WorkingRow::agents_own);
        for run in runs.iter().filter(|run| run.grouped()) {
            // AI Elements' `open ?? running`, held open while a request or
            // a question in it waits.
            let open = run.pending.is_some() || self.steps_toggled.get(&run.key).copied().unwrap_or(run.state.live());
            now.live |= run.turn;
            now.moving |= matches!(run.state, steps::RunState::Live | steps::RunState::Stopping);
            let (title, description, tone) = steps::summary(run.state);
            let title: SharedString = match (&agent_row, run.state) {
                (Some(row), steps::RunState::Live) if run.turn => row.text(),
                (Some(_) | None, _) => title.into(),
            };
            now.heads.insert(run.key, (open, title.clone()));
            let body = BlockBody::Steps { title, description: description.map(Into::into), tone, open, key: run.key };
            let (first, last) = (run.drawn.first(), run.drawn.last());
            for id in &run.members {
                let host = Some(id) == first;
                let inset = Inset::Step { first: host, last: Some(id) == last };
                now.draws.insert(*id, StepDraw { summary: host.then(|| body.clone()), open, inset });
            }
        }
        now
    }

    /// Takes the groups as they are now, for a draw of every entry.
    pub(super) fn take_steps(&mut self, context: &Context) {
        let now = self.step_draws(context);
        self.steps = now.draws;
        self.step_heads = now.heads;
        self.steps_live = now.live;
        self.steps_moving = now.moving;
        self.commentary_steps = now.commentary;
    }

    /// Redraws each step whose group's drawing changed: a run grown, cut or
    /// over, opened or closed (OpenSpec change `agents-tool-steps`,
    /// decision 2).
    pub(super) fn refresh_steps(&mut self, context: &Context) -> Vec<Splice> {
        self.refresh_steps_but(&BTreeSet::new(), context)
    }

    /// As [`Self::refresh_steps`], leaving `undrawn` (entries not drawn
    /// yet, which are drawn as the groups now say) alone.
    pub(super) fn refresh_steps_but(&mut self, undrawn: &BTreeSet<EntryId>, context: &Context) -> Vec<Splice> {
        let mut now = self.step_draws(context);
        // An entry a settled draw left waits for the next whole one, drawn
        // as it was: its group's change is found then.
        for id in self.left_undrawn() {
            match self.steps.get(&id) {
                Some(old) => now.draws.insert(id, old.clone()),
                None => now.draws.remove(&id),
            };
            if self.commentary_steps.contains(&id) {
                now.commentary.insert(id);
            } else {
                now.commentary.remove(&id);
            }
        }
        // A commentary that became a step or a message is drawn again too
        // (`agents-air-codex`, decision 4), grouped or not.
        let changed: BTreeSet<EntryId> = self
            .steps
            .iter()
            .filter(|(id, draw)| now.draws.get(id) != Some(draw))
            .chain(now.draws.iter().filter(|(id, draw)| self.steps.get(id) != Some(draw)))
            .map(|(id, _)| *id)
            .chain(self.commentary_steps.symmetric_difference(&now.commentary).copied())
            .filter(|id| !undrawn.contains(id))
            .collect();
        self.steps = now.draws;
        self.step_heads = now.heads;
        self.steps_live = now.live;
        self.steps_moving = now.moving;
        self.commentary_steps = now.commentary;
        changed.into_iter().filter_map(|id| self.redraw(id, context)).collect()
    }

    /// The step groups: each one's key, whether it is open, and its
    /// summary's title, in order.
    pub(in crate::agent::model) fn step_groups(&self) -> impl Iterator<Item = (EntryId, bool, &SharedString)> {
        self.step_heads.iter().map(|(key, (open, title))| (*key, *open, title))
    }

    /// Whether a drawn step group's summary spins now (a run `Live` or
    /// `Stopping`), which a running subagent can hold after its turn ended
    /// (`agents-subagent-spawn-line` review S2): the view wants the motion
    /// clock for it.
    pub(in crate::agent::model) fn steps_moving(&self) -> bool {
        self.steps_moving
    }

    /// Whether commentary message `id` is drawn as a step.
    pub(in crate::agent::model) fn commentary_step(&self, id: EntryId) -> bool {
        self.commentary_steps.contains(&id)
    }

    /// A step group's summary pressed: opens or closes group `key`.
    pub(super) fn toggle_step_group(&mut self, key: EntryId, context: &Context) -> Vec<Splice> {
        let mut splices = self.draw(Due::All, context);
        if let Some((open, _)) = self.step_heads.get(&key) {
            self.steps_toggled.insert(key, !open);
            splices.extend(self.refresh_steps(context));
        }
        self.follow_selection();
        splices
    }

    /// `toggle_agent_steps`: opens every step group when one is closed,
    /// else closes them all.
    pub(in crate::agent::model) fn toggle_steps(&mut self, context: &Context) -> Vec<Splice> {
        let mut splices = self.draw(Due::All, context);
        let open = self.step_heads.values().any(|(open, _)| !open);
        let keys: Vec<EntryId> = self.step_heads.keys().copied().collect();
        for key in keys {
            self.steps_toggled.insert(key, open);
        }
        splices.extend(self.refresh_steps(context));
        self.follow_selection();
        splices
    }

    /// The blocks of entry `id`.
    pub(in crate::agent::model) fn entry_blocks(&self, id: EntryId) -> Range<usize> {
        self.blocks.partition_point(|b| b.entry < id)..self.blocks.partition_point(|b| b.entry <= id)
    }

    pub(in crate::agent::model) fn thought_open(&self, id: EntryId) -> bool {
        self.toggled.get(&id).copied().unwrap_or(self.auto_open == Some(id))
    }

    /// The thought open on its own: the latest entry, while a turn runs.
    fn wanted_auto_open(&self, context: &Context) -> Option<EntryId> {
        match self.entries.last() {
            Some((id, Entry::Thought { .. })) if context.session.turn_running() => Some(*id),
            Some(_) | None => None,
        }
    }

    /// Redraws the thoughts whose openness changed (`all`: every one).
    pub(super) fn update_thoughts(&mut self, all: bool, context: &Context) -> Vec<Splice> {
        let before = self.auto_open;
        self.auto_open = self.wanted_auto_open(context);
        let ids: Vec<EntryId> = if all {
            self.entries.iter().filter(|(_, e)| matches!(e, Entry::Thought { .. })).map(|(id, _)| *id).collect()
        } else {
            [before, self.auto_open].into_iter().flatten().collect()
        };
        ids.into_iter().filter_map(|id| self.redraw_thought(id)).collect()
    }

    /// Draws thought `id` open or closed as [`Self::thought_open`] says,
    /// when that isn't how it is drawn.
    fn redraw_thought(&mut self, id: EntryId) -> Option<Splice> {
        let open = self.thought_open(id);
        let (at, _) = self.own_block(id)?;
        let BlockBody::Thought { open: drawn, .. } = &mut self.blocks[at].body else { return None };
        if *drawn == open {
            return None;
        }
        *drawn = open;
        Some(Splice { range: at..at + 1, count: 1 })
    }

    /// The thought trigger: opens or closes thought `id`.
    pub(in crate::agent::model) fn toggle_thought(&mut self, id: EntryId, context: &Context) -> Vec<Splice> {
        let mut splices = self.draw(Due::All, context);
        let open = !self.thought_open(id);
        self.toggled.insert(id, open);
        splices.extend(self.redraw_thought(id));
        self.follow_selection();
        splices
    }

    /// `toggle_agent_thoughts`: opens every thought when one is closed,
    /// else closes them all.
    pub(super) fn toggle_thoughts(&mut self, context: &Context) -> Vec<Splice> {
        let mut splices = self.draw(Due::All, context);
        let ids: Vec<EntryId> =
            self.entries.iter().filter(|(_, e)| matches!(e, Entry::Thought { .. })).map(|(id, _)| *id).collect();
        let open = ids.iter().any(|id| !self.thought_open(*id));
        splices.extend(ids.into_iter().filter_map(|id| {
            self.toggled.insert(id, open);
            self.redraw_thought(id)
        }));
        self.follow_selection();
        splices
    }

    /// The block a pending permission request's buttons are drawn in, or
    /// `None` when `entry` is no pending request (OpenSpec change
    /// `agents-zone-focus-and-scroll` decision 4), read from the pending
    /// set (`agents-absorb-cost` decision 7).
    pub(in crate::agent::model) fn permission_block(&self, entry: EntryId) -> Option<usize> {
        if !self.facts.pending.contains_key(&entry) {
            return None;
        }
        let (at, body) = self.own_block(entry)?;
        match body {
            BlockBody::Permission { outcome: None, .. } => Some(at),
            BlockBody::Permission { outcome: Some(_), .. }
            | BlockBody::UserText { .. }
            | BlockBody::AgentPart { .. }
            | BlockBody::Thought { .. }
            | BlockBody::Tool { .. }
            | BlockBody::Notice { .. }
            | BlockBody::Failure { .. }
            | BlockBody::Compaction { .. }
            | BlockBody::Relayed { .. }
            | BlockBody::Commentary { .. }
            | BlockBody::Steps { .. }
            | BlockBody::Sent { .. }
            | BlockBody::Subagent { .. }
            | BlockBody::SubagentMessage { .. }
            | BlockBody::Question { .. } => None,
        }
    }

    /// The block waiting question `entry`'s card is drawn in, or `None`
    /// when `entry` is no waiting question or its card isn't drawn
    /// (OpenSpec change `agents-form-elicitation`, decision 10).
    pub(super) fn question_block(&self, entry: EntryId) -> Option<usize> {
        if !self.facts.questions.contains_key(&entry) {
            return None;
        }
        let (at, body) = self.own_block(entry)?;
        match body {
            BlockBody::Question { summary: None, .. } => Some(at),
            BlockBody::Question { summary: Some(_), .. }
            | BlockBody::Permission { .. }
            | BlockBody::UserText { .. }
            | BlockBody::AgentPart { .. }
            | BlockBody::Thought { .. }
            | BlockBody::Tool { .. }
            | BlockBody::Notice { .. }
            | BlockBody::Failure { .. }
            | BlockBody::Compaction { .. }
            | BlockBody::Relayed { .. }
            | BlockBody::Commentary { .. }
            | BlockBody::Sent { .. }
            | BlockBody::Subagent { .. }
            | BlockBody::SubagentMessage { .. }
            | BlockBody::Steps { .. } => None,
        }
    }

    /// `copy_last_agent_message`: the latest agent message's text.
    /// Its citations are written in as Markdown links (OpenSpec change
    /// `agents-ui-reference-gaps`, decision 3); relayed text is skipped.
    pub(super) fn last_agent_message(&self) -> Option<String> {
        self.entries.iter().rev().find_map(|(_, entry)| match entry {
            Entry::Agent { text, citations, .. } => Some(markdown::cited_copy(text, citations)),
            Entry::User { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        })
    }

    /// `copy_last_code_block`: the last code block's text, at any depth,
    /// of the latest agent message that has one (thoughts don't count).
    pub(super) fn last_code_block(&self) -> Option<String> {
        self.entries.iter().rev().filter(|(_, entry)| matches!(entry, Entry::Agent { .. })).find_map(|(id, _)| {
            let parts = self.rendered.get(id)?;
            parts.iter().rev().find_map(|part| markdown::last_code(&part.block)).map(Code::copy_text)
        })
    }

    /// `copy_last_table_*`: the last table, at any depth, of the latest
    /// agent message that has one (thoughts don't count): its entry and
    /// the table's start in the entry's text.
    pub(super) fn last_table(&self) -> Option<(EntryId, usize)> {
        self.entries.iter().rev().filter(|(_, entry)| matches!(entry, Entry::Agent { .. })).find_map(|(id, _)| {
            let parts = self.rendered.get(id)?;
            parts.iter().rev().find_map(|part| part.tables.last().copied()).map(|start| (*id, start))
        })
    }

    /// The start in entry `id`'s text of the `index`-th table of its
    /// rendered part `part`, as a response numbers them.
    pub(super) fn table_start(&self, id: EntryId, part: usize, index: usize) -> Option<usize> {
        self.rendered.get(&id)?.get(part)?.tables.get(index).copied()
    }

    /// The table that starts at `start` in agent message or thought `id`'s
    /// text, to its end in the text as it is now (rows that came after the
    /// last draw included), as `format` says, built now and not kept
    /// (`process R14`). `None` when the entry has no such table, which
    /// leaves the clipboard alone.
    pub(super) fn table_text(&self, id: EntryId, start: usize, format: TableFormat) -> Option<String> {
        let index = self.entries.binary_search_by_key(&id, |(own, _)| *own).ok()?;
        let text = match &self.entries[index].1 {
            Entry::Agent { text, .. } | Entry::Thought { text } => text,
            Entry::User { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => return None,
        };
        let table = markdown::table_at(text, start)?;
        Some(match format {
            TableFormat::Markdown => table_copy::table_markdown(&table),
            TableFormat::Html => table_copy::table_html(&table),
        })
    }

    /// Entry `id`'s rendered parts' places in the dump's numbering
    /// ([`markdown::part_places`]), one per part; none for an entry with
    /// no rendered parts.
    pub(in crate::agent::model) fn part_places(&self, id: EntryId) -> Vec<markdown::PartPlace> {
        self.rendered.get(&id).map_or_else(Vec::new, |parts| markdown::part_places(parts))
    }

    /// An entry's whole text, for a message's copy button.
    pub(in crate::agent::model) fn message_text(&self, id: EntryId) -> Option<&str> {
        let index = self.entries.binary_search_by_key(&id, |(own, _)| *own).ok()?;
        match &self.entries[index].1 {
            Entry::Agent { text, .. } | Entry::User { text, .. } => Some(text),
            Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// A message's text for its copy button: as [`ChatList::message_text`],
    /// with each placed attachment's chip as its label in its place
    /// (`agents-prompt-paste-attachment`, decision 7), as a copy of the
    /// drawn text gives them.
    pub(in crate::agent::model) fn message_copy(&self, id: EntryId) -> Option<String> {
        let index = self.entries.binary_search_by_key(&id, |(own, _)| *own).ok()?;
        match &self.entries[index].1 {
            Entry::User { text, attachments, .. } => Some(labelled_text(text, attachments)),
            Entry::Agent { text, .. } => Some(text.clone()),
            Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// The text each copy of the conversation the zone holds keeps, in
    /// bytes (OpenSpec change `agents-absorb-cost`, decision 8's table).
    #[cfg(test)]
    pub(in crate::agent::model) fn held_text(&self) -> HeldText {
        use crate::agent::transcript::ToolItem;
        let rich = |blocks: &[Arc<RichBlock>]| blocks.iter().map(|block| markdown::shown_text(block).len()).sum::<usize>();
        let mut held = HeldText::default();
        for (_, entry) in &self.entries {
            held.entries += match entry {
                Entry::User { text, .. } | Entry::Agent { text, .. } | Entry::Thought { text } | Entry::Relayed { text } => text.len(),
                Entry::Tool { content, .. } => content
                    .iter()
                    .map(|item| match item {
                        ToolItem::Text { text, .. } => text.len(),
                        ToolItem::Output(output) => output.text.len(),
                        ToolItem::Diff(_) => 0,
                    })
                    .sum(),
                Entry::Compaction { summary, .. } => summary.len(),
                Entry::Permission { .. } | Entry::Question { .. } | Entry::Notice { .. } | Entry::Failure(_) | Entry::Sent { .. }
                | Entry::Subagent { .. } | Entry::SubagentMessage { .. } => 0,
            };
        }
        held.rendered = self.rendered.values().flatten().map(|part| markdown::shown_text(&part.block).len()).sum();
        held.text_renders = self.texts.values().map(|blocks| rich(blocks)).sum();
        // The renders' cache and a drawn text part hold no source (OpenSpec
        // change `agents-absorb-cost` decision 8), so neither adds here.
        for block in &self.blocks {
            match &block.body {
                // A relayed text's line is a copy of its text, as a user
                // part is.
                BlockBody::UserText { text: line, .. } | BlockBody::Relayed { line, .. } | BlockBody::Commentary { line } => {
                    held.user_parts += line.len();
                }
                // A failure's and a compaction's words are short and their
                // own.
                BlockBody::Failure { .. }
                | BlockBody::Compaction { .. }
                | BlockBody::Question { .. }
                | BlockBody::Sent { .. }
                | BlockBody::Subagent { .. }
                | BlockBody::SubagentMessage { .. } => {}
                // A pending permission's detail is its own, not a copy of
                // an entry's.
                BlockBody::Permission { .. }
                | BlockBody::AgentPart { .. }
                | BlockBody::Thought { .. }
                | BlockBody::Tool { .. }
                | BlockBody::Notice { .. }
                | BlockBody::Steps { .. } => {}
            }
        }
        held
    }
}

/// What [`ChatList::held_text`] counts: each copy's bytes of text.
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::agent::model) struct HeldText {
    /// The zone's copy of the entries (`ChatList.entries`).
    pub entries: usize,
    /// The shown text of the rendered agent messages and thoughts.
    pub rendered: usize,
    /// User messages' parts, as their blocks hold them.
    pub user_parts: usize,
    /// The shown text of tool text items' renders.
    pub text_renders: usize,
}

#[cfg(test)]
mod tests {
    use crate::agent::transcript::{Event, Exit, FileOp, StopReason, ToolItem, Transcript};

    use super::super::super::harness::*;
    use super::super::super::*;
    use super::*;

    /// The text and cut of the one block user message `text` is drawn as.
    fn user_shown(text: &str) -> (String, UserShown) {
        let blocks = drawn(EntryId(1), &user(text), false);
        let [Block { part: 0, start: 0, last: true, body: BlockBody::UserText { text, shown, attached, .. }, .. }] = blocks.as_slice()
        else {
            panic!("one block: {blocks:?}")
        };
        assert!(attached.is_empty());
        (text.to_string(), *shown)
    }

    /// Decision 1 of `agents-user-bubble-one-part`: a user message is one
    /// block whatever its size, its blank lines and leading line breaks
    /// kept as sent.
    #[test]
    fn a_user_message_is_one_block_whatever_its_size() {
        let text = "one\nline\n\n\ntwo\n\nthree";
        assert_eq!(user_shown(text), (text.to_string(), UserShown::Whole), "its blank lines inside it");
        assert_eq!(user_shown("\n\nlead"), ("\n\nlead".to_string(), UserShown::Whole), "leading line breaks kept");
        assert_eq!(user_shown(""), (String::new(), UserShown::Whole), "an empty message is one empty block");
        assert_eq!(user_shown("\n\n"), ("\n\n".to_string(), UserShown::Whole));
        // 64 KiB of short lines is one block (its first 200 lines shown).
        let long = "a line\n".repeat(64 * 1024 / 7);
        let (shown, cut) = user_shown(&long);
        assert_eq!(shown.lines().count(), USER_TRIM_LINES);
        assert!(matches!(cut, UserShown::Trimmed { .. }));
        // Under both limits, nothing is cut however many blank lines.
        let blank = "x\n\n".repeat(60);
        assert_eq!(user_shown(&blank).1, UserShown::Whole);
    }

    /// Decision 6: 200 lines are whole, 201 are cut where the 201st starts.
    #[test]
    fn user_trim_cuts_past_200_lines() {
        let lines = |count: usize| (0..count).map(|n| format!("l{n}")).collect::<Vec<_>>().join("\n");
        assert_eq!(user_trim(&lines(200)), UserShown::Whole);
        assert_eq!(user_trim(&format!("{}\n", lines(200))), UserShown::Whole, "a last line break starts no line");
        let text = lines(201);
        let end = text.rfind("l200").expect("the 201st line");
        assert_eq!(user_trim(&text), UserShown::Trimmed { end, more_lines: 1 });
        let text = lines(300);
        let end = text.find("l200").expect("the 201st line");
        assert_eq!(user_trim(&text), UserShown::Trimmed { end, more_lines: 100 });
        // The bubble shows the 200 lines, without a blank one after them.
        let (shown, _) = user_shown(&text);
        assert_eq!(shown, lines(200));
    }

    /// Decision 6: past 16 KiB the cut is the last line break at or before
    /// it, or, in one longer line, the last `char` boundary at or before it.
    #[test]
    fn user_trim_cuts_past_16_kib() {
        // 300 lines of 100 bytes: 162 of them fit in 16 KiB.
        let line = "x".repeat(99);
        let text = vec![line.as_str(); 300].join("\n");
        let UserShown::Trimmed { end, more_lines } = user_trim(&text) else { panic!("cut") };
        assert!(end <= USER_TRIM_BYTES && text.as_bytes()[end - 1] == b'\n', "at a line break: {end}");
        assert!(end + 100 > USER_TRIM_BYTES, "the last one that fits: {end}");
        assert_eq!(more_lines, 300 - end / 100);
        // One 20 KiB line, in ASCII and in two-byte letters.
        let ascii = "x".repeat(20 * 1024);
        assert_eq!(user_trim(&ascii), UserShown::Trimmed { end: USER_TRIM_BYTES, more_lines: 1 });
        let accented = "\u{e9}".repeat(10 * 1024 + 1);
        let UserShown::Trimmed { end, more_lines } = user_trim(&accented) else { panic!("cut") };
        assert_eq!((end, more_lines), (USER_TRIM_BYTES, 1));
        let odd = format!("a{}", "\u{e9}".repeat(10 * 1024));
        let UserShown::Trimmed { end, .. } = user_trim(&odd) else { panic!("cut") };
        assert!(odd.is_char_boundary(end) && end == USER_TRIM_BYTES - 1, "back to a boundary: {end}");
        // Exactly 16 KiB is whole.
        assert_eq!(user_trim(&"x".repeat(USER_TRIM_BYTES)), UserShown::Whole);
        // A line break with nothing before it isn't a place to cut.
        let lead = format!("\n{}", "x".repeat(20 * 1024));
        let UserShown::Trimmed { end, .. } = user_trim(&lead) else { panic!("cut") };
        assert_eq!(end, USER_TRIM_BYTES);
    }

    /// `agents-prompt-paste-attachment` decision 7: a placed attachment is a
    /// chip in the text, at its place, in the order of the places; one with
    /// no place, or a place the text doesn't reach, stays a row under it.
    #[test]
    fn a_placed_attachment_is_a_chip_in_the_text_and_no_row() {
        use crate::agent::transcript::AttachmentId;
        let kept = |id: u64, name: &str, at: Option<u64>| Attachment::Text { id: AttachmentId(id), name: name.into(), bytes: 21 * 1024, at };
        let link = |at: Option<u64>| Attachment::Link { path: "src/a.rs".into(), name: "a.rs".into(), at };
        let attachments = [kept(1, "pasted text", Some(8)), link(None), kept(2, "pasted text 2", Some(0)), link(Some(99))];
        let block = user_block(EntryId(1), "look at  and fix it", &attachments, &[]);
        let BlockBody::UserText { text, attached, chips, .. } = &block.body else { panic!("a user text") };
        assert_eq!(text.as_ref(), format!("{TOKEN_CHAR}look at {TOKEN_CHAR} and fix it"));
        let labels: Vec<_> = chips.iter().map(|chip| (chip.index, chip.label.as_ref())).collect();
        assert_eq!(labels, [(2, "pasted text 2 · 21 KiB"), (0, "pasted text · 21 KiB")]);
        let rows: Vec<_> = attached.iter().map(|row| row.index).collect();
        assert_eq!(rows, [1, 3], "no place, and past the text");

        // Unplaced messages are as they were; a token character typed in
        // the text isn't taken for a chip.
        let plain = user_block(EntryId(1), "hi", &[link(None)], &[]);
        let BlockBody::UserText { text, chips, attached, .. } = &plain.body else { panic!("a user text") };
        assert_eq!((text.as_ref(), chips.len(), attached.len()), ("hi", 0, 1));
        let stray = user_block(EntryId(1), &format!("a{TOKEN_CHAR}b"), &[kept(1, "n", Some(1))], &[]);
        let BlockBody::UserText { text, .. } = &stray.body else { panic!("a user text") };
        assert_eq!(text.as_ref(), format!("a{TOKEN_CHAR}\u{fffd}b"));

        // Only a chip: an empty message.
        let alone = user_block(EntryId(1), "", &[kept(1, "pasted text", Some(0))], &[]);
        let BlockBody::UserText { text, chips, attached, .. } = &alone.body else { panic!("a user text") };
        assert_eq!((text.as_ref(), chips.len(), attached.len()), (TOKEN_CHAR.to_string().as_str(), 1, 0));
    }

    /// A copy of the whole message gives each placed attachment as its
    /// label in its place; an unplaced message is its text.
    #[test]
    fn a_messages_copy_has_each_chip_as_its_label() {
        use crate::agent::transcript::AttachmentId;
        let kept = |at: Option<u64>| Attachment::Text { id: AttachmentId(1), name: "pasted text".into(), bytes: 21 * 1024, at };
        assert_eq!(labelled_text("look at  and fix it", &[kept(Some(8))]), "look at pasted text \u{b7} 21 KiB and fix it");
        assert_eq!(labelled_text("look at  and fix it", &[kept(None)]), "look at  and fix it");
        assert_eq!(labelled_text("", &[kept(Some(0))]), "pasted text \u{b7} 21 KiB");
    }

    /// A bubble cut at 200 lines shows the chips whose places it reaches; a
    /// place past the cut is a row, so nothing is hidden.
    #[test]
    fn a_trimmed_bubble_lists_a_placed_attachment_past_its_end() {
        use crate::agent::transcript::AttachmentId;
        let text: String = (0..300).map(|n| format!("l{n}\n")).collect();
        let at = |at: usize| Attachment::Text { id: AttachmentId(1), name: "pasted text".into(), bytes: 4, at: Some(at as u64) };
        let end = text.find("l200").unwrap();
        let before = user_block(EntryId(1), &text, &[at(3)], &[]);
        let BlockBody::UserText { chips, attached, .. } = &before.body else { panic!("a user text") };
        assert_eq!((chips.len(), attached.len()), (1, 0));
        let past = user_block(EntryId(1), &text, &[at(end + 10)], &[]);
        let BlockBody::UserText { chips, attached, .. } = &past.body else { panic!("a user text") };
        assert_eq!((chips.len(), attached.len()), (0, 1), "listed, not hidden");
    }

    /// Decision 6's words: the count of lines a bubble leaves out and the
    /// size its sheet describes, the spec's `800 more lines`, `1 more line`
    /// and `1,024 lines · 64 KiB`.
    #[test]
    fn the_trim_words_count_lines_with_thousands_and_one_singular() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(thousands(12_345), "12,345");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(more_lines_words(1), "1 more line");
        assert_eq!(more_lines_words(2), "2 more lines");
        assert_eq!(more_lines_words(800), "800 more lines");
        assert_eq!(more_lines_words(12_345), "12,345 more lines");
        // 1,024 lines of 63 bytes and a line break: 64 KiB exactly.
        let text = format!("{}\n", "x".repeat(63)).repeat(1024);
        assert_eq!(text.len(), 64 * 1024);
        assert_eq!(message_size_words(&text), "1,024 lines \u{b7} 64 KiB");
        // A last line with no break after it counts, and one line is
        // singular.
        assert_eq!(message_size_words("one"), "1 line \u{b7} 3 bytes");
        assert_eq!(message_size_words("one\n"), "1 line \u{b7} 4 bytes");
        assert_eq!(message_size_words("one\ntwo"), "2 lines \u{b7} 7 bytes");
        assert_eq!(message_size_words(""), "0 lines \u{b7} 0 bytes");
    }

    /// Decision 8: each entry kind's block, a permission's reject kinds
    /// first, keyed by entry and option id.
    #[test]
    fn each_entry_is_drawn_as_its_blocks() {
        let blocks = drawn(EntryId(5), &permission("Run cargo test?"), false);
        let [Block { entry: EntryId(5), part: 0, last: true, body: BlockBody::Permission { options, outcome: None, .. }, .. }] =
            blocks.as_slice()
        else {
            panic!("{blocks:?}")
        };
        let ids: Vec<&str> = options.iter().map(|o| o.id.as_ref()).collect();
        assert_eq!(ids, ["reject-once", "allow-once"]);

        let message = drawn(EntryId(2), &agent("a\n\nb"), false);
        assert_eq!(message.iter().map(|b| (b.part, b.start, b.last)).collect::<Vec<_>>(), [(0, 0, false), (1, 3, true)]);
        assert!(matches!(&message[0].body, BlockBody::AgentPart { .. }));
        let message = drawn(EntryId(2), &user("a\n\nb"), false);
        assert!(matches!(message.as_slice(), [Block { body: BlockBody::UserText { text, .. }, .. }] if text.as_ref() == "a\n\nb"));
        assert_eq!(drawn(EntryId(1), &user(""), false).len(), 1, "an empty message is one block");
        assert_eq!(drawn(EntryId(1), &agent(""), false).len(), 1, "an empty message is one block");
        let tool = Entry::tool("c".into(), "Read".into(), ToolKind::Read, ToolStatus::Pending);
        assert!(matches!(drawn(EntryId(3), &tool, false)[0].body, BlockBody::Tool { kind: ToolKind::Read, .. }));
        assert!(matches!(drawn(EntryId(4), &thought("t"), true)[0].body, BlockBody::Thought { open: true, .. }));
    }

    fn relayed(text: &str) -> Entry {
        Entry::Relayed { text: text.into() }
    }

    fn log(entries: Vec<Entry>) -> Vec<(EntryId, Entry)> {
        entries.into_iter().enumerate().map(|(i, entry)| (EntryId(i as u64 + 1), entry)).collect()
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 1: relayed
    /// text nests under the newest tool call, permission or thought of its
    /// turn, else under the turn's user message.
    #[test]
    fn relayed_text_nests_under_the_newest_trace_line_of_its_turn() {
        let tool = || Entry::tool("c".into(), "Run rm".into(), ToolKind::Execute, ToolStatus::Failed);
        // After a tool call, the agent's words between skipped.
        let entries = log(vec![user("hi"), tool(), agent("ok"), relayed("[Request interrupted]")]);
        assert_eq!(relayed_parent(&entries, EntryId(4)), Some(EntryId(2)));
        // After a permission.
        let entries = log(vec![user("hi"), tool(), permission("Run rm?"), relayed("x")]);
        assert_eq!(relayed_parent(&entries, EntryId(4)), Some(EntryId(3)));
        // After a thought, a relayed text before skipped.
        let entries = log(vec![user("hi"), thought("t"), relayed("a"), relayed("b")]);
        assert_eq!(relayed_parent(&entries, EntryId(4)), Some(EntryId(2)));
        // At the turn's start.
        let entries = log(vec![user("hi"), relayed("x")]);
        assert_eq!(relayed_parent(&entries, EntryId(2)), Some(EntryId(1)));
        // Across two turns: the first turn's tool call isn't the second's.
        let entries = log(vec![user("one"), tool(), agent("done"), user("two"), agent("hm"), relayed("x")]);
        assert_eq!(relayed_parent(&entries, EntryId(6)), Some(EntryId(4)));
        // The prompt above the page.
        let entries = log(vec![agent("a"), relayed("x")]);
        assert_eq!(relayed_parent(&entries, EntryId(2)), None);
    }

    #[test]
    fn a_relayed_text_of_several_lines_is_one_line() {
        assert_eq!(relayed_line("one\ntwo\r\n\n\nthree\n"), "one two three");
        assert_eq!(relayed_line("[Request interrupted]"), "[Request interrupted]");
        let [Block { body: BlockBody::Relayed { line, after: None }, .. }] = &drawn(EntryId(2), &relayed("a\n\nb"), false)[..] else {
            panic!("one marker line");
        };
        assert_eq!(line.as_ref(), "a b");
    }

    /// The zone draws the marker under its parent.
    #[test]
    fn a_zone_draws_relayed_text_after_its_tool_call() {
        let mut zone = Zone::ready();
        let tool = Entry::tool("c".into(), "Run rm".into(), ToolKind::Execute, ToolStatus::Failed);
        zone.feed(&[added(1, user("hi")), added(2, tool), added(3, relayed("no"))]);
        // The call and the text are a step group, closed once done
        // (`agents-tool-steps`).
        zone.model.toggle_steps();
        let last = zone.model.list.blocks().last().expect("blocks");
        assert_eq!(last.body, BlockBody::Relayed { line: "no".into(), after: Some(EntryId(2)) });
    }

    /// Decision 8: new entries splice in at the end, a streaming message
    /// redraws only its last block, a trim drops blocks and a replay starts
    /// the list over.
    #[test]
    fn absorbing_changes_splices_only_what_changed() {
        let mut zone = Zone::ready();
        let absorbed = zone.feed(&[added(1, user("hi")), added(2, agent("Hel"))]);
        assert_eq!(absorbed.splices, [Splice { range: 0..0, count: 2 }]);

        let absorbed = zone.feed(&[Event::Appended { id: EntryId(2), text: "lo\n\nthere".into() }]);
        assert_eq!(absorbed.splices, [Splice { range: 1..2, count: 2 }]);
        assert_eq!(texts(&zone.model), ["hi", "Hello", "there"]);
        let absorbed = zone.feed(&[Event::Appended { id: EntryId(2), text: " you".into() }]);
        assert_eq!(absorbed.splices, [Splice { range: 2..3, count: 1 }], "only the last part");
        assert_eq!(texts(&zone.model), ["hi", "Hello", "there you"]);

        let absorbed = zone.feed(&[
            added(3, permission("Run?")),
            Event::Answered { id: EntryId(3), outcome: PermissionOutcome::Cancelled },
        ]);
        assert_eq!(absorbed.splices, [Splice { range: 3..3, count: 1 }], "a new entry's change is in its copy");
        let absorbed = zone.feed(&[Event::Trimmed { through: EntryId(1), dropped: 1 }]);
        assert_eq!(absorbed.splices, [Splice { range: 0..1, count: 0 }]);
        assert_eq!(texts(&zone.model), ["Hello", "there you", "Run?"]);

        let absorbed = zone.replay(&[added(1, user("again")), ready()]);
        assert_eq!(absorbed.splices, [Splice { range: 0..3, count: 1 }]);
        assert_eq!(texts(&zone.model), ["again"]);
    }

    /// Decision 8: a thought is open while it is the latest entry and the
    /// turn runs, closed once another follows, unless the user toggled it.
    #[test]
    fn thoughts_open_while_latest_and_streaming() {
        let open = |zone: &Zone, id: u64| matches!(own(&zone.model, id), BlockBody::Thought { open: true, .. });
        let mut zone = Zone::ready();
        zone.feed(&[turn(TurnState::Working), added(1, thought("hmm"))]);
        assert!(open(&zone, 1));
        let absorbed = zone.feed(&[added(2, agent("answer"))]);
        assert!(!open(&zone, 1));
        assert!(!absorbed.splices.is_empty());

        assert_eq!(zone.model.toggle_thought(EntryId(1)), [Splice { range: 0..1, count: 1 }]);
        assert!(open(&zone, 1));
        zone.feed(&[added(3, thought("more"))]);
        assert!(open(&zone, 3));
        zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert!(!open(&zone, 3), "closed once the turn ends");
        assert!(open(&zone, 1), "toggled stays");

        assert_eq!(zone.model.toggle_thoughts().len(), 1, "one was closed: all open");
        assert_eq!(zone.model.toggle_thoughts().len(), 2, "all open: all close");
        assert!(zone.model.list.blocks().iter().all(|b| !matches!(b.body, BlockBody::Thought { open: true, .. })));

        let mut idle = Zone::ready();
        idle.feed(&[added(1, thought("hmm"))]);
        assert!(matches!(idle.model.list.blocks()[0].body, BlockBody::Thought { open: false, .. }), "no turn running");
    }

    /// OpenSpec change `agents-zone-focus-and-scroll` decision 4: a pending
    /// request names the block its buttons are drawn in, and none once
    /// answered.
    #[test]
    fn a_pending_permission_names_its_block() {
        let mut zone = Zone::ready();
        zone.feed(&[
            turn(TurnState::Working),
            added(1, Entry::user("go")),
            added(2, thought("hmm")),
            added(3, permission("Run cargo test?")),
        ]);
        let ix = zone.model.permission_block(EntryId(3)).expect("pending");
        assert_eq!(zone.model.list.blocks()[ix].entry, EntryId(3));
        assert!(matches!(zone.model.list.blocks()[ix].body, BlockBody::Permission { outcome: None, .. }));
        assert_eq!(zone.model.permission_block(EntryId(2)), None, "a thought isn't a request");
        assert_eq!(zone.model.permission_block(EntryId(9)), None, "no such entry");
        zone.feed(&[Event::Answered { id: EntryId(3), outcome: PermissionOutcome::Selected { option: "allow-once".into() } }]);
        assert_eq!(zone.model.permission_block(EntryId(3)), None, "answered");
    }

    /// `agents-zone-attention` decision 2: the working row is inserted after
    /// the blocks when it appears, removed from there when it goes, and left
    /// alone otherwise.
    #[test]
    fn the_working_rows_splice_inserts_removes_or_leaves_it() {
        use TailItem::Working;
        assert_eq!(tail_splice(&[], &[Working], 4), Some(Splice { range: 4..4, count: 1 }));
        assert_eq!(tail_splice(&[Working], &[], 4), Some(Splice { range: 4..5, count: 0 }));
        assert_eq!(tail_splice(&[], &[Working], 0), Some(Splice { range: 0..0, count: 1 }));
        assert_eq!(tail_splice(&[Working], &[Working], 4), None, "its text may change, its place doesn't");
        assert_eq!(tail_splice(&[], &[], 4), None);
    }

    /// `agents-fast-start` decision 8: the startup steps are items after the
    /// blocks; a step that is added or finishes splices from where the tail
    /// first differs, one whose seconds change splices nothing.
    #[test]
    fn the_startup_steps_splice_from_where_the_tail_first_differs() {
        use TailItem::Step as S;
        use super::super::super::startup::{Step::*, StepState::*};
        let (connecting, running) = ([S(Connecting, Running)], [S(Connecting, Done), S(Launching, Running)]);
        assert_eq!(tail_splice(&[], &connecting, 2), Some(Splice { range: 2..2, count: 1 }));
        assert_eq!(tail_splice(&connecting, &running, 2), Some(Splice { range: 2..3, count: 2 }), "from the first change");
        let next = [S(Connecting, Done), S(Launching, Done), S(Opening, Running)];
        assert_eq!(tail_splice(&running, &next, 2), Some(Splice { range: 3..4, count: 2 }));
        assert_eq!(tail_splice(&next, &next, 2), None);
        assert_eq!(tail_splice(&next, &[], 2), Some(Splice { range: 2..5, count: 0 }), "all go at ready");
    }

    /// OpenSpec change `agents-zone-focus-and-scroll` decision 5: the
    /// working row's insert or removal ends the absorb's splices, at the
    /// block count as the absorb left it; a change of its words alone
    /// splices nothing; the list's items are the blocks and the row.
    #[test]
    fn the_working_rows_splice_follows_the_blocks_splices() {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.item_count(), 0);
        let absorbed = zone.feed(&[added(1, user("hi")), turn(TurnState::Working)]);
        assert_eq!(absorbed.splices, [Splice { range: 0..0, count: 1 }, Splice { range: 1..1, count: 1 }]);
        assert_eq!(zone.model.item_count(), 2, "the block and the row");
        let tool = Entry::tool("c1".into(), "Read main.rs".into(), ToolKind::Read, ToolStatus::InProgress);
        let absorbed = zone.feed(&[added(2, tool)]);
        // The call's live step group stands for the row (`agents-tool-steps`
        // decision 3): its summary and line, then the row's removal.
        assert_eq!(absorbed.splices, [Splice { range: 1..1, count: 2 }, Splice { range: 3..4, count: 0 }]);
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Working), "the row keeps its words (agents-ui-reference-gaps decision 4)");
        assert_eq!(zone.model.item_count(), 3);
        let absorbed = zone.feed(&[added(3, agent("Done."))]);
        // The call's group, over, is drawn bare (a run of one).
        assert_eq!(absorbed.splices.last(), Some(&Splice { range: 3..3, count: 1 }), "the row comes back after the reply");
        assert_eq!(texts(&zone.model), ["hi", "Read main.rs", "Done."]);
        let absorbed = zone.model.ended();
        assert_eq!(absorbed.splices, [Splice { range: 3..4, count: 0 }], "the row goes from after the blocks");
        assert_eq!(zone.model.item_count(), 3);
    }

    /// The copy actions read the zone's own copy.
    #[test]
    fn the_copy_actions_read_the_zones_copy() {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.last_agent_message(), None);
        zone.feed(&[added(1, user("hi")), added(2, agent("one")), added(3, agent("two")), added(4, thought("t"))]);
        assert_eq!(zone.model.last_agent_message().as_deref(), Some("two"));
        assert_eq!(zone.model.message_text(EntryId(1)), Some("hi"));
        assert_eq!(zone.model.message_text(EntryId(4)), None);
        assert!(!zone.model.cancel(), "no turn");
        zone.feed(&[turn(TurnState::Working)]);
        assert!(zone.model.cancel());
        zone.feed(&[turn(TurnState::Cancelling)]);
        assert!(!zone.model.cancel(), "already cancelling");
    }

    fn appended(id: u64, text: &str) -> Event {
        Event::Appended { id: EntryId(id), text: text.into() }
    }

    const STREAMED: &str = "Intro with [a link](https://example.com) and **bold**.\n\n\
                            ```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\
                            - one\n- [x] two\n\n> quoted\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nSee [d] — é.\n\n[d]: https://d.example\n";

    /// Decision 5: whatever the chunks, a streamed message ends with the
    /// parts of its whole text.
    #[test]
    fn streaming_at_every_split_point_ends_with_the_whole_texts_parts() {
        let whole = STREAMED;
        for split in (1..whole.len()).filter(|at| whole.is_char_boundary(*at)) {
            let mut zone = Zone::ready();
            zone.feed(&[added(1, user("hi")), added(2, agent(&whole[..split]))]);
            zone.feed(&[appended(2, &whole[split..])]);
            assert_eq!(parts_of(&zone.model, 2), markdown::render(whole), "split at {split}");
            in_step(&zone.model);
        }
        // Character by character.
        let mut zone = Zone::ready();
        zone.feed(&[added(1, agent(""))]);
        for c in whole.chars() {
            zone.feed(&[appended(1, &c.to_string())]);
        }
        in_step(&zone.model);
        assert_eq!(parts_of(&zone.model, 1), markdown::render(whole));
    }

    /// Decision 5: an unclosed fence is code to the end; its closing fence
    /// and the text after it add a part, the parts above unchanged.
    #[test]
    fn an_unclosed_fence_is_code_and_its_close_adds_a_part() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, agent("Intro\n\n```rust\nfn a() {}\n"))]);
        let absorbed = zone.feed(&[appended(1, "fn b() {}\n")]);
        assert_eq!(texts(&zone.model), ["Intro", "fn a() {}\nfn b() {}\n"]);
        assert_eq!(markdown::kind_word(&parts_of(&zone.model, 1)[1].block), "code:rust");
        assert_eq!(absorbed.splices, [Splice { range: 1..2, count: 1 }], "the paragraph above stays");
        let intro = parts_of(&zone.model, 1)[0].block.clone();
        let absorbed = zone.feed(&[appended(1, "```\nAfter")]);
        assert_eq!(texts(&zone.model), ["Intro", "fn a() {}\nfn b() {}\n", "After"]);
        assert_eq!(absorbed.splices, [Splice { range: 1..2, count: 2 }], "the code's bubble no longer ends there");
        assert!(Arc::ptr_eq(&intro, &parts_of(&zone.model, 1)[0].block));
        in_step(&zone.model);
    }

    /// Decision 5: a reference definition that arrives late changes the
    /// earlier part that uses it, which is spliced from there.
    #[test]
    fn a_late_reference_definition_splices_from_the_part_it_changes() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("q")), added(2, agent("Lead.\n\nSee [the docs][d].\n\n"))]);
        assert_eq!(texts(&zone.model), ["q", "Lead.", "See [the docs][d]."]);
        let absorbed = zone.feed(&[appended(2, "[d]: https://example.com")]);
        assert_eq!(texts(&zone.model), ["q", "Lead.", "See the docs."], "the definition isn't shown");
        assert_eq!(absorbed.splices, [Splice { range: 2..3, count: 1 }]);
        let RichBlock::Paragraph(inline) = &*parts_of(&zone.model, 2)[1].block else { panic!() };
        assert_eq!(inline.links()[0].target.as_ref(), "https://example.com");
        in_step(&zone.model);
    }

    /// Decision 1 of `agents-user-bubble-one-part`: a user message is one
    /// plain block, which text appended to it replaces in place; past 200
    /// lines it is trimmed.
    #[test]
    fn a_user_message_is_one_plain_block_that_appending_replaces() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("**a**\n\nb"))]);
        assert_eq!(texts(&zone.model), ["**a**\n\nb"], "plain, asterisks and the blank line kept");
        assert!(zone.model.list.rendered.is_empty());
        let absorbed = zone.feed(&[appended(1, "c\n\nd")]);
        assert_eq!(texts(&zone.model), ["**a**\n\nbc\n\nd"]);
        assert_eq!(absorbed.splices, [Splice { range: 0..1, count: 1 }]);
        // Past 200 lines the one block is cut, and says how many are left.
        let lines = "line\n".repeat(USER_TRIM_LINES);
        let absorbed = zone.feed(&[appended(1, &lines)]);
        assert_eq!(absorbed.splices, [Splice { range: 0..1, count: 1 }]);
        let [Block { body: BlockBody::UserText { shown: UserShown::Trimmed { more_lines, .. }, .. }, .. }] = zone.model.list.blocks()
        else {
            panic!("{:?}", zone.model.list.blocks())
        };
        // Five lines before the 200 that follow, the first joined to `d`.
        assert_eq!(*more_lines, 4);
        let long = format!("{}\nrest", "x".repeat(20 * 1024));
        zone.feed(&[added(2, user(&long))]);
        assert_eq!(zone.model.list.blocks().len(), 2, "one block each");
    }

    /// Decision 5: a thought is one item holding all its blocks, rendered
    /// again whole as it grows.
    #[test]
    fn a_thought_renders_as_one_block() {
        let mut zone = Zone::ready();
        zone.feed(&[turn(TurnState::Working), added(1, thought("Plan:\n\n- a"))]);
        let absorbed = zone.feed(&[appended(1, "\n- b\n\nDone.")]);
        // After its live step group's summary (`agents-tool-steps`).
        assert_eq!(absorbed.splices, [Splice { range: 1..2, count: 1 }]);
        let [Block { body: BlockBody::Steps { .. }, .. }, Block { body: BlockBody::Thought { blocks, open: true }, .. }] =
            zone.model.list.blocks()
        else {
            panic!("{:?}", zone.model.list.blocks())
        };
        let kinds: Vec<String> = blocks.iter().map(|block| markdown::kind_word(block)).collect();
        assert_eq!(kinds, ["paragraph", "list", "paragraph"]);
        assert_eq!(markdown::shown_text(&blocks[1]), "- a\n- b");
        in_step(&zone.model);
    }

    /// Decision 5: trims and resets keep the cache in step with the
    /// entries.
    #[test]
    fn trims_and_resets_keep_the_cache_in_step() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, agent("one")), added(2, thought("t")), added(3, user("u")), added(4, agent("four"))]);
        in_step(&zone.model);
        zone.feed(&[Event::Trimmed { through: EntryId(2), dropped: 2 }]);
        assert_eq!(zone.model.list.rendered.keys().copied().collect::<Vec<_>>(), [EntryId(4)]);
        in_step(&zone.model);
        zone.replay(&[added(1, agent("again *x*")), added(2, thought("hm")), ready()]);
        assert_eq!(zone.model.list.rendered.keys().copied().collect::<Vec<_>>(), [EntryId(1), EntryId(2)]);
        assert_eq!(texts(&zone.model), ["again x", "hm"]);
        in_step(&zone.model);
    }

    /// Decision 4: a renderer panic shows the source as one plain
    /// paragraph (the walk can't panic, so the guard is checked directly).
    #[test]
    fn the_renderer_runs_guarded() {
        let (parts, panicked) = render_entry(&agent("*a*")).unwrap();
        assert!(!panicked);
        assert_eq!(parts, markdown::render("*a*"));
        assert_eq!(render_entry(&user("*a*")), None);
        let mut model = ChatModel::new("Fake", None);
        let plain = vec![Part::plain(0..3, RichBlock::Paragraph(Inline::plain("*a*")))];
        model.list.keep_render(EntryId(1), Some((plain.clone(), true)));
        assert!(model.list.render_failed);
        assert_eq!(model.list.rendered[&EntryId(1)], plain);
    }

    /// A Markdown message of at least 256 KiB: prose, lists and a long
    /// fence.
    fn long_markdown() -> String {
        let mut text = String::new();
        let mut section = 0;
        while text.len() < 256 * 1024 {
            section += 1;
            text.push_str(&format!(
                "## Section {section}\n\nSome prose with **bold**, a [link](https://example.com/{section}) and `code`,\n\
                 wrapped onto a second line.\n\n- item one\n- item two\n  - nested {section}\n\n"
            ));
            // A long table, split into pieces, which its rows grow into.
            if section == 10 {
                text.push_str("| name | size |\n| --- | ---: |\n");
                for row in 0..240 {
                    text.push_str(&format!("| row {row} | {row} |\n"));
                }
                text.push('\n');
            }
            if section == 20 {
                text.push_str("```rust\n");
                for line in 0..2_000 {
                    text.push_str(&format!("let x{line} = {line};\n"));
                }
                text.push_str("```\n\n");
            }
        }
        text
    }

    /// Decision 6's guard (`testing R8`: the rule, not a time): streaming a
    /// 256 KiB message in 64-byte appends ends with the whole text's parts;
    /// each absorb splices from the first item whose part changed (or
    /// whose bubble's end moved) and touches no other entry; and the parts
    /// it didn't change, and every other entry's, keep their cached values.
    #[test]
    fn streaming_a_long_message_re_renders_only_what_changed() {
        let whole = long_markdown();
        let mut zone = Zone::ready();
        zone.feed(&[added(1, thought("before")), added(2, agent("")), added(3, user("after"))]);
        let thought_before = parts_of(&zone.model, 1);
        let mut at = 0;
        while at < whole.len() {
            let mut end = (at + 64).min(whole.len());
            while !whole.is_char_boundary(end) {
                end += 1;
            }
            let old = parts_of(&zone.model, 2);
            let items = zone.model.list.entry_blocks(EntryId(2));
            let absorbed = zone.feed(&[appended(2, &whole[at..end])]);
            let new = parts_of(&zone.model, 2);
            // The first item that must change: a part that differs, or the
            // last one when the count changed (its bubble's end moved).
            let differs = old.iter().zip(&new).take_while(|(old, new)| old == new).count();
            let first = if old.len() == new.len() { differs } else { differs.min(old.len() - 1) };
            match absorbed.splices.as_slice() {
                [] => assert_eq!(old, new, "nothing changed at {at}"),
                [splice] => {
                    assert_eq!(splice.range.start, items.start + first, "at {at}");
                    assert_eq!(splice.range.end, items.end, "at {at}: only this entry's items");
                    assert_eq!(splice.count, new.len() - first, "at {at}");
                }
                more => panic!("at {at}: {more:?}"),
            }
            for (old, new) in old.iter().zip(&new).take(differs) {
                assert!(Arc::ptr_eq(&old.block, &new.block), "at {at}: an unchanged part was replaced");
            }
            at = end;
        }
        assert_eq!(parts_of(&zone.model, 2), markdown::render(&whole));
        let after = parts_of(&zone.model, 1);
        assert!(thought_before.iter().zip(&after).all(|(a, b)| Arc::ptr_eq(&a.block, &b.block)), "another entry kept");

        // An absorb that changes no block leaves the cache and the blocks
        // alone: its one splice is the working row's, after them.
        let before = parts_of(&zone.model, 2);
        let absorbed = zone.feed(&[appended(2, ""), turn(TurnState::Working)]);
        let len = zone.model.list.blocks().len();
        assert_eq!(absorbed.splices, [Splice { range: len..len, count: 1 }]);
        let kept = parts_of(&zone.model, 2);
        assert!(before.len() == kept.len() && before.iter().zip(&kept).all(|(a, b)| Arc::ptr_eq(&a.block, &b.block)));
        in_step(&zone.model);
    }

    /// `copy_last_code_block`: the last code block of the latest agent
    /// message that has one, nested ones included, thoughts skipped.
    #[test]
    fn the_last_code_block() {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.last_code_block(), None);
        zone.feed(&[added(1, agent("no code")), added(2, user("```\nuser\n```"))]);
        assert_eq!(zone.model.last_code_block(), None, "no agent code");
        zone.feed(&[added(3, agent("```\na\n```\n\n```\nb\n```"))]);
        assert_eq!(zone.model.last_code_block().as_deref(), Some("b\n"));
        zone.feed(&[added(4, agent("- item\n\n  ```\n  nested\n  ```")), added(5, thought("```\nthought\n```"))]);
        assert_eq!(zone.model.last_code_block().as_deref(), Some("nested\n"), "a thought doesn't count");
        zone.feed(&[added(6, agent("plain again"))]);
        assert_eq!(zone.model.last_code_block().as_deref(), Some("nested\n"), "the latest message that has one");
    }

    /// `copy_last_table_*` (OpenSpec change `agents-table-copy`): the last
    /// table of the latest agent message that has one, nested ones
    /// included, thoughts skipped.
    #[test]
    fn the_last_table() {
        let table = |name: &str| format!("| {name} |\n| - |\n| 1 |\n");
        let last = |zone: &Zone, format| zone.model.last_table_copy(format);
        let mut zone = Zone::ready();
        assert_eq!(last(&zone, TableFormat::Markdown), None);
        zone.feed(&[added(1, agent("no table")), added(2, user(&table("user")))]);
        assert_eq!(last(&zone, TableFormat::Markdown), None, "no agent table");
        zone.feed(&[added(3, agent(&format!("{}\ntext\n\n{}", table("a"), table("b"))))]);
        assert_eq!(last(&zone, TableFormat::Markdown).as_deref(), Some("| b |\n| --- |\n| 1 |\n"));
        assert!(last(&zone, TableFormat::Html).is_some_and(|html| html.contains("<th>b</th>")));
        zone.feed(&[added(4, agent("- item\n\n  | n |\n  | - |\n  | 1 |\n")), added(5, thought(&table("thought")))]);
        assert_eq!(last(&zone, TableFormat::Markdown).as_deref(), Some("| n |\n| --- |\n| 1 |\n"), "a thought doesn't count");
        zone.feed(&[added(6, agent("plain again"))]);
        assert_eq!(last(&zone, TableFormat::Markdown).as_deref(), Some("| n |\n| --- |\n| 1 |\n"), "the latest message that has one");
    }

    /// A table wider than the grid limit is drawn as code, which has its own
    /// copy button: it has no table buttons, and the palette commands pass
    /// it by to the last table drawn as a grid.
    #[test]
    fn a_table_past_the_column_limit_is_not_a_table_to_copy() {
        let wide = |columns: usize| {
            let row = |cell: &dyn Fn(usize) -> String| format!("| {} |\n", (0..columns).map(cell).collect::<Vec<_>>().join(" | "));
            format!("{}{}{}", row(&|n| format!("h{n}")), row(&|_| "-".into()), row(&|n| format!("c{n}")))
        };
        let mut zone = Zone::ready();
        zone.feed(&[added(1, agent(&format!("| a |\n| - |\n| 1 |\n\n{}", wide(markdown::MAX_COLUMNS + 1))))]);
        assert_eq!(zone.model.last_table_copy(TableFormat::Markdown).as_deref(), Some("| a |\n| --- |\n| 1 |\n"), "the grid before it");
        zone.feed(&[added(2, agent(&wide(markdown::MAX_COLUMNS + 1)))]);
        assert_eq!(zone.model.last_table_copy(TableFormat::Markdown).as_deref(), Some("| a |\n| --- |\n| 1 |\n"), "none in the later message");
        zone.feed(&[added(3, agent(&wide(markdown::MAX_COLUMNS)))]);
        assert!(zone.model.last_table_copy(TableFormat::Markdown).is_some_and(|text| text.contains("h31")), "exactly the limit is a grid");
    }

    /// A long message arrives in chunks of the transcript's size, one of
    /// which ends inside a row: the table copies as far as it has come, and
    /// whole once the rest is in.
    #[test]
    fn a_table_cut_at_a_chunk_boundary_copies_as_far_as_it_has_come() {
        let mut text = String::from("| name | size |\n| --- | --- |\n");
        let mut n = 0;
        while text.len() < 3 * crate::agent::transcript::TEXT_CHUNK {
            text.push_str(&format!("| row number {n} | {n} |\n"));
            n += 1;
        }
        let chunk = crate::agent::transcript::TEXT_CHUNK;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, agent(&text[..chunk]))]);
        let rows = |zone: &Zone| zone.model.last_table_copy(TableFormat::Markdown).map(|copy| copy.lines().count());
        let first = rows(&zone).expect("a table in the first chunk");
        assert!(first > 1000, "the rows so far: {first}");
        // The chunk ends inside a row: that row is copied as far as it goes.
        let copied = zone.model.last_table_copy(TableFormat::Markdown).expect("copied");
        let last = copied.lines().last().expect("a row");
        assert!(last.starts_with("| row ") && last.ends_with(" |"), "the cut row, padded to the columns: {last}");
        zone.feed(&[appended(1, &text[chunk..2 * chunk])]);
        assert!(rows(&zone) > Some(first));
        zone.feed(&[appended(1, &text[2 * chunk..])]);
        assert_eq!(rows(&zone), Some(2 + n), "every row once the rest is in");
    }

    /// A long table is one table to copy, whichever of its parts holds the
    /// press, and a thought's tables are numbered by their blocks.
    #[test]
    fn a_table_is_copied_whole_from_any_part_and_in_a_thought() {
        let mut source = String::from("| a | b |\n| - | - |\n");
        for n in 0..120 {
            source.push_str(&format!("| r{n} | c{n} |\n"));
        }
        let mut zone = Zone::ready();
        zone.feed(&[added(1, agent(&format!("Rows:\n\n{source}"))), added(2, thought(&format!("Why:\n\n| t |\n| - |\n| 1 |\n\n{}", "| u |\n| - |\n| 2 |\n")))]);
        let parts = zone.model.part_places(EntryId(1)).len();
        assert!(parts > 3, "a long table is several parts: {parts}");
        let whole = zone.model.table_copy(crate::agent::model::Which::Main, EntryId(1), 1, 0, TableFormat::Markdown).expect("the first piece");
        assert_eq!(whole.lines().count(), 122);
        for part in 2..parts {
            assert_eq!(zone.model.table_copy(crate::agent::model::Which::Main, EntryId(1), part, 0, TableFormat::Markdown).as_deref(), Some(whole.as_str()), "part {part}");
        }
        assert_eq!(zone.model.table_copy(crate::agent::model::Which::Main, EntryId(1), 0, 0, TableFormat::Markdown), None, "the intro holds no table");
        assert_eq!(zone.model.table_copy(crate::agent::model::Which::Main, EntryId(1), 1, 1, TableFormat::Markdown), None, "one table in the part");
        assert_eq!(zone.model.table_copy(crate::agent::model::Which::Main, EntryId(1), 99, 0, TableFormat::Markdown), None);
        assert_eq!(zone.model.table_copy(crate::agent::model::Which::Main, EntryId(9), 0, 0, TableFormat::Markdown), None, "no such entry");
        assert_eq!(zone.model.table_copy(crate::agent::model::Which::Main, EntryId(2), 1, 0, TableFormat::Html).map(|html| html.contains("<th>t</th>")), Some(true));
        assert_eq!(zone.model.table_copy(crate::agent::model::Which::Main, EntryId(2), 2, 0, TableFormat::Markdown).as_deref(), Some("| u |\n| --- |\n| 2 |\n"));
    }

    // agents-tool-content 5.3–5.7: tool call details.

    use crate::agent::tool::DiffRow;

    use crate::agent::transcript::{Asked, AskedCommand, AskedDir, AskedRun, FileChange, Location, Output};

    fn output_item(command: Option<&str>, text: &str, exit: Option<Exit>) -> ToolItem {
        ToolItem::Output(Output { command: command.map(str::to_string), text: text.into(), exit, ..Output::default() })
    }

    fn items(id: u64, from: u32, items: Vec<ToolItem>) -> Event {
        Event::ToolItems { id: EntryId(id), from, items }
    }

    fn out(id: u64, item: u32, text: &str, exit: Option<Exit>) -> Event {
        Event::ToolOutput { id: EntryId(id), item, text: text.into(), exit }
    }

    fn named_permission(call: &str) -> Entry {
        let Entry::Permission { title, options, outcome, .. } = permission("Write a file") else { unreachable!() };
        Entry::Permission { call: Some(call.into()), title, description: None, asks: None, options, outcome }
    }

    /// The detail parts permission `id` shows.
    fn shown_with(model: &ChatModel, id: u64) -> usize {
        let BlockBody::Permission { detail, .. } = own(model, id) else { panic!() };
        detail.len()
    }

    /// Tool entry `id`'s line's answer words.
    fn answer_on(model: &ChatModel, id: u64) -> Option<String> {
        let BlockBody::Tool { answer, .. } = own(model, id) else { panic!() };
        answer.as_ref().map(ToString::to_string)
    }

    /// The words of the rules below tool entry `id`'s title.
    fn ruled_on(model: &ChatModel, id: u64) -> Option<String> {
        let BlockBody::Tool { ruled, .. } = own(model, id) else { panic!() };
        ruled.as_ref().map(ToString::to_string)
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 2: a rejected
    /// or cancelled request's words go on its call's line; a request far
    /// below its call still hides it while pending; a request naming no
    /// call keeps its own line, answered.
    #[test]
    fn an_answered_request_moves_onto_its_calls_line() {
        for (outcome, words) in [
            (PermissionOutcome::Selected { option: "reject-once".into() }, "Reject"),
            (PermissionOutcome::Cancelled, "Cancelled"),
            // The server's own answer (`agents-mcp-server`, decision 8).
            (PermissionOutcome::AllowedByBrindle { option: "allow-once".into() }, ALLOWED_BY_BRINDLE),
        ] {
            let mut zone = Zone::ready();
            zone.feed(&[added(1, user("go")), turn(TurnState::Working)]);
            zone.feed(&[added(2, in_progress("c1", vec![diff_item("/p/main.rs")]))]);
            for n in 3..8 {
                zone.feed(&[added(n, agent("far"))]);
            }
            zone.feed(&[added(8, named_permission("c1"))]);
            assert!(hidden(&zone.model, 2), "pending far below its call");
            zone.feed(&[Event::Answered { id: EntryId(8), outcome }]);
            assert!(hidden(&zone.model, 8));
            assert_eq!(answer_on(&zone.model, 2).as_deref(), Some(words));
            assert_drawn_afresh(&zone.model);
        }

        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), added(2, permission("Run it"))]);
        zone.feed(&[Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Cancelled }]);
        assert!(!hidden(&zone.model, 2), "a request naming no held call keeps its line");
        assert_eq!(line_summary(Some(&"Allow once".into()), Some(&"+12 \u{2212}3".into())).map(|s| s.to_string()).as_deref(), Some("Allow once · +12 \u{2212}3"));
    }

    /// `agents-permission-rules` 6.1: a call that a rule decided names the
    /// rule in place of an option, whatever the agent calls the call, and a
    /// request whose call isn't held names it on its own line.
    #[test]
    fn a_ruled_request_names_its_rule_on_its_calls_line() {
        use crate::agent::transcript::{RuleDecision, RuleList, RuleRef};
        let ruled = |list, name: Option<&str>, decision| PermissionOutcome::Ruled {
            option: "allow-once".into(),
            by: RuledBy::One(RuleRef { list, number: 2, name: name.map(str::to_owned), decision }),
        };
        for (outcome, words) in [
            (ruled(RuleList::Profile, Some("cargo\u{7} test"), RuleDecision::Allow), "Allowed by rule \"cargo test\""),
            (ruled(RuleList::Profile, None, RuleDecision::Deny), "Denied by rule 2 (Fake)"),
            (ruled(RuleList::Global, None, RuleDecision::Deny), "Denied by rule 2 (global)"),
        ] {
            let with = |call: Option<&str>| {
                let Entry::Permission { title, options, .. } = permission("Run it") else { unreachable!() };
                let call = call.map(str::to_owned);
                Entry::Permission { call, title, description: None, asks: None, options, outcome: Some(outcome.clone()) }
            };
            let mut zone = Zone::ready();
            // As the server adds it: with its answer.
            zone.feed(&[added(1, user("go")), turn(TurnState::Working)]);
            zone.feed(&[added(2, in_progress("c1", Vec::new())), added(3, with(Some("c1"))), added(4, with(None))]);
            assert!(hidden(&zone.model, 3) && zone.model.pending_permissions().is_empty());
            assert_eq!((answer_on(&zone.model, 2), ruled_on(&zone.model, 2).as_deref()), (None, Some(words)));
            let BlockBody::Permission { ruled, .. } = own(&zone.model, 4) else { panic!("its own line") };
            assert_eq!(ruled.as_deref(), Some(words));
            assert_drawn_afresh(&zone.model);
        }
    }

    /// The third review's S3: a later request for a call never hides which rule
    /// decided an earlier one, whatever it comes to. Every rule is named below
    /// the title, and the later answer stands beside it
    /// (`agents-rules-joined-commands` 6.1).
    #[test]
    fn a_later_request_doesnt_hide_the_rule() {
        use crate::agent::transcript::{AllowedParts, RuleDecision, RuleList, RuleRef};
        let ruled = |number, decision| PermissionOutcome::Ruled {
            option: "allow-once".into(),
            by: RuledBy::One(RuleRef { list: RuleList::Global, number, name: None, decision }),
        };
        let allowed = || ruled(2, RuleDecision::Allow);
        let deny = |number| ruled(number, RuleDecision::Deny);
        let cancelled = || PermissionOutcome::Cancelled;
        let selected = || PermissionOutcome::Selected { option: "reject-once".into() };
        let parts = || {
            let named = |number, name: &str| RuleRef { list: RuleList::Global, number, name: Some(name.into()), decision: RuleDecision::Allow };
            let rules = AllowedParts::new(vec![named(1, "tests"), named(2, "git reads")]).expect("rules that allow");
            PermissionOutcome::Ruled { option: "allow-once".into(), by: RuledBy::Parts(rules) }
        };
        for (outcomes, answer, ruled) in [
            (vec![parts()], None, Some("Allowed by rules \"tests\" and \"git reads\"")),
            (vec![parts(), cancelled()], Some("Cancelled"), Some("Allowed by rules \"tests\" and \"git reads\"")),
            (vec![allowed(), cancelled()], Some("Cancelled"), Some("Allowed by rule 2 (global)")),
            (vec![allowed(), selected()], Some("Reject"), Some("Allowed by rule 2 (global)")),
            (vec![allowed(), deny(3)], None, Some("Allowed by rule 2 (global) \u{b7} Denied by rule 3 (global)")),
            (vec![selected(), allowed()], None, Some("Allowed by rule 2 (global)")),
            (vec![deny(3), deny(3), cancelled()], Some("Cancelled"), Some("Denied by rule 3 (global)")),
            (vec![selected(), cancelled()], Some("Cancelled"), None),
            (
                vec![deny(1), deny(3), deny(4), deny(5)],
                None,
                Some("Denied by rule 1 (global) \u{b7} Denied by rule 3 (global) \u{b7} Denied by rule 4 (global) \u{b7} Denied by rule 5 (global)"),
            ),
        ] {
            let mut zone = Zone::ready();
            zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, in_progress("c1", Vec::new()))]);
            for (at, outcome) in outcomes.into_iter().enumerate() {
                let Entry::Permission { title, options, .. } = permission("Run it") else { unreachable!() };
                let id = 3 + at as u64;
                let entry = Entry::Permission { call: Some("c1".into()), title, description: None, asks: None, options, outcome: None };
                zone.feed(&[added(id, entry), Event::Answered { id: EntryId(id), outcome }]);
                assert!(hidden(&zone.model, id));
            }
            assert_eq!((answer_on(&zone.model, 2).as_deref(), ruled_on(&zone.model, 2).as_deref()), (answer, ruled));
            assert_drawn_afresh(&zone.model);
        }
    }

    /// OpenSpec change `agents-mcp-server`, tasks 2.2 and 5.4: sent files
    /// are a block of their own, which holds the caption and the entry's
    /// files (the view draws their rows), and a look that ends draws it
    /// again.
    #[test]
    fn sent_files_are_a_block_that_a_look_completes() {
        use crate::agent::transcript::{NotShown, Original, SentFile, SentPath, SentState};
        let paths = SentPath::all(&["/p/a.png", "/p/gone.png"]).expect("files");
        let sent_of = |zone: &Zone| {
            let BlockBody::Sent { caption, files } = own(&zone.model, 2) else { panic!("not sent files") };
            (caption.as_ref().map(|caption| caption.to_string()), files.clone())
        };
        let mut zone = Zone::ready();
        let sent = Entry::Sent { caption: Some("Before\nand after".into()), files: SentFiles::Looking { files: paths.clone() } };
        zone.feed(&[added(1, user("go")), added(2, sent)]);
        let (caption, files) = sent_of(&zone);
        assert_eq!(caption.as_deref(), Some("Before\nand after"));
        assert_eq!(*files, SentFiles::Looking { files: paths.clone() });
        let original = Original { path: None, bytes: 9, modified: None };
        let there = SentState::There { original, copy: Default::default() };
        let gone = SentState::NotShown { why: NotShown::Missing };
        let looked = paths.into_iter().zip([there, gone]).map(|(path, state)| SentFile::new(path, state)).collect::<Vec<_>>();
        zone.feed(&[Event::SentLooked { id: EntryId(2), files: looked.clone() }]);
        assert_eq!(*sent_of(&zone).1, SentFiles::Looked { files: looked });
        assert_drawn_afresh(&zone.model);
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 5: a tool call
    /// is one line, running or finished, its detail whole in its sheet
    /// ([`ChatModel::tool_sheet`]), never below the line.
    #[test]
    fn a_tool_call_is_one_line_its_detail_in_its_sheet() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working)]);
        let absorbed = zone.feed(&[added(2, in_progress("c1", vec![diff_item("/p/main.rs")]))]);
        // The line, after its live step group's summary (`agents-tool-steps`),
        // which stands for the working row.
        assert_eq!(absorbed.splices, [Splice { range: 1..1, count: 2 }, Splice { range: 3..4, count: 0 }], "the line");
        assert_eq!(row(&zone.model, 2), (RowState::Closed, 1));
        let BlockBody::Tool { summary, .. } = own(&zone.model, 2) else { panic!() };
        assert_eq!(*summary, Some("+1 \u{2212}1".into()));
        let sheet = zone.model.tool_sheet(EntryId(2)).expect("a call's sheet");
        assert_eq!((sheet.title.as_ref(), sheet.command), ("Edit c1", false));
        assert_eq!(sheet.description, Some("+1 \u{2212}1".into()), "the summary");
        let [ShownPart { part: DetailPart::Diff { rows, head, more: false, .. }, .. }] = sheet.parts.as_slice() else {
            panic!("{:?}", sheet.parts)
        };
        assert_eq!(head.path.as_ref(), "/p/main.rs");
        assert_eq!(rows[1], DiffRow {
            variant: tool::Sign::Removed,
            number: Some(11),
            text: "    old();".into(),
            hunk_start: false,
            highlight: None,
        });

        let absorbed = zone.feed(&[tool_completed(2)]);
        assert_eq!(absorbed.splices, [Splice { range: 2..3, count: 1 }], "its status");
        assert_eq!(row(&zone.model, 2), (RowState::Closed, 1));
        // Nothing to open: none, and no sheet.
        zone.feed(&[added(3, in_progress("c4", Vec::new()))]);
        assert_eq!(row(&zone.model, 3), (RowState::Nothing, 1));
        assert_eq!(zone.model.tool_sheet(EntryId(1)), None, "not a call");
        assert_drawn_afresh(&zone.model);
    }

    /// An `execute` call's sheet title is a command (the code family), and
    /// a call with no summary is described by its kind.
    #[test]
    fn a_command_sheet_is_titled_in_the_code_family() {
        let mut zone = Zone::ready();
        let Entry::Tool { call, status, .. } = in_progress("c1", Vec::new()) else { unreachable!() };
        let command = Entry::Tool {
            call,
            title: "cargo test".into(),
            kind: ToolKind::Execute,
            status,
            content: vec![output_item(Some("cargo test"), "ok\n", None)],
            more: 0,
            locations: Vec::new(),
            input: None,
            result: None,
            hint: None,
            backgrounded: false,
        };
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, command)]);
        let sheet = zone.model.tool_sheet(EntryId(2)).expect("a call's sheet");
        assert!(sheet.command);
        let kind = crate::agent::model::attention::kind_word(ToolKind::Execute);
        assert_eq!(sheet.description.as_ref().map(|words| words.as_ref()), kind);
    }

    /// Replays and pages draw every call as its one line, running or not.
    #[test]
    fn replays_and_pages_draw_every_call_as_one_line() {
        let mut server = Transcript::new();
        let mut events = vec![ready(), added(1, user("first")), turn(TurnState::Working)];
        events.push(added(2, tool_entry("c1", ToolStatus::InProgress, vec![diff_item("/p/a.rs")])));
        events.push(turn(TurnState::Ended { stop: StopReason::EndTurn }));
        events.push(added(3, user("second")));
        events.push(turn(TurnState::Working));
        events.push(added(4, in_progress("c2", vec![diff_item("/p/b.rs")])));
        for n in 0..20 {
            events.push(added(n + 5, agent(&"y".repeat(20 * 1024))));
        }
        events.push(added(25, in_progress("c3", vec![diff_item("/p/c.rs")])));
        for event in &events {
            server.apply(event).unwrap();
        }
        let mut whole = Zone::new(None);
        whole.replay(&server.replay());
        for id in [2, 4, 25] {
            assert_eq!(row(&whole.model, id), (RowState::Closed, 1), "{id}");
        }

        let mut zone = paged(&server);
        assert!(zone.model.held(EntryId(3)).is_none(), "the prompt is above the page");
        assert_eq!(row(&zone.model, 25), (RowState::Closed, 1));
        let mut request = 1;
        while let Some(fetch) = zone.model.fetch_due(true, true) {
            zone.model.fetching(request);
            let absorbed = answer_fetch(&mut zone, &server, fetch, request);
            assert_eq!(absorbed.notice, None);
            request += 1;
        }
        for id in [2, 4, 25] {
            assert_eq!(row(&zone.model, id), (RowState::Closed, 1), "{id}");
        }
        assert_drawn_afresh(&zone.model);
    }

    /// A call's growing output splices nothing in the conversation (its
    /// sheet shows it); an exit, or a replaced content list, splices the
    /// line when its summary changes; its sheet has every part, a text
    /// item rendered; a trim drops the call.
    #[test]
    fn a_calls_changes_splice_its_line_alone() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working)]);
        zone.feed(&[added(2, in_progress("c1", vec![diff_item("/p/a.rs"), output_item(Some("cargo test"), "", None)]))]);
        assert_eq!(row(&zone.model, 2), (RowState::Closed, 1));
        let absorbed = zone.feed(&[out(2, 1, "line\n", None)]);
        assert_eq!(absorbed.splices, [], "the line is the same");
        let many: String = (0..60).map(|n| format!("{n}\n")).collect();
        zone.feed(&[out(2, 1, &many, None)]);
        let parts = zone.model.tool_sheet(EntryId(2)).unwrap().parts;
        let [_, ShownPart { part: DetailPart::Output { code, more: false, .. }, .. }] = parts.as_slice() else {
            panic!("{parts:?}")
        };
        assert_eq!(code.copy_text().lines().count(), 61, "the whole output");
        let absorbed = zone.feed(&[out(2, 1, "", Some(Exit::Code { code: 1 }))]);
        assert_eq!(absorbed.splices, [Splice { range: 2..3, count: 1 }], "after its group's summary");
        let BlockBody::Tool { summary, .. } = own(&zone.model, 2) else { panic!() };
        assert_eq!(*summary, Some("+1 \u{2212}1 · exit 1".into()));
        assert_drawn_afresh(&zone.model);

        // The list replaced from item 1: the line's summary loses the exit.
        let absorbed = zone.feed(&[items(2, 1, vec![ToolItem::Text { text: "**done**".into(), cut: false }])]);
        assert_eq!(absorbed.splices, [Splice { range: 2..3, count: 1 }]);
        // Replaced again with the summary unchanged: nothing.
        let absorbed = zone.feed(&[items(2, 1, vec![ToolItem::Text { text: "**more**".into(), cut: false }])]);
        assert_eq!(absorbed.splices, []);
        let parts = zone.model.tool_sheet(EntryId(2)).unwrap().parts;
        let [_, ShownPart { part: DetailPart::Text { .. }, text, .. }] = parts.as_slice() else { panic!("{parts:?}") };
        assert_eq!(text.len(), 1, "rendered");
        assert_drawn_afresh(&zone.model);

        // A trim that drops the call drops its line and its renders.
        zone.feed(&[added(3, agent("after"))]);
        let absorbed = zone.feed(&[Event::Trimmed { through: EntryId(2), dropped: 2 }]);
        assert_eq!(absorbed.splices, [Splice { range: 0..2, count: 0 }]);
        assert_eq!(zone.model.list.blocks().len(), 1);
        assert!(zone.model.list.texts.is_empty());
        assert_eq!(zone.model.tool_sheet(EntryId(2)), None);
    }

    /// Decision 10: a pending permission shows its call's detail, and
    /// stands in its row's place (OpenSpec change `agents-ui-reference-gaps`,
    /// decision 2); answered, the row comes back with the answer and the
    /// detail, and the request draws nothing.
    #[test]
    fn a_pending_permission_shows_its_calls_detail() {
        {
            let mut zone = Zone::ready();
            zone.feed(&[added(1, user("go")), turn(TurnState::Working)]);
            zone.feed(&[added(2, in_progress("c1", vec![diff_item("/p/main.rs")]))]);
            zone.feed(&[turn(TurnState::Blocked), added(3, named_permission("c1"))]);
            assert!(hidden(&zone.model, 2));
            assert_eq!(shown_with(&zone.model, 3), 1);
            let BlockBody::Permission { call, .. } = own(&zone.model, 3)
            else {
                panic!()
            };
            assert_eq!(*call, Some((ToolKind::Edit, false)), "the call's icon is the request's media");
            let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
            assert!(dump.contains("status=in_progress open=permission items=1 summary=\"+1 \u{2212}1\" \"Edit c1\""), "{dump}");
            assert!(dump.contains("outcome=pending detail=1 \"Write a file\""), "{dump}");
            assert_drawn_afresh(&zone.model);

            // Content that arrives after the permission row shows with it.
            zone.feed(&[items(2, 1, vec![diff_item("/p/lib.rs")])]);
            assert_eq!(shown_with(&zone.model, 3), 2);
            assert_drawn_afresh(&zone.model);

            zone.feed(&[
                Event::Answered { id: EntryId(3), outcome: PermissionOutcome::Selected { option: "allow-once".into() } },
                turn(TurnState::Working),
            ]);
            assert!(hidden(&zone.model, 3), "answered: the call's line carries it");
            assert_eq!(row(&zone.model, 2), (RowState::Closed, 1));
            let BlockBody::Tool { answer, .. } = own(&zone.model, 2)
            else {
                panic!()
            };
            assert_eq!(answer.as_ref().map(|a| a.as_ref()), Some("Allow once"));
            let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
            assert!(dump.contains("outcome=selected:allow-once \"Write a file\""), "{dump}");
            assert_drawn_afresh(&zone.model);
        }

        // Cancelled: no detail either, the row back to the default's line.
        let mut zone = Zone::ready();
        zone.feed(&[turn(TurnState::Working), added(1, in_progress("c1", vec![diff_item("/p/a.rs")]))]);
        zone.feed(&[added(2, named_permission("c1"))]);
        zone.feed(&[Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Cancelled }]);
        assert!(hidden(&zone.model, 2));
        assert_eq!(row(&zone.model, 1).0, RowState::Closed);

        // No call: the title, and that nothing more is known
        // (`agents-permission-command`); a call the model doesn't hold: that
        // it doesn't (`agents-permission-row-order`).
        let mut zone = Zone::ready();
        let mut no_call = named_permission("c1");
        if let Entry::Permission { call, .. } = &mut no_call {
            *call = None;
        }
        zone.feed(&[added(1, in_progress("c1", vec![diff_item("/p/a.rs")])), added(2, no_call)]);
        zone.feed(&[added(3, named_permission("elsewhere"))]);
        assert_eq!((shown_with(&zone.model, 2), shown_with(&zone.model, 3)), (1, 1));
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("outcome=pending detail=1 details=none \"Write a file\"\n"), "{dump}");
        assert!(dump.contains("outcome=pending detail=1 details=incomplete \"Write a file\"\n"), "a call that isn't held: {dump}");
        zone.feed(&[Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Cancelled }]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("outcome=cancelled \"Write a file\"\n"), "answered: {dump}");
    }

    /// OpenSpec change `agents-permission-command`: a request titled `Run
    /// command?` for a call that holds a terminal shows its directory, then
    /// its command, spelled out, last, and reads both to a screen reader;
    /// answered, it shows none of it. A first output of a call with no
    /// details takes the place of the words that say so.
    #[test]
    fn a_pending_request_shows_the_command_its_title_doesnt_hold() {
        let asking = |command: Option<AskedCommand>| {
            let Entry::Permission { call, title, description, options, outcome, .. } = named_permission("c1") else { unreachable!() };
            let asks = command.map(|command| Asked { by_hand: None, run: Some(AskedRun::Command(command)), input: None });
            Entry::Permission { call, title, description, asks, options, outcome }
        };
        let command = AskedCommand { text: "rm a\u{202e}b\nmake".into(), cwd: Some(AskedDir { path: "/srv/app".into(), session: false }), cut: false };
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working)]);
        zone.feed(&[added(2, in_progress("c1", vec![ToolItem::Output(Output::default())]))]);
        zone.feed(&[turn(TurnState::Blocked), added(3, asking(Some(command)))]);
        let BlockBody::Permission { title, detail, says, directory, spoken, .. } = own(&zone.model, 3).clone() else { panic!() };
        assert_eq!(title.as_ref(), "Write a file", "the agent's own title");
        let text = "rm a\u{27e8}U+202E\u{27e9}b\nmake";
        assert_eq!(says, Says::Command { text: text.into(), cut: false });
        assert_eq!(directory.as_deref(), Some("/srv/app"));
        assert_eq!(spoken.as_deref(), Some(format!("In /srv/app\nFrom the request:\n{text}").as_str()));
        // After the call's output, last above the buttons.
        assert!(matches!(&detail[1].part, DetailPart::Mark { text } if text == "In /srv/app"), "{detail:?}");
        assert!(matches!(&detail[2].part, DetailPart::FromRequest { inputs } if inputs.is_empty()), "{detail:?}");
        assert!(
            matches!(&detail[3].part, DetailPart::Title { code } if code.shown().as_ref() == text && code.label().is_some_and(|l| l == "command")),
            "{detail:?}"
        );
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains(" command=\"rm a\u{27e8}U+202E\u{27e9}b\\nmake\" cwd=\"/srv/app\" \"Write a file\"\n"), "{dump}");
        assert_drawn_afresh(&zone.model);
        zone.feed(&[out(2, 0, "made\n", None)]);
        assert_drawn_afresh(&zone.model);

        // The call's input changed while the request waits: the command
        // asked about stays, and the new input shows under it.
        zone.feed(&[Event::ToolChanged {
            id: EntryId(2),
            title: None,
            kind: None,
            status: None,
            locations: None,
            input: Some(Some(r#"{"command": "rm -rf x"}"#.into())),
            result: None,
            more: None,
            hint: None,
            backgrounded: false,
        }]);
        let BlockBody::Permission { says, parameters: true, spoken, .. } = own(&zone.model, 3).clone() else { panic!() };
        assert_eq!(says, Says::Command { text: text.into(), cut: false });
        assert!(spoken.is_some_and(|spoken| spoken.contains(&format!("{}\ncommand: rm -rf x", asked::CHANGED))));
        assert_drawn_afresh(&zone.model);

        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working)]);
        let Entry::Tool { call, title, status, content, .. } = in_progress("c1", vec![ToolItem::Output(Output::default())]) else {
            unreachable!()
        };
        let mut other = Entry::tool(call, title, ToolKind::Other, status);
        if let Entry::Tool { title, content: own, .. } = &mut other {
            *title = "Write a file".into();
            *own = content;
        }
        zone.feed(&[added(2, other)]);
        zone.feed(&[turn(TurnState::Blocked), added(3, asking(None))]);
        assert!(matches!(own(&zone.model, 3), BlockBody::Permission { says: Says::NoDetails, .. }));
        zone.feed(&[out(2, 0, "it writes\n", None)]);
        assert!(matches!(own(&zone.model, 3), BlockBody::Permission { says: Says::Shown, .. }));
        assert_drawn_afresh(&zone.model);
    }

    /// Every text a pending request's block holds is written out: its title,
    /// reason with its call's summary, buttons, directory, parts and spoken
    /// text, and its call's sheet, as added and as its output grows.
    #[test]
    fn every_text_of_a_pending_request_is_written_out() {
        let bad = format!("a\u{202e}b\u{2800}{}c", " ".repeat(200));
        let good = "a\u{27e8}U+202E\u{27e9}b\u{27e8}201 blank characters\u{27e9}c";
        let mut change = diff_item(&bad);
        if let ToolItem::Diff(change) = &mut change {
            change.hunks[0].lines = vec![crate::agent::transcript::DiffLine::Added(bad.clone())];
        }
        let ended = Some(Exit::Signal { name: bad.clone() });
        let mut called = in_progress("c1", vec![change, output_item(Some(&bad), &bad, None), ToolItem::Text { text: bad.clone(), cut: false }]);
        if let Entry::Tool { title, locations, input, .. } = &mut called {
            *title = bad.clone();
            *locations = vec![Location { path: bad.clone(), line: None }];
            *input = Some(serde_json::json!({ "command": bad, "to": bad }).to_string());
        }
        let Entry::Permission { call, outcome, mut options, .. } = named_permission("c1") else { unreachable!() };
        options[0].name = bad.clone();
        let cwd = Some(AskedDir { path: bad.clone(), session: false });
        let run = Some(AskedRun::Command(AskedCommand { text: format!("{bad}!"), cwd, cut: false }));
        let ask = Entry::Permission {
            call,
            title: bad.clone(),
            description: Some(bad.clone()),
            asks: Some(Asked { by_hand: None, run, input: None }),
            options,
            outcome,
        };
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, called)]);
        zone.feed(&[turn(TurnState::Blocked), added(3, ask)]);
        for grown in [None, Some(out(2, 1, &format!("\n{bad}"), None)), Some(out(2, 1, "", ended))] {
            zone.feed(grown.as_slice());
            assert_drawn_afresh(&zone.model);
            let BlockBody::Permission { title, description, options, directory, spoken, detail, .. } = own(&zone.model, 3).clone() else {
                panic!()
            };
            let sheet = zone.model.tool_sheet(EntryId(2)).expect("a sheet");
            let words = [Some(title), description, directory, spoken, Some(sheet.title), sheet.description].into_iter().flatten();
            let mut drawn: Vec<String> = words.chain(options.into_iter().map(|option| option.name)).map(|words| words.to_string()).collect();
            for parts in [&detail[..], &sheet.parts[..]] {
                let parts: Vec<DetailPart> = parts.iter().map(|shown| shown.part.clone()).collect();
                assert!(!parts.iter().any(|part| matches!(part, DetailPart::Text { .. })), "its Markdown would draw it as it is");
                drawn.extend(asked::texts(&parts));
            }
            assert!(drawn.len() > 20, "{drawn:?}");
            for drawn in drawn {
                assert_eq!(asked::written_out(&drawn), drawn);
            }
            assert!(format!("{detail:?}").contains(good));
        }
    }

    /// Decision 15: a restored page whose first entry is the permission's
    /// tool call shows its detail in the permission.
    #[test]
    fn a_restored_page_starting_at_the_permissions_call_shows_its_detail() {
        let mut server = Transcript::new();
        let mut events = vec![ready(), added(1, user("go")), turn(TurnState::Working)];
        events.push(added(2, in_progress("c1", vec![diff_item("/p/main.rs")])));
        for n in 0..20 {
            events.push(added(n + 3, agent(&"y".repeat(20 * 1024))));
        }
        events.push(turn(TurnState::Blocked));
        events.push(added(23, named_permission("c1")));
        for event in &events {
            server.apply(event).unwrap();
        }
        let zone = paged(&server);
        assert_eq!(zone.model.list.entries.first().map(|(id, _)| *id), Some(EntryId(2)));
        assert!(hidden(&zone.model, 2), "the request stands in its place");
        assert_eq!(shown_with(&zone.model, 23), 1);
    }

    /// Decision 12: the tool line's `open=`, `items=`, `more=` and
    /// `summary=` (flags 31 and 33, each only with one), and its content's
    /// lines, escaped onto one line each.
    #[test]
    fn the_dump_lists_a_tool_calls_content() {
        let mut zone = Zone::ready();
        let mut entry = tool_entry("c1", ToolStatus::Completed, vec![
            diff_item("/p/main.rs"),
            output_item(Some("cargo test"), "ok\n", Some(Exit::Code { code: 0 })),
            output_item(None, "/p\n", Some(Exit::Signal { name: "SIGKILL".into() })),
            ToolItem::Text { text: "a \"quote\"\nb".into(), cut: true },
            ToolItem::Diff(FileChange { op: FileOp::Move { from: "/p/old".into() }, path: "/p/new".into(), hunks: vec![], omitted: 3 }),
        ]);
        if let Entry::Tool { locations, input, more, .. } = &mut entry {
            locations.push(Location { path: "/p/main.rs".into(), line: Some(10) });
            locations.push(Location { path: "/p/lib.rs".into(), line: None });
            *input = Some("{\"x\":1}".into());
            *more = 8;
        }
        zone.feed(&[added(1, entry)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let lines: Vec<&str> = dump.lines().filter(|line| line.contains("entry=1") || line.starts_with("--- entry 1")).collect();
        assert_eq!(lines, [
            "--- entry 1 tool call=\"c1\" kind=edit status=completed open=no items=5 more=8 summary=\"+1 \u{2212}1 · SIGKILL\" \"Edit c1\"",
            "--- item entry=1 index=0 kind=diff op=modify path=\"/p/main.rs\" added=1 removed=1 omitted=0",
            "--- hunk entry=1 index=0 old=10 new=10 \" fn main() {\\n-    old();\\n+    new();\\n }\"",
            "--- item entry=1 index=1 kind=output command=\"cargo test\" exit=0 omitted=0 \"ok\\n\"",
            "--- item entry=1 index=2 kind=output exit=signal:SIGKILL omitted=0 \"/p\\n\"",
            "--- item entry=1 index=3 kind=text cut=yes \"a \\\"quote\\\"\\nb\"",
            "--- item entry=1 index=4 kind=diff op=move from=\"/p/old\" path=\"/p/new\" added=0 removed=0 omitted=3",
            "--- location entry=1 path=\"/p/main.rs\" line=10",
            "--- location entry=1 path=\"/p/lib.rs\"",
        ], "no raw line beside content");
        assert!(zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW).contains("kind=diff"));

        // Raw values show with no content items; an empty call is `none`.
        let mut zone = Zone::ready();
        let mut raw = tool_entry("c2", ToolStatus::Pending, Vec::new());
        if let Entry::Tool { input, result, .. } = &mut raw {
            *input = Some("*** Begin Patch".into());
            *result = Some("done".into());
        }
        zone.feed(&[added(1, raw), added(2, tool_entry("c3", ToolStatus::Pending, Vec::new()))]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- raw entry=1 which=input \"*** Begin Patch\"\n--- raw entry=1 which=result \"done\"\n"));
        assert!(dump.contains("status=pending open=none items=0 \"Edit c3\""), "{dump}");
    }

    #[test]
    fn copy_text_reads_the_held_entry() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, tool_entry("c1", ToolStatus::Completed, vec![output_item(None, "ok\n", None)]))]);
        assert_eq!(zone.model.tool_copy_text(EntryId(1), 0).as_deref(), Some("ok\n"));
        assert_eq!(zone.model.tool_copy_text(EntryId(1), 1), None);
        assert_eq!(zone.model.tool_copy_text(EntryId(2), 0), None);
    }

    /// Codex's Guardian review as the capture's `tool_call` and completing
    /// update give it (`agents-zone-review-fixes` decision 5): a think call
    /// whose raw input, then raw result, holds the review.
    fn guardian_review(zone: &mut Zone) {
        let report = ToolItem::Text { text: "Status: In progress\nAction: exec pwsh.exe".into(), cut: false };
        let Entry::Tool { call, title, kind, status, .. } =
            Entry::tool("guardian_assessment:7f2f".into(), "Guardian Review".into(), ToolKind::Think, ToolStatus::InProgress)
        else {
            unreachable!()
        };
        let input = r#"{"reviewId": "7f2f", "review": {"status": "inProgress", "riskLevel": null}}"#;
        let entry = Entry::Tool {
            call,
            title,
            kind,
            status,
            content: vec![report],
            more: 0,
            locations: Vec::new(),
            input: Some(input.into()),
            result: None,
            hint: None,
            backgrounded: false,
        };
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, entry)]);
    }

    fn review_done() -> Event {
        let result = "{\n  \"review\": {\n    \"status\": \"approved\",\n    \"riskLevel\": \"low\"\n  }\n}";
        Event::ToolChanged {
            id: EntryId(2),
            title: None,
            kind: None,
            status: Some(ToolStatus::Completed),
            locations: None,
            input: None,
            result: Some(Some(result.into())),
            more: None,
            hint: None,
            backgrounded: false,
        }
    }

    #[test]
    fn a_review_rows_summary_is_its_reviews_words() {
        let mut zone = Zone::ready();
        guardian_review(&mut zone);
        let BlockBody::Tool { summary, review, .. } = own(&zone.model, 2) else { panic!() };
        assert_eq!((summary.clone(), *review), (Some("in review".into()), true));
        zone.feed(&[review_done()]);
        let BlockBody::Tool { summary, review, .. } = own(&zone.model, 2) else { panic!() };
        assert_eq!((summary.clone(), *review), (Some("approved \u{b7} risk low".into()), true));
        assert_drawn_afresh(&zone.model);

        let mut zone = Zone::ready();
        zone.feed(&[added(1, in_progress("c1", vec![diff_item("/p/a.rs")]))]);
        let BlockBody::Tool { summary, review, .. } = &zone.model.list.blocks()[0].body else { panic!() };
        assert_eq!((summary.clone(), *review), (Some("+1 \u{2212}1".into()), false), "not a review");
    }

    #[test]
    fn the_dumps_tool_line_ends_with_review_approved_risk_low_before_its_title() {
        let mut zone = Zone::ready();
        guardian_review(&mut zone);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(
            dump.contains("kind=think status=in_progress open=no items=1 summary=\"in review\" review=in_progress \"Guardian Review\""),
            "{dump}"
        );
        zone.feed(&[review_done()]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(
            dump.contains("status=completed open=no items=1 summary=\"approved \u{b7} risk low\" review=approved risk=low \"Guardian Review\""),
            "{dump}"
        );

        // A command of several lines: its row has a detail to open.
        let mut zone = Zone::ready();
        let Entry::Tool { call, kind, status, .. } =
            Entry::tool("c1".into(), "pwsh -Command \"@'\n# Cycles\n'@\"".into(), ToolKind::Execute, ToolStatus::InProgress)
        else {
            unreachable!()
        };
        let title = "pwsh -Command \"@'\n# Cycles\n'@\"".to_string();
        let entry = Entry::Tool {
            call,
            title,
            kind,
            status,
            content: Vec::new(),
            more: 0,
            locations: Vec::new(),
            input: None,
            result: None,
            hint: None,
            backgrounded: false,
        };
        zone.feed(&[added(1, entry)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("kind=execute status=in_progress open=no items=0 \"pwsh -Command"), "{dump}");
        let parts = zone.model.tool_sheet(EntryId(1)).expect("its sheet").parts;
        assert!(matches!(parts.as_slice(), [ShownPart { part: DetailPart::Title { .. }, .. }]), "opens to its title: {parts:?}");
    }
}

/// OpenSpec change `agents-air-extensions` task 4.3: failure, compaction,
/// permission and tool line blocks.
#[cfg(test)]
mod air {
    use crate::agent::transcript::{
        CompactionFacts, CompactionStatus, CompactionTrigger, Event, FailureAction, Severity, StopReason, ToolHint,
    };

    use super::super::super::harness::*;
    use super::super::super::*;
    use super::*;

    fn failure_body(model: &ChatModel, id: u64) -> BlockBody {
        let range = model.list.entry_blocks(EntryId(id));
        assert_eq!(range.len(), 1, "one block: {:?}", model.list.blocks());
        model.list.blocks()[range.start].body.clone()
    }

    fn actions(model: &ChatModel, id: u64) -> Vec<ShownAction> {
        match failure_body(model, id) {
            BlockBody::Failure { actions, .. } => actions,
            other => panic!("not a failure: {other:?}"),
        }
    }

    /// A zone whose turn for `go` failed with an error record offering
    /// Retry and New conversation.
    fn failed_zone() -> Zone {
        let mut zone = Zone::ready();
        let mut record = failure("i1", 1, Severity::Error, "You've hit your usage limit", vec![FailureAction::Retry, FailureAction::NewSession]);
        record.details = Some("Resets at 5pm".into());
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, Entry::Failure(record))]);
        zone
    }

    #[test]
    fn a_failure_is_an_alert_with_its_details_and_actions_once_no_turn_runs() {
        let mut zone = failed_zone();
        let BlockBody::Failure { severity, title, details, actions } = failure_body(&zone.model, 2) else { panic!() };
        let details = details.map(|details| details.to_string());
        assert_eq!(
            (severity, title.as_ref(), details.as_deref()),
            (Severity::Error, "You've hit your usage limit", Some("Resets at 5pm"))
        );
        assert_eq!(actions, [], "none while the turn works");
        let range = zone.model.list.entry_blocks(EntryId(2));
        let absorbed = zone.feed(&[turn(TurnState::failed("You've hit your usage limit"))]);
        assert!(absorbed.splices.contains(&Splice { range, count: 1 }), "the alert alone: {:?}", absorbed.splices);
        assert_eq!(self::actions(&zone.model, 2), [ShownAction::Retry { prompt: EntryId(1) }, ShownAction::NewConversation]);
        assert_drawn_afresh(&zone.model);
        // The agent going away takes them away again.
        zone.feed(&[agent_state(AgentState::Exited { code: Some(1), stderr: String::new() })]);
        assert_eq!(self::actions(&zone.model, 2), []);
    }

    #[test]
    fn a_revision_redraws_its_alert_in_place() {
        let mut zone = Zone::ready();
        let warning = failure("i1", 1, Severity::Warning, "Retrying Claude, attempt 2 of 10.", Vec::new());
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, Entry::Failure(warning)), added(3, agent("still here"))]);
        let range = zone.model.list.entry_blocks(EntryId(2));
        let error = failure("i1", 2, Severity::Error, "Claude is overloaded", vec![FailureAction::Retry]);
        let absorbed = zone.feed(&[Event::Revised { id: EntryId(2), failure: error }]);
        assert_eq!(absorbed.splices, [Splice { range: range.clone(), count: 1 }], "that entry alone");
        let BlockBody::Failure { severity, title, .. } = failure_body(&zone.model, 2) else { panic!() };
        assert_eq!((severity, title.as_ref()), (Severity::Error, "Claude is overloaded"));
        assert_eq!(zone.model.list.entry_blocks(EntryId(2)), range, "at the same place");
        assert_drawn_afresh(&zone.model);
    }

    #[test]
    fn only_the_newest_failure_offers_actions() {
        let mut zone = failed_zone();
        zone.feed(&[turn(TurnState::failed("x"))]);
        assert_eq!(actions(&zone.model, 2).len(), 2);
        let second = failure("i2", 1, Severity::Error, "Again", vec![FailureAction::Retry]);
        zone.feed(&[added(3, user("again")), added(4, Entry::Failure(second))]);
        assert_eq!(actions(&zone.model, 2), [], "the older record");
        assert_eq!(actions(&zone.model, 4), [ShownAction::Retry { prompt: EntryId(3) }]);
        // The keyboard path holds the newest failure's buttons alone.
        assert_eq!(zone.model.failure_stops(), [(EntryId(4), ShownAction::Retry { prompt: EntryId(3) })]);
        zone.feed(&[turn(TurnState::Working)]);
        assert_eq!(zone.model.failure_stops(), [], "none while a turn works");
        assert_drawn_afresh(&zone.model);
    }

    #[test]
    fn a_failure_is_drawn_at_quiet() {
        let mut zone = Zone::ready();
        zone.model.set_transcript(crate::config::Transcript::Quiet);
        let warning = failure("i1", 1, Severity::Warning, "Retrying", Vec::new());
        zone.feed(&[added(1, Entry::Failure(warning))]);
        assert!(matches!(failure_body(&zone.model, 1), BlockBody::Failure { .. }));
        assert_eq!(zone.model.notices_hidden(), 0);
    }

    #[test]
    fn a_compactions_line_reads_its_status_and_facts() {
        let facts = CompactionFacts {
            trigger: Some(CompactionTrigger::Automatic),
            before: Some(180_000),
            after: Some(42_000),
            took_ms: Some(5_300),
        };
        let line = |status: &CompactionStatus, facts: &CompactionFacts, error: Option<&str>| compaction_line(status, facts, error);
        assert_eq!(
            line(&CompactionStatus::Completed, &facts, None),
            ("Conversation compacted \u{b7} automatic \u{b7} 180k \u{2192} 42k tokens \u{b7} 5.3 s".to_string(), CompactionTone::Plain)
        );
        let none = CompactionFacts::default();
        assert_eq!(line(&CompactionStatus::Completed, &none, None).0, "Conversation compacted");
        let manual = CompactionFacts { trigger: Some(CompactionTrigger::Manual), took_ms: Some(12_000), ..none.clone() };
        assert_eq!(line(&CompactionStatus::Completed, &manual, None).0, "Conversation compacted \u{b7} 12 s", "manual isn't said");
        let idle = CompactionFacts { trigger: Some(CompactionTrigger::Idle), after: Some(900), ..none.clone() };
        assert_eq!(line(&CompactionStatus::Completed, &idle, None).0, "Conversation compacted \u{b7} idle \u{b7} 900 tokens");
        assert_eq!(line(&CompactionStatus::InProgress, &facts, None), ("Compacting conversation\u{2026}".to_string(), CompactionTone::Running));
        assert_eq!(
            line(&CompactionStatus::Failed, &none, Some("context too small")),
            ("Compaction failed: context too small".to_string(), CompactionTone::Destructive)
        );
        assert_eq!(line(&CompactionStatus::Failed, &none, None).0, "Compaction failed");
        assert_eq!(line(&CompactionStatus::Cancelled, &none, None), ("Compaction cancelled".to_string(), CompactionTone::Plain));
        assert_eq!(line(&CompactionStatus::Other { name: "paused".into() }, &none, None).0, "Compaction paused");
    }

    #[test]
    fn a_compaction_is_one_marker_redrawn_as_it_goes() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, compaction(CompactionStatus::InProgress, CompactionFacts::default(), ""))]);
        let body = |zone: &Zone| zone.model.list.blocks()[zone.model.list.entry_blocks(EntryId(1)).start].body.clone();
        assert_eq!(
            body(&zone),
            BlockBody::Compaction { line: "Compacting conversation\u{2026}".into(), tone: CompactionTone::Running, summary: false }
        );
        let facts = CompactionFacts { before: Some(180_000), after: Some(42_000), ..CompactionFacts::default() };
        let absorbed = zone.feed(&[
            Event::Compacted { id: EntryId(1), status: CompactionStatus::Completed, facts, error: None, clear_summary: false },
            Event::Appended { id: EntryId(1), text: "The summary.".into() },
        ]);
        assert_eq!(absorbed.splices, [Splice { range: 0..1, count: 1 }]);
        assert_eq!(
            body(&zone),
            BlockBody::Compaction {
                line: "Conversation compacted \u{b7} 180k \u{2192} 42k tokens".into(),
                tone: CompactionTone::Plain,
                summary: true
            }
        );
        assert_eq!(zone.model.compaction_summary(EntryId(1)), Some("The summary."));
        assert_drawn_afresh(&zone.model);
    }

    #[test]
    fn a_pending_permissions_description_joins_its_reason_and_the_calls_summary() {
        let joined = |reason: Option<&str>, summary: Option<&str>| {
            permission_description(reason, summary.map(|s| SharedString::from(s.to_string())).as_ref()).map(|d| d.to_string())
        };
        assert_eq!(
            joined(Some("Reason: Needed to verify the change."), Some("exit 1")).as_deref(),
            Some("Reason: Needed to verify the change. \u{b7} exit 1")
        );
        assert_eq!(joined(Some("Reason: x"), None).as_deref(), Some("Reason: x"));
        assert_eq!(joined(None, Some("exit 1")).as_deref(), Some("exit 1"));
        assert_eq!(joined(Some("  "), None), None);

        let mut zone = Zone::ready();
        let call = command_call("call_2", "npm test", None);
        let Entry::Permission { call: named, title, options, outcome, .. } = permission("npm test") else { unreachable!() };
        let request = Entry::Permission {
            call: named,
            title,
            description: Some("Reason: Needed to verify the change.".into()),
            asks: None,
            options,
            outcome,
        };
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, call), added(3, request)]);
        let BlockBody::Permission { title, description, .. } = own(&zone.model, 3).clone() else {
            panic!("{:?}", zone.model.list.blocks())
        };
        assert_eq!(title.as_ref(), "npm test");
        assert_eq!(description.map(|d| d.to_string()).as_deref(), Some("Reason: Needed to verify the change. \u{b7} exit 0"));
    }

    #[test]
    fn a_tool_lines_title_and_icon_come_from_its_hint() {
        let described = command_call("c1", "cargo test", Some("Run the tests"));
        let plain = command_call("c2", "cargo build", None);
        assert_eq!(tool::line_title(&described), "Run the tests");
        assert_eq!(tool::line_title(&plain), "cargo build");
        assert_eq!(tool::hint_icon(&described), None);
        let with = |hint: ToolHint| {
            let mut entry = plain.clone();
            if let Entry::Tool { hint: own, .. } = &mut entry {
                *own = Some(hint);
            }
            entry
        };
        assert_eq!(tool::hint_icon(&with(ToolHint::Mcp { server: "github".into(), tool: "create_issue".into() })), Some(HintIcon::Mcp));
        assert_eq!(tool::hint_icon(&with(ToolHint::Skill { name: "review".into(), path: None })), Some(HintIcon::Skill));

        let mut zone = Zone::ready();
        zone.feed(&[added(1, described), added(2, plain), turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        // The two calls' step group, opened (`agents-tool-steps`).
        zone.model.toggle_steps();
        let line = |id: u64| match own(&zone.model, id) {
            BlockBody::Tool { title, summary, .. } => (title.to_string(), summary.as_ref().map(ToString::to_string)),
            other => panic!("{other:?}"),
        };
        assert_eq!(line(1), ("Run the tests".to_string(), Some("exit 0".to_string())), "the summary alone");
        assert_eq!(line(2), ("cargo build".to_string(), Some("exit 0".to_string())));
        let sheet = zone.model.tool_sheet(EntryId(1)).expect("its sheet");
        assert_eq!((sheet.title.as_ref(), sheet.command), ("cargo test", true), "the sheet is headed by the command");
    }
}

/// OpenSpec change `agents-tool-steps` sections 3 and 4: step groups in the
/// zone's blocks.
#[cfg(test)]
mod step_groups {
    use crate::agent::transcript::{Child, ChildEnd, ChildState, Event, StopReason, ToolKind, ToolStatus};

    use super::super::super::harness::*;
    use super::super::super::*;
    use super::*;

    fn lister(thread: u32, call: Option<u64>, state: ChildState) -> Event {
        Event::Child {
            child: Child {
                thread: ThreadId(thread),
                parent: None,
                name: "lister".into(),
                task: "List files in directory".into(),
                call: call.map(EntryId),
                state,
            },
        }
    }

    /// A message to subagent `thread` that no call says it sent.
    fn message(thread: u32, task: Option<&str>) -> Entry {
        Entry::SubagentMessage { thread: ThreadId(thread), task: task.map(Into::into) }
    }

    /// A SendMessage call that names no subagent.
    fn send_message(call: &str) -> Entry {
        Entry::tool(call.into(), "SendMessage".into(), ToolKind::Other, ToolStatus::Completed)
    }

    /// How the main list draws call `id`.
    fn line(zone: &Zone, id: u64) -> ToolLine {
        zone.model.tool_line(Which::Main, EntryId(id), (ToolStatus::Completed, false, false))
    }

    /// The task beneath call `id`'s Messaged line, when it is drawn as one.
    fn sent(zone: &Zone, id: u64) -> Option<String> {
        match line(zone, id) {
            ToolLine::Messaged { name, task, .. } => {
                assert_eq!(name, "lister");
                task.map(|task| task.to_string())
            }
            ToolLine::Own | ToolLine::Subagent(_) | ToolLine::Background(_) => None,
        }
    }

    fn ended() -> ChildState {
        ChildState::Ended { end: ChildEnd::Completed }
    }

    fn end_turn() -> Event {
        turn(TurnState::Ended { stop: StopReason::EndTurn })
    }

    /// Task 3.2 (decisions 4 and 8): an unlinked subagent's start entry is
    /// a line, one step; while the subagent runs its group stays live past
    /// the turn's end, and it is done when the subagent ends.
    #[test]
    fn a_start_line_is_a_step_that_keeps_its_group_live_while_the_subagent_runs() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), lister(1, None, ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Working\u{2026}:open", "2 subagent+<>"]);
        assert_drawn_afresh(&zone.model);
        zone.feed(&[added(3, agent("Started it.")), end_turn()]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Working\u{2026}:open", "2 subagent+<>", "3 agent"]);
        assert_drawn_afresh(&zone.model);
        zone.feed(&[lister(1, None, ended())]);
        assert_eq!(shape(&zone.model), ["1 user", "2 subagent", "3 agent"], "a finished run of one is bare");
        assert_drawn_afresh(&zone.model);
    }

    /// Decision 4: a record arriving after its entry draws the line then;
    /// a link arriving after takes the line away.
    #[test]
    fn a_record_arriving_after_its_entry_draws_the_line_and_a_late_link_removes_it() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), added(2, Entry::Subagent { thread: ThreadId(1) }), added(3, agent("ok")), end_turn()]);
        assert_eq!(shape(&zone.model), ["1 user", "3 agent"], "no record: nothing drawn");
        zone.feed(&[lister(1, None, ChildState::Running)]);
        let drawn = shape(&zone.model);
        assert!(drawn.iter().any(|block| block.starts_with("2 subagent")), "{drawn:?}");
        assert_drawn_afresh(&zone.model);
        zone.feed(&[lister(1, Some(9), ChildState::Running)]);
        assert_eq!(shape(&zone.model), ["1 user", "3 agent"], "a linked subagent keeps one line, the call's");
        assert_drawn_afresh(&zone.model);
    }

    /// `agents-messaged-line-from-call` decision 4: a call that says whom
    /// it messaged is the line, with the subagent's own name and the
    /// message's first line, and needs no resume.
    #[test]
    fn a_call_that_messaged_a_subagent_is_its_messaged_line() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            lister(1, None, ended()),
            added(2, sending("c1", 1, "Now count them\nand sort them")),
            added(3, agent("ok")),
            end_turn(),
        ]);
        assert_eq!(shape(&zone.model), ["1 user", "2 tool", "3 agent"], "one line, the call's, bare as a run of one");
        assert_eq!(sent(&zone, 2).as_deref(), Some("Now count them"));
        assert_drawn_afresh(&zone.model);
    }

    /// A subagent of another conversation is messaged from this one: the
    /// call's row is the line here.
    #[test]
    fn a_call_may_message_another_conversations_subagent() {
        let mut zone = Zone::ready();
        let Event::Child { child } = lister(2, None, ended()) else { unreachable!() };
        zone.feed(&[
            added(1, user("go")),
            lister(1, None, ended()),
            Event::Child { child: Child { parent: Some(ThreadId(1)), ..child } },
            added(2, sending("c1", 2, "Now count them")),
        ]);
        assert!(matches!(line(&zone, 2), ToolLine::Messaged { thread: ThreadId(2), .. }));
    }

    /// Task 3.2: a call drawn as a Messaged line and a message with no call
    /// are two steps, neither failed.
    #[test]
    fn two_lines_make_two_steps() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            lister(1, None, ended()),
            added(2, sending("c1", 1, "Now count them")),
            added(3, message(1, Some("And again"))),
            added(4, agent("ok")),
            end_turn(),
        ]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 2 steps:closed", "4 agent"]);
        assert_drawn_afresh(&zone.model);
    }

    /// A SendMessage call that failed shows its tool row with its failure,
    /// also when it was drawn as its Messaged line before.
    #[test]
    fn a_failed_send_message_call_shows_its_own_row() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            lister(1, None, ended()),
            added(2, sending("c1", 1, "Now count them")),
            added(3, sending("c2", 1, "And again")),
            added(4, agent("ok")),
            end_turn(),
        ]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 2 steps:closed", "4 agent"]);
        assert!(sent(&zone, 2).is_some());
        let failed = Event::ToolChanged {
            id: EntryId(2),
            title: None,
            kind: None,
            status: Some(ToolStatus::Failed),
            locations: None,
            input: None,
            result: None,
            more: None,
            hint: None,
            backgrounded: false,
        };
        let absorbed = zone.feed(&[failed]);
        assert!(!absorbed.splices.is_empty());
        assert!(matches!(line(&zone, 2), ToolLine::Own), "the failure shows");
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 2 steps, 1 failed:closed", "4 agent"]);
        assert_drawn_afresh(&zone.model);
    }

    /// Review S1: a call is its Messaged line once it completed. Before
    /// that nothing says the message was sent: not while its request waits,
    /// nor once it was allowed, nor when the turn was stopped or the session
    /// went with the call unfinished.
    #[test]
    fn a_call_reads_messaged_only_once_it_completed() {
        let ask = |call: &str| {
            let Entry::Permission { title, description, asks, options, outcome, .. } = permission("SendMessage") else { unreachable!() };
            Entry::Permission { call: Some(call.into()), title, description, asks, options, outcome }
        };
        for status in [ToolStatus::Pending, ToolStatus::InProgress] {
            let mut zone = Zone::ready();
            zone.feed(&[added(1, user("go")), turn(TurnState::Working), lister(1, None, ended())]);
            zone.feed(&[added(2, sending_at("c1", 1, "Now count them", status))]);
            assert!(matches!(line(&zone, 2), ToolLine::Own), "at work");
            zone.feed(&[added(3, ask("c1")), turn(TurnState::Blocked)]);
            assert!(matches!(line(&zone, 2), ToolLine::Own), "asked");
            assert_drawn_afresh(&zone.model);
            zone.feed(&[
                Event::Answered { id: EntryId(3), outcome: PermissionOutcome::Selected { option: "allow-once".into() } },
                turn(TurnState::Working),
            ]);
            assert!(matches!(line(&zone, 2), ToolLine::Own), "allowed");
            let at = zone.model.list.entry_blocks(EntryId(2)).start;
            let absorbed = zone.feed(&[tool_completed(2)]);
            assert_eq!(sent(&zone, 2).as_deref(), Some("Now count them"));
            assert!(absorbed.splices.iter().any(|splice| splice.range.contains(&at)), "{:?}", absorbed.splices);
            assert_drawn_afresh(&zone.model);

            zone.feed(&[added(4, sending_at("c2", 1, "Now sort them", status))]);
            zone.feed(&[turn(TurnState::Ended { stop: StopReason::Cancelled })]);
            assert!(matches!(line(&zone, 4), ToolLine::Own), "stopped");
            zone.model.lost("gone");
            assert!(matches!(line(&zone, 4), ToolLine::Own), "the session went");
            assert!(sent(&zone, 2).is_some(), "one that was sent stays so");
            assert_drawn_afresh(&zone.model);
        }
    }

    /// Review S1: a call whose request was refused or cancelled shows its
    /// own row with that answer, whatever status the agent then gives it; a
    /// later request that was allowed makes it the line again.
    #[test]
    fn a_refused_call_shows_its_own_row_with_the_answer() {
        let refused = [
            (PermissionOutcome::Cancelled, "Cancelled"),
            (PermissionOutcome::Selected { option: "reject-once".into() }, "Reject"),
        ];
        for (outcome, words) in refused {
            for status in [ToolStatus::Pending, ToolStatus::Completed] {
                let mut zone = Zone::ready();
                let asked = |outcome: PermissionOutcome| {
                    let Entry::Permission { title, description, asks, options, .. } = permission("SendMessage") else { unreachable!() };
                    Entry::Permission { call: Some("c1".into()), title, description, asks, options, outcome: Some(outcome) }
                };
                zone.feed(&[
                    added(1, user("go")),
                    lister(1, None, ended()),
                    added(2, sending_at("c1", 1, "Now count them", status)),
                    added(3, asked(outcome.clone())),
                    end_turn(),
                ]);
                assert!(matches!(line(&zone, 2), ToolLine::Own), "{outcome:?} {status:?}");
                let BlockBody::Tool { answer, .. } = own(&zone.model, 2) else { panic!("{:?}", zone.model.blocks()) };
                assert_eq!(answer.as_deref(), Some(words));
                assert_drawn_afresh(&zone.model);
                zone.feed(&[added(4, asked(PermissionOutcome::Selected { option: "allow-once".into() })), tool_completed(2)]);
                assert!(sent(&zone, 2).is_some(), "asked again and allowed");
                assert_drawn_afresh(&zone.model);
            }
        }
    }

    /// Previous and Next Tool Call pass a call drawn as a Messaged line
    /// over (review N7).
    #[test]
    fn stepping_passes_a_messaged_line_over() {
        use crate::agent::transcript::ToolItem;
        let detailed = |mut entry: Entry| {
            if let Entry::Tool { content, .. } = &mut entry {
                content.push(ToolItem::Text { text: "x".into(), cut: false });
            }
            entry
        };
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            lister(1, None, ended()),
            added(2, detailed(read("a"))),
            added(3, detailed(sending("c1", 1, "Now count them"))),
            added(4, detailed(read("b"))),
        ]);
        assert!(zone.model.step_tool_sheet(Direction::Previous));
        assert_eq!(zone.model.sheet(), ZoneSheet::Tool { entry: EntryId(4) });
        assert!(zone.model.step_tool_sheet(Direction::Previous));
        assert_eq!(zone.model.sheet(), ZoneSheet::Tool { entry: EntryId(2) });
    }

    /// When the call's input says whom it messages, its row is spliced for
    /// its new line.
    #[test]
    fn an_input_arriving_splices_its_calls_row() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), lister(1, None, ended()), added(2, send_message("c1")), added(3, agent("ok")), end_turn()]);
        assert!(matches!(line(&zone, 2), ToolLine::Own));
        let at = zone.model.list.entry_blocks(EntryId(2)).start;
        let absorbed = zone.feed(&[messages(2, 1, "Now count them")]);
        assert_eq!(sent(&zone, 2).as_deref(), Some("Now count them"));
        assert!(
            absorbed.splices.iter().any(|splice| splice.range == (at..at + 1) && splice.count == 1),
            "{:?} for the row at {at}",
            absorbed.splices
        );
        assert_drawn_afresh(&zone.model);
    }

    /// A message no call sent draws its own line at its own place.
    #[test]
    fn a_message_with_no_call_draws_its_own_line() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), lister(1, None, ended()), added(2, message(1, Some("Again"))), added(3, agent("ok")), end_turn()]);
        assert_eq!(shape(&zone.model), ["1 user", "2 messaged", "3 agent"]);
        let BlockBody::SubagentMessage { name, task, .. } = own(&zone.model, 2) else { panic!("{:?}", zone.model.blocks()) };
        assert_eq!((name.as_ref(), task.as_deref()), ("lister", Some("Again")));
        assert_drawn_afresh(&zone.model);
    }

    /// A message to a subagent the zone holds no record of draws nothing,
    /// and a call that sent one its own row, until the record comes: the
    /// row is spliced then.
    #[test]
    fn a_message_whose_record_is_missing_draws_no_line() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            added(2, sending("c1", 1, "Count")),
            added(3, agent("ok")),
            added(4, message(1, None)),
            added(5, agent("ok")),
            end_turn(),
        ]);
        assert!(matches!(line(&zone, 2), ToolLine::Own));
        assert_eq!(shape(&zone.model), ["1 user", "2 tool", "3 agent", "5 agent"]);
        let at = zone.model.list.entry_blocks(EntryId(2)).start;
        let absorbed = zone.feed(&[lister(1, None, ended())]);
        assert!(absorbed.splices.iter().any(|splice| splice.range == (at..at + 1)), "{:?}", absorbed.splices);
        assert_eq!(sent(&zone, 2).as_deref(), Some("Count"));
        assert_eq!(shape(&zone.model), ["1 user", "2 tool", "3 agent", "4 messaged", "5 agent"]);
        assert_drawn_afresh(&zone.model);
    }

    /// A subagent's state change redraws both its line and its group.
    #[test]
    fn a_subagents_state_change_redraws_its_line() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), lister(1, None, ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })]);
        let status = |zone: &Zone| match own(&zone.model, 2) {
            BlockBody::Subagent { status, description, .. } => (*status, description.as_ref().map(|words| words.to_string())),
            other => panic!("{other:?}"),
        };
        assert_eq!(status(&zone), (TraceStatus::Running, Some("running".into())));
        zone.feed(&[lister(1, None, ChildState::Blocked)]);
        assert_eq!(status(&zone), (TraceStatus::Running, Some("waiting for approval".into())));
        zone.feed(&[lister(1, None, ChildState::Ended { end: ChildEnd::Failed })]);
        assert_eq!(status(&zone), (TraceStatus::Error, Some("failed".into())));
        assert_drawn_afresh(&zone.model);
    }

    /// The word `running` follows the session as the group does (review
    /// S5): a session that is lost leaves the line at rest with no word,
    /// and a respawn that finds the subagent running says it again.
    #[test]
    fn a_start_lines_running_word_goes_when_the_session_cant_report() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), lister(1, None, ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })]);
        let status = |zone: &Zone| match own(&zone.model, 2) {
            BlockBody::Subagent { status, description, .. } => (*status, description.as_ref().map(|words| words.to_string())),
            other => panic!("{other:?}"),
        };
        assert_eq!(status(&zone), (TraceStatus::Running, Some("running".into())));
        zone.model.lost("gone");
        assert_eq!(status(&zone), (TraceStatus::Plain, None), "lost");
        assert_drawn_afresh(&zone.model);
        zone.model.respawning();
        zone.feed(&[ready(), lister(1, None, ChildState::Running)]);
        assert_eq!(status(&zone), (TraceStatus::Running, Some("running".into())), "back");
    }

    /// An older page brings a call as the line it is.
    #[test]
    fn a_prepended_page_draws_its_calls_as_messaged_lines() {
        let mut server = crate::agent::transcript::Transcript::new();
        let mut events = vec![ready(), added(1, user("go")), added(2, sending("c1", 1, "Now count them"))];
        events.extend((3..30).map(|n| added(n, agent(&format!("**{n}** {}", "x".repeat(20 * 1024))))));
        events.push(end_turn());
        for event in &events {
            server.apply(event).unwrap();
        }
        let mut zone = paged(&server);
        zone.feed(&[lister(1, None, ended())]);
        assert!(zone.model.list.entries().iter().all(|(id, _)| *id != EntryId(2)), "the call is on an earlier page");
        let mut request = 7;
        while let Some(fetch) = zone.model.fetch_due(true, true) {
            zone.model.fetching(request);
            answer_fetch(&mut zone, &server, fetch, request);
            request += 1;
        }
        assert_eq!(sent(&zone, 2).as_deref(), Some("Now count them"));
        assert_drawn_afresh(&zone.model);
    }

    /// A trim that takes the call takes its line, and nothing stands in for
    /// it.
    #[test]
    fn a_trimmed_call_takes_its_line() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            lister(1, None, ended()),
            added(2, sending("c1", 1, "Now count them")),
            added(3, sending("c2", 1, "Now sort them")),
            added(4, agent("ok")),
            end_turn(),
        ]);
        zone.feed(&[Event::Trimmed { through: EntryId(2), dropped: 2 }]);
        assert_eq!(shape(&zone.model), ["3 tool", "4 agent"]);
        assert_eq!(sent(&zone, 3).as_deref(), Some("Now sort them"));
        assert_drawn_afresh(&zone.model);
    }

    /// Decision 4: a linked subagent's start entry draws nothing and cuts
    /// no run, while a message to it draws its own line.
    #[test]
    fn a_linked_subagents_start_entry_draws_nothing_while_its_message_does() {
        let mut zone = Zone::ready();
        let agent_call = Entry::tool("a1".into(), "Agent".into(), ToolKind::Other, ToolStatus::Completed);
        zone.feed(&[
            added(1, user("go")),
            lister(1, Some(2), ended()),
            added(2, agent_call),
            added(3, Entry::Subagent { thread: ThreadId(1) }),
            added(4, message(1, Some("Again"))),
            added(5, agent("ok")),
            end_turn(),
        ]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 2 steps:closed", "5 agent"]);
        assert_drawn_afresh(&zone.model);
    }

    /// Two messages to one subagent are two lines at their calls' rows; a
    /// call to a name two subagents share stays a tool line, beside the
    /// line of the resume it may have sent.
    #[test]
    fn each_message_is_a_line_at_its_calls_row_and_an_ambiguous_one_is_beside_a_tool_line() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            lister(1, None, ended()),
            added(2, sending("c1", 1, "First")),
            added(3, sending("c2", 1, "Second")),
            added(4, send_message("c3")),
            added(5, message(1, Some("Third"))),
            added(6, agent("ok")),
            end_turn(),
        ]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 4 steps:closed", "6 agent"]);
        assert!(!zone.model.toggle_step_group(EntryId(2)).is_empty());
        assert_eq!(
            shape(&zone.model),
            ["1 user", "2 steps:Took 4 steps:open", "2 tool+<", "3 tool+", "4 tool+", "5 messaged+>", "6 agent"]
        );
        assert_eq!([2, 3, 4].map(|call| sent(&zone, call)), [Some("First".into()), Some("Second".into()), None]);
        assert_drawn_afresh(&zone.model);
    }

    /// Task 3.4 (decision 13): the dump says a subagent entry's name,
    /// state, task and link as the record holds them now, a message entry's
    /// subagent by the record's name and its own task, and whom a call
    /// messaged (`agents-messaged-line-from-call`).
    #[test]
    fn the_dump_lists_the_subagent_entries_with_their_words() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            added(2, Entry::Subagent { thread: ThreadId(1) }),
            added(3, Entry::Subagent { thread: ThreadId(2) }),
            added(4, sending("c1", 1, "Now \"count\" them")),
            added(5, message(1, Some("Now count them"))),
            added(6, message(1, None)),
            end_turn(),
        ]);
        let dump = |zone: &Zone| zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let first = dump(&zone);
        assert!(first.contains("--- entry 2 subagent thread=1 state=unknown\n"), "no record yet: {first}");
        assert!(first.contains("--- entry 5 subagent-message thread=1 state=unknown task=\"Now count them\"\n"), "{first}");
        assert!(first.contains(" hint=message thread=1 message=\"Now \\\"count\\\" them\" "), "{first}");
        zone.feed(&[lister(1, None, ChildState::Blocked), lister(2, Some(4), ended())]);
        let dump = dump(&zone);
        assert!(dump.contains("--- entry 2 subagent thread=1 name=\"lister\" state=blocked task=\"List files in directory\"\n"), "{dump}");
        assert!(dump.contains("--- entry 3 subagent thread=2 name=\"lister\" state=completed task=\"List files in directory\" linked\n"), "{dump}");
        assert!(dump.contains("--- entry 5 subagent-message thread=1 name=\"lister\" task=\"Now count them\"\n"), "{dump}");
        assert!(dump.contains("--- entry 6 subagent-message thread=1 name=\"lister\"\n"), "{dump}");
    }

    /// Review S1: a group a running subagent holds live stands for the
    /// turn's working row only while it is the newest run of a working
    /// turn; a start line's group elsewhere is no working row.
    #[test]
    fn a_group_held_live_by_a_subagent_stands_for_the_working_row_only_when_newest_in_a_working_turn() {
        let mut zone = Zone::ready();
        let first = [added(1, user("go")), turn(TurnState::Working), lister(1, None, ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })];
        zone.feed(&first);
        assert_eq!(zone.model.tail_now(), [], "the newest run of a working turn: its summary stands for the row");
        // The agent writes text after the spawn: the run is no longer the newest.
        zone.feed(&[added(3, agent("Started it."))]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Working\u{2026}:open", "2 subagent+<>", "3 agent"]);
        assert_eq!(zone.model.tail_now(), [TailItem::Working], "text after the spawn: the working row is back");
        // The turn ends and the next prompt is sent, with no step yet.
        zone.feed(&[end_turn(), added(4, user("more")), turn(TurnState::Working)]);
        assert_eq!(zone.model.tail_now(), [TailItem::Working], "the old group is no working row");
        assert_drawn_afresh(&zone.model);
    }

    /// Review S1, the agent's own turn: the old group isn't retitled with
    /// the profile's name.
    #[test]
    fn a_group_held_live_by_a_subagent_is_not_titled_as_the_agents_own_turn() {
        use crate::agent::transcript::AgentTurn;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), lister(1, None, ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })]);
        zone.feed(&[added(3, agent("Started it.")), end_turn(), agent_turn(AgentTurn::Running)]);
        let titles: Vec<String> = zone.model.step_groups().map(|(_, _, title)| title.to_string()).collect();
        assert_eq!(titles, ["Working\u{2026}"], "{titles:?}");
        assert_eq!(zone.model.tail_now().len(), 1, "the agent's own turn has its working row");
    }

    /// The newest run's own turn still stands for the row: the title it
    /// was given (`agents-form-elicitation`, decision 14) stays.
    #[test]
    fn the_newest_run_of_the_agents_own_turn_keeps_its_title() {
        use crate::agent::transcript::AgentTurn;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), end_turn(), agent_turn(AgentTurn::Running), added(2, read("a"))]);
        let titles: Vec<String> = zone.model.step_groups().map(|(_, _, title)| title.to_string()).collect();
        assert_eq!(titles.len(), 1);
        assert_ne!(titles[0], "Took 1 step");
        assert_eq!(zone.model.tail_now(), []);
    }

    fn read(call: &str) -> Entry {
        Entry::tool(call.into(), format!("Read {call}"), ToolKind::Read, ToolStatus::Completed)
    }

    /// Each block as `ENTRY WHAT`: `steps:TITLE:open|closed`, or the
    /// entry's own kind, with `+` for a step's inset (`<` first, `>` last).
    fn shape(model: &ChatModel) -> Vec<String> {
        model
            .blocks()
            .iter()
            .map(|block| {
                let what = match &block.body {
                    BlockBody::Steps { title, open, .. } => format!("steps:{title}:{}", if *open { "open" } else { "closed" }),
                    BlockBody::UserText { .. } => "user".into(),
                    BlockBody::AgentPart { .. } => "agent".into(),
                    BlockBody::Thought { .. } => "thought".into(),
                    BlockBody::Tool { .. } => "tool".into(),
                    BlockBody::Permission { .. } => "permission".into(),
                    BlockBody::Relayed { .. } => "relayed".into(),
                    BlockBody::Commentary { .. } => "commentary".into(),
                    BlockBody::Notice { .. } => "notice".into(),
                    BlockBody::Question { summary: None, .. } => "question".into(),
                    BlockBody::Question { summary: Some(_), .. } => "answered".into(),
                    BlockBody::Failure { .. } => "failure".into(),
                    BlockBody::Compaction { .. } => "compaction".into(),
                    BlockBody::Sent { .. } => "sent".into(),
                    BlockBody::Subagent { .. } => "subagent".into(),
                    BlockBody::SubagentMessage { .. } => "messaged".into(),
                };
                let inset = match block.inset {
                    Inset::None => String::new(),
                    Inset::Step { first, last } => format!("+{}{}", if first { "<" } else { "" }, if last { ">" } else { "" }),
                };
                format!("{} {what}{inset}", block.entry.0)
            })
            .collect()
    }

    /// Task 3.1 and the spec's "Grouped while working" and "Closed by the
    /// reply": a working turn's newest run is open under its summary, which
    /// stands for the working row; the reply closes it, its steps drawing
    /// nothing, and the row comes back.
    #[test]
    fn a_run_is_grouped_while_working_and_closed_by_the_reply() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, read("a")), added(3, read("b"))]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Working\u{2026}:open", "2 tool+<", "3 tool+>"]);
        assert_eq!(zone.model.tail_now(), [], "the summary stands for the working row");
        assert_drawn_afresh(&zone.model);
        zone.feed(&[added(4, agent("Found it."))]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 2 steps:closed", "4 agent"]);
        assert_eq!(zone.model.tail_now(), [TailItem::Working], "the row is back after the reply");
        assert_drawn_afresh(&zone.model);
        // Task 3.5: the dump's line before the group, every entry listed.
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- steps key=2 open=false title=\"Took 2 steps\"\n--- entry 2 tool"), "{dump}");
        assert!(dump.contains("--- entry 3 tool"), "{dump}");
    }

    /// Task 3.1: a finished run of one is drawn bare; a live one grouped.
    #[test]
    fn a_finished_run_of_one_is_bare() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, read("a"))]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Working\u{2026}:open", "2 tool+<>"]);
        zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(shape(&zone.model), ["1 user", "2 tool"]);
        assert_drawn_afresh(&zone.model);
    }

    /// Task 3.2: a press opens a closed group and closes an open one; the
    /// person's choice holds as the run grows.
    #[test]
    fn a_group_opens_and_closes_on_a_press() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), added(2, read("a")), added(3, read("b")), added(4, agent("ok"))]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 2 steps:closed", "4 agent"]);
        assert!(!zone.model.toggle_step_group(EntryId(2)).is_empty());
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 2 steps:open", "2 tool+<", "3 tool+>", "4 agent"]);
        assert_drawn_afresh(&zone.model);
        zone.model.toggle_step_group(EntryId(2));
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 2 steps:closed", "4 agent"]);
        // A live group the person closed stays closed as it grows.
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, read("a"))]);
        zone.model.toggle_step_group(EntryId(2));
        zone.feed(&[added(3, read("b"))]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Working\u{2026}:closed"]);
        assert_drawn_afresh(&zone.model);
    }

    /// Task 4.2's model half: Toggle Agent Steps opens every group when one
    /// is closed, then closes them all.
    #[test]
    fn toggle_steps_opens_every_closed_group() {
        let mut zone = Zone::ready();
        for n in 0..3 {
            let at = n * 4 + 1;
            zone.feed(&[added(at, user("go")), added(at + 1, read("a")), added(at + 2, read("b")), added(at + 3, agent("ok"))]);
        }
        assert_eq!(zone.model.step_groups().filter(|(_, open, _)| !open).count(), 3);
        zone.model.toggle_step_group(EntryId(2));
        zone.model.toggle_steps();
        assert!(zone.model.step_groups().all(|(_, open, _)| open), "one was closed: all open");
        assert_eq!(zone.model.list.blocks().iter().filter(|block| matches!(block.body, BlockBody::Tool { .. })).count(), 6);
        zone.model.toggle_steps();
        assert!(zone.model.step_groups().all(|(_, open, _)| !open));
        assert_drawn_afresh(&zone.model);
    }

    /// Task 3.2 and the spec's "A pending request stays in view": a group
    /// with a pending request is open whatever the person chose, its
    /// summary waiting; its buttons' block is found.
    #[test]
    fn a_pending_request_holds_its_group_open() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, read("a"))]);
        zone.model.toggle_step_group(EntryId(2));
        zone.feed(&[turn(TurnState::Blocked), added(3, permission("Run cargo test?"))]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Waiting for approval:open", "2 tool+<", "3 permission+>"]);
        let block = zone.model.permission_block(EntryId(3)).expect("its buttons are drawn");
        assert!(matches!(zone.model.list.blocks()[block].body, BlockBody::Permission { outcome: None, .. }));
        zone.model.toggle_step_group(EntryId(2));
        assert_eq!(zone.model.permission_block(EntryId(3)), Some(block), "a press doesn't close it");
        assert_drawn_afresh(&zone.model);
    }

    /// Task 3.3: stopping, the summary says so, standing for the row.
    #[test]
    fn a_cancel_makes_the_summary_stopping() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, read("a")), turn(TurnState::Cancelling)]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Stopping\u{2026}:open", "2 tool+<>"]);
        assert_eq!(zone.model.tail_now(), []);
    }

    fn commentary(text: &str) -> Entry {
        Entry::agent_in(text, Some(MessagePhase::Commentary))
    }

    fn edit(call: &str) -> Entry {
        Entry::tool(call.into(), format!("Edit {call}"), ToolKind::Edit, ToolStatus::Completed)
    }

    /// `agents-air-codex` 3.1: a Codex turn's commentary is a step of its
    /// run while it works, one line each; the answer closes one run of
    /// four, `Took 4 steps`, with the answer after it.
    #[test]
    fn a_codex_turns_commentary_folds_into_its_run() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            turn(TurnState::Working),
            added(2, commentary("I'll look at the parser.")),
            added(3, read("a")),
            added(4, commentary("Now the fix.")),
            added(5, edit("b")),
        ]);
        assert_eq!(shape(&zone.model), [
            "1 user",
            "2 steps:Working\u{2026}:open",
            "2 commentary+<",
            "3 tool+",
            "4 commentary+",
            "5 tool+>",
        ]);
        assert_drawn_afresh(&zone.model);
        zone.feed(&[added(6, Entry::agent_in("Fixed.", Some(MessagePhase::FinalAnswer)))]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 4 steps:closed", "6 agent"]);
        assert_drawn_afresh(&zone.model);
        zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(shape(&zone.model), ["1 user", "2 steps:Took 4 steps:closed", "6 agent"]);
        zone.model.toggle_step_group(EntryId(2));
        assert_eq!(texts(&zone.model)[2], "I'll look at the parser.");
        assert_drawn_afresh(&zone.model);
    }

    /// `agents-air-codex` 3.1 and 3.2: a turn that ends on commentary draws
    /// it as a message, spliced in where its line was; a stop does too.
    #[test]
    fn a_turn_ended_on_commentary_draws_it_as_a_message() {
        for end in [TurnState::Ended { stop: StopReason::EndTurn }, TurnState::Ended { stop: StopReason::Cancelled }] {
            let mut zone = Zone::ready();
            zone.feed(&[
                added(1, user("go")),
                turn(TurnState::Working),
                added(2, commentary("Running the tests.")),
                added(3, read("a")),
            ]);
            assert_eq!(shape(&zone.model), ["1 user", "2 steps:Working\u{2026}:open", "2 commentary+<", "3 tool+>"]);
            zone.feed(&[turn(end.clone())]);
            assert_eq!(shape(&zone.model), ["1 user", "2 agent", "3 tool"], "{end:?}");
            assert_drawn_afresh(&zone.model);
        }
    }

    /// `agents-air-codex` 3.2: a commentary's line is its text on one line,
    /// growing as it streams, inset as a step; its sheet opens from a tool
    /// call's in its place, and only for commentary.
    #[test]
    fn a_commentarys_line_and_sheet() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            turn(TurnState::Working),
            added(2, read("a")),
            added(3, commentary("  First line.\n\nSecond")),
        ]);
        let line = zone.model.list.blocks().iter().find(|block| block.entry == EntryId(3)).expect("drawn").clone();
        assert_eq!(line.body, BlockBody::Commentary { line: "First line. Second".into() });
        assert_eq!(line.inset, Inset::Step { first: false, last: true });
        zone.feed(&[crate::agent::transcript::Event::Appended { id: EntryId(3), text: " line.".into() }]);
        assert_eq!(texts(&zone.model)[3], "First line. Second line.");
        assert_drawn_afresh(&zone.model);
        assert!(zone.model.open_sheet(ZoneSheet::Tool { entry: EntryId(2) }));
        assert!(zone.model.open_sheet(ZoneSheet::Commentary { entry: EntryId(3) }));
        assert_eq!(zone.model.sheet(), ZoneSheet::Commentary { entry: EntryId(3) });
        assert_eq!(zone.model.commentary_text(EntryId(3)), Some("  First line.\n\nSecond line."));
        assert!(!zone.model.open_sheet(ZoneSheet::Commentary { entry: EntryId(2) }), "a tool call isn't commentary");
        assert!(!zone.model.open_sheet(ZoneSheet::Commentary { entry: EntryId(1) }));
    }

    /// Task 3.4: Previous Tool Call opens the calls of a closed group.
    #[test]
    fn stepping_finds_a_call_in_a_closed_group() {
        use crate::agent::transcript::ToolItem;
        let with_detail = |call: &str| {
            let mut entry = read(call);
            if let Entry::Tool { content, .. } = &mut entry {
                content.push(ToolItem::Text { text: "x".into(), cut: false });
            }
            entry
        };
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), added(2, with_detail("a")), added(3, with_detail("b")), added(4, agent("ok"))]);
        assert!(zone.model.step_groups().all(|(_, open, _)| !open));
        assert!(zone.model.step_tool_sheet(Direction::Previous));
        assert_eq!(zone.model.sheet(), ZoneSheet::Tool { entry: EntryId(3) });
        assert!(zone.model.step_tool_sheet(Direction::Previous));
        assert_eq!(zone.model.sheet(), ZoneSheet::Tool { entry: EntryId(2) });
        assert!(zone.model.tool_sheet(EntryId(2)).is_some());
    }
}
