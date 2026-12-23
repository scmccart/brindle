//! A tool call's detail in an agent zone (OpenSpec change
//! `agents-tool-content`, design decision 10): what an open row shows
//! below its line, as parts the conversation's list lays out one at a
//! time; the summary on its line; what its copy buttons copy; and whether
//! the row is open.
//!
//! Pure: values in, values out (`fcis R1`). The model ([`super::model`])
//! renders a text item's Markdown and draws the parts as blocks.

use std::sync::Arc;

use brindle_ui::{Code, Icon, TraceStatus};
use gpui::SharedString;

use crate::agent::transcript::{
    AskedCommand, BackgroundTask, Child, ChildEnd, ChildState, DiffLine, Entry, EntryId, Exit, FileChange, FileOp, Output, RAW_LIMIT,
    TaskState, ThreadId, ToolHint, ToolItem, ToolKind, ToolStatus, clean,
};
pub use crate::config::Shown;

/// The most lines of a diff or an output a pending permission shows
/// (OpenSpec change `agents-ui-ai-elements`, gap G8: the reference's
/// `max-h-64` at the small code block's line height): a diff's first lines,
/// an output's last, then `Show all`, which opens the call's sheet
/// (`agents-ui-reference-gaps`, decision 5).
pub const DETAIL_LINES: usize = 16;

/// How a tool call's line is drawn (the dump's `open=`, its sheet aside).
/// Its detail opens in the zone's sheet (OpenSpec change
/// `agents-ui-reference-gaps`, decision 5), never below the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    /// The line, a press opening its detail in the sheet.
    Closed,
    /// The line alone: a pending permission shows the detail.
    WithPermission,
    /// The line alone: there is nothing to open.
    Nothing,
}

impl RowState {
    /// The dump's word.
    pub fn word(self) -> &'static str {
        match self {
            Self::Closed => "no",
            Self::WithPermission => "permission",
            Self::Nothing => "none",
        }
    }

    /// Whether a press on the line opens its sheet.
    pub fn opens(self) -> bool {
        match self {
            Self::Closed => true,
            Self::WithPermission | Self::Nothing => false,
        }
    }
}

/// How a call's line is drawn: with nothing to open; with a pending
/// permission that names it, which shows the detail; else opening its
/// sheet.
pub fn row_state(entry: &Entry, pending_permission: bool) -> RowState {
    if !has_detail(entry) {
        return RowState::Nothing;
    }
    if pending_permission {
        return RowState::WithPermission;
    }
    RowState::Closed
}

/// Whether a tool call's status still runs (the turn decides the rest).
pub fn unfinished(status: ToolStatus) -> bool {
    match status {
        ToolStatus::Pending | ToolStatus::InProgress => true,
        ToolStatus::Completed | ToolStatus::Failed => false,
    }
}

/// Whether a tool entry has anything to open: a title of several lines,
/// content, a count of items left out, locations, or a raw value.
pub fn has_detail(entry: &Entry) -> bool {
    match entry {
        Entry::Tool { title, content, more, locations, input, result, .. } => {
            several_lines(title)
                || !content.is_empty()
                || *more > 0
                || !locations.is_empty()
                || input.is_some()
                || result.is_some()
        }
        // A compaction's sheet is its own (`ZoneSheet::Compaction`), not a
        // tool's.
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Compaction { .. } => false,
    }
}

/// Whether a title holds a line break: its line shows it on one line
/// ([`brindle_ui::one_line`]), so its detail shows it whole.
fn several_lines(title: &str) -> bool {
    title.contains(['\n', '\r'])
}

/// A diff line's sign, and one line of a diff as drawn: its variant, its
/// one number (the new file's, a removed line's the old file's, gap G11),
/// its text, and whether it starts a hunk after another (a border line
/// above it). Plain values: the parts hold what the zone's
/// [`brindle_ui::Diff`] draws, so drawing reads them as they are
/// (`process R14`).
pub use brindle_ui::{CodeLine as DiffRow, CodeLineVariant as Sign};

/// A diff's header: its operation's word, its path and, for a move or
/// copy, the path it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHead {
    pub op: SharedString,
    pub path: SharedString,
    pub from: Option<SharedString>,
}

/// An output's header: its command line, when the agent gave one, and how
/// it ended, once it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputHead {
    pub command: Option<SharedString>,
    pub exit: Option<SharedString>,
    /// Its code block's label: the command (else `output`), then how it
    /// ended (`cargo test · exit 1`).
    pub label: SharedString,
}

impl OutputHead {
    pub fn new(command: Option<SharedString>, exit: Option<SharedString>) -> Self {
        let what = command.clone().unwrap_or_else(|| "output".into());
        let label = match &exit {
            Some(exit) => format!("{what} \u{b7} {exit}").into(),
            None => what,
        };
        Self { command, exit, label }
    }
}

/// Which raw value a part shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raw {
    Input,
    Result,
}

impl Raw {
    pub fn word(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Result => "result",
        }
    }
}

/// One part of a tool call's detail, a list item of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailPart {
    /// The call's whole title, when it has several lines (OpenSpec change
    /// `agents-zone-review-fixes`, decision 3), under `label`: `command`
    /// for an execute call, `title` for any other. Each code a part holds
    /// is built once, here, so drawing clones it (OpenSpec change
    /// `agents-markdown-long-blocks`, decision 7). In a pending request,
    /// the command it asks to run ([`request`]).
    Title { code: Code },
    /// Text item `item`, its Markdown rendered by the model; its source
    /// stays in the entry (OpenSpec change `agents-absorb-cost`, decision 8).
    Text { item: usize },
    /// A review's text item `item` (decision 5 of `agents-zone-review-fixes`):
    /// plain text with its line breaks, not Markdown, labelled `review`.
    Report { item: usize, code: Code },
    /// The first [`DETAIL_LINES`] lines of diff item `item`; `more` when it
    /// has others, which `Show all` opens.
    Diff { item: usize, head: DiffHead, rows: Arc<[DiffRow]>, more: bool },
    /// The last [`DETAIL_LINES`] lines of output item `item`, whole lines
    /// with their line breaks, labelled as its header; `more` as a diff's.
    Output { item: usize, head: OutputHead, code: Code, more: bool },
    /// The files the call works on, one line each (`path:line`).
    Locations { lines: Arc<[SharedString]> },
    /// A raw value, as text, labelled with its word.
    Raw { which: Raw, code: Code },
    /// What was left out, in words.
    Mark { text: SharedString },
}

/// A file operation's word on a diff's header.
pub fn op_word(op: &FileOp) -> SharedString {
    match op {
        FileOp::Add => "Added".into(),
        FileOp::Delete => "Deleted".into(),
        FileOp::Modify => "Modified".into(),
        FileOp::Move { .. } => "Moved".into(),
        FileOp::Copy { .. } => "Copied".into(),
        FileOp::Other { name } => name.clone().into(),
    }
}

/// How a command ended, in words: `exit N`, or the signal's name.
pub fn exit_word(exit: &Exit) -> String {
    match exit {
        Exit::Code { code } => format!("exit {code}"),
        Exit::Signal { name } => name.clone(),
    }
}

fn plural(count: u64, one: &str, many: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {many}") }
}

/// A review an agent made of another call before it ran (OpenSpec change
/// `agents-zone-review-fixes`, decision 5), such as Codex's Guardian
/// review: a `think` call whose raw value holds `review.status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub status: ReviewStatus,
    /// `review.riskLevel`, when it names one.
    pub risk: Option<String>,
}

/// Where a review is: the statuses a capture shows (Codex 2.12.1's
/// `inProgress`, `approved`, and `aborted` after a cancel), else the
/// agent's own name for it, such as a denial no capture shows yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewStatus {
    InProgress,
    Approved,
    Aborted,
    /// A status this build doesn't know, as the agent named it.
    Other(String),
}

impl ReviewStatus {
    fn read(name: &str) -> Self {
        match name {
            "inProgress" | "in_progress" => Self::InProgress,
            "approved" => Self::Approved,
            "aborted" => Self::Aborted,
            other => Self::Other(other.to_string()),
        }
    }

    /// The dump's word: `in_progress`, `approved`, `aborted` or
    /// `other:NAME`.
    pub fn word(&self) -> String {
        match self {
            Self::InProgress => "in_progress".into(),
            Self::Approved => "approved".into(),
            Self::Aborted => "aborted".into(),
            Self::Other(name) => format!("other:{name}"),
        }
    }
}

/// The review a tool entry is: for a `think` call, the `review` its raw
/// result holds, else its raw input's. A raw value that isn't JSON (a
/// string, or one cut at its bound) or has no `review.status` string is no
/// review.
pub fn review(entry: &Entry) -> Option<Review> {
    let Entry::Tool { kind: ToolKind::Think, input, result, .. } = entry else { return None };
    let read = |raw: &Option<String>| {
        let value: serde_json::Value = serde_json::from_str(raw.as_deref()?).ok()?;
        let review = value.get("review")?;
        let status = ReviewStatus::read(review.get("status")?.as_str()?);
        let risk = review.get("riskLevel").and_then(serde_json::Value::as_str).map(str::to_string);
        Some(Review { status, risk })
    };
    read(result).or_else(|| read(input))
}

/// A review's words on its row's line: `approved · risk low`, `in review`.
pub fn review_words(review: &Review) -> SharedString {
    let status = match &review.status {
        ReviewStatus::InProgress => "in review",
        ReviewStatus::Approved => "approved",
        ReviewStatus::Aborted => "aborted",
        ReviewStatus::Other(name) => name,
    };
    match &review.risk {
        Some(risk) => format!("{status} \u{b7} risk {risk}").into(),
        None => SharedString::from(status.to_string()),
    }
}

/// A tool call's detail, in order: its title when it has several lines,
/// its content items (a text item whole, a diff's or an output's lines
/// [`DETAIL_LINES`] at a time, each with the marks for what it left out),
/// the count of items left out, then its locations, then its raw input
/// and result only when it has no content items. Empty for an entry with
/// nothing to open.
pub fn detail(entry: &Entry) -> Vec<DetailPart> {
    detail_cut(entry, Some(DETAIL_LINES))
}

/// A tool call's whole detail, as its sheet shows it (OpenSpec change
/// `agents-ui-reference-gaps`, decision 5): [`detail`] with no diff or
/// output cut to [`DETAIL_LINES`].
pub fn sheet_detail(entry: &Entry) -> Vec<DetailPart> {
    detail_cut(entry, None)
}

/// [`detail`], each diff and output cut to its last `cut` lines.
fn detail_cut(entry: &Entry, cut: Option<usize>) -> Vec<DetailPart> {
    let Entry::Tool { title, kind, content, more, locations, input, result, .. } = entry else { return Vec::new() };
    let mut parts = Vec::new();
    if several_lines(title) {
        let label = match kind {
            ToolKind::Execute => "command",
            ToolKind::Read
            | ToolKind::Edit
            | ToolKind::Delete
            | ToolKind::Move
            | ToolKind::Search
            | ToolKind::Think
            | ToolKind::Fetch
            | ToolKind::SwitchMode
            | ToolKind::Other => "title",
        };
        parts.push(DetailPart::Title { code: Code::new(Some(label.into()), title.clone()) });
    }
    let is_review = review(entry).is_some();
    for (item, content) in content.iter().enumerate() {
        match content {
            ToolItem::Text { text, cut } => {
                parts.push(if is_review {
                    DetailPart::Report { item, code: Code::new(Some("review".into()), text.clone()) }
                } else {
                    DetailPart::Text { item }
                });
                if *cut {
                    parts.push(DetailPart::Mark { text: "The rest of this text isn't kept".into() });
                }
            }
            ToolItem::Diff(change) => diff_parts(item, change, cut, &mut parts),
            ToolItem::Output(output) => parts.extend(output_parts(item, output, cut)),
        }
    }
    if *more > 0 {
        let text = format!("{} not shown", plural(u64::from(*more), "more item", "more items"));
        parts.push(DetailPart::Mark { text: text.into() });
    }
    if !locations.is_empty() {
        let lines = locations
            .iter()
            .map(|location| match location.line {
                Some(line) => SharedString::from(format!("{}:{line}", location.path)),
                None => SharedString::from(location.path.clone()),
            })
            .collect();
        parts.push(DetailPart::Locations { lines });
    }
    if content.is_empty() {
        for (which, value) in [(Raw::Input, input), (Raw::Result, result)] {
            if let Some(text) = value {
                parts.push(DetailPart::Raw { which, code: Code::new(Some(which.word().into()), readable_raw(text)) });
            }
        }
    }
    parts
}

/// How a pending permission request says what it approves (OpenSpec change
/// `agents-permission-command`, decision 2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Says {
    /// Its title or its call's detail does.
    #[default]
    Shown,
    /// The command it asks to run, which its title doesn't hold, spelled
    /// out ([`spell_out`]); `cut` when the server dropped its end.
    Command { text: SharedString, cut: bool },
    /// An execute call's raw input shows, with no command Brindle can read
    /// in it.
    Unread,
    /// The agent gave no command for an execute call, and no raw input.
    NoCommand,
    /// Nothing but the title is known.
    NoDetails,
}

/// What a pending permission request shows under its title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    pub says: Says,
    /// The directory its command runs in, when it isn't the session's,
    /// spelled out.
    pub directory: Option<SharedString>,
    /// The call's raw input says more than the command and what else the
    /// row shows, and shows among the parts.
    pub parameters: bool,
    pub parts: Vec<DetailPart>,
}

const UNREAD_COMMAND: &str = "Brindle can't tell which command this runs";
const NO_COMMAND: &str = "The agent didn't give the command";
const NO_DETAILS: &str = "There are no details beyond this title";

/// The most characters of a command shown with no word of its length: about
/// as many as fill the lines [`DETAIL_LINES`] allows a diff.
const LONG_COMMAND: usize = 1500;

/// What the pending request titled `title`, asking to run `command` (the
/// structured one, when the agent gave it), shows of tool call `call`:
/// first the command, unless the title is it, its directory, and the raw
/// input's other parameters, then the call's [`detail`]. With no command,
/// the raw input shows even where the call's content hides it from the
/// call's sheet (but for a file change, whose diff stands for it), and when
/// nothing says what is approved, the call's own title, or that nothing
/// does. No command is ever read from a title.
///
/// The command is the one asked about; the rest is the call as it is now,
/// so an input that changed after the request shows beside the command.
pub fn request(title: &str, command: Option<&AskedCommand>, call: Option<&Entry>) -> Request {
    let mut parts = call.map(detail).unwrap_or_default();
    parts.retain(|part| !matches!(part, DetailPart::Raw { which: Raw::Input, .. }));
    let (input, content) = match call {
        Some(Entry::Tool { input, content, .. }) => (input.as_deref(), content.as_slice()),
        Some(_) | None => (None, &[][..]),
    };
    // The texts the row shows: a raw input's field that is one of them,
    // such as Claude's description, isn't said again.
    let mut said: Vec<&str> = content
        .iter()
        .filter_map(|item| match item {
            ToolItem::Text { text, .. } => Some(text.as_str()),
            ToolItem::Diff(_) | ToolItem::Output(_) => None,
        })
        .collect();
    let (says, directory, parameters) = match command {
        Some(command) => {
            said.push(&command.text);
            said.extend(command.cwd.as_ref().map(|cwd| cwd.path.as_str()));
            // The call's own title of several lines is this command, or
            // the agent's words for it.
            parts.retain(|part| !matches!(part, DetailPart::Title { .. }));
            let mut first = Vec::new();
            // A title equal to a cut command was cut with it.
            let says = if !command.cut && holds(title, &command.text) {
                Says::Shown
            } else {
                let text = written_out(&command.text);
                first.push(DetailPart::Title { code: Code::drawn_as(Some("command".into()), command.text.clone(), text.clone()) });
                if command.cut {
                    first.push(DetailPart::Mark { text: "The rest of this command isn't kept".into() });
                }
                Says::Command { text: text.into(), cut: command.cut }
            };
            // Beside the buttons, so a start or a middle out of view isn't
            // missed.
            let (lines, chars) = (command.text.trim_end().lines().count(), command.text.chars().count());
            if lines > DETAIL_LINES {
                first.push(DetailPart::Mark { text: format!("This command is {lines} lines long").into() });
            } else if chars > LONG_COMMAND {
                first.push(DetailPart::Mark { text: format!("This command is {chars} characters long").into() });
            }
            let elsewhere = command.cwd.as_ref().filter(|cwd| !cwd.session);
            let directory = elsewhere.map(|cwd| SharedString::from(written_out(&cwd.path)));
            if let Some(directory) = &directory {
                first.push(DetailPart::Mark { text: format!("In {directory}").into() });
            }
            let others = input.map(|input| input_parts(input, &said)).unwrap_or_default();
            let parameters = !others.is_empty();
            first.extend(others);
            parts.splice(0..0, first);
            (says, directory, parameters)
        }
        None => {
            let execute = matches!(call, Some(Entry::Tool { kind: ToolKind::Execute, .. }));
            let diff = content.iter().any(|item| matches!(item, ToolItem::Diff(_)));
            let input = input.filter(|_| !diff).map(|input| input_parts(input, &said)).unwrap_or_default();
            let shown = !input.is_empty();
            // Where the call's sheet has it: before the raw result.
            let at = parts.iter().position(|part| matches!(part, DetailPart::Raw { .. })).unwrap_or(parts.len());
            parts.splice(at..at, input);
            // An execute call's other parts (a terminal, the agent's words)
            // don't say what runs.
            let says = if execute && shown {
                parts.push(DetailPart::Mark { text: UNREAD_COMMAND.into() });
                Says::Unread
            } else if shown || (!execute && parts.iter().any(|part| tells(part, call))) {
                Says::Shown
            } else {
                fall_back(title, call, execute, &mut parts)
            };
            (says, None, false)
        }
    };
    let parts = parts.into_iter().map(|part| spelled_text(part, content)).collect();
    Request { says, directory, parameters, parts }
}

/// Raw input `input` in a request that shows the texts `said`: its fields
/// but one for each of them, then a mark when the server dropped its end;
/// nothing when it says no more.
fn input_parts(input: &str, said: &[&str]) -> Vec<DetailPart> {
    // As the server keeps one past `RAW_LIMIT` (`agents-event-bounds`).
    let cut = input.ends_with('…') && input.len() + 8 > RAW_LIMIT;
    let same = |value: &str, said: &str| clean(value).trim() == said.trim() && !said.trim().is_empty();
    let text = match serde_json::from_str::<serde_json::Value>(input) {
        Ok(serde_json::Value::Object(fields)) => {
            let mut said = said.to_vec();
            let repeats = |said: &mut Vec<&str>, value: &serde_json::Value| {
                let at = value.as_str().and_then(|value| said.iter().position(|said| same(value, said)));
                at.map(|at| said.swap_remove(at)).is_some()
            };
            let fields: serde_json::Map<_, _> = fields.into_iter().filter(|(_, value)| !repeats(&mut said, value)).collect();
            if fields.is_empty() {
                return Vec::new();
            }
            fields_text(&fields)
        }
        Ok(_) | Err(_) if said.iter().any(|said| same(input, said)) => return Vec::new(),
        Ok(_) | Err(_) => input.to_string(),
    };
    let shown = written_out(&text);
    let mut parts = vec![DetailPart::Raw { which: Raw::Input, code: Code::drawn_as(Some(Raw::Input.word().into()), text, shown) }];
    if cut {
        parts.push(DetailPart::Mark { text: "The rest of this input isn't kept".into() });
    }
    parts
}

/// A raw input's `fields` in a request: `key: value` lines when every value
/// is a string, one of several lines indented under its key, so none can
/// pass for another field; else indented JSON.
fn fields_text(fields: &serde_json::Map<String, serde_json::Value>) -> String {
    let json = || serde_json::to_string_pretty(fields).unwrap_or_default();
    let mut lines = Vec::with_capacity(fields.len());
    for (key, value) in fields {
        let serde_json::Value::String(value) = value else { return json() };
        if key.contains(|c: char| c.is_control() || c == ':') {
            return json();
        }
        if several_lines(value) {
            lines.push(format!("{key}:"));
            lines.extend(value.split('\n').map(|line| format!("  {line}")));
        } else {
            lines.push(format!("{key}: {value}"));
        }
    }
    lines.join("\n")
}

/// Adds to `parts`, which don't say what the request titled `title`
/// approves, the title of its `call`, when that is another, and the words
/// for what is missing.
fn fall_back(title: &str, call: Option<&Entry>, execute: bool, parts: &mut Vec<DetailPart>) -> Says {
    if let Some(Entry::Tool { call: id, title: own, .. }) = call {
        // One of several lines is in the detail; one that is the call's id
        // is no title.
        if own != title && own != id && !own.trim().is_empty() {
            if !several_lines(own) {
                parts.push(DetailPart::Title { code: Code::drawn_as(Some("title".into()), own.clone(), written_out(own)) });
            }
            if !execute {
                return Says::Shown;
            }
        }
    }
    // A title of several lines is the agent's words for the command here,
    // not the command.
    for part in parts.iter_mut() {
        if let DetailPart::Title { code } = part
            && execute
        {
            *code = Code::new(Some("title".into()), code.copy_text());
        }
    }
    let (says, words) = if execute { (Says::NoCommand, NO_COMMAND) } else { (Says::NoDetails, NO_DETAILS) };
    parts.push(DetailPart::Mark { text: words.into() });
    says
}

/// Whether `part` of `call`'s detail says anything of what the call does:
/// not an empty text or output, nor a mark for what was left out.
fn tells(part: &DetailPart, call: Option<&Entry>) -> bool {
    match part {
        DetailPart::Text { item } => match call {
            Some(Entry::Tool { content, .. }) => {
                matches!(content.get(*item), Some(ToolItem::Text { text, .. }) if !text.trim().is_empty())
            }
            Some(_) | None => false,
        },
        DetailPart::Output { code, .. } => !code.shown().trim().is_empty(),
        DetailPart::Title { .. }
        | DetailPart::Report { .. }
        | DetailPart::Diff { .. }
        | DetailPart::Locations { .. }
        | DetailPart::Raw { .. } => true,
        DetailPart::Mark { .. } => false,
    }
}

/// Whether a request's `title` stands for `command`: it is the command, or
/// exactly `Run COMMAND?`, with or without backticks. The agent words every
/// other title (`Cancel instead of running COMMAND`), so the command shows
/// beside it.
fn holds(title: &str, command: &str) -> bool {
    let (title, command) = (title.trim(), command.trim());
    title == command || title == format!("Run {command}?") || title == format!("Run `{command}`?")
}

/// The longest run of spaces, and the most empty lines in a row, a request
/// draws as they are: longer ones could push what follows out of view.
const MOST_SPACES: usize = 80;
const MOST_EMPTY_LINES: usize = 3;

/// `text` as a request draws a command, a title, a directory or a raw
/// input: [`spell_out`], with each run of spaces or empty lines past the
/// bounds above written as its length (`⟨500 spaces⟩`, `⟨60 empty lines⟩`).
pub fn written_out(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut empty: Vec<String> = Vec::new();
    let flush = |empty: &mut Vec<String>, lines: &mut Vec<String>| {
        if empty.len() > MOST_EMPTY_LINES {
            lines.push(format!("\u{27e8}{} empty lines\u{27e9}", empty.len()));
            empty.clear();
        } else {
            lines.append(empty);
        }
    };
    for line in spell_out(text).split('\n') {
        if line.trim().is_empty() {
            empty.push(close_spaces(line));
        } else {
            flush(&mut empty, &mut lines);
            lines.push(close_spaces(line));
        }
    }
    flush(&mut empty, &mut lines);
    lines.join("\n")
}

/// One line with each run of more than [`MOST_SPACES`] spaces, of any kind,
/// written as its length.
fn close_spaces(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut run = String::new();
    let close = |run: &mut String, out: &mut String| {
        let count = run.chars().count();
        if count > MOST_SPACES {
            out.push_str(&format!("\u{27e8}{count} spaces\u{27e9}"));
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in line.chars() {
        if c.is_whitespace() {
            run.push(c);
        } else {
            close(&mut run, &mut out);
            out.push(c);
        }
    }
    close(&mut run, &mut out);
    out
}

/// `text` with every character that could hide or reorder it written as
/// its code point (`⟨U+202E⟩`): the control characters but a line break and
/// a tab, the direction marks, embeddings, overrides, and isolates, and the
/// characters that draw nothing, except an emoji's own joiner or selector.
pub fn spell_out(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    // The character drawn before, which an emoji's joiner or selector
    // belongs to.
    let mut drawn: Option<char> = None;
    while let Some(c) = chars.next() {
        let line_break = c == '\n' || (c == '\r' && chars.peek() == Some(&'\n'));
        let emoji = matches!(c, '\u{200d}' | '\u{fe0e}' | '\u{fe0f}')
            && drawn.is_some_and(|before| before >= '\u{2190}' && !before.is_alphanumeric());
        if line_break || c == '\t' || emoji || !hides(c) {
            out.push(c);
            drawn = Some(c);
        } else {
            out.push_str(&format!("\u{27e8}U+{:04X}\u{27e9}", u32::from(c)));
            drawn = None;
        }
    }
    out
}

fn hides(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00ad}'
                | '\u{034f}'
                | '\u{061c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

/// `part` of a call whose content is `content` as its request draws it:
/// [`spelled`], and a text that holds a hidden character as plain text,
/// since its Markdown draws it as it is.
pub fn spelled_text(part: DetailPart, content: &[ToolItem]) -> DetailPart {
    if let DetailPart::Text { item } = part
        && let Some(ToolItem::Text { text, .. }) = content.get(item)
        && text.chars().any(hides)
    {
        return DetailPart::Report { item, code: Code::drawn_as(Some("text".into()), text.clone(), spell_out(text)) };
    }
    spelled(part)
}

/// `part` with everything it draws spelled out ([`spell_out`]). What its
/// copy button copies stays the agent's: an item's from the entry, a code's
/// own text.
pub fn spelled(part: DetailPart) -> DetailPart {
    let word = |text: SharedString| if text.chars().any(hides) { spell_out(&text).into() } else { text };
    let spell = |code: Code, draw: fn(&str) -> String| {
        Code::drawn_as(code.label().cloned().map(word), code.copy_text(), draw(code.shown()))
    };
    match part {
        DetailPart::Title { code } => DetailPart::Title { code: spell(code, written_out) },
        DetailPart::Report { item, code } => DetailPart::Report { item, code: spell(code, spell_out) },
        DetailPart::Raw { which, code } => DetailPart::Raw { which, code: spell(code, written_out) },
        DetailPart::Diff { item, head, rows, more } => {
            let head = DiffHead { op: word(head.op), path: word(head.path), from: head.from.map(word) };
            let rows = if rows.iter().any(|row| row.text.chars().any(hides)) {
                rows.iter().map(|row| DiffRow { text: word(row.text.clone()), ..row.clone() }).collect()
            } else {
                rows
            };
            DetailPart::Diff { item, head, rows, more }
        }
        DetailPart::Output { item, head, code, more } => {
            let head = OutputHead { command: head.command.map(word), exit: head.exit.map(word), label: word(head.label) };
            DetailPart::Output { item, head, code: spell(code, spell_out), more }
        }
        DetailPart::Locations { lines } => DetailPart::Locations { lines: lines.iter().cloned().map(word).collect() },
        // The marks are Brindle's words.
        other @ (DetailPart::Text { .. } | DetailPart::Mark { .. }) => other,
    }
}

/// What a request's `parts` read to a screen reader, a part a line: the
/// command, a raw value, a file change's file, the locations, and the
/// notes. A text and an output aren't what is approved.
pub fn spoken<'a>(parts: impl IntoIterator<Item = &'a DetailPart>) -> Option<String> {
    let mut lines: Vec<String> = Vec::new();
    for part in parts {
        match part {
            DetailPart::Title { code } | DetailPart::Raw { code, .. } => lines.push(code.shown().to_string()),
            DetailPart::Diff { head, .. } => lines.push(format!("{} {}", head.op, head.path)),
            DetailPart::Locations { lines: files } => lines.extend(files.iter().map(ToString::to_string)),
            DetailPart::Mark { text } => lines.push(text.to_string()),
            DetailPart::Text { .. } | DetailPart::Report { .. } | DetailPart::Output { .. } => {}
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// A raw value as its sheet shows it: a JSON object whose every value is a
/// string (a web search's `query`, a fetch's `url` and `prompt`) as
/// `key: value` lines, each string as written rather than with JSON's
/// escapes (`\"`, `\n`), keys in the order the server wrote them; anything
/// else (another JSON value, one cut at its bound, plain text) as held.
fn readable_raw(text: &str) -> String {
    let Ok(serde_json::Value::Object(fields)) = serde_json::from_str::<serde_json::Value>(text) else {
        return text.to_string();
    };
    if fields.is_empty() {
        return text.to_string();
    }
    let mut lines = Vec::with_capacity(fields.len());
    for (key, value) in &fields {
        let serde_json::Value::String(value) = value else { return text.to_string() };
        lines.push(format!("{key}: {value}"));
    }
    lines.join("\n")
}

/// A diff's rows with their line numbers, hunk by hunk: one number a line,
/// the new file's, a removed line's the old file's (gap G11).
pub fn diff_rows(change: &FileChange) -> Vec<DiffRow> {
    let mut rows = Vec::new();
    for (index, hunk) in change.hunks.iter().enumerate() {
        // Counted with `checked_add`: a side past `u32::MAX` goes
        // unnumbered (`agents-event-bounds` decision 7), whatever the hunk.
        let (mut old, mut new) = (Some(hunk.old_start), Some(hunk.new_start));
        let next = |at: Option<u32>| at.and_then(|at| at.checked_add(1));
        for (at, line) in hunk.lines.iter().enumerate() {
            let (variant, number) = match line {
                DiffLine::Context(_) => {
                    let shown = (Sign::Default, new);
                    old = next(old);
                    new = next(new);
                    shown
                }
                DiffLine::Removed(_) => {
                    let shown = (Sign::Removed, old);
                    old = next(old);
                    shown
                }
                DiffLine::Added(_) => {
                    let shown = (Sign::Added, new);
                    new = next(new);
                    shown
                }
            };
            rows.push(DiffRow { variant, number, text: line.text().to_string().into(), hunk_start: index > 0 && at == 0 });
        }
    }
    rows
}

/// A diff's header.
pub fn diff_head(change: &FileChange) -> DiffHead {
    let from = match &change.op {
        FileOp::Move { from } | FileOp::Copy { from } => Some(SharedString::from(from.clone())),
        FileOp::Add | FileOp::Delete | FileOp::Modify | FileOp::Other { .. } => None,
    };
    DiffHead { op: op_word(&change.op), path: change.path.clone().into(), from }
}

fn diff_parts(item: usize, change: &FileChange, cut: Option<usize>, parts: &mut Vec<DetailPart>) {
    let mut rows = diff_rows(change);
    let more = cut.is_some_and(|cut| rows.len() > cut);
    if let Some(cut) = cut {
        rows.truncate(cut);
    }
    parts.push(DetailPart::Diff { item, head: diff_head(change), rows: rows.into(), more });
    if change.omitted > 0 {
        let text = format!("{} not shown", plural(u64::from(change.omitted), "more line", "more lines"));
        parts.push(DetailPart::Mark { text: text.into() });
    }
}

/// An output's header.
pub fn output_head(output: &Output) -> OutputHead {
    OutputHead::new(output.command.clone().map(SharedString::from), output.exit.as_ref().map(|exit| exit_word(exit).into()))
}

/// The byte where the last `count` lines of `text` start (a last line with
/// no line break counts as one), and whether lines come before it.
pub fn last_lines(text: &str, count: usize) -> (usize, bool) {
    let body = text.strip_suffix('\n').unwrap_or(text);
    match body.rmatch_indices('\n').nth(count.saturating_sub(1)) {
        Some((at, _)) => (at + 1, true),
        None => (0, false),
    }
}

/// Output item `item`'s parts, as [`detail`] holds them: the mark for its
/// dropped start, then its last [`DETAIL_LINES`] lines under its header.
/// Built on their own, so a delta redraws one output alone (OpenSpec change
/// `agents-absorb-cost`, decision 6).
pub fn output_parts(item: usize, output: &Output, cut: Option<usize>) -> Vec<DetailPart> {
    let mut parts = Vec::new();
    if output.omitted > 0 {
        let mut text = format!("The first {} of output aren't kept", plural(output.omitted, "byte", "bytes"));
        if output.partial {
            text.push_str(", nor the start of its first line");
        }
        parts.push(DetailPart::Mark { text: text.into() });
    }
    let head = output_head(output);
    let text = output.text.as_str();
    let (start, more) = match cut {
        Some(cut) => last_lines(text, cut),
        None => (0, false),
    };
    let code = Code::new(Some(head.label.clone()), text[start..].to_string());
    parts.push(DetailPart::Output { item, head, code, more });
    parts
}

/// The summary on a tool call's line: the lines added and removed over
/// its diffs (`+A −R`), then how its last output that ended did; `None`
/// with neither.
pub fn summary(entry: &Entry) -> Option<SharedString> {
    let Entry::Tool { content, .. } = entry else { return None };
    let exit = content.iter().rev().find_map(|item| match item {
        ToolItem::Output(Output { exit: Some(ended), .. }) => Some(exit_word(ended)),
        ToolItem::Output(_) | ToolItem::Diff(_) | ToolItem::Text { .. } => None,
    });
    let diffs = diff_counts(entry).map(|(added, removed)| format!("+{added} \u{2212}{removed}"));
    let words: Vec<String> = diffs.into_iter().chain(exit).collect();
    (!words.is_empty()).then(|| words.join(" · ").into())
}

/// A tool call's file changes' lines added and removed, summed over its
/// diffs; `None` when it has no diff (OpenSpec change `agents-tool-steps`
/// sums these over a step group).
pub fn diff_counts(entry: &Entry) -> Option<(usize, usize)> {
    let Entry::Tool { content, .. } = entry else { return None };
    let mut counts: Option<(usize, usize)> = None;
    for change in content.iter().filter_map(|item| match item {
        ToolItem::Diff(change) => Some(change),
        ToolItem::Output(_) | ToolItem::Text { .. } => None,
    }) {
        let (added, removed) = counts.get_or_insert((0, 0));
        for line in change.hunks.iter().flat_map(|hunk| &hunk.lines) {
            match line {
                DiffLine::Added(_) => *added += 1,
                DiffLine::Removed(_) => *removed += 1,
                DiffLine::Context(_) => {}
            }
        }
    }
    counts
}

/// Whether a tool call's last command that ended failed: a non-zero exit
/// or a signal.
pub fn last_exit_failed(entry: &Entry) -> bool {
    let Entry::Tool { content, .. } = entry else {
        return false;
    };
    let last = content.iter().rev().find_map(|item| match item {
        ToolItem::Output(Output { exit: Some(exit), .. }) => Some(exit),
        ToolItem::Output(_) | ToolItem::Diff(_) | ToolItem::Text { .. } => None,
    });
    match last {
        Some(Exit::Code { code }) => *code != 0,
        Some(Exit::Signal { .. }) => true,
        None => false,
    }
}

/// A tool call line's title (OpenSpec change `agents-air-extensions`,
/// decision 9; open question 4): a command's description when the agent
/// gave one (`commandTitle`), else the call's own title. The tool call
/// sheet's header stays the call's own title, the command.
pub fn line_title(entry: &Entry) -> String {
    match entry {
        Entry::Tool { hint: Some(ToolHint::Command { description }), .. } if !description.trim().is_empty() => {
            description.clone()
        }
        Entry::Tool { title, .. } => title.clone(),
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Compaction { .. } => String::new(),
    }
}

/// The icon a hint gives a tool call's line in its kind's place (decision
/// 9): lucide `plug` for an MCP server's tool, `sparkles` for a skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintIcon {
    Mcp,
    Skill,
}

/// The icon tool call `entry`'s hint gives its line, if any; a command's
/// hint gives none.
pub fn hint_icon(entry: &Entry) -> Option<HintIcon> {
    let Entry::Tool { hint: Some(hint), .. } = entry else { return None };
    match hint {
        ToolHint::Mcp { .. } => Some(HintIcon::Mcp),
        ToolHint::Skill { .. } => Some(HintIcon::Skill),
        // A subagent's line is drawn by its own pattern
        // (`agents-air-background-work`, decision 6).
        ToolHint::Command { .. } | ToolHint::Subagent => None,
    }
}

/// The icon a tool call's line shows: a review's shield (OpenSpec change
/// `agents-zone-review-fixes`), else its kind's.
pub fn tool_icon(kind: ToolKind, review: bool) -> Icon {
    if review {
        return Icon::ShieldCheck;
    }
    match kind {
        ToolKind::Read => Icon::FileText,
        ToolKind::Edit => Icon::Pencil,
        ToolKind::Delete => Icon::Trash,
        ToolKind::Move => Icon::Move,
        ToolKind::Search => Icon::Search,
        ToolKind::Execute => Icon::Terminal,
        ToolKind::Think => Icon::Brain,
        ToolKind::Fetch => Icon::Globe,
        ToolKind::SwitchMode | ToolKind::Other => Icon::Wrench,
    }
}

/// The icon a tool call's line shows with its hint (OpenSpec change
/// `agents-air-extensions`, decision 9): a review's shield, else an MCP
/// call's `plug` or a skill's `sparkles`, else its kind's.
pub fn line_icon(kind: ToolKind, review: bool, hint: Option<HintIcon>) -> Icon {
    match hint.filter(|_| !review) {
        Some(HintIcon::Mcp) => Icon::Plug,
        Some(HintIcon::Skill) => Icon::Sparkles,
        None => tool_icon(kind, review),
    }
}

/// The line of a tool call a subagent is linked to (OpenSpec change
/// `agents-air-background-work`, decision 6): any call, a Skill call
/// included. The view draws it with lucide `bot`, and a press shows
/// `thread`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentLine {
    /// The linked subagent's conversation.
    pub thread: ThreadId,
    /// `running` while the subagent runs or waits, whatever the call says
    /// (Claude ends a backgrounded Agent call long before its subagent);
    /// then the call's own status.
    pub status: TraceStatus,
    /// The subagent's state while it isn't running and the call's status
    /// doesn't say it (`waiting for approval`, `failed`, `cancelled`).
    pub description: Option<SharedString>,
}

/// The line of tool entry `id` of the conversation `log` (`None`: the main
/// one), with `status`, `exit_failed` and `working` as for
/// [`trace_status`], when one of `children` was started by it; `None`
/// draws the call's own line.
pub fn subagent_line(
    log: Option<ThreadId>,
    id: EntryId,
    (status, exit_failed, working): (ToolStatus, bool, bool),
    children: &[Child],
) -> Option<SubagentLine> {
    let child = children.iter().find(|child| child.parent == log && child.call == Some(id))?;
    let failed = status == ToolStatus::Failed || exit_failed;
    let description = match &child.state {
        ChildState::Running => None,
        ChildState::Blocked => Some("waiting for approval".into()),
        ChildState::Ended { end } => match end {
            ChildEnd::Completed => failed.then(|| "completed".into()),
            ChildEnd::Failed => (!failed).then(|| "failed".into()),
            ChildEnd::Cancelled => Some("cancelled".into()),
            ChildEnd::Disconnected => Some("disconnected".into()),
            ChildEnd::Other { name } => Some(name.clone().into()),
        },
    };
    let status = if child.state.is_live() { TraceStatus::Running } else { trace_status(status, exit_failed, working) };
    Some(SubagentLine { thread: child.thread, status, description })
}

/// The line of a backgrounded tool call (decision 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundLine {
    pub status: TraceStatus,
    /// `in background` or `paused` while its task runs; `failed`,
    /// `stopped` or `lost` once it ended that way.
    pub description: Option<SharedString>,
    /// The task's id, once known: its line's press can open the task.
    pub task: Option<String>,
}

/// The line of tool entry `id` of the conversation `log` (`None`: the main
/// one), `backgrounded` when the agent marked it so, with `status`,
/// `exit_failed` and `working` as for [`trace_status`]: while its task
/// runs, `running` and `in background` (`paused` when paused); once the
/// task ends, the call's own status and the end's word when it failed,
/// stopped or was lost; a marked call with no task known yet (the marker
/// and the task come in either order) reads `in background` without a
/// spinner. `None` for a call neither marked nor linked to a task.
pub fn background_line(
    log: Option<ThreadId>,
    (id, backgrounded): (EntryId, bool),
    (status, exit_failed, working): (ToolStatus, bool, bool),
    tasks: &[BackgroundTask],
) -> Option<BackgroundLine> {
    let task = tasks.iter().find(|task| task.thread == log && task.call == Some(id));
    let Some(task) = task else {
        let quiet = match trace_status(status, exit_failed, working) {
            TraceStatus::Running => TraceStatus::Pending,
            other @ (TraceStatus::Plain | TraceStatus::Pending | TraceStatus::Error) => other,
        };
        return backgrounded.then(|| BackgroundLine { status: quiet, description: Some("in background".into()), task: None });
    };
    let (status, description) = match task.state {
        TaskState::Running => (TraceStatus::Running, Some("in background")),
        TaskState::Paused => (TraceStatus::Running, Some("paused")),
        TaskState::Completed => (trace_status(status, exit_failed, working), None),
        TaskState::Failed => (trace_status(status, exit_failed, working), Some("failed")),
        TaskState::Stopped => (trace_status(status, exit_failed, working), Some("stopped")),
        TaskState::Lost => (trace_status(status, exit_failed, working), Some("lost")),
    };
    Some(BackgroundLine { status, description: description.map(SharedString::from), task: Some(task.id.clone()) })
}

/// A tool call's trace status (OpenSpec change `agents-ui-reference-gaps`,
/// decision 4's table, after `agents-ui-ai-elements` decision 5): pending
/// or in progress runs while the turn works, else waits dimmed as pending;
/// completed is plain, or an error when its last command failed; failed is
/// an error. A call whose permission request waits isn't drawn (decision
/// 2), so it has no row here.
pub fn trace_status(status: ToolStatus, exit_failed: bool, working: bool) -> TraceStatus {
    match status {
        ToolStatus::Pending | ToolStatus::InProgress if working => TraceStatus::Running,
        ToolStatus::Pending | ToolStatus::InProgress => TraceStatus::Pending,
        ToolStatus::Completed if exit_failed => TraceStatus::Error,
        ToolStatus::Completed => TraceStatus::Plain,
        ToolStatus::Failed => TraceStatus::Error,
    }
}

/// What a content item's copy button copies: a diff as unified diff text,
/// an output as its text, a text item as its source.
pub fn copy_text(item: &ToolItem) -> String {
    match item {
        ToolItem::Text { text, .. } => text.clone(),
        ToolItem::Output(output) => output.text.to_string(),
        ToolItem::Diff(change) => {
            let (old, new) = match &change.op {
                FileOp::Add => ("/dev/null".to_string(), change.path.clone()),
                FileOp::Delete => (change.path.clone(), "/dev/null".to_string()),
                FileOp::Move { from } | FileOp::Copy { from } => (from.clone(), change.path.clone()),
                FileOp::Modify | FileOp::Other { .. } => (change.path.clone(), change.path.clone()),
            };
            let mut out = format!("--- {old}\n+++ {new}\n");
            for hunk in &change.hunks {
                let count = |keep: fn(&DiffLine) -> bool| hunk.lines.iter().filter(|line| keep(line)).count();
                let olds = count(|line| !matches!(line, DiffLine::Added(_)));
                let news = count(|line| !matches!(line, DiffLine::Removed(_)));
                out.push_str(&format!("@@ -{},{olds} +{},{news} @@\n", hunk.old_start, hunk.new_start));
                for line in &hunk.lines {
                    let sign = match line {
                        DiffLine::Context(_) => ' ',
                        DiffLine::Added(_) => '+',
                        DiffLine::Removed(_) => '-',
                    };
                    out.push(sign);
                    out.push_str(line.text());
                    out.push('\n');
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{AskedDir, Hunk, Location};

    /// Decision 5's table, row by row.
    #[test]
    fn a_tool_calls_trace_status_follows_its_status_exit_and_turn() {
        use ToolStatus::{Completed, Failed, InProgress, Pending};
        // `agents-ui-reference-gaps` decision 4: pending runs too while the
        // turn works (claude-agent-acp never sends `in_progress`).
        let rows = [
            (Pending, false, true, TraceStatus::Running),
            (Pending, false, false, TraceStatus::Pending),
            (InProgress, false, true, TraceStatus::Running),
            (InProgress, false, false, TraceStatus::Pending),
            (Completed, false, true, TraceStatus::Plain),
            (Completed, false, false, TraceStatus::Plain),
            (Completed, true, false, TraceStatus::Error),
            (Failed, false, true, TraceStatus::Error),
            (Failed, false, false, TraceStatus::Error),
        ];
        for (status, failed, working, want) in rows {
            assert_eq!(trace_status(status, failed, working), want, "{status:?} {failed} {working}");
        }
        assert_eq!(tool_icon(ToolKind::Execute, false), Icon::Terminal);
        assert_eq!(tool_icon(ToolKind::Execute, true), Icon::ShieldCheck);
        assert_eq!(tool_icon(ToolKind::Other, false), Icon::Wrench);
        // A hint's icon in the kind's place; a review keeps its shield.
        assert_eq!(line_icon(ToolKind::Other, false, Some(HintIcon::Mcp)), Icon::Plug);
        assert_eq!(line_icon(ToolKind::Other, false, Some(HintIcon::Skill)), Icon::Sparkles);
        assert_eq!(line_icon(ToolKind::Execute, false, None), Icon::Terminal);
        assert_eq!(line_icon(ToolKind::Other, true, Some(HintIcon::Mcp)), Icon::ShieldCheck);
    }

    /// `agents-air-background-work` 5.3 (decision 6): the linked subagent's
    /// status while it runs or waits, then the call's; its state as the
    /// description where the call's status doesn't say it; any call of the
    /// log it was started from, and none of another log's.
    #[test]
    fn a_subagents_line_follows_the_subagent_then_the_call() {
        use crate::agent::transcript::ChildLog;
        let child = |parent: Option<u32>, state| Child {
            thread: ThreadId(4),
            parent: parent.map(ThreadId),
            name: "Explore".into(),
            task: String::new(),
            call: Some(EntryId(7)),
            state,
            log: ChildLog::Kept,
        };
        let line = |log, status, children: &[Child]| {
            subagent_line(log, EntryId(7), (status, false, false), children).map(|line| (line.status, line.description))
        };
        let rows: [(ChildState, ToolStatus, TraceStatus, Option<&str>); 8] = [
            (ChildState::Running, ToolStatus::Completed, TraceStatus::Running, None),
            (ChildState::Blocked, ToolStatus::Completed, TraceStatus::Running, Some("waiting for approval")),
            (ChildState::Ended { end: ChildEnd::Completed }, ToolStatus::Completed, TraceStatus::Plain, None),
            (ChildState::Ended { end: ChildEnd::Completed }, ToolStatus::Failed, TraceStatus::Error, Some("completed")),
            (ChildState::Ended { end: ChildEnd::Failed }, ToolStatus::Completed, TraceStatus::Plain, Some("failed")),
            (ChildState::Ended { end: ChildEnd::Failed }, ToolStatus::Failed, TraceStatus::Error, None),
            (ChildState::Ended { end: ChildEnd::Cancelled }, ToolStatus::Completed, TraceStatus::Plain, Some("cancelled")),
            (ChildState::Ended { end: ChildEnd::Other { name: "merged".into() } }, ToolStatus::Completed, TraceStatus::Plain, Some("merged")),
        ];
        for (state, status, want, description) in rows {
            let children = [child(None, state.clone())];
            assert_eq!(line(None, status, &children), Some((want, description.map(SharedString::from))), "{state:?} {status:?}");
        }
        let nested = [child(Some(2), ChildState::Running)];
        assert_eq!(line(None, ToolStatus::Completed, &nested), None, "another log's call");
        assert_eq!(line(Some(ThreadId(2)), ToolStatus::Completed, &nested).map(|line| line.0), Some(TraceStatus::Running));
        assert_eq!(subagent_line(None, EntryId(8), (ToolStatus::Completed, false, false), &nested[..0]), None);
        let found = subagent_line(None, EntryId(7), (ToolStatus::Completed, false, false), &[child(None, ChildState::Running)]);
        assert_eq!(found.map(|line| line.thread), Some(ThreadId(4)));
    }

    /// `agents-air-background-work` 5.3 (decision 7): a backgrounded line
    /// in each state of its task, and before its task comes.
    #[test]
    fn a_backgrounded_line_follows_its_task() {
        use crate::agent::transcript::TaskKind;
        let task = |state| BackgroundTask {
            id: "ping".into(),
            thread: None,
            name: "ping".into(),
            kind: TaskKind::Shell,
            description: None,
            summary: None,
            output: None,
            call: Some(EntryId(3)),
            state,
            stoppable: true,
        };
        let line = |backgrounded, status, working, tasks: &[BackgroundTask]| {
            background_line(None, (EntryId(3), backgrounded), (status, false, working), tasks)
                .map(|line| (line.status, line.description.map(|words| words.to_string()), line.task))
        };
        let words = |text: &str| Some(text.to_string());
        let ping = Some("ping".to_string());
        let rows = [
            (TaskState::Running, ToolStatus::Completed, (TraceStatus::Running, words("in background"))),
            (TaskState::Paused, ToolStatus::Completed, (TraceStatus::Running, words("paused"))),
            (TaskState::Completed, ToolStatus::Completed, (TraceStatus::Plain, None)),
            (TaskState::Failed, ToolStatus::Completed, (TraceStatus::Plain, words("failed"))),
            (TaskState::Stopped, ToolStatus::Failed, (TraceStatus::Error, words("stopped"))),
            (TaskState::Lost, ToolStatus::Completed, (TraceStatus::Plain, words("lost"))),
        ];
        for (state, status, (want, description)) in rows {
            assert_eq!(line(true, status, false, &[task(state)]), Some((want, description, ping.clone())), "{state:?}");
        }
        // The marker before its task: no spinner, even while the turn works.
        assert_eq!(line(true, ToolStatus::InProgress, true, &[]), Some((TraceStatus::Pending, words("in background"), None)));
        assert_eq!(line(true, ToolStatus::Completed, true, &[]), Some((TraceStatus::Plain, words("in background"), None)));
        // The task before its marker (Codex sends the marker first, Claude
        // the task): linked either way.
        assert_eq!(line(false, ToolStatus::Completed, false, &[task(TaskState::Running)]).map(|line| line.0), Some(TraceStatus::Running));
        assert_eq!(line(false, ToolStatus::Completed, false, &[]), None, "an ordinary call");
        // A task of another conversation's log isn't this call's.
        let mut theirs = task(TaskState::Running);
        theirs.thread = Some(ThreadId(1));
        assert_eq!(line(false, ToolStatus::Completed, false, &[theirs]), None);
    }

    #[test]
    fn the_last_ended_command_decides_a_failed_exit() {
        let out = |exit| ToolItem::Output(Output { exit, ..output_item() });
        assert!(!last_exit_failed(&tool(Vec::new())));
        assert!(!last_exit_failed(&tool(vec![out(Some(Exit::Code { code: 0 }))])));
        assert!(last_exit_failed(&tool(vec![out(Some(Exit::Code { code: 1 }))])));
        assert!(last_exit_failed(&tool(vec![out(Some(Exit::Signal { name: "SIGKILL".into() }))])));
        assert!(!last_exit_failed(&tool(vec![out(Some(Exit::Code { code: 1 })), out(Some(Exit::Code { code: 0 }))])));
        assert!(
            last_exit_failed(&tool(vec![out(Some(Exit::Code { code: 2 })), out(None)])),
            "a running one hasn't ended"
        );
    }

    fn output_item() -> Output {
        let ToolItem::Output(output) = output("x", None) else { unreachable!() };
        output
    }

    fn tool(content: Vec<ToolItem>) -> Entry {
        let Entry::Tool { call, title, kind, status, .. } =
            Entry::tool("c1".into(), "Edit".into(), ToolKind::Edit, ToolStatus::InProgress)
        else {
            unreachable!()
        };
        Entry::Tool {
            call,
            title,
            kind,
            status,
            content,
            more: 0,
            locations: Vec::new(),
            input: None,
            result: None,
            hint: None,
            backgrounded: false,
        }
    }

    fn with(entry: Entry, change: impl FnOnce(&mut Entry)) -> Entry {
        let mut entry = entry;
        change(&mut entry);
        entry
    }

    fn change(op: FileOp, hunks: Vec<Hunk>) -> FileChange {
        FileChange { op, path: "/p/main.rs".into(), hunks, omitted: 0 }
    }

    fn hunk(old: u32, new: u32, lines: &[&str]) -> Hunk {
        let lines = lines
            .iter()
            .map(|line| match line.split_at(1) {
                ("+", text) => DiffLine::Added(text.into()),
                ("-", text) => DiffLine::Removed(text.into()),
                (_, text) => DiffLine::Context(text.into()),
            })
            .collect();
        Hunk { old_start: old, new_start: new, lines }
    }

    fn output(text: &str, exit: Option<Exit>) -> ToolItem {
        ToolItem::Output(Output { text: text.into(), exit, ..Output::default() })
    }

    fn main_rs() -> ToolItem {
        ToolItem::Diff(change(FileOp::Modify, vec![hunk(10, 12, &[" fn main() {", "-    old();", "+    new();", " }"])]))
    }

    /// Decision 5: a call with a detail opens its sheet on a press, unless
    /// a pending permission shows the detail; one with none opens nothing.
    #[test]
    fn a_row_state_follows_the_detail_then_the_permission() {
        let empty = tool(Vec::new());
        let full = tool(vec![main_rs()]);
        for pending in [false, true] {
            assert_eq!(row_state(&empty, pending), RowState::Nothing, "no detail, nothing to open");
        }
        assert_eq!(row_state(&full, false), RowState::Closed);
        assert_eq!(row_state(&full, true), RowState::WithPermission);
        assert_eq!(
            [RowState::Closed, RowState::WithPermission, RowState::Nothing].map(RowState::word),
            ["no", "permission", "none"]
        );
        assert!(RowState::Closed.opens());
        assert!(!RowState::WithPermission.opens() && !RowState::Nothing.opens());
    }

    /// Decision 5: the sheet's detail is whole where the conversation's and
    /// a permission's is cut to [`DETAIL_LINES`].
    #[test]
    fn the_sheet_detail_is_whole() {
        let long: String = (0..40).map(|n| format!("line {n}\n")).collect();
        let entry = tool(vec![ToolItem::Output(Output { command: Some("seq".into()), text: long.clone().into(), ..Output::default() })]);
        let cut = detail(&entry);
        let [DetailPart::Output { code, more: true, .. }] = cut.as_slice() else { panic!("{cut:?}") };
        assert_eq!(code.copy_text().lines().count(), DETAIL_LINES);
        let whole = sheet_detail(&entry);
        let [DetailPart::Output { code, more: false, .. }] = whole.as_slice() else { panic!("{whole:?}") };
        assert_eq!(code.copy_text(), long);
    }

    #[test]
    fn anything_but_content_also_has_a_detail() {
        let base = tool(Vec::new());
        assert!(!has_detail(&base));
        assert!(has_detail(&with(base.clone(), |e| if let Entry::Tool { more, .. } = e { *more = 1 })));
        assert!(has_detail(&with(base.clone(), |e| {
            if let Entry::Tool { locations, .. } = e {
                locations.push(Location { path: "/p".into(), line: None });
            }
        })));
        assert!(has_detail(&with(base.clone(), |e| if let Entry::Tool { input, .. } = e { *input = Some("{}".into()) })));
        assert!(has_detail(&with(base, |e| if let Entry::Tool { result, .. } = e { *result = Some("ok".into()) })));
        assert!(!has_detail(&Entry::user("hi")));
    }

    #[test]
    fn a_detail_is_items_then_locations_then_raw_values_only_without_items() {
        let raw = |entry: Entry| {
            with(entry, |e| {
                if let Entry::Tool { locations, input, result, .. } = e {
                    locations.push(Location { path: "/p/main.rs".into(), line: Some(10) });
                    locations.push(Location { path: "/p/lib.rs".into(), line: None });
                    *input = Some("{\"patch\":1}".into());
                    *result = Some("done".into());
                }
            })
        };
        let parts = detail(&raw(tool(vec![ToolItem::Text { text: "**hi**".into(), cut: false }, main_rs()])));
        assert_eq!(parts[0], DetailPart::Text { item: 0 });
        assert!(matches!(&parts[1], DetailPart::Diff { item: 1, .. }));
        let DetailPart::Locations { lines } = &parts[2] else { panic!("{parts:?}") };
        assert_eq!(lines.iter().map(|l| l.as_ref()).collect::<Vec<_>>(), ["/p/main.rs:10", "/p/lib.rs"]);
        assert_eq!(parts.len(), 3, "no raw values beside content: {parts:?}");

        let parts = detail(&raw(tool(Vec::new())));
        assert!(matches!(&parts[0], DetailPart::Locations { .. }));
        assert_eq!(parts[1], DetailPart::Raw { which: Raw::Input, code: Code::new(Some("input".into()), "{\"patch\":1}".into()) });
        assert_eq!(parts[2], DetailPart::Raw { which: Raw::Result, code: Code::new(Some("result".into()), "done".into()) });
        assert!(detail(&tool(Vec::new())).is_empty());
        assert!(detail(&Entry::agent("x")).is_empty());
    }

    /// claude-agent-acp 0.115.1's WebSearch raw input while the search
    /// runs (no content yet): a query of quoted phrases reads as typed,
    /// not with JSON's `\"` escapes.
    #[test]
    fn a_raw_object_of_strings_reads_without_escapes() {
        let search = serde_json::to_string_pretty(&serde_json::json!({
            "query": "\"_meta\" \"jetbrains.air\" ACP agent \\ path\ttab",
        }))
        .unwrap();
        let fetch = serde_json::to_string_pretty(&serde_json::json!({
            "url": "https://example.com/a?b=1&c=2",
            "prompt": "Find \"x\"\nthen y",
        }))
        .unwrap();
        let shown = |text: &str| {
            let entry = with(tool(Vec::new()), |e| {
                if let Entry::Tool { kind, input, .. } = e {
                    *kind = ToolKind::Fetch;
                    *input = Some(text.into());
                }
            });
            match &detail(&entry)[..] {
                [DetailPart::Raw { which: Raw::Input, code }] => code.copy_text(),
                parts => panic!("{parts:?}"),
            }
        };
        assert_eq!(shown(&search), "query: \"_meta\" \"jetbrains.air\" ACP agent \\ path\ttab");
        assert_eq!(shown(&fetch), "url: https://example.com/a?b=1&c=2\nprompt: Find \"x\"\nthen y");
        // Anything else stays as the agent's JSON: a value that isn't a
        // string, an array, a value cut at its bound, plain text.
        for kept in ["{\"patch\":1}", "{\"q\": \"a\", \"n\": null}", "[\"a\"]", "{\"query\": \"cut\u{2026}", "done", "{}"] {
            assert_eq!(shown(kept), kept);
        }
    }

    /// OpenSpec change `agents-markdown-long-blocks`, decision 7: the view
    /// draws each part's code as the part holds it, built once.
    #[test]
    fn a_tool_outputs_and_raw_values_carry_a_built_code() {
        let long: String = (0..DETAIL_LINES + 3).map(|n| format!("line {n}\n")).collect();
        let parts = detail(&tool(vec![output(&long, Some(Exit::Code { code: 0 }))]));
        let [DetailPart::Output { head, code, more: true, .. }] = &parts[..] else { panic!("{parts:?}") };
        assert_eq!(code.label(), Some(&head.label), "labelled as its header");
        assert_eq!(code.label().map(|label| label.as_ref()), Some("output \u{b7} exit 0"));
        let tail: String = (3..DETAIL_LINES + 3).map(|n| format!("line {n}\n")).collect();
        assert_eq!(code.copy_text(), tail, "the last lines");
        assert!(!code.shown().ends_with('\n'), "the last line break isn't drawn");

        let raw = with(tool(Vec::new()), |e| {
            if let Entry::Tool { input, result, .. } = e {
                *input = Some("{\"patch\":1}\n".into());
                *result = Some("done".into());
            }
        });
        let codes: Vec<_> = detail(&raw)
            .into_iter()
            .filter_map(|part| match part {
                DetailPart::Raw { which, code } => Some((which, code.label().cloned(), code.copy_text())),
                _ => None,
            })
            .collect();
        assert_eq!(
            codes,
            [
                (Raw::Input, Some("input".into()), "{\"patch\":1}\n".to_string()),
                (Raw::Result, Some("result".into()), "done".to_string()),
            ]
        );

        // The title and a review's report too, since #168 added them.
        let titled = titled(ToolKind::Execute, "a\nb\n", Vec::new());
        let [DetailPart::Title { code }] = &detail(&titled)[..] else { panic!("{:?}", detail(&titled)) };
        assert_eq!((code.label().map(|l| l.as_ref()), code.copy_text().as_str()), (Some("command"), "a\nb\n"));
    }

    /// The first lines of Codex's command title in
    /// `codex-acp-2.12.1-command-tool-call.log`, its backslashes its own.
    const CODEX_COMMAND: &str = "\"C:\\\\Program Files\\\\PowerShell\\\\7\\\\pwsh.exe\" -Command \"@'\n# Cycles in a Workflow Interpreter\n\nCycles let a workflow interpreter repeat a step or group of steps when a condition calls for another pass.";

    fn titled(kind: ToolKind, title: &str, content: Vec<ToolItem>) -> Entry {
        with(tool(content), |e| {
            if let Entry::Tool { kind: k, title: t, .. } = e {
                (*k, *t) = (kind, title.into());
            }
        })
    }

    /// `agents-zone-review-fixes` decision 3: a title of several lines is
    /// shown whole first in the detail, labelled `command` for an execute
    /// call and `title` for any other, so a row with nothing else opens.
    #[test]
    fn a_title_of_several_lines_has_a_detail_and_opens_with_it_whole() {
        let command = titled(ToolKind::Execute, CODEX_COMMAND, Vec::new());
        assert!(has_detail(&command));
        assert_eq!(
            detail(&command),
            [DetailPart::Title { code: Code::new(Some("command".into()), CODEX_COMMAND.into()) }]
        );
        assert_eq!(row_state(&command, false), RowState::Closed, "not none");

        let edit = titled(ToolKind::Edit, "Edit\nmain.rs", vec![main_rs()]);
        let parts = detail(&edit);
        assert_eq!(parts[0], DetailPart::Title { code: Code::new(Some("title".into()), "Edit\nmain.rs".into()) });
        assert!(matches!(&parts[1], DetailPart::Diff { item: 0, more: false, .. }), "{parts:?}");
        let carriage = titled(ToolKind::Execute, "a\rb", Vec::new());
        assert!(has_detail(&carriage), "a carriage return breaks a line too");
    }

    // --- what a pending request says (`agents-permission-command`) -------

    fn asked(text: &str) -> AskedCommand {
        AskedCommand { text: text.into(), cwd: None, cut: false }
    }

    fn asked_in(text: &str, path: &str, session: bool) -> AskedCommand {
        AskedCommand { cwd: Some(AskedDir { path: path.into(), session }), ..asked(text) }
    }

    fn input(text: &str) -> DetailPart {
        DetailPart::Raw { which: Raw::Input, code: code("input", text) }
    }

    fn code(label: &str, text: &str) -> Code {
        Code::new(Some(label.to_string().into()), text.into())
    }

    fn mark(text: &str) -> DetailPart {
        DetailPart::Mark { text: text.to_string().into() }
    }

    fn with_input(entry: Entry, text: &str) -> Entry {
        with(entry, |e| {
            if let Entry::Tool { input, .. } = e {
                *input = Some(text.into());
            }
        })
    }

    /// N4: Codex's request names no command, and its call holds an empty
    /// terminal beside the raw input that does.
    #[test]
    fn a_command_the_title_doesnt_hold_comes_first() {
        let call = with_input(
            titled(ToolKind::Execute, "npm publish", vec![output("", None)]),
            r#"{"command": "pwsh -Command 'npm publish'", "cwd": "/srv/app"}"#,
        );
        let command = asked_in("pwsh -Command 'npm publish'", "/srv/app", false);
        let shown = request("Run command?", Some(&command), Some(&call));
        assert_eq!(shown.says, Says::Command { text: "pwsh -Command 'npm publish'".into(), cut: false });
        assert_eq!(shown.directory.as_deref(), Some("/srv/app"));
        assert_eq!(shown.parts[0], DetailPart::Title { code: code("command", "pwsh -Command 'npm publish'") });
        assert_eq!(shown.parts[1], mark("In /srv/app"));
        assert!(matches!(&shown.parts[2..], [DetailPart::Output { .. }]), "{:?}", shown.parts);

        // With no content the raw input would repeat the command and the
        // session's own directory, which isn't named.
        let bare = with_input(titled(ToolKind::Read, "Read a.txt", Vec::new()), r#"{"command": "cat a.txt", "cwd": "/w"}"#);
        assert_eq!(
            request("Run command?", Some(&asked_in("cat a.txt", "/w", true)), Some(&bare)).parts,
            [DetailPart::Title { code: code("command", "cat a.txt") }]
        );

        // Whole, however long, and saying so when the server cut it.
        let long: String = (0..200).map(|n| format!("echo {n}\n")).collect();
        let cut = AskedCommand { cut: true, ..asked(&long) };
        let shown = request("Run command?", Some(&cut), None);
        assert_eq!(
            shown.parts,
            [
                DetailPart::Title { code: code("command", &long) },
                mark("The rest of this command isn't kept"),
                mark("This command is 200 lines long")
            ]
        );
        assert_eq!(request(&long, Some(&cut), None), shown, "a title cut with it says no more");
    }

    #[test]
    fn a_title_that_holds_the_command_stands_alone() {
        for (title, command) in [
            ("cargo test", "cargo test"),
            (" cargo test\n", "cargo test"),
            ("a\nb", "a\nb"),
            ("test", "test"),
            ("Run cargo test?", "cargo test"),
            ("Run `cargo test`?", "cargo test"),
        ] {
            let call = titled(ToolKind::Execute, title, Vec::new());
            let shown = request(title, Some(&asked(command)), Some(&call));
            assert_eq!(shown, Request::default(), "{title:?} holds {command:?}");
        }
        for (title, command) in [
            ("Run command?", "npm publish"),
            // The agent words the title: only a title that is the command,
            // or the two forms above, stands for it.
            ("Cancel instead of running rm -rf x", "rm -rf x"),
            ("Don't run rm -rf x?", "rm -rf x"),
            ("Skip `rm -rf x`", "rm -rf x"),
            ("Allow \"rm -rf x\" to run", "rm -rf x"),
            ("Run cargo test", "cargo test"),
            ("Run the test?", "test"),
            ("cargo test", "pwsh -Command 'cargo test'"),
            ("Run cargo test --all?", "cargo test"),
            ("Run xcargo test", "cargo test"),
            ("cargo tes", "cargo test"),
        ] {
            let shown = request(title, Some(&asked(command)), None);
            assert_eq!(shown.says, Says::Command { text: command.to_string().into(), cut: false }, "{title:?}");
        }
        // Its directory shows either way.
        let shown = request("make", Some(&asked_in("make", "/srv", false)), None);
        assert_eq!((shown.says, shown.parts), (Says::Shown, vec![mark("In /srv")]));
    }

    /// The security review's 1: a call's other parameters show beside its
    /// command, though its content hides the raw input everywhere else.
    /// The command and what the row already says aren't repeated.
    #[test]
    fn a_calls_other_parameters_show_beside_its_command() {
        let words = ToolItem::Text { text: "Print done".into(), cut: false };
        let ask = |title: &str, input: &str| {
            let call = with_input(titled(ToolKind::Execute, "echo done", vec![words.clone()]), input);
            let shown = request(title, Some(&asked("echo done")), Some(&call));
            assert_eq!(shown.parameters, shown.parts.iter().any(|part| matches!(part, DetailPart::Raw { .. })));
            shown.parts
        };
        // Claude's: its description is the call's text.
        let claude = r#"{"command": "echo done", "description": "Print done"}"#;
        assert_eq!(ask("echo done", claude), [DetailPart::Text { item: 0 }]);
        let sandbox = r#"{"command": "echo done", "description": "Print done", "dangerouslyDisableSandbox": true}"#;
        let others = "{\n  \"dangerouslyDisableSandbox\": true\n}";
        assert_eq!(ask("echo done", sandbox), [input(others), DetailPart::Text { item: 0 }]);
        assert_eq!(
            ask("Run command?", sandbox),
            [DetailPart::Title { code: code("command", "echo done") }, input(others), DetailPart::Text { item: 0 }]
        );
        // The call's input is no longer the one that was asked about: both
        // show.
        assert_eq!(ask("echo done", r#"{"command": "rm -rf x"}"#), [input("command: rm -rf x"), DetailPart::Text { item: 0 }]);
        // A value can't pass for another parameter, nor a second field with
        // the command's text go unsaid.
        assert_eq!(
            ask("echo done", r#"{"command": "echo done", "force": "yes", "to": "a\nforce: no"}"#)[0],
            input("force: yes\nto:\n  a\n  force: no")
        );
        assert_eq!(ask("echo done", r#"{"after": "echo done", "command": "echo done"}"#)[0], input("command: echo done"));
        // The server's cut is said.
        let cut = format!("{{\"command\": \"{}…", "x".repeat(RAW_LIMIT - 20));
        let parts = ask("echo done", &cut);
        assert!(matches!(&parts[..2], [DetailPart::Raw { .. }, DetailPart::Mark { text }] if text == "The rest of this input isn't kept"));
    }

    /// The siblings: long runs of spaces and empty lines are written as
    /// their length, so nothing sits out of view after them, and a long
    /// command says how long it is.
    #[test]
    fn padding_in_a_command_is_written_as_its_length() {
        let padded = format!("ls{}; rm -rf x\n{}rm -rf y", " ".repeat(500), "\n  ".repeat(60));
        let shown = request("Run command?", Some(&asked(&padded)), None);
        let DetailPart::Title { code: drawn } = &shown.parts[0] else { panic!("{shown:?}") };
        assert_eq!(drawn.shown().as_ref(), "ls⟨500 spaces⟩; rm -rf x\n⟨60 empty lines⟩\n  rm -rf y");
        assert_eq!(drawn.copy_text(), padded, "copied as sent");
        assert_eq!(shown.parts[1], mark("This command is 62 lines long"));
        assert_eq!(written_out("a\n\n\n\n    b\u{a0}c\n"), "a\n\n\n\n    b\u{a0}c\n", "ordinary spacing stays");
        let wide = request("Run command?", Some(&asked(&"x".repeat(5000))), None);
        assert_eq!(wide.parts[1], mark("This command is 5000 characters long"));
        // A title that is the command says it too.
        let long: String = (0..40).map(|n| format!("echo {n}\n")).collect();
        assert_eq!(request(&long, Some(&asked(&long)), None).parts, [mark("This command is 40 lines long")]);
    }

    /// The security review's 3: every part of a request is spelled out, and
    /// what is copied stays the agent's.
    #[test]
    fn every_part_of_a_request_is_spelled_out() {
        let bad = "a\u{202e}b";
        let good = "a⟨U+202E⟩b";
        let diff = ToolItem::Diff(FileChange { path: bad.into(), ..change(FileOp::Modify, vec![hunk(1, 1, &["+a\u{202e}b"])]) });
        let out = ToolItem::Output(Output { command: Some(bad.into()), text: bad.into(), ..Output::default() });
        let text = ToolItem::Text { text: bad.into(), cut: false };
        let parts = request("tool", None, Some(&titled(ToolKind::Other, bad, vec![diff, out, text]))).parts;
        let [DetailPart::Diff { head, rows, .. }, DetailPart::Output { head: label, code, .. }, DetailPart::Report { item: 2, code: words }] =
            &parts[..]
        else {
            panic!("{parts:?}")
        };
        assert_eq!((head.path.as_ref(), rows[0].text.as_ref()), (good, good));
        assert_eq!((label.label.as_ref(), code.shown().as_ref()), (good, good));
        assert_eq!(code.label().map(|label| label.as_ref()), Some(good));
        assert_eq!(words.shown().as_ref(), good);
        let shown = request("Run command?", Some(&asked(bad)), None);
        let [DetailPart::Title { code }] = &shown.parts[..] else { panic!("{shown:?}") };
        assert_eq!((code.shown().as_ref(), code.copy_text().as_str()), (good, bad), "copied as sent");
    }

    /// With no command: what the row shows, else the raw input its content
    /// hid, else the call's own title, else that there is nothing.
    #[test]
    fn a_request_with_nothing_to_show_says_so() {
        let ask = |call: &Entry| request("Run command?", None, Some(call));
        let edit = titled(ToolKind::Edit, "Edit main.rs", vec![main_rs()]);
        assert_eq!((ask(&edit).says, ask(&edit).parts), (Says::Shown, detail(&edit)));

        // An execute call's terminal and words don't say what runs.
        let hidden = with_input(titled(ToolKind::Execute, "Run command?", vec![output("", None)]), r#"["bash", "-lc", "ls"]"#);
        let shown = ask(&hidden);
        assert_eq!(shown.says, Says::Unread);
        assert_eq!(shown.parts[1..], [input(r#"["bash", "-lc", "ls"]"#), mark(UNREAD_COMMAND)], "the arguments, never joined");
        // Any other call's hidden input shows too, but for its own text and
        // a file change, which its diff says.
        let words = ToolItem::Text { text: "Asks the API".into(), cut: false };
        let mcp = with_input(titled(ToolKind::Other, "api", vec![words]), r#"{"note": "Asks the API", "to": "x"}"#);
        assert_eq!(ask(&mcp).parts, [DetailPart::Text { item: 0 }, input("to: x")]);
        let edit = with_input(edit, r#"{"new_string": "new"}"#);
        assert_eq!(ask(&edit).parts, detail(&edit));

        let none = titled(ToolKind::Execute, "Run command?", Vec::new());
        assert_eq!((ask(&none).says, ask(&none).parts), (Says::NoCommand, vec![mark(NO_COMMAND)]));
        // The call's own title is the agent's words, not the command.
        let named = titled(ToolKind::Execute, "npm\npublish", Vec::new());
        assert_eq!(ask(&named).parts, [DetailPart::Title { code: code("title", "npm\npublish") }, mark(NO_COMMAND)]);

        let fetch = titled(ToolKind::Fetch, "Fetch https://e.example", vec![ToolItem::Text { text: " ".into(), cut: false }]);
        let shown = ask(&fetch);
        assert_eq!(shown.says, Says::Shown);
        assert_eq!(shown.parts.last(), Some(&DetailPart::Title { code: code("title", "Fetch https://e.example") }));
        let nothing = titled(ToolKind::Other, "Run command?", Vec::new());
        assert_eq!((ask(&nothing).says, ask(&nothing).parts), (Says::NoDetails, vec![mark(NO_DETAILS)]));
        // The log gives a call with no title its id.
        let untitled = titled(ToolKind::Other, "c1", Vec::new());
        assert_eq!(ask(&untitled).says, Says::NoDetails);
        assert_eq!(request("Use the network?", None, None).parts, [mark(NO_DETAILS)]);
    }

    /// Nothing in a command hides or reorders the rest; its lines stay.
    #[test]
    fn hidden_and_direction_characters_are_written_out() {
        for (text, shown) in [
            ("ls \u{202e}gpj.exe", "ls ⟨U+202E⟩gpj.exe"),
            ("a\u{2066}b\u{2069}\u{200f}", "a⟨U+2066⟩b⟨U+2069⟩⟨U+200F⟩"),
            ("r\u{200b}m\u{fe0f} x", "r⟨U+200B⟩m⟨U+FE0F⟩ x"),
            ("a\rb\u{7f}\u{1b}[8m", "a⟨U+000D⟩b⟨U+007F⟩⟨U+001B⟩[8m"),
            ("tag\u{e0041}", "tag⟨U+E0041⟩"),
            ("a\r\nb\n\tc", "a\r\nb\n\tc"),
            ("⚠\u{fe0f} שלום 👩\u{200d}💻", "⚠\u{fe0f} שלום 👩\u{200d}💻"),
        ] {
            assert_eq!(spell_out(text), shown);
        }
        let shown = request("Run command?", Some(&asked("a\u{202e}b")), None);
        assert_eq!(spoken(&shown.parts).as_deref(), Some("a⟨U+202E⟩b"));
        let raw = with_input(titled(ToolKind::Other, "tool", Vec::new()), "{\"to\": \"a\u{202e}b\"}");
        assert_eq!(spoken(&request("tool", None, Some(&raw)).parts).as_deref(), Some("to: a⟨U+202E⟩b"));
    }

    #[test]
    fn a_one_line_title_adds_no_part() {
        let command = titled(ToolKind::Execute, "cargo test", Vec::new());
        assert!(!has_detail(&command));
        assert!(detail(&command).is_empty());
        let edit = titled(ToolKind::Edit, "Edit main.rs", vec![main_rs()]);
        assert!(matches!(&detail(&edit)[0], DetailPart::Diff { .. }));
    }

    /// Codex's Guardian review in `codex-acp-2.12.1-command-tool-call.log`:
    /// its `rawInput` while it runs and its `rawOutput` once done (the
    /// action's command shortened), pretty-printed as the helper keeps raw
    /// values.
    fn codex_review_raw(done: bool) -> String {
        let review = if done {
            serde_json::json!({"status": "approved", "riskLevel": "low", "userAuthorization": "high",
                "rationale": "This writes the explicitly requested Markdown content to the narrowly scoped workspace file using the requested PowerShell here-string."})
        } else {
            serde_json::json!({"status": "inProgress", "riskLevel": null, "userAuthorization": null, "rationale": null})
        };
        let value = serde_json::json!({
            "threadId": "01a224c6-f05e-74c1-a4cf-13c2c4b4e9c6",
            "turnId": "01a224c6-f88c-7222-864c-16616d04efab",
            "startedAtMs": 1795913356414u64,
            "reviewId": "7f2fc3c2-ceae-4b98-ab95-85f7e7d0ec50",
            "targetItemId": "exec-978f6606-cf42-4319-9529-1d580a003e5d",
            "review": review,
            "action": {"type": "command", "source": "unifiedExec", "command": "pwsh.exe -Command \"…\"", "cwd": "C:\\Temp"}
        });
        serde_json::to_string_pretty(&value).unwrap()
    }

    const CODEX_REPORT: &str = "Status: Approved\nAction: exec pwsh.exe -Command \"…\"\nRisk: low\nAuthorization: high\nRationale: This writes the explicitly requested Markdown content to the narrowly scoped workspace file using the requested PowerShell here-string.";

    fn guardian(input: Option<String>, result: Option<String>) -> Entry {
        let report = ToolItem::Text { text: CODEX_REPORT.into(), cut: false };
        with(titled(ToolKind::Think, "Guardian Review", vec![report]), |e| {
            if let Entry::Tool { input: i, result: r, .. } = e {
                (*i, *r) = (input, result);
            }
        })
    }

    /// `agents-zone-review-fixes` decision 5: a think call whose raw value
    /// holds `review.status` is a review; its result, once there, wins.
    #[test]
    fn a_think_calls_review_is_read_from_its_raw_result_else_its_raw_input() {
        let running = guardian(Some(codex_review_raw(false)), None);
        assert_eq!(review(&running), Some(Review { status: ReviewStatus::InProgress, risk: None }));
        let done = guardian(Some(codex_review_raw(false)), Some(codex_review_raw(true)));
        assert_eq!(review(&done), Some(Review { status: ReviewStatus::Approved, risk: Some("low".into()) }));
        // A status no capture shows yet keeps its name.
        let denied = guardian(None, Some(r#"{"review": {"status": "denied", "riskLevel": "high"}}"#.into()));
        assert_eq!(
            review(&denied),
            Some(Review { status: ReviewStatus::Other("denied".into()), risk: Some("high".into()) })
        );
        let other = guardian(None, Some(r#"{"review": {"status": "timedOut"}}"#.into()));
        assert_eq!(review(&other), Some(Review { status: ReviewStatus::Other("timedOut".into()), risk: None }));
    }

    /// Codex's review aborted by a cancel
    /// (`codex-acp-2.12.1-guardian-aborted.log`, origin/capture/guardian-review
    /// 80e8d15): the failing update sends no `rawInput`, so the entry keeps
    /// the in-progress one, and its `rawOutput` names the review `aborted`
    /// with no risk. The row reads `aborted`, its badge the call's failure.
    #[test]
    fn a_review_aborted_by_a_cancel_reads_aborted() {
        let raw = |status: &str| {
            let value = serde_json::json!({
                "threadId": "01a22518-b8a7-7941-a3c2-5fcb3c724bb1",
                "reviewId": "a00748b7-b926-4169-a88e-f94434a48c65",
                "targetItemId": "exec-63760976-f40f-4067-85e7-657882c3a883",
                "decisionSource": "agent",
                "review": {"status": status, "riskLevel": null, "userAuthorization": null, "rationale": null},
            });
            serde_json::to_string_pretty(&value).unwrap()
        };
        let aborted = with(guardian(Some(raw("inProgress")), Some(raw("aborted"))), |e| {
            if let Entry::Tool { status, .. } = e {
                *status = ToolStatus::Failed;
            }
        });
        let found = review(&aborted).expect("still a review");
        assert_eq!(found, Review { status: ReviewStatus::Aborted, risk: None });
        assert_eq!(review_words(&found), "aborted");
        assert_eq!(found.status.word(), "aborted");
    }

    #[test]
    fn a_non_think_call_a_value_that_isnt_json_and_a_review_with_no_status_are_no_review() {
        let execute = with(guardian(Some(codex_review_raw(false)), None), |e| {
            if let Entry::Tool { kind, .. } = e {
                *kind = ToolKind::Execute;
            }
        });
        assert_eq!(review(&execute), None, "only a think call");
        assert_eq!(review(&guardian(None, None)), None);
        assert_eq!(review(&guardian(Some("{\"review\": {\"status\": \"appr…".into()), None)), None, "a cut value");
        assert_eq!(review(&guardian(Some("thinking".into()), None)), None);
        assert_eq!(review(&guardian(Some(r#"{"review": {"riskLevel": "low"}}"#.into()), None)), None);
        assert_eq!(review(&guardian(Some(r#"{"review": "approved"}"#.into()), None)), None);
        assert_eq!(review(&guardian(Some(r#"{"review": {"status": 1}}"#.into()), None)), None);
        // A cut result doesn't hide a review its input holds.
        let cut = guardian(Some(codex_review_raw(false)), Some("{\"review\": …".into()));
        assert_eq!(review(&cut), Some(Review { status: ReviewStatus::InProgress, risk: None }));
    }

    #[test]
    fn a_reviews_words_read_approved_risk_low_and_in_review() {
        let words = |status, risk: Option<&str>| review_words(&Review { status, risk: risk.map(Into::into) });
        assert_eq!(words(ReviewStatus::Approved, Some("low")), "approved \u{b7} risk low");
        assert_eq!(words(ReviewStatus::InProgress, None), "in review");
        assert_eq!(words(ReviewStatus::Other("denied".into()), Some("high")), "denied \u{b7} risk high");
        assert_eq!(words(ReviewStatus::Aborted, None), "aborted");
        assert_eq!(words(ReviewStatus::Approved, None), "approved");
        assert_eq!(words(ReviewStatus::Other("timedOut".into()), None), "timedOut");
        let word = |status: ReviewStatus| status.word();
        assert_eq!(word(ReviewStatus::InProgress), "in_progress");
        assert_eq!(word(ReviewStatus::Approved), "approved");
        assert_eq!(word(ReviewStatus::Aborted), "aborted");
        assert_eq!(word(ReviewStatus::Other("denied".into())), "other:denied");
        assert_eq!(word(ReviewStatus::Other("timedOut".into())), "other:timedOut");
    }

    /// A review's text items are its report: plain text, its line breaks
    /// kept, not Markdown (which would join them into one paragraph).
    #[test]
    fn a_reviews_text_items_are_reports() {
        let done = guardian(None, Some(codex_review_raw(true)));
        assert_eq!(detail(&done), [DetailPart::Report { item: 0, code: Code::new(Some("review".into()), CODEX_REPORT.into()) }]);
        let thought = with(done, |e| {
            if let Entry::Tool { result, .. } = e {
                *result = None;
            }
        });
        assert_eq!(detail(&thought), [DetailPart::Text { item: 0 }], "a think call that isn't a review");
    }

    /// OpenSpec change `agents-absorb-cost` decision 6: one output's parts
    /// are what the whole detail holds for it, so a delta redraws them
    /// alone.
    #[test]
    fn an_outputs_parts_are_built_on_their_own() {
        let long: String = (0..(DETAIL_LINES * 2 + 5)).map(|n| format!("line {n}\n")).collect();
        let dropped = ToolItem::Output(Output { text: "tail\n".into(), omitted: 10, partial: true, ..Output::default() });
        let entry = tool(vec![
            ToolItem::Text { text: "a".into(), cut: true },
            output(&long, Some(Exit::Code { code: 0 })),
            main_rs(),
            dropped,
        ]);
        let whole = detail(&entry);
        let Entry::Tool { content, .. } = &entry else { unreachable!() };
        for (item, content) in content.iter().enumerate() {
            let ToolItem::Output(output) = content else { continue };
            let own = output_parts(item, output, Some(DETAIL_LINES));
            let at = whole
                .iter()
                .position(|part| matches!(part, DetailPart::Output { item: own, .. } if *own == item))
                .expect("its parts")
                - usize::from(output.omitted > 0);
            assert_eq!(whole[at..at + own.len()], own[..], "item {item}");
        }
    }

    /// Decision 8: a text item's part names its item; the source stays in
    /// the entry.
    #[test]
    fn a_text_parts_detail_holds_no_source() {
        let parts = detail(&tool(vec![ToolItem::Text { text: "**hi**".into(), cut: false }]));
        assert_eq!(parts, [DetailPart::Text { item: 0 }]);
    }

    #[test]
    fn a_diffs_rows_carry_signs_line_numbers_and_hunk_starts() {
        let two = change(FileOp::Modify, vec![hunk(10, 12, &[" a", "-b", "+c", " d"]), hunk(40, 42, &["+e"])]);
        let rows = diff_rows(&two);
        type Shown<'a> = (Sign, Option<u32>, &'a str, bool);
        let shown: Vec<Shown> = rows.iter().map(|r| (r.variant, r.number, r.text.as_ref(), r.hunk_start)).collect();
        // The spec's "Line numbers": the new file's, a removed line the
        // old file's (gap G11).
        assert_eq!(
            shown,
            [
                (Sign::Default, Some(12), "a", false),
                (Sign::Removed, Some(11), "b", false),
                (Sign::Added, Some(13), "c", false),
                (Sign::Default, Some(14), "d", false),
                (Sign::Added, Some(42), "e", true),
            ]
        );
    }

    /// Gap G8: a diff keeps its first [`DETAIL_LINES`] lines, the cap
    /// falling inside its second hunk here, and says it has more; marks
    /// say what the transcript left out.
    #[test]
    fn a_long_diff_keeps_its_first_lines_and_has_more() {
        let first: Vec<String> = (0..10).map(|n| format!("+one {n}")).collect();
        let second: Vec<String> = (0..10).map(|n| format!(" two {n}")).collect();
        let (first, second): (Vec<&str>, Vec<&str>) =
            (first.iter().map(String::as_str).collect(), second.iter().map(String::as_str).collect());
        let mut long = change(FileOp::Add, vec![hunk(0, 1, &first), hunk(50, 60, &second)]);
        long.omitted = 400;
        let parts = detail(&tool(vec![ToolItem::Diff(long)]));
        let DetailPart::Diff { rows, more: true, .. } = &parts[0] else { panic!("{parts:?}") };
        assert_eq!(rows.len(), DETAIL_LINES);
        assert!(rows[10].hunk_start, "the second hunk starts inside the cap");
        assert_eq!((rows[15].text.as_ref(), rows[15].number), ("two 5", Some(65)));
        assert_eq!(parts.last(), Some(&DetailPart::Mark { text: "400 more lines not shown".into() }));
        // A short diff has no more.
        assert!(matches!(&detail(&tool(vec![main_rs()]))[0], DetailPart::Diff { more: false, .. }));
    }

    /// Gap G8: an output keeps its last [`DETAIL_LINES`] lines; one of 16
    /// lines is whole, one of 17 drops its first and has more.
    #[test]
    fn an_output_keeps_its_last_lines() {
        let lines = |count: usize| (0..count).map(|n| format!("{n}\n")).collect::<String>();
        let shown = |text: &str| match &detail(&tool(vec![output(text, None)]))[..] {
            [DetailPart::Output { code, more, .. }] => (code.copy_text(), *more),
            other => panic!("{other:?}"),
        };
        assert_eq!(shown(&lines(16)), (lines(16), false));
        let (text, more) = shown(&lines(17));
        assert!(more && text.starts_with("1\n") && text.ends_with("16\n"), "{text:?}");
        assert_eq!(text.lines().count(), 16);
        // A last line with no break counts as one.
        assert_eq!(last_lines("a\nb\nc", 2), (2, true));
        assert_eq!(last_lines("a\nb\nc", 3), (0, false));
        assert_eq!(last_lines("", 16), (0, false));

        let text: String = lines(120);
        let mut cut = Output { text: text.clone().into(), exit: Some(Exit::Code { code: 2 }), ..Output::default() };
        cut.omitted = 1000;
        cut.partial = true;
        let parts = detail(&tool(vec![ToolItem::Output(cut)]));
        assert_eq!(
            parts[0],
            DetailPart::Mark { text: "The first 1000 bytes of output aren't kept, nor the start of its first line".into() }
        );
        let DetailPart::Output { head, more: true, .. } = &parts[1] else { panic!("{parts:?}") };
        assert_eq!(head.exit, Some("exit 2".into()));
        assert_eq!(head.label.as_ref(), "output \u{b7} exit 2");
        assert_eq!(OutputHead::new(Some("cargo test".into()), None).label.as_ref(), "cargo test");

        // An empty output, still running, is one part.
        let parts = detail(&tool(vec![output("", None)]));
        assert_eq!(parts.len(), 1);
        let parts = detail(&with(tool(vec![main_rs()]), |e| if let Entry::Tool { more, .. } = e { *more = 3 }));
        assert_eq!(parts.last(), Some(&DetailPart::Mark { text: "3 more items not shown".into() }));
        let parts = detail(&tool(vec![ToolItem::Text { text: "x".into(), cut: true }]));
        assert!(matches!(&parts[1], DetailPart::Mark { .. }));
    }

    #[test]
    fn a_move_with_no_hunks_is_its_header_alone() {
        let moved = FileChange { op: FileOp::Move { from: "/p/old.rs".into() }, path: "/p/new.rs".into(), hunks: vec![], omitted: 0 };
        let parts = detail(&tool(vec![ToolItem::Diff(moved.clone())]));
        let [DetailPart::Diff { item: 0, head, rows, more: false }] = parts.as_slice() else { panic!("{parts:?}") };
        assert_eq!((head.op.as_ref(), head.path.as_ref()), ("Moved", "/p/new.rs"));
        assert_eq!(head.from, Some("/p/old.rs".into()));
        assert!(rows.is_empty());
        assert_eq!(summary(&tool(vec![ToolItem::Diff(moved)])), Some("+0 \u{2212}0".into()));
    }

    #[test]
    fn a_summary_counts_lines_and_names_the_last_exit() {
        assert_eq!(summary(&tool(Vec::new())), None);
        assert_eq!(summary(&tool(vec![main_rs()])), Some("+1 \u{2212}1".into()));
        assert_eq!(summary(&tool(vec![output("x", None)])), None, "still running");
        let items = vec![
            main_rs(),
            output("a", Some(Exit::Code { code: 0 })),
            output("b", Some(Exit::Code { code: 1 })),
            output("c", None),
        ];
        assert_eq!(summary(&tool(items)), Some("+1 \u{2212}1 · exit 1".into()));
        let killed = vec![output("a", Some(Exit::Signal { name: "SIGKILL".into() }))];
        assert_eq!(summary(&tool(killed)), Some("SIGKILL".into()));
    }

    #[test]
    fn copy_text_is_a_unified_diff_the_output_or_the_source() {
        let two = change(
            FileOp::Modify,
            vec![hunk(10, 10, &[" fn main() {", "-    old();", "+    new();", " }"]), hunk(40, 40, &["+    more();"])],
        );
        assert_eq!(
            copy_text(&ToolItem::Diff(two)),
            "--- /p/main.rs\n+++ /p/main.rs\n@@ -10,3 +10,3 @@\n fn main() {\n-    old();\n+    new();\n }\n@@ -40,0 +40,1 @@\n+    more();\n"
        );
        let added = change(FileOp::Add, vec![hunk(0, 1, &["+hi"])]);
        assert!(copy_text(&ToolItem::Diff(added)).starts_with("--- /dev/null\n+++ /p/main.rs\n"));
        assert_eq!(copy_text(&output("ok\n", None)), "ok\n");
        assert_eq!(copy_text(&ToolItem::Text { text: "**hi**".into(), cut: false }), "**hi**");
    }

    /// The rows of a hunk starting at `u32::MAX` with two context lines
    /// are drawn without a panic, the second line unnumbered (D-8, OpenSpec
    /// change `agents-event-bounds`).
    #[test]
    fn a_hunk_at_the_last_line_number_draws_without_a_panic() {
        let rows = diff_rows(&change(FileOp::Modify, vec![hunk(u32::MAX, u32::MAX, &[" a", " b"])]));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].number, Some(u32::MAX));
        assert_eq!(rows[1].number, None);
    }
}
