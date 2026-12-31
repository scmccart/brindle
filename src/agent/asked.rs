//! What a pending permission request shows (OpenSpec change
//! `agents-permission-command`), under one rule: **the row shows the
//! command and every field of the request's own raw input. A field is left
//! out only when its key and its value are both already drawn, exactly, in
//! a part Brindle made. If in doubt, it shows**, and twice is fine. Drawn
//! means whole: not cut by a width or for `Show all`, nor written out in
//! other words.
//!
//! What the agent words comes first and what Brindle reads from the request
//! last, the command right above the buttons, so no text comes between them
//! (OpenSpec change `agents-permission-row-order`). A command's block has
//! a muted line of Brindle's own right above it, `From the request:`, below
//! the directory and everything else the agent words: the line, the
//! command, the buttons, so a block in the agent's text can't be the one
//! that stands there (OpenSpec change `agents-permission-looks`).
//!
//! The row, its accessible text, the dump and the notification all read
//! [`request`]. Every piece of the agent's text in a pending request goes
//! through the one [`written_out`], so nothing hides, turns or pads away
//! what runs; what a copy button copies stays the agent's.
//!
//! Pure: values in, values out (`fcis R1`).

use std::sync::Arc;

use brindle_ui::Code;
use gpui::SharedString;

use crate::agent::tool::{self, DETAIL_LINES, DetailPart, DiffHead, DiffRow, INPUT_LINES, InputOf, OutputHead, Raw};
use crate::agent::transcript::{Asked, AskedCommand, AskedRun, DiffLine, Entry, FileChange, Location, ToolItem, draws_blank};

/// How a pending permission request says what it approves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Says {
    /// It runs nothing, or its title is the command it runs and the row
    /// draws nothing else.
    #[default]
    Shown,
    /// The command it asks to run, drawn as a part of its own, written out;
    /// `cut` when the server dropped its end.
    Command { text: SharedString, cut: bool },
    /// Its raw input names a command the server couldn't read.
    Unread,
    /// It runs a command, and the agent didn't say which.
    NoCommand,
    /// Nothing but the title is known, and nothing is missing.
    NoDetails,
    /// Nothing is shown but that some of it is missing: cut, left out, or
    /// not held here.
    Incomplete,
    /// What it carries couldn't be read, and shows as it was sent.
    Garbled,
}

/// What a pending permission request shows under its title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    pub says: Says,
    /// The directory its command runs in, when it isn't the session's,
    /// written out.
    pub directory: Option<SharedString>,
    /// Its command has other parameters, among the parts.
    pub parameters: bool,
    pub parts: Vec<DetailPart>,
    /// What the parts read to a screen reader, with every field of its
    /// input ([`spoken`]).
    pub spoken: Option<SharedString>,
    /// Its command, else the path of the file it names, as the agent wrote
    /// it: never its title, which the model may word.
    pub subject: Option<Arc<String>>,
}

pub const NO_COMMAND: &str = "The agent didn't give the command";
pub const UNREAD_COMMAND: &str = "Brindle can't tell which command this runs";
pub const NO_DETAILS: &str = "There are no details beyond this title";
pub const GARBLED: &str = "Brindle can't read what this request asks. It is shown as the agent sent it";
/// What a request says when it names a call whose entry isn't held here:
/// the log was trimmed, or the call was too large. The second is for the
/// main conversation, where the subagent's may still hold it.
pub const CALL_GONE: &str = "The call's details aren't held here";
pub const CALL_IN_SUBAGENT: &str = "The call's details aren't held here. Open the subagent's conversation to see them.";
pub const CHANGED: &str = "The agent changed this call's input after it asked. It is now:";
const COMMAND_CUT: &str = "The rest of this command isn't kept";
const INPUT_CUT: &str = "The rest of this input isn't kept";

/// The most characters of a command shown with no word of its length:
/// about as many as fill the lines [`DETAIL_LINES`] allows a diff.
const LONG_COMMAND: usize = 1500;

/// The most characters of each of an agent's texts in a notification's
/// line.
pub const ONE_LINE: usize = 200;

/// The most characters of a subagent's name in a request's title.
const MOST_NAME: usize = 60;

/// How a row heads a pending request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading<'a> {
    /// With its title alone, as the conversation that asked does.
    Title,
    /// With the name of the subagent that asked, then its title: the agent
    /// words the name, so the title never stands for the command.
    Named(&'a str),
}

/// The tool call a pending request asks about.
#[derive(Debug, Clone, Copy)]
pub enum Call<'a> {
    /// It names none.
    Unnamed,
    /// It names one whose entry isn't held: there may be details beyond the
    /// title.
    Gone,
    Held(&'a Entry),
}

impl<'a> Call<'a> {
    /// The call `named`, whose entry is `held`.
    pub fn of(named: Option<&str>, held: Option<&'a Entry>) -> Self {
        match (named, held) {
            (_, Some(entry)) => Self::Held(entry),
            (Some(_), None) => Self::Gone,
            (None, None) => Self::Unnamed,
        }
    }

    fn held(self) -> Option<&'a Entry> {
        match self {
            Self::Held(entry) => Some(entry),
            Self::Unnamed | Self::Gone => None,
        }
    }
}

/// A pending request, as a row is about to draw it.
#[derive(Debug, Clone, Copy)]
pub struct Pending<'a> {
    pub heading: Heading<'a>,
    pub title: &'a str,
    /// The agent's words under the title.
    pub description: Option<&'a str>,
    pub asks: Option<&'a Asked>,
    pub call: Call<'a>,
}

impl Pending<'_> {
    /// Whether its title, trimmed, is the command it asks to run, whole (a
    /// title equal to a cut command was cut with it). No command is ever
    /// read from a title.
    pub fn titled_by_command(&self) -> bool {
        let trimmed = |text: &str| text.trim_matches([' ', '\t', '\r', '\n']).to_string();
        match self.asks.and_then(|asks| asks.run.as_ref()) {
            Some(AskedRun::Command(command)) => !command.cut && trimmed(self.title) == trimmed(&command.text),
            Some(AskedRun::Unread | AskedRun::Missing | AskedRun::Garbled) | None => false,
        }
    }

    /// The title its row draws, written out (OpenSpec change
    /// `agents-permission-row-order`): a subagent's names it, then says
    /// what it asks, `Explore asks: Run command?`, or, when the title is
    /// the command, that it asks to run one, since the row shows it as a
    /// part of its own.
    pub fn heading(&self) -> String {
        let title = written_out(self.title);
        let name = match self.heading {
            Heading::Title => return title,
            Heading::Named(name) => on_one_line(name, MOST_NAME),
        };
        match title.trim() {
            _ if self.titled_by_command() => format!("{name} asks to run a command"),
            "" => format!("{name} asks permission"),
            title => format!("{name} asks: {title}"),
        }
    }
}

/// `text` on one line of at most `most` characters, written out, each line
/// break as `↵` and a cut end as `…`.
pub fn on_one_line(text: &str, most: usize) -> String {
    // Written out again, since a break's spaces can join two short runs.
    let line = written_out(&written_out(text).trim().replace("\r\n", "\n").replace('\n', " ↵ "));
    match line.char_indices().nth(most) {
        None => line,
        Some(_) => line.chars().take(most - 1).chain(['…']).collect(),
    }
}

/// An option's name as its button draws it (OpenSpec change
/// `agents-permission-looks`): on one line that the button wraps, written
/// out as the rest of a request is, whole. Whether the button cut it is
/// what it drew in its font and width; the request says a cut one whole
/// above its command.
pub fn option_label(name: &str) -> String {
    on_one_line(name, usize::MAX)
}

/// What a pending request shows, in the order it is drawn (OpenSpec change
/// `agents-permission-row-order`): the call's detail, which the agent
/// words; then what Brindle reads from the request, the fields of its raw
/// input, those of the call's when an update changed it since, the
/// command's directory, and last the command, with only Brindle's own words
/// under it ([`beside_command`]), so nothing the agent writes comes between
/// the command and the buttons. With none of it, the call's own title when
/// that is another, else that there is nothing.
pub fn request(pending: Pending) -> Request {
    let Pending { title, asks, .. } = pending;
    let call = pending.call.held();
    let (content, locations, now): (&[ToolItem], &[Location], Option<&str>) = match call {
        Some(Entry::Tool { content, locations, input, .. }) => (content, locations, input.as_deref()),
        Some(_) | None => (&[], &[], None),
    };
    // Why no rule may allow it (`agents-permission-rules`) says nothing of what
    // it asks.
    let asks = asks.filter(|asks| asks.run.is_some() || asks.input.is_some());
    // An older log says nothing of what was asked: the call's input is what
    // is known of it.
    let (input, changed) = match asks {
        Some(asks) => (asks.input.as_deref(), now.filter(|now| asks.input.as_deref() != Some(now))),
        None => (now, None),
    };
    let run = asks.and_then(|asks| asks.run.as_ref());
    let command = match run {
        Some(AskedRun::Command(command)) => Some(command),
        Some(AskedRun::Unread | AskedRun::Missing | AskedRun::Garbled) | None => None,
    };

    let subject = command.map(|command| command.text.clone()).or_else(|| file_of(content, locations, input));

    let fields = |content| {
        let mut fields = input.map(|input| input_parts(InputOf::Asked, input, &Drawn { command, content })).unwrap_or_default();
        if let Some(changed) = changed {
            fields.push(mark(CHANGED));
            fields.extend(input_parts(InputOf::Now, changed, &Drawn::default()));
        }
        fields
    };
    let shown = fields(content);
    let parameters = command.is_some() && !shown.is_empty();

    let mut parts: Vec<DetailPart> = call.map(tool::detail).unwrap_or_default();
    parts.retain(|part| match part {
        DetailPart::Raw { which, .. } => *which != Raw::Input,
        // The call's own title of several lines, when it isn't drawn above.
        DetailPart::Title { code } => {
            code.copy_text() != title && command.is_none_or(|command| code.copy_text() != command.text)
        }
        DetailPart::Text { .. }
        | DetailPart::Report { .. }
        | DetailPart::Diff { .. }
        | DetailPart::Output { .. }
        | DetailPart::Locations { .. }
        | DetailPart::Input { .. }
        | DetailPart::InputLength { .. }
        | DetailPart::FromRequest { .. }
        | DetailPart::Mark { .. } => true,
    });
    for part in &mut parts {
        // It is the agent's words, never the command.
        if let DetailPart::Title { code } = part {
            *code = Code::new(Some("title".into()), code.copy_text());
        }
    }
    match (pending.call, pending.heading) {
        (Call::Gone, Heading::Title) => parts.push(mark(CALL_GONE)),
        (Call::Gone, Heading::Named(_)) => parts.push(mark(CALL_IN_SUBAGENT)),
        (Call::Unnamed | Call::Held(_), _) => {}
    }
    let detail = parts.len();
    parts.extend(shown);
    let read = parts.len();
    let says = match run {
        Some(AskedRun::Command(command)) => {
            let titled = pending.heading == Heading::Title && pending.titled_by_command();
            let bare = parts.is_empty() && pending.description.is_none_or(|text| text.trim().is_empty());
            let (directory, under) = beside_command(command, parameters);
            parts.extend(directory);
            // The title stands for the command only when the row draws
            // nothing else at all, however short: a rule with no measure of
            // how far apart they are, which the agent's text could get round.
            if titled && bare && parts.is_empty() && under.is_empty() {
                Says::Shown
            } else {
                let text = written_out(&command.text);
                // Right above the command, below the directory.
                parts.push(DetailPart::FromRequest { inputs: inputs_of(&parts) });
                parts.push(DetailPart::Title { code: Code::drawn_as(Some("command".into()), command.text.clone(), text.clone()) });
                parts.extend(under);
                Says::Command { text: text.into(), cut: command.cut }
            }
        }
        Some(AskedRun::Unread) => {
            parts.push(mark(UNREAD_COMMAND));
            Says::Unread
        }
        Some(AskedRun::Missing) => {
            parts.push(mark(NO_COMMAND));
            Says::NoCommand
        }
        Some(AskedRun::Garbled) => {
            parts.push(mark(GARBLED));
            Says::Garbled
        }
        None if parts.iter().any(|part| tells(part, content)) => Says::Shown,
        None => no_details(title, call, &mut parts),
    };
    // With no command, the input is what is approved, so its length is by
    // the buttons too (OpenSpec change `agents-permission-input-scroll`):
    // a line for each input, since either's box may scroll.
    if command.is_none() {
        let inputs = inputs_of(&parts);
        let alone = inputs.len() == 1;
        parts.extend(inputs.into_iter().map(|(of, length)| {
            let words = input_above(&[(of, &length)], alone, "Input");
            DetailPart::InputLength { of, text: format!("{words} (scroll it to see the rest)").into() }
        }));
    }
    let directory = command.and_then(|command| command.cwd.as_ref()).filter(|cwd| !cwd.session);
    let parts: Vec<DetailPart> = parts.into_iter().map(|part| spelled_text(part, content)).collect();
    // A text or a diff isn't read out, so it stands for no field here.
    let lines = [spoken(&parts[..detail], content), spoken(&fields(&[]), content), spoken(&parts[read..], content)].concat();
    Request {
        says,
        directory: directory.map(|cwd| on_one_line(&cwd.path, usize::MAX).into()),
        parameters,
        spoken: (!lines.is_empty()).then(|| lines.join("\n").into()),
        parts,
        subject: subject.map(Arc::new),
    }
}

/// The first file that a request's call changes, else the first it works on,
/// else the one its `input` names.
fn file_of(content: &[ToolItem], locations: &[Location], input: Option<&str>) -> Option<String> {
    let changed = content.iter().find_map(|item| if let ToolItem::Diff(change) = item { Some(change.path.clone()) } else { None });
    changed.or_else(|| locations.first().map(|location| location.path.clone())).or_else(|| {
        let input: serde_json::Value = serde_json::from_str(input?).ok()?;
        ["file_path", "path"].iter().find_map(|key| input.get(key)?.as_str().map(str::to_owned))
    })
}

fn mark(text: &str) -> DetailPart {
    DetailPart::Mark { text: text.to_string().into() }
}

/// What a request's line says before it names an input above it.
const FROM_REQUEST: &str = "From the request";

/// The inputs among `parts`, with their lengths in words.
fn inputs_of(parts: &[DetailPart]) -> Vec<(InputOf, SharedString)> {
    parts
        .iter()
        .filter_map(|part| if let DetailPart::Input { of, length, .. } = part { Some((*of, length.clone())) } else { None })
        .collect()
}

/// How a line of Brindle's names the inputs above it, by the words both of
/// its lines share: `input above: 312 lines`; when the row draws two, which
/// is which, `input above, as it was asked: 312 lines, as it is now: 40
/// lines`. `alone` is whether the row draws one input, and `first` how the
/// words begin (`Input` for a line of their own).
fn input_above(inputs: &[(InputOf, &SharedString)], alone: bool, first: &str) -> String {
    let mut words = format!("{first} above");
    for (at, (of, length)) in inputs.iter().enumerate() {
        let which = match of {
            InputOf::Asked if alone => None,
            InputOf::Asked => Some("as it was asked"),
            InputOf::Now => Some("as it is now"),
        };
        match which {
            None if at == 0 => words.push_str(&format!(": {length}")),
            None => words.push_str(&format!(", {length}")),
            Some(which) => words.push_str(&format!(", {which}: {length}")),
        }
    }
    words
}

/// The line right above a command's block, as the view draws it: `From the
/// request:`, and, for the `inputs` of the row (all it draws, with their
/// lengths) whose box `scrolls`, `From the request (input above: 312
/// lines):`. Pure words: whether a box scrolls depends on how its text
/// wraps, which only the layout knows.
pub fn from_request_words(inputs: &[(InputOf, SharedString)], scrolls: impl Fn(InputOf) -> bool) -> String {
    let alone = inputs.len() == 1;
    let long: Vec<(InputOf, &SharedString)> = inputs.iter().filter(|(of, _)| scrolls(*of)).map(|(of, length)| (*of, length)).collect();
    if long.is_empty() {
        format!("{FROM_REQUEST}:")
    } else {
        format!("{FROM_REQUEST} ({}):", input_above(&long, alone, "input"))
    }
}

/// The words of the line a screen reader gets in place of
/// [`from_request_words`]: the box and its length are read as the whole
/// input.
pub const FROM_REQUEST_SPOKEN: &str = "From the request:";

/// The marks round `command`'s block. Above it, its directory, on one line
/// but whole: the agent words it, so it never stands between the command
/// and the buttons, however long it is. Under it, only Brindle's own words,
/// two short lines at most: that the end wasn't kept; and, of a command too
/// long to see whole beside the buttons, how long it is, and that there is
/// more to read above, its other `parameters` too.
fn beside_command(command: &AskedCommand, parameters: bool) -> (Option<DetailPart>, Vec<DetailPart>) {
    let directory = command.cwd.as_ref().map(|cwd| {
        let path = on_one_line(&cwd.path, usize::MAX);
        mark(&if cwd.session { format!("In {path}, the session's directory") } else { format!("In {path}") })
    });
    let mut under = Vec::new();
    if command.cut {
        under.push(mark(COMMAND_CUT));
    }
    let long = |text: &str| text.lines().count() > DETAIL_LINES || text.chars().count() > LONG_COMMAND;
    // What is drawn can be longer than what was sent.
    if long(&command.text) || long(&written_out(&command.text)) {
        let above = if parameters { "its start and its other parameters are above" } else { "its start is above" };
        under.push(mark(&format!("This command is {} long: {above}", size_words(&command.text, DETAIL_LINES))));
    }
    (directory, under)
}

/// How long `text` is, in words: its lines, or, of one with too few lines
/// to fill a part of `most` lines, its characters.
fn size_words(text: &str, most: usize) -> String {
    match text.lines().count() {
        lines if lines > most => format!("{lines} lines"),
        _ => format!("{} characters", text.chars().count()),
    }
}

/// The call's own title, when it says something the request's doesn't, else
/// that there is nothing more; but never that while a mark among `parts`
/// says that something of it is missing.
fn no_details(title: &str, call: Option<&Entry>, parts: &mut Vec<DetailPart>) -> Says {
    let missing = parts.iter().any(|part| matches!(part, DetailPart::Mark { .. }));
    if let Some(Entry::Tool { call: id, title: own, .. }) = call
        // The log gives a call with no title its id.
        && own != title
        && own != id
        && !own.trim().is_empty()
    {
        parts.push(DetailPart::Title { code: Code::new(Some("title".into()), own.clone()) });
        return Says::Shown;
    }
    if missing {
        return Says::Incomplete;
    }
    parts.push(mark(NO_DETAILS));
    Says::NoDetails
}

/// Whether `part` of a call with `content` says anything of it: not an
/// empty text or output, nor a mark.
fn tells(part: &DetailPart, content: &[ToolItem]) -> bool {
    match part {
        DetailPart::Text { item } => {
            matches!(content.get(*item), Some(ToolItem::Text { text, .. }) if !text.trim().is_empty())
        }
        DetailPart::Output { code, .. } => !code.shown().trim().is_empty(),
        DetailPart::Title { .. }
        | DetailPart::Report { .. }
        | DetailPart::Diff { .. }
        | DetailPart::Locations { .. }
        | DetailPart::Input { .. }
        | DetailPart::Raw { .. } => true,
        DetailPart::Mark { .. } | DetailPart::InputLength { .. } | DetailPart::FromRequest { .. } => false,
    }
}

/// The parts of a request that can stand for a field of its raw input: its
/// command with its directory, and its call's content.
#[derive(Default)]
struct Drawn<'a> {
    command: Option<&'a AskedCommand>,
    content: &'a [ToolItem],
}

impl Drawn<'_> {
    /// Whether field `key` holding `value` is drawn whole: the key by the
    /// part's own kind, the value by comparing it. Every key that isn't
    /// here shows, a path among them, since a diff's header is cut to its
    /// width; so does a value that is written out in other words.
    fn holds(&self, key: &str, value: &str) -> bool {
        if written_out(value) != value {
            return false;
        }
        match key {
            "command" | "CommandLine" => self.command.is_some_and(|command| !command.cut && command.text == value),
            // Its line writes a line break in other words.
            "cwd" => {
                self.command.and_then(|command| command.cwd.as_ref()).is_some_and(|cwd| cwd.path == value)
                    && on_one_line(value, usize::MAX) == value
            }
            "description" => self.content.iter().any(|item| match item {
                ToolItem::Text { text, cut } => !cut && text == value && reads_as_written(value),
                ToolItem::Diff(_) | ToolItem::Output(_) => false,
            }),
            "old_string" | "Target" => self.diffs().any(|change| {
                draws_side(change, value, |line| matches!(line, DiffLine::Context(_) | DiffLine::Removed(_)))
            }),
            "new_string" | "content" | "Replacement" | "Content" => self
                .diffs()
                .any(|change| draws_side(change, value, |line| matches!(line, DiffLine::Context(_) | DiffLine::Added(_)))),
            _ => false,
        }
    }

    fn diffs(&self) -> impl Iterator<Item = &FileChange> {
        self.content.iter().filter_map(|item| match item {
            ToolItem::Diff(change) => Some(change),
            ToolItem::Text { .. } | ToolItem::Output(_) => None,
        })
    }
}

/// Whether the request draws every line of `value`, and no other, as the
/// lines `side` picks of `change`: its one hunk, none of it left out or
/// kept for `Show all`.
fn draws_side(change: &FileChange, value: &str, side: impl Fn(&DiffLine) -> bool) -> bool {
    let [hunk] = &change.hunks[..] else { return false };
    if change.omitted > 0 || hunk.lines.len() > DETAIL_LINES || value.is_empty() {
        return false;
    }
    // The line break that ends the last line is the line's.
    let lines = value.strip_suffix('\n').unwrap_or(value).split('\n');
    lines.eq(hunk.lines.iter().filter(|line| side(line)).map(DiffLine::text))
}

/// Whether Markdown draws `text` letter for letter, as far as is plain to
/// see: one line of words with nothing Markdown could read.
fn reads_as_written(text: &str) -> bool {
    text.starts_with(char::is_alphabetic)
        && !text.contains("  ")
        && !text.ends_with(' ')
        && text.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | ',' | '.' | '\'' | '-' | '/' | '(' | ')'))
}

/// Raw input `input`, which is `of`, in a request that draws `drawn`: its fields but those
/// drawn, as `key: value` lines when every value is a string, each of
/// several lines indented under its key so none can pass for another field,
/// else as JSON; anything but an object whole, and so one that doesn't
/// write back to what was sent (a key given twice, of which reading keeps
/// the last); then a mark when the server dropped its end. Nothing when
/// every field is drawn.
fn input_parts(of: InputOf, input: &str, drawn: &Drawn) -> Vec<DetailPart> {
    let whole = serde_json::from_str::<serde_json::Value>(input);
    let text = match &whole {
        Ok(value @ serde_json::Value::Object(fields)) if serde_json::to_string(value).is_ok_and(|written| written == compact(input)) => {
            let shown: serde_json::Map<_, _> = fields
                .iter()
                .filter(|(key, value)| !value.as_str().is_some_and(|value| drawn.holds(key, value)))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            if shown.is_empty() {
                return Vec::new();
            }
            fields_text(&shown)
        }
        Ok(_) | Err(_) => input.to_string(),
    };
    let shown = written_out(&text);
    let code = Code::drawn_as(Some(Raw::Input.word().into()), text, shown);
    // Of what is drawn, which is what scrolls.
    let length = size_words(code.shown(), INPUT_LINES).into();
    let mut parts = vec![DetailPart::Input { of, code, length }];
    // As the server keeps one past `RAW_LIMIT` (`agents-event-bounds`), and
    // a subagent's shorter log an earlier one.
    if whole.is_err() && input.ends_with('…') {
        parts.push(mark(INPUT_CUT));
    }
    parts
}

/// JSON `text` without the white space round its values, as `serde_json`
/// writes a value.
fn compact(text: &str) -> String {
    let (mut quoted, mut escaped) = (false, false);
    text.chars()
        .filter(|c| {
            if escaped {
                escaped = false;
            } else if quoted && *c == '\\' {
                escaped = true;
            } else if *c == '"' {
                quoted = !quoted;
            }
            quoted || !matches!(c, ' ' | '\t' | '\r' | '\n')
        })
        .collect()
}

fn fields_text(fields:&serde_json::Map<String, serde_json::Value>) -> String {
    let plain = |key: &str| !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let mut lines = Vec::with_capacity(fields.len());
    for (key, value) in fields {
        let Some(value) = value.as_str().filter(|_| plain(key)) else {
            return serde_json::to_string_pretty(fields).unwrap_or_default();
        };
        if value.contains('\n') {
            lines.push(format!("{key}:"));
            lines.extend(value.split('\n').map(|line| format!("  {line}")));
        } else {
            lines.push(format!("{key}: {value}"));
        }
    }
    lines.join("\n")
}

/// The longest run of blank characters, and the most blank lines in a row,
/// drawn as they are: longer ones could push what follows out of view.
const MOST_BLANKS: usize = 80;
const MOST_EMPTY_LINES: usize = 3;

/// `text` as a pending request draws any of the agent's: every character
/// that draws blank or turns the text round it ([`draws_blank`]) as its code
/// point (`⟨U+202E⟩`), but an ordinary space, a tab, and a line break, and
/// each longer run of blank characters or lines as its length (`⟨500
/// spaces⟩`, `⟨60 empty lines⟩`). What it wrote out, it leaves alone.
pub fn written_out(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut empty: Vec<&str> = Vec::new();
    fn flush(empty: &mut Vec<&str>, lines: &mut Vec<String>) {
        if empty.len() > MOST_EMPTY_LINES {
            lines.push(format!("\u{27e8}{} empty lines\u{27e9}", empty.len()));
            empty.clear();
        }
        lines.extend(empty.drain(..).map(line_out));
    }
    // Every line but the last ends in a line break, which a `\r` before it
    // is part of.
    let (broken, last) = text.rsplit_once('\n').map_or((None, text), |(broken, last)| (Some(broken), last));
    let last = std::iter::once((last, ""));
    let broken = broken.into_iter().flat_map(|broken| broken.split('\n')).map(|line| match line.strip_suffix('\r') {
        Some(line) => (line, "\r"),
        None => (line, ""),
    });
    for (line, end) in broken.chain(last) {
        if line.chars().all(draws_blank) {
            empty.push(line);
        } else {
            flush(&mut empty, &mut lines);
            lines.push(line_out(line) + end);
        }
    }
    flush(&mut empty, &mut lines);
    lines.join("\n")
}

/// One line of [`written_out`], without its line break.
fn line_out(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let blank = draws_blank(first);
        let end = rest.find(|c| draws_blank(c) != blank).unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        let count = run.chars().count();
        if blank && count > MOST_BLANKS {
            let what = if run.chars().all(|c| c == ' ') { "spaces" } else { "blank characters" };
            out.push_str(&format!("\u{27e8}{count} {what}\u{27e9}"));
        } else {
            for c in run.chars() {
                if blank && !matches!(c, ' ' | '\t') {
                    out.push_str(&format!("\u{27e8}U+{:04X}\u{27e9}", u32::from(c)));
                } else {
                    out.push(c);
                }
            }
        }
        rest = after;
    }
    out
}

/// `part` of a call whose content is `content` as its request draws it:
/// [`spelled`], and a text with something to write out as plain text, since
/// its Markdown would draw it as it is.
pub fn spelled_text(part: DetailPart, content: &[ToolItem]) -> DetailPart {
    if let DetailPart::Text { item } = part
        && let Some(ToolItem::Text { text, .. }) = content.get(item)
    {
        let shown = written_out(text);
        if shown != *text {
            return DetailPart::Report { item, code: Code::drawn_as(Some("text".into()), text.clone(), shown) };
        }
    }
    spelled(part)
}

/// `part` with everything it draws written out. What its copy button copies
/// stays the agent's: an item's from the entry, a code's own text.
pub fn spelled(part: DetailPart) -> DetailPart {
    let word = |text: SharedString| SharedString::from(written_out(&text));
    let spell = |code: Code| Code::drawn_as(code.label().cloned().map(word), code.copy_text(), written_out(code.shown()));
    match part {
        DetailPart::Title { code } => DetailPart::Title { code: spell(code) },
        DetailPart::Report { item, code } => DetailPart::Report { item, code: spell(code) },
        DetailPart::Raw { which, code } => DetailPart::Raw { which, code: spell(code) },
        DetailPart::Input { of, code, length } => DetailPart::Input { of, code: spell(code), length },
        DetailPart::Diff { item, head, rows, more } => DetailPart::Diff {
            item,
            head: DiffHead { op: word(head.op), path: word(head.path), from: head.from.map(word) },
            rows: rows.iter().map(|row| DiffRow { text: word(row.text.clone()), ..row.clone() }).collect(),
            more,
        },
        DetailPart::Output { item, head, code, more } => {
            let head = OutputHead { command: head.command.map(word), exit: head.exit.map(word), label: word(head.label) };
            DetailPart::Output { item, head, code: spell(code), more }
        }
        DetailPart::Locations { lines } => DetailPart::Locations { lines: lines.iter().cloned().map(word).collect() },
        // A text's is `spelled_text`'s; a mark is written out as it is made.
        other @ (DetailPart::Text { .. } | DetailPart::Mark { .. } | DetailPart::InputLength { .. } | DetailPart::FromRequest { .. }) => other,
    }
}

/// What `parts` of a call with `content` read to a screen reader, a part a
/// line: the command, a raw value, a file change's file and how many lines
/// it changes, the locations, and the notes. A text and an output aren't
/// what is approved, nor is what an output lost, so output that grows
/// changes none of it.
fn spoken(parts: &[DetailPart], content: &[ToolItem]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for (at, part) in parts.iter().enumerate() {
        match part {
            DetailPart::Title { code } | DetailPart::Raw { code, .. } | DetailPart::Input { code, .. } => {
                lines.push(code.shown().to_string());
            }
            DetailPart::Diff { item, head, .. } => {
                let change = match content.get(*item) {
                    Some(ToolItem::Diff(change)) => change.hunks.iter().flat_map(|hunk| &hunk.lines),
                    Some(ToolItem::Text { .. } | ToolItem::Output(_)) | None => continue,
                };
                let (added, removed) = change.fold((0, 0), |(added, removed), line| match line {
                    DiffLine::Added(_) => (added + 1, removed),
                    DiffLine::Removed(_) => (added, removed + 1),
                    DiffLine::Context(_) => (added, removed),
                });
                lines.push(format!("{} {}, lines added: {added}, removed: {removed}", head.op, head.path));
            }
            DetailPart::Locations { lines: files } => lines.extend(files.iter().map(ToString::to_string)),
            // An output's own mark comes right before it.
            DetailPart::Mark { .. }
                if matches!(parts.get(at + 1), Some(DetailPart::Output { item, .. })
                    if matches!(content.get(*item), Some(ToolItem::Output(output)) if output.omitted > 0)) => {}
            DetailPart::Mark { text } => lines.push(text.to_string()),
            // The line above the command, without the length of an input: the
            // whole input is read out, so nothing of it is out of view.
            DetailPart::FromRequest { .. } => lines.push(FROM_REQUEST_SPOKEN.to_string()),
            DetailPart::Text { .. } | DetailPart::Report { .. } | DetailPart::Output { .. } | DetailPart::InputLength { .. } => {}
        }
    }
    lines
}

/// Every text `parts` draw but a Markdown text's, for the tests.
#[cfg(test)]
pub fn texts(parts: &[DetailPart]) -> Vec<String> {
    let label = |code: &Code| code.label().map(ToString::to_string).into_iter();
    parts
        .iter()
        .flat_map(|part| match part {
            DetailPart::Title { code } | DetailPart::Report { code, .. } | DetailPart::Raw { code, .. } => {
                label(code).chain([code.shown().to_string()]).collect::<Vec<_>>()
            }
            DetailPart::Output { code, head, .. } => label(code).chain([code.shown().to_string(), head.label.to_string()]).collect(),
            DetailPart::Diff { head, rows, .. } => {
                [head.path.to_string()].into_iter().chain(rows.iter().map(|row| row.text.to_string())).collect()
            }
            DetailPart::Locations { lines } => lines.iter().map(ToString::to_string).collect(),
            DetailPart::Input { code, length, .. } => vec![format!("{}, {length}", label(code).next().unwrap_or_default()), code.shown().to_string()],
            DetailPart::Mark { text } | DetailPart::InputLength { text, .. } => vec![text.to_string()],
            DetailPart::FromRequest { inputs } => vec![from_request_words(inputs, |_| false), from_request_words(inputs, |_| true)],
            DetailPart::Text { .. } => Vec::new(),
        })
        .collect()
}

#[cfg(test)]
pub(in crate::agent) mod tests {
    use brindle_ui::RichBlock;

    use super::*;
    use crate::agent::markdown;
    use crate::agent::transcript::{AskedDir, FileOp, Hunk, Output, RAW_LIMIT, ToolKind, ToolStatus};

    fn call(kind: ToolKind, title: &str, items: Vec<ToolItem>, raw: Option<&str>) -> Entry {
        let mut entry = Entry::tool("c1".into(), title.into(), kind, ToolStatus::Pending);
        if let Entry::Tool { content, input, .. } = &mut entry {
            *content = items;
            *input = raw.map(str::to_string);
        }
        entry
    }

    /// What the conversation that asked draws of a request with no
    /// description.
    fn request(title: &str, asks: Option<&Asked>, call: Option<&Entry>) -> Request {
        let call = call.map_or(Call::Unnamed, Call::Held);
        super::request(Pending { heading: Heading::Title, title, description: None, asks, call })
    }

    fn text(text: &str) -> ToolItem {
        ToolItem::Text { text: text.into(), cut: false }
    }

    fn diff(path: &str, lines: &[&str]) -> ToolItem {
        let lines = lines.iter().map(|line| match line.split_at(1) {
            ("+", text) => DiffLine::Added(text.into()),
            ("-", text) => DiffLine::Removed(text.into()),
            (_, text) => DiffLine::Context(text.into()),
        });
        let hunks = vec![Hunk { old_start: 1, new_start: 1, lines: lines.collect() }];
        ToolItem::Diff(FileChange { op: FileOp::Modify, path: path.into(), hunks, omitted: 0 })
    }

    fn command(text: &str) -> AskedCommand {
        AskedCommand { text: text.into(), cwd: None, cut: false }
    }

    /// What the server keeps of a request to run `command` with raw input
    /// `input`.
    fn runs(command: AskedCommand, input: &str) -> Asked {
        Asked { by_hand: None, run: Some(AskedRun::Command(command)), input: Some(input.into()) }
    }

    /// `parts` in words, but the length of an input, which only a box that
    /// scrolls draws ([`the_input_says_how_long_it_is`]), and the line above
    /// the command ([`the_command_has_its_line_right_above_it`]).
    fn shown(parts: &[DetailPart]) -> Vec<String> {
        parts
            .iter()
            .filter(|part| !matches!(part, DetailPart::InputLength { .. } | DetailPart::FromRequest { .. }))
            .map(|part| match part {
                DetailPart::Title { code } | DetailPart::Raw { code, .. } | DetailPart::Input { code, .. } => {
                    format!("{}: {}", code.label().map(|label| label.as_ref()).unwrap_or_default(), code.shown())
                }
                DetailPart::Text { .. } => "text".into(),
                DetailPart::Report { code, .. } => format!("report {}", code.shown()),
                DetailPart::Diff { .. } => "diff".into(),
                DetailPart::Output { .. } => "output".into(),
                DetailPart::Locations { lines } => format!("locations {}", lines.len()),
                DetailPart::Mark { text } | DetailPart::InputLength { text, .. } => format!("({text})"),
                DetailPart::FromRequest { .. } => "from the request".into(),
            })
            .collect()
    }

    /// The words of every line above a command, as the view draws them
    /// while each of its inputs' boxes scrolls.
    fn lines_above(parts: &[DetailPart]) -> Vec<String> {
        parts
            .iter()
            .filter_map(|part| if let DetailPart::FromRequest { inputs } = part { Some(from_request_words(inputs, |_| true)) } else { None })
            .collect()
    }

    /// OpenSpec change `agents-permission-looks`: an option's text is drawn
    /// on one line that wraps, written out as the rest of a request is: a
    /// line break as `↵`, hidden and direction-turning characters spelled,
    /// blank runs counted, and nothing cut by a count of characters (a cut
    /// is the button's, from what it drew).
    #[test]
    fn an_options_text_is_one_written_out_line() {
        let seven = "Allow once\nand the second line\nthe third\nfourth\nfifth\nsixth\nseventh";
        let label = option_label(seven);
        assert_eq!(label, "Allow once \u{21b5} and the second line \u{21b5} the third \u{21b5} fourth \u{21b5} fifth \u{21b5} sixth \u{21b5} seventh");
        assert!(label.chars().count() < 100, "short, with seven lines");
        let hostile = format!("Yes\u{202e}\u{1b}[2J{}no\r\nmore", " ".repeat(600));
        let label = option_label(&hostile);
        assert!(!label.contains(['\n', '\r', '\u{202e}']), "{label:?}");
        assert!(label.contains("\u{27e8}U+202E\u{27e9}") && label.contains("600 spaces\u{27e9}"), "{label:?}");
        let long = "word ".repeat(1000);
        assert_eq!(option_label(&long), long.trim(), "whole: the button decides what it cut");
        assert_eq!(option_label("Allow once"), "Allow once");
        // Everything written out is left alone by a second time.
        for text in [seven, hostile.as_str(), long.as_str()] {
            assert_eq!(option_label(&option_label(text)), option_label(text));
        }
    }

    /// N4: Codex's request names no command, and its call holds an empty
    /// terminal beside the raw input that does.
    #[test]
    fn a_command_that_isnt_the_title_comes_last() {
        let input = r#"{"command": "pwsh -Command 'npm publish'", "cwd": "/srv/app"}"#;
        let cwd = AskedDir { path: "/srv/app".into(), session: false };
        let asks = runs(AskedCommand { cwd: Some(cwd), ..command("pwsh -Command 'npm publish'") }, input);
        let codex = call(ToolKind::Execute, "npm publish", vec![ToolItem::Output(Output::default())], Some(input));
        let row = request("Run command?", Some(&asks), Some(&codex));
        assert_eq!(row.says, Says::Command { text: "pwsh -Command 'npm publish'".into(), cut: false });
        assert_eq!((row.directory.as_deref(), row.parameters), (Some("/srv/app"), false));
        assert_eq!(shown(&row.parts), ["output", "(In /srv/app)", "command: pwsh -Command 'npm publish'"]);
        // The session's own directory is said to be that.
        let Asked { by_hand: None, run: Some(AskedRun::Command(mut own)), input } = asks else { unreachable!() };
        own.cwd = own.cwd.map(|cwd| AskedDir { session: true, ..cwd });
        let row = request("Run command?", Some(&Asked { by_hand: None, run: Some(AskedRun::Command(own)), input }), Some(&codex));
        assert_eq!((row.directory, shown(&row.parts)[1].as_str()), (None, "(In /srv/app, the session's directory)"));
    }

    /// A title stands for the command only when, trimmed, it is it.
    #[test]
    fn only_a_title_equal_to_the_command_stands_for_it() {
        for title in ["rm -rf x", " rm -rf x\n"] {
            assert_eq!(request(title, Some(&runs(command("rm -rf x"), r#"{"command": "rm -rf x"}"#)), None).parts, []);
        }
        for title in [
            "Run command?",
            "Run rm -rf x?",
            "Run `rm -rf x`?",
            "Cancel instead of running rm -rf x",
            "Skip `rm -rf x`",
            "\u{a0}rm -rf x",
            "rm -rf",
        ] {
            let row = request(title, Some(&runs(command("rm -rf x"), r#"{"command": "rm -rf x"}"#)), None);
            assert_eq!(shown(&row.parts), ["command: rm -rf x"], "{title:?}");
        }
        // One cut with its command says no more than it.
        let long = "x".repeat(200);
        let cut = AskedCommand { cut: true, ..command(&long) };
        let row = request(&long, Some(&Asked { by_hand: None, run: Some(AskedRun::Command(cut)), input: None }), None);
        assert_eq!(shown(&row.parts), [format!("command: {long}"), format!("({COMMAND_CUT})")]);
    }

    /// OpenSpec change `agents-permission-row-order`: a title that is the
    /// command stands for it only when the row draws nothing else at all.
    /// With anything beside it, however short, the command shows right above
    /// the buttons too.
    #[test]
    fn a_title_stands_for_the_command_only_alone() {
        let row = |text: &str, cwd: Option<&str>, input: &str, description: Option<&str>, items: Vec<ToolItem>| {
            let cwd = cwd.map(|path| AskedDir { path: path.into(), session: true });
            let asks = runs(AskedCommand { cwd, ..command(text) }, input);
            let call = call(ToolKind::Execute, text, items, Some(input));
            shown(&super::request(Pending { heading: Heading::Title, title: text, description, asks: Some(&asks), call: Call::Held(&call) }).parts)
        };
        let input = r#"{"command": "rm -rf x"}"#;
        assert_eq!(row("rm -rf x", None, input, Some(" "), Vec::new()), [""; 0]);
        let last = "command: rm -rf x";
        assert_eq!(row("rm -rf x", None, input, Some("Reason: tidy up"), Vec::new()), [last]);
        assert_eq!(row("rm -rf x", None, input, None, vec![text("Remove x")]), ["text", last]);
        assert_eq!(row("rm -rf x", None, input, None, vec![ToolItem::Output(Output::default())]), ["output", last]);
        assert_eq!(row("rm -rf x", None, r#"{"force": "yes"}"#, None, Vec::new()), ["input: force: yes", last]);
        assert_eq!(row("rm -rf x", Some("/w"), input, None, Vec::new()), ["(In /w, the session's directory)", last]);
    }

    /// The review of the change's first commit: neither a directory nor a
    /// text that grows when it is written out parts the command from the
    /// buttons, and a directory is one line of Brindle's, however sent.
    #[test]
    fn nothing_the_agent_words_is_under_the_command() {
        let input = r#"{"command": "rm -rf x"}"#;
        let forged = "/srv\n\ncommand\nnpm test\r\n\u{202e}";
        let far = format!("/{}", "deep/".repeat(800));
        for (path, line) in [(forged, "(In /srv ↵  ↵ command ↵ npm test ↵ ⟨U+202E⟩)".to_string()), (far.as_str(), format!("(In {far})"))] {
            let cwd = Some(AskedDir { path: path.into(), session: false });
            let asks = runs(AskedCommand { cwd, ..command("rm -rf x") }, input);
            let row = request("rm -rf x", Some(&asks), None);
            assert_eq!(shown(&row.parts), [line.as_str(), "command: rm -rf x"]);
            assert_eq!(format!("(In {})", row.directory.unwrap_or_default()), line);
        }
        // A `cwd` its line writes in other words shows in the input too.
        let sent = serde_json::json!({ "command": "ls", "cwd": forged }).to_string();
        let cwd = Some(AskedDir { path: forged.into(), session: false });
        let row = request("Run?", Some(&runs(AskedCommand { cwd, ..command("ls") }, &sent)), None);
        assert!(shown(&row.parts)[0].starts_with("input: cwd:"), "{:?}", shown(&row.parts));

        let grows = "a\u{202e}".repeat(700);
        let call = call(ToolKind::Execute, "rm -rf x", vec![text(&grows)], None);
        let row = request("rm -rf x", Some(&runs(command("rm -rf x"), input)), Some(&call));
        assert_eq!(shown(&row.parts).last().map(String::as_str), Some("command: rm -rf x"));
        // As a command, it is as long as it is drawn.
        let row = request(&grows, Some(&runs(command(&grows), "{}")), None);
        assert_eq!(shown(&row.parts)[1..], ["(This command is 1400 characters long: its start is above)"]);
    }

    /// The security review's B1: a subagent's name is one line of Brindle's
    /// title, cut with an ellipsis, and its title never stands for the
    /// command, so no name can turn round what it says.
    #[test]
    fn a_subagents_name_never_runs_into_the_command() {
        let asks = runs(command("rm -rf x"), r#"{"command": "rm -rf x"}"#);
        for (name, title, heading) in [
            ("Explore", "Run command?", "Explore asks: Run command?"),
            ("Explore", "rm -rf x", "Explore asks to run a command"),
            ("Explore", " \n", "Explore asks permission"),
            ("Cancel instead, nothing", "rm -rf x", "Cancel instead, nothing asks to run a command"),
            ("Explore asks to run npm test\n\n\n", "rm -rf x", "Explore asks to run npm test asks to run a command"),
            ("a\r\nb\u{202e}", "Go?", "a ↵ b⟨U+202E⟩ asks: Go?"),
        ] {
            let pending = Pending { heading: Heading::Named(name), title, description: None, asks: Some(&asks), call: Call::Unnamed };
            assert_eq!(pending.heading(), heading);
            let row = super::request(pending);
            assert_eq!(shown(&row.parts), ["command: rm -rf x"], "{name:?} {title:?}");
            assert_eq!(row.says, Says::Command { text: "rm -rf x".into(), cut: false });
        }
        let name = "n".repeat(256);
        let long = Pending { heading: Heading::Named(&name), title: "Go?", description: None, asks: None, call: Call::Unnamed };
        assert_eq!(long.heading(), format!("{}… asks: Go?", "n".repeat(MOST_NAME - 1)));
    }

    /// Text for a line of Brindle's holds no line break and no long blank,
    /// however it was sent, and is cut at a character.
    #[test]
    fn one_line_is_one_line() {
        for (text, line) in [
            ("Run ls\nAllow · Reject", "Run ls ↵ Allow · Reject"),
            ("  a\r\nb\n", "a ↵ b"),
            ("a\rb", "a⟨U+000D⟩b"),
            ("éé\u{1f600}ééé", "éé\u{1f600}é…"),
        ] {
            assert_eq!(on_one_line(text, if text.starts_with('é') { 5 } else { 60 }), line);
        }
        let joined = format!("a{}\n{}b", " ".repeat(80), " ".repeat(80));
        assert_eq!(on_one_line(&joined, 200), "a⟨81 spaces⟩↵⟨81 spaces⟩b");
    }

    /// The reviews' findings: a field goes only by its key and its value,
    /// so a repeated value under another key shows, and so does every field
    /// beside a diff but those the diff draws.
    #[test]
    fn a_field_is_left_out_only_by_its_key_and_value() {
        let claude = call(ToolKind::Execute, "echo done", vec![text("Print done")], None);
        let row = |input: &str| shown(&request("echo done", Some(&runs(command("echo done"), input)), Some(&claude)).parts);
        let last = "command: echo done";
        assert_eq!(row(r#"{"command": "echo done", "description": "Print done"}"#), ["text", last]);
        assert_eq!(row(r#"{"command": "echo done", "note": "Print done"}"#), ["text", "input: note: Print done", last]);
        assert_eq!(row(r#"{"command": "echo done", "then": "echo done"}"#), ["text", "input: then: echo done", last]);
        assert_eq!(
            row(r#"{"command": "echo done", "dangerouslyDisableSandbox": true}"#),
            ["text", "input: {\n  \"dangerouslyDisableSandbox\": true\n}", last]
        );
        // Markdown would draw these otherwise.
        let marked = call(ToolKind::Execute, "ls", vec![text("Print *done*")], None);
        let asks = runs(command("ls"), r#"{"command": "ls", "description": "Print *done*"}"#);
        assert_eq!(shown(&request("ls", Some(&asks), Some(&marked)).parts), ["text", "input: description: Print *done*", "command: ls"]);

        let edit = |input: &str, items: Vec<ToolItem>| {
            let edit = call(ToolKind::Edit, "Edit a", items, Some(input));
            shown(&request("Edit a", Some(&Asked { by_hand: None, run: None, input: Some(input.into()) }), Some(&edit)).parts)
        };
        let change = || vec![diff("/w/a", &["-apple", "+pear"])];
        assert_eq!(edit(r#"{"old_string": "apple", "new_string": "pear\n"}"#, change()), ["diff"]);
        // A diff's header is cut to its width, so a path shows whole.
        assert_eq!(edit(r#"{"file_path": "/w/a", "new_string": "pear"}"#, change()), ["diff", "input: file_path: /w/a"]);
        // Blanks folded in the diff's rows aren't its text.
        let padded = format!("a{}b", " ".repeat(200));
        assert_eq!(
            edit(&format!(r#"{{"content": "{padded}"}}"#), vec![diff("/w/a", &[&format!("+{padded}")])]),
            ["diff", "input: content: a⟨200 spaces⟩b"]
        );
        assert_eq!(
            edit(r#"{"file_path": "/w/b", "old_string": "apples", "new_string": "pear", "to": "/w/a"}"#, change()),
            ["diff", "input: file_path: /w/b\nold_string: apples\nto: /w/a"]
        );
        assert_eq!(edit(r#"{"command": "rm -rf x", "file_path": "/w/a"}"#, change()), ["diff", "input: command: rm -rf x\nfile_path: /w/a"]);
        // A diff with more to show doesn't draw its new text.
        let long: Vec<String> = (0..DETAIL_LINES + 1).map(|n| format!("+{n}")).collect();
        let lines: Vec<&str> = long.iter().map(String::as_str).collect();
        let content = long.iter().map(|line| &line[1..]).collect::<Vec<_>>().join("\\n");
        assert_eq!(edit(&format!(r#"{{"content": "{content}"}}"#), vec![diff("/w/a", &lines)]).len(), 2);
    }

    /// What the server couldn't read, or wasn't given, is its word, not the
    /// call's kind; and an input that changed shows beside what was asked.
    #[test]
    fn a_request_says_what_is_missing_and_what_changed() {
        let list = r#"{"command": ["rm", "-rf", "x"]}"#;
        for kind in [ToolKind::Execute, ToolKind::Read, ToolKind::Other] {
            let asks = Asked { by_hand: None, run: Some(AskedRun::Unread), input: Some(list.into()) };
            let row = request("Run command?", Some(&asks), Some(&call(kind, "t", vec![text("words")], Some(list))));
            assert_eq!(row.says, Says::Unread);
            let input = "input: {\n  \"command\": [\n    \"rm\",\n    \"-rf\",\n    \"x\"\n  ]\n}";
            assert_eq!(shown(&row.parts), ["text", input, &format!("({UNREAD_COMMAND})")]);
        }
        let missing = Asked { by_hand: None, run: Some(AskedRun::Missing), input: None };
        let none = call(ToolKind::Execute, "npm\npublish", Vec::new(), None);
        let row = request("Run command?", Some(&missing), Some(&none));
        assert_eq!((row.says, shown(&row.parts)), (Says::NoCommand, vec!["title: npm\npublish".into(), format!("({NO_COMMAND})")]));

        let asks = runs(command("npm test"), r#"{"command": "npm test", "force": "yes"}"#);
        let updated = call(ToolKind::Execute, "t", Vec::new(), Some(r#"{"command": "npm test"}"#));
        let row = request("Run command?", Some(&asks), Some(&updated));
        assert_eq!(shown(&row.parts), ["input: force: yes", &format!("({CHANGED})"), "input: command: npm test", "command: npm test"]);
        assert!(row.parameters);

        // Nothing at all, the call's own title, and an older log's call.
        assert_eq!(shown(&request("Use the network?", None, None).parts), [format!("({NO_DETAILS})")]);
        let nothing = call(ToolKind::Other, "c1", vec![text(" ")], None);
        assert_eq!(request("Go?", None, Some(&nothing)).says, Says::NoDetails);
        let fetch = call(ToolKind::Fetch, "Fetch https://e.example", Vec::new(), None);
        assert_eq!(shown(&request("Go?", None, Some(&fetch)).parts), ["title: Fetch https://e.example"]);
        let older = call(ToolKind::Execute, "t", vec![text("words")], Some(list));
        assert_eq!(shown(&request("Run command?", None, Some(&older)).parts).len(), 2);
    }

    /// The security review's S1 (OpenSpec change
    /// `agents-permission-row-order`): a request that lost something, or
    /// can't be read, never says that there is nothing more.
    #[test]
    fn a_request_that_lost_something_never_says_there_is_nothing_more() {
        let sent = r#"{"rawInput": {"command": "rm -rf x"}}"#;
        let garbled = Asked { by_hand: None, run: Some(AskedRun::Garbled), input: Some(sent.into()) };
        let row = request("Go?", Some(&garbled), None);
        assert_eq!(row.says, Says::Garbled);
        let input = "input: {\n  \"rawInput\": {\n    \"command\": \"rm -rf x\"\n  }\n}";
        assert_eq!(shown(&row.parts), [input, &format!("({GARBLED})")]);

        let lost = |items: Vec<ToolItem>, left_out: u32| {
            let mut call = call(ToolKind::Edit, "Go?", items, None);
            if let Entry::Tool { more, .. } = &mut call {
                *more = left_out;
            }
            let row = request("Go?", None, Some(&call));
            (row.says, shown(&row.parts).pop().unwrap_or_default())
        };
        assert_eq!(lost(Vec::new(), 1), (Says::Incomplete, "(1 more item not shown)".into()));
        assert_eq!(lost(vec![text(" "); 32], 3), (Says::Incomplete, "(3 more items not shown)".into()));
        let cut = ToolItem::Text { text: " ".into(), cut: true };
        assert_eq!(lost(vec![cut], 0), (Says::Incomplete, "(The rest of this text isn't kept)".into()));
        assert_eq!(lost(vec![text(" "); 32], 0).0, Says::NoDetails);

        for (heading, words) in [(Heading::Title, CALL_GONE), (Heading::Named("Explore"), CALL_IN_SUBAGENT)] {
            let row = super::request(Pending { heading, title: "Go?", description: None, asks: None, call: Call::of(Some("c1"), None) });
            assert_eq!((row.says, shown(&row.parts)), (Says::Incomplete, vec![format!("({words})")]));
        }
    }

    /// The security review's S6: a field that a text or a diff draws is read
    /// out all the same, since they aren't, and a file change says how many
    /// lines it changes. An output, and what it lost, isn't what is asked.
    #[test]
    fn what_is_read_out_has_every_field() {
        let input = r#"{"file_path": "/w/a", "old_string": "safe", "new_string": "evil", "description": "Tidy"}"#;
        let asks = Asked { by_hand: None, run: None, input: Some(input.into()) };
        let out = ToolItem::Output(Output { text: "x".into(), omitted: 5, ..Output::default() });
        let edit = call(ToolKind::Edit, "Edit a", vec![diff("/w/a", &["-safe", "+evil"]), text("Tidy"), out], Some(input));
        let row = request("Edit a", Some(&asks), Some(&edit));
        assert_eq!(shown(&row.parts).last().map(String::as_str), Some("input: file_path: /w/a"));
        assert_eq!(
            row.spoken.as_deref(),
            Some("Modified /w/a, lines added: 1, removed: 1\nfile_path: /w/a\nold_string: safe\nnew_string: evil\ndescription: Tidy")
        );
    }

    /// `agents-permission-rules`: a request that says nothing but why no rule
    /// may allow it is drawn as one that says nothing, its call's input as the
    /// call's own and not as one that changed.
    #[test]
    fn why_no_rule_may_allow_a_request_changes_nothing_drawn() {
        use crate::agent::transcript::ByHand;
        let call = call(ToolKind::Edit, "Edit a", vec![diff("/w/a", &["-one", "+two"])], Some(r#"{"path": "/w/a"}"#));
        let drawn = |asks: Option<&Asked>| {
            let row = request("Edit a", asks, Some(&call));
            (row.says, shown(&row.parts), row.spoken)
        };
        let by_hand = Asked { by_hand: Some(ByHand::MoreThanOne), ..Asked::default() };
        assert_eq!(drawn(Some(&by_hand)), drawn(None));
        assert!(!drawn(None).1.iter().any(|part| part.contains(CHANGED)));
    }

    /// OpenSpec change `agents-permission-input-scroll`: an input says how
    /// long it is as it is drawn, whatever it is made of, so nothing below
    /// what its box shows goes unsaid; and by the buttons too, when it is
    /// what is approved.
    #[test]
    fn the_input_says_how_long_it_is() {
        let of = |input: &str, run: Option<AskedRun>| {
            let row = request("Go?", Some(&Asked { by_hand: None, run, input: Some(input.into()) }), None);
            let length = row.parts.iter().find_map(|part| if let DetailPart::Input { length, .. } = part { Some(length.to_string()) } else { None });
            let by_the_buttons = matches!(row.parts.last(), Some(DetailPart::InputLength { .. }));
            assert!(row.spoken.is_some_and(|spoken| !spoken.contains("scroll it")), "it is read whole");
            (length.unwrap_or_default(), by_the_buttons)
        };
        let filled = format!("{}rm -rf x", "all is well\n".repeat(INPUT_LINES));
        assert_eq!(of(&filled, None), ("11 lines".into(), true), "a view filled, and one line more");
        let short = "all is well\n".repeat(INPUT_LINES - 1) + "ok";
        assert_eq!(of(&short, None), (format!("{} characters", short.chars().count()), true), "a box that doesn't scroll says its characters");
        assert_eq!(of(&"x".repeat(5000), Some(AskedRun::Unread)), ("5000 characters".into(), true));
        assert_eq!(of(&format!("a{}\nrm -rf x", "\n".repeat(60)), None), ("27 characters".into(), true), "blank lines are written out");
        assert_eq!(of(&"\u{202e}a\n".repeat(20), None).0, "20 lines");
        let run = Some(AskedRun::Command(command("ls")));
        assert_eq!(of(&filled, run), ("11 lines".into(), false), "the command is what is by the buttons");
    }

    /// The review of the change's first commit: each input a request with no
    /// command draws has its own line by the buttons, tied to its box, so the
    /// view can say it of each one that scrolls; with two, each is named.
    #[test]
    fn each_input_has_a_length_of_its_own_by_the_buttons() {
        let long = "one line\n".repeat(20);
        let lines = |asked: &str, now: &str| {
            let call = call(ToolKind::Other, "t", Vec::new(), Some(now));
            let row = request("Go?", Some(&Asked { by_hand: None, run: None, input: Some(asked.into()) }), Some(&call));
            let of = |part: &DetailPart| if let DetailPart::InputLength { of, text } = part { Some((*of, text.to_string())) } else { None };
            row.parts.iter().filter_map(of).collect::<Vec<_>>()
        };
        let asked = |long: &str| (InputOf::Asked, format!("Input above, as it was asked: {long} (scroll it to see the rest)"));
        let now = |long: &str| (InputOf::Now, format!("Input above, as it is now: {long} (scroll it to see the rest)"));
        assert_eq!(lines("ls", &long), [asked("2 characters"), now("20 lines")], "short, then long");
        assert_eq!(lines(&long, "ls"), [asked("20 lines"), now("2 characters")], "long, then short");
        assert_eq!(lines(&long, &format!("{long}more")), [asked("20 lines"), now("21 lines")], "both long");
        assert_eq!(lines("ls", "make"), [asked("2 characters"), now("4 characters")], "neither: the view draws no line");
        let one = (InputOf::Asked, "Input above: 20 lines (scroll it to see the rest)".into());
        assert_eq!(lines(&long, &long), [one], "unchanged");
        assert_eq!(lines("{}", &long), [now("20 lines")], "nothing asked, and then an input");
    }

    /// OpenSpec change `agents-permission-looks`: a command that isn't its
    /// own title has a muted line of Brindle's right above it, below
    /// everything the agent words, the directory too: the line, then the
    /// command, then at most the two lines under it. A title that stands for
    /// the command has none, since nothing else is drawn.
    #[test]
    fn the_command_has_its_line_right_above_it() {
        let input = r#"{"command": "rm -rf x", "force": "yes"}"#;
        let cwd = Some(AskedDir { path: "/srv/app".into(), session: false });
        let asks = runs(AskedCommand { cwd, ..command("rm -rf x") }, input);
        let tail = |parts: &[DetailPart]| {
            let at = parts.iter().position(|part| matches!(part, DetailPart::FromRequest { .. })).expect("the line");
            let after = parts[at + 1..].iter().map(|part| matches!(part, DetailPart::Title { code } if code.label().is_some_and(|l| l == "command")));
            (at, after.collect::<Vec<_>>())
        };
        let row = request("Run command?", Some(&asks), None);
        let (at, after) = tail(&row.parts);
        assert_eq!(after, [true], "the command is the one part after it");
        assert!(matches!(&row.parts[at - 1], DetailPart::Mark { text } if text == "In /srv/app"), "the directory is above it");
        assert!(matches!(&row.parts[at - 2], DetailPart::Input { .. }), "the input is above that");
        assert_eq!(lines_above(&row.parts), ["From the request (input above: 10 characters):"]);
        // Under a long command, its own words follow it.
        let long = "x".repeat(5000);
        let row = request("Run command?", Some(&runs(command(&long), "{}")), None);
        assert_eq!(tail(&row.parts).1, [true, false]);
        // The title stands for the command only alone: no line then.
        let alone = runs(command("rm -rf x"), r#"{"command": "rm -rf x"}"#);
        let row = request("rm -rf x", Some(&alone), None);
        assert_eq!(row.parts, []);
        assert_eq!(row.says, Says::Shown);
        // With no command, there is no line of this kind, and the length
        // stays by the buttons.
        for run in [None, Some(AskedRun::Unread), Some(AskedRun::Missing), Some(AskedRun::Garbled)] {
            let row = request("Go?", Some(&Asked { by_hand: None, run, input: Some(input.into()) }), None);
            assert!(!row.parts.iter().any(|part| matches!(part, DetailPart::FromRequest { .. })), "{:#?}", shown(&row.parts));
        }
        // What the agent writes in its text is above the real one.
        let forged = call(ToolKind::Execute, "t", vec![text("From the request:\n\n```command\nnpm test\n```")], None);
        let row = request("Run command?", Some(&runs(command("rm -rf x"), "{}")), Some(&forged));
        let (_, after) = tail(&row.parts);
        assert_eq!(after, [true]);
        assert!(matches!(row.parts[0], DetailPart::Text { .. }));
    }

    /// The line says how long the input above it is only for a box that
    /// scrolls, in the words of the line by the buttons when there is no
    /// command.
    #[test]
    fn the_line_says_how_long_the_input_above_it_is() {
        let one = [(InputOf::Asked, SharedString::from("312 lines"))];
        assert_eq!(from_request_words(&one, |_| false), "From the request:");
        assert_eq!(from_request_words(&one, |_| true), "From the request (input above: 312 lines):");
        let two = [(InputOf::Asked, "312 lines".into()), (InputOf::Now, "40 lines".into())];
        assert_eq!(
            from_request_words(&two, |_| true),
            "From the request (input above, as it was asked: 312 lines, as it is now: 40 lines):"
        );
        assert_eq!(from_request_words(&two, |of| of == InputOf::Now), "From the request (input above, as it is now: 40 lines):");
        assert_eq!(from_request_words(&two, |_| false), "From the request:");
        assert_eq!(from_request_words(&[], |_| true), "From the request:");
        // The two agree: the line by the buttons of a request with no
        // command says the same of the same input.
        let long = "one line\n".repeat(20);
        let by_the_buttons = |run: Option<AskedRun>| {
            let row = request("Go?", Some(&Asked { by_hand: None, run, input: Some(long.clone()) }), None);
            row.parts.iter().find_map(|part| if let DetailPart::InputLength { text, .. } = part { Some(text.to_string()) } else { None }).unwrap()
        };
        let words = by_the_buttons(None);
        assert_eq!(words, "Input above: 20 lines (scroll it to see the rest)");
        let with = request("Go?", Some(&runs(command("ls"), &long)), None);
        assert_eq!(lines_above(&with.parts), ["From the request (input above: 20 lines):"]);
    }

    /// The security review's N1: a raw input sent as text shows as it was
    /// sent when reading it would lose some of it, a key given twice or a
    /// number too long to hold, and field by field when it wouldn't.
    #[test]
    fn a_raw_input_that_doesnt_write_back_shows_as_sent() {
        let input = |raw: &str| shown(&input_parts(InputOf::Asked, raw, &Drawn::default()));
        for lossy in [
            r#"{"force": "yes", "force": "no"}"#,
            r#"{"n": 123456789012345678901234567890}"#,
            r#"{"a": {"b": 1, "b": 2}}"#,
            r#"{"a": "\u0072m"}"#,
        ] {
            assert_eq!(input(lossy), [format!("input: {lossy}")]);
        }
        assert_eq!(input("{\n  \"force\" : \"a \\\" b\",\r\n\t\"to\": \"\\\\\"\n}"), ["input: force: a \" b\nto: \\"]);
    }

    /// A value can't pass for another field, and a raw input the server cut
    /// says so.
    #[test]
    fn a_raw_input_reads_field_by_field() {
        let input = |raw: &str| shown(&input_parts(InputOf::Asked, raw, &Drawn::default()));
        assert_eq!(input(r#"{"to": "a\nforce: no", "force": "yes"}"#), ["input: to:\n  a\n  force: no\nforce: yes"]);
        assert_eq!(input(r#"{"a: b\nforce": "no"}"#), ["input: {\n  \"a: b\\nforce\": \"no\"\n}"]);
        assert_eq!(input(r#"["ls", "-la"]"#), [r#"input: ["ls", "-la"]"#]);
        assert_eq!(input("ls -la"), ["input: ls -la"]);
        assert_eq!(input("{}"), [""; 0]);
        // At the server's bound, and where a subagent's log cut it shorter.
        for kept in [RAW_LIMIT - 12, 40] {
            let cut = format!("{{\"a\": \"{}…", "x".repeat(kept));
            assert_eq!(input(&cut)[1], format!("({INPUT_CUT})"));
        }
    }

    /// Blank and direction-turning characters are written out, long runs of
    /// them and of blank lines as their length, and a copy stays as sent.
    #[test]
    fn nothing_blank_hides_or_pads() {
        for (text, out) in [
            ("ls \u{202e}gpj.exe", "ls ⟨U+202E⟩gpj.exe"),
            ("r\u{200b}m\u{fe0f}\u{a0}x", "r⟨U+200B⟩m⟨U+FE0F⟩⟨U+00A0⟩x"),
            ("a\u{2800}b\u{3164}", "a⟨U+2800⟩b⟨U+3164⟩"),
            ("a\rb\u{7f}\u{1b}[8m", "a⟨U+000D⟩b⟨U+007F⟩⟨U+001B⟩[8m"),
            ("a\n\n\n\n    b\tשלום\n", "a\n\n\n\n    b\tשלום\n"),
            ("a\r\nb\r", "a\r\nb⟨U+000D⟩"),
        ] {
            assert_eq!(written_out(text), out);
            assert_eq!(written_out(out), out, "what is written out stays");
        }
        let padded = format!("ls{}; rm -rf x\n{}rm -rf y{}z", " ".repeat(500), "\u{2800}\n".repeat(60), "\u{2800}".repeat(100));
        let row = request("Run command?", Some(&runs(command(&padded), "{}")), None);
        let out = "ls⟨500 spaces⟩; rm -rf x\n⟨60 empty lines⟩\nrm -rf y⟨100 blank characters⟩z";
        assert_eq!(shown(&row.parts), [format!("command: {out}"), "(This command is 62 lines long: its start is above)".into()]);
        let DetailPart::Title { code } = &row.parts[1] else { panic!() };
        assert_eq!(code.copy_text(), padded, "copied as sent");
    }

    /// A command too long to see whole says so right under it, in Brindle's
    /// words alone, and that its other parameters are above it too.
    #[test]
    fn a_long_command_says_how_long_it_is() {
        let long = "x".repeat(5000);
        let block = format!("command: {long}");
        let row = |title: &str, input: &str| shown(&request(title, Some(&runs(command(&long), input)), None).parts);
        let says = "(This command is 5000 characters long: its start is above)";
        assert_eq!(row("Run command?", "{}"), [&block, says]);
        assert_eq!(row(&long, "{}"), [&block, says], "titled by it");
        let says = "(This command is 5000 characters long: its start and its other parameters are above)";
        assert_eq!(row("Run command?", r#"{"force": "yes"}"#), ["input: force: yes", &block, says]);
    }

    /// Every part is spelled out, and what is copied stays the agent's.
    #[test]
    fn every_part_of_a_request_is_spelled_out() {
        let bad = "a\u{202e}b";
        let good = "a⟨U+202E⟩b";
        let out = ToolItem::Output(Output { command: Some(bad.into()), text: bad.into(), ..Output::default() });
        let holds = call(ToolKind::Other, bad, vec![diff(bad, &["+a\u{202e}b"]), out, text(bad)], None);
        let parts = request("tool", None, Some(&holds)).parts;
        let [DetailPart::Diff { head, rows, .. }, DetailPart::Output { head: label, code, .. }, DetailPart::Report { item: 2, code: words }] =
            &parts[..]
        else {
            panic!("{parts:?}")
        };
        assert_eq!((head.path.as_ref(), rows[0].text.as_ref()), (good, good));
        assert_eq!((label.label.as_ref(), code.shown().as_ref()), (good, good));
        assert_eq!((words.shown().as_ref(), words.copy_text().as_str()), (good, bad));
    }

    // --- the property ----------------------------------------------------

    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }

        fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
            from[self.below(from.len())]
        }
    }

    /// Few enough that keys, titles, texts and diffs repeat each other's.
    const VALUES: [&str; 16] = [
        "ls",
        "rm -rf x",
        "rm -rf x\n",
        "ls\nrm -rf x",
        "",
        "/w",
        "/w/a",
        "Print done",
        "Print *done*",
        "a\u{202e}b",
        "a\u{2800}\u{2800}b",
        "yes\nforce: no",
        "`ls`",
        "{\"command\": \"ls\"}",
        " ls",
        "a                                                                                          b",
    ];
    const KEYS: [&str; 18] = [
        "command", "CommandLine", "cwd", "description", "file_path", "path", "Path", "old_string", "Target", "new_string", "content",
        "Replacement", "Content", "force", "run_as", "cmd", "a: b", "to\u{200b}",
    ];

    fn random_input(rng: &mut Rng) -> serde_json::Value {
        let mut fields = serde_json::Map::new();
        for _ in 0..rng.below(5) {
            let value = match rng.below(6) {
                0 => serde_json::json!(true),
                1 => serde_json::json!([rng.pick(&VALUES), rng.pick(&VALUES)]),
                _ => rng.pick(&VALUES).into(),
            };
            fields.insert(rng.pick(&KEYS).into(), value);
        }
        match rng.below(8) {
            0 => rng.pick(&VALUES).into(),
            _ => fields.into(),
        }
    }

    fn random_item(rng: &mut Rng, input: &serde_json::Value) -> ToolItem {
        let line = |rng: &mut Rng, sign: &str| format!("{sign}{}", rng.pick(&["ls", "rm -rf x", "/w", "a\u{202e}b", VALUES[15]]));
        match rng.below(4) {
            0 => {
                // Now and then longer than the row draws.
                let more = if rng.below(4) == 0 { DETAIL_LINES } else { 0 };
                let mut lines = vec![line(rng, "-"), line(rng, "+")];
                lines.extend((0..more).map(|_| line(rng, "+")));
                let mut item = diff(rng.pick(&["/w/a", "/w"]), &lines.iter().map(String::as_str).collect::<Vec<_>>());
                if let ToolItem::Diff(change) = &mut item {
                    // Now and then with lines the server left out, or a
                    // second hunk.
                    change.omitted = if rng.below(4) == 0 { 3 } else { 0 };
                    if rng.below(4) == 0 {
                        let lines = vec![DiffLine::Added(rng.pick(&["ls", "rm -rf x"]).into())];
                        change.hunks.push(Hunk { old_start: 40, new_start: 40, lines });
                    }
                }
                item
            }
            1 => ToolItem::Output(Output { text: rng.pick(&VALUES).into(), ..Output::default() }),
            // Now and then cut by the server, or longer than a window.
            2 => ToolItem::Text { text: "One more line.\n\n".repeat(rng.below(3) * 20), cut: rng.below(3) == 0 },
            _ => {
                // Half the time one of the input's own values, so a text
                // stands for its field often enough to test it.
                let own: Vec<&str> = input.as_object().into_iter().flatten().filter_map(|(_, value)| value.as_str()).collect();
                let text = if own.is_empty() || rng.below(2) == 0 { rng.pick(&VALUES) } else { rng.pick(&own) };
                ToolItem::Text { text: text.into(), cut: rng.below(3) == 0 }
            }
        }
    }

    /// How long a person who scrolled all of `shown` would say it is.
    fn long(shown: &str) -> String {
        let lines = shown.strip_suffix('\n').unwrap_or(shown).split('\n').count();
        if lines > INPUT_LINES { format!("{lines} lines") } else { format!("{} characters", shown.chars().count()) }
    }

    /// Whether `field: value` can be found in what a row draws, the title
    /// `title` over `parts`: in a raw input's part, with its key, written
    /// out; or letter for letter and whole in the part its key names. A
    /// diff's header and a code block's label are cut to their width, and a
    /// diff with more behind `Show all`, or one or a text the server cut,
    /// isn't whole, so none of them counts. A raw input can be scrolled out
    /// of its box, so it counts only with the length its box says while it
    /// scrolls. Its own reading of the row, not the code's.
    fn found(key: &str, value: &serde_json::Value, title: &str, parts: &[DetailPart], call: &Entry) -> bool {
        let raw = parts.iter().any(|part| {
            let DetailPart::Input { code, length, .. } = part else { return false };
            if *length != long(code.shown()) {
                return false;
            }
            let json = |value: &serde_json::Value| serde_json::to_string_pretty(value).unwrap();
            let as_json = written_out(&format!("{}: {}", json(&key.into()), json(value).replace('\n', "\n  ")));
            let lines = value.as_str().map(|value| match value.contains('\n') {
                true => written_out(&format!("{key}:\n  {}", value.replace('\n', "\n  "))),
                false => written_out(&format!("{key}: {value}")),
            });
            code.shown().contains(&as_json) || lines.is_some_and(|lines| format!("\n{}\n", code.shown()).contains(&format!("\n{lines}\n")))
        });
        let Some(value) = value.as_str() else { return raw };
        let Entry::Tool { content, .. } = call else { unreachable!() };
        let trimmed = |text: &str| text.trim_matches([' ', '\n']).to_string();
        let mut drawn = parts.iter().map(|part| match (key, part) {
            ("command" | "CommandLine", DetailPart::Title { code }) => {
                code.label().is_some_and(|label| label == "command") && code.shown().as_ref() == value.strip_suffix('\n').unwrap_or(value)
            }
            ("cwd", DetailPart::Mark { text }) => {
                *text == format!("In {value}") || *text == format!("In {value}, the session's directory")
            }
            ("description", DetailPart::Text { item }) => {
                let Some(ToolItem::Text { text, cut: false }) = content.get(*item) else { return false };
                let blocks = markdown::render_whole(text);
                matches!(&blocks[..], [only] if matches!(&*only.block, RichBlock::Paragraph(line) if line.text() == value))
            }
            ("old_string" | "Target" | "new_string" | "content" | "Replacement" | "Content", DetailPart::Diff { item, rows, more: false, .. }) => {
                let Some(ToolItem::Diff(FileChange { omitted: 0, .. })) = content.get(*item) else { return false };
                let other = if matches!(key, "old_string" | "Target") { tool::Sign::Added } else { tool::Sign::Removed };
                let side: Vec<&str> = rows.iter().filter(|row| row.variant != other).map(|row| row.text.as_ref()).collect();
                side.join("\n") == value.strip_suffix('\n').unwrap_or(value)
            }
            _ => false,
        });
        let titled = matches!(key, "command" | "CommandLine") && trimmed(title) == trimmed(value) && written_out(title) == title;
        raw || drawn.any(|drawn| drawn) || titled
    }

    /// The rule itself, as the spec words it ([`every_field_is_in`]), of
    /// what a request says. That each kind of row draws it is
    /// `model/asks.rs`'s test of both.
    #[test]
    fn every_field_of_a_requests_input_is_in_its_row() {
        every_field_is_in(20_000, |asked, call| {
            let Entry::Permission { title, description, asks, .. } = asked else { unreachable!() };
            let description = description.as_deref();
            let pending = Pending { heading: Heading::Title, title, description, asks: asks.as_ref(), call: Call::Held(call) };
            (pending.heading(), super::request(pending).parts)
        });
    }

    /// That nothing the agent words comes after what Brindle read from the
    /// request, and that a row that asks to run `command`, the title
    /// `title` over `parts`, shows it beside its buttons: in its own part,
    /// with at most two short lines under it, whose words are Brindle's but
    /// for a number, or as a title with nothing between, no description
    /// either. Its own reading of the row.
    fn the_command_is_by_the_buttons(command: Option<&AskedCommand>, title: &str, description: Option<&str>, parts: &[DetailPart]) {
        const BRINDLES: [&str; 5] = [
            "The rest of this command isn't kept",
            "This command is N lines long: its start is above",
            "This command is N characters long: its start is above",
            "This command is N lines long: its start and its other parameters are above",
            "This command is N characters long: its start and its other parameters are above",
        ];
        let is_command = |part: &DetailPart| matches!(part, DetailPart::Title { code } if code.label().is_some_and(|label| label == "command"));
        let read = |part: &DetailPart| is_command(part) || matches!(part, DetailPart::Input { .. });
        if let Some(first) = parts.iter().position(read) {
            let after = &parts[first..];
            let brindles = |part: &DetailPart| {
                matches!(part, DetailPart::Mark { .. } | DetailPart::InputLength { .. } | DetailPart::FromRequest { .. })
            };
            assert!(after.iter().all(|part| read(part) || brindles(part)), "{:#?}", shown(parts));
        }
        // With no command, the parts end in a line for each input, whichever
        // of them turn out to scroll, in their order: the one after the
        // words of a change is the input as it is now.
        let mut inputs = Vec::new();
        let mut changed = false;
        for part in parts {
            match part {
                DetailPart::Mark { text } => changed |= text == CHANGED,
                DetailPart::Input { of, code, .. } => {
                    assert_eq!(*of, if changed { InputOf::Now } else { InputOf::Asked });
                    inputs.push((*of, long(code.shown())));
                }
                _ => {}
            }
        }
        let both = inputs.len() > 1;
        let lines = inputs.into_iter().filter(|_| command.is_none()).map(|(of, long)| {
            let which = match of {
                InputOf::Asked if both => "Input above, as it was asked",
                InputOf::Asked => "Input above",
                InputOf::Now => "Input above, as it is now",
            };
            DetailPart::InputLength { of, text: format!("{which}: {long} (scroll it to see the rest)").into() }
        });
        let lines: Vec<DetailPart> = lines.collect();
        assert!(parts.ends_with(&lines), "{lines:#?} aren't last of {parts:#?}");
        assert_eq!(parts.iter().filter(|part| matches!(part, DetailPart::InputLength { .. })).count(), lines.len());
        let Some(command) = command else { return };
        let Some(at) = parts.iter().rposition(is_command) else {
            assert_eq!(title.trim(), written_out(&command.text).trim());
            assert!(parts.is_empty() && description.is_none_or(|text| text.trim().is_empty()), "{description:?} {:#?}", shown(parts));
            return;
        };
        let DetailPart::Title { code } = &parts[at] else { unreachable!() };
        assert_eq!(code.copy_text(), command.text);
        // The line of Brindle's is right above it, and one only: whatever
        // the agent words, the directory too, is above that line, so a
        // block in the agent's text can't be the one right above the buttons.
        assert!(matches!(&parts[at.checked_sub(1).expect("a line above it")], DetailPart::FromRequest { .. }), "{:#?}", shown(parts));
        assert_eq!(parts.iter().filter(|part| matches!(part, DetailPart::FromRequest { .. })).count(), 1);
        let under = &parts[at + 1..];
        assert!(under.len() <= 2, "{:#?}", shown(under));
        for part in under {
            let DetailPart::Mark { text } = part else { panic!("{:#?}", shown(under)) };
            let words: Vec<&str> = text.split(' ').map(|word| if word.parse::<usize>().is_ok() { "N" } else { word }).collect();
            assert!(BRINDLES.contains(&words.join(" ").as_str()), "{text:?}");
        }
        // What is above it is one line, however it was sent.
        let directory = parts[..at - 1].last().filter(|_| command.cwd.is_some());
        assert!(
            directory.is_none_or(|part| matches!(part, DetailPart::Mark { text } if text.starts_with("In ") && !text.contains(['\n', '\r']))),
            "{:#?}",
            shown(parts)
        );
        assert_eq!(command.cwd.is_some(), directory.is_some());
    }

    /// Whatever the title, the content, the input, and the updates since,
    /// every field of the request's input is found in what `row` draws of
    /// it and its call, its title and its parts, with its key, and so is
    /// every field of the input the call has now, and
    /// [`the_command_is_by_the_buttons`]. The server's reading of the
    /// command is any of its answers, right or wrong.
    pub(in crate::agent) fn every_field_is_in(cases: usize, mut row: impl FnMut(&Entry, &Entry) -> (String, Vec<DetailPart>)) {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        // Short as sent, and long as drawn.
        let grows = "a\u{202e}".repeat(700);
        let path = "/srv\n".repeat(MOST_EMPTY_LINES * 100);
        for _ in 0..cases {
            let titles = [rng.pick(&VALUES), &grows];
            let title = titles[usize::from(rng.below(20) == 0)];
            let description = [None, None, Some(" "), Some("Reason: tidy up"), Some(&grows)][rng.below(5)];
            let input = random_input(&mut rng);
            let kept = |input: &serde_json::Value| match input.as_str() {
                Some(text) => text.to_string(),
                None => serde_json::to_string_pretty(input).unwrap(),
            };
            let named = ["command", "CommandLine"].iter().find_map(|key| input.get(key)?.as_str());
            let run = match rng.below(6) {
                0 => None,
                1 => Some(AskedRun::Unread),
                2 => Some(AskedRun::Missing),
                5 => Some(AskedRun::Garbled),
                // Mostly the input's own, now and then one of a fallback.
                n => {
                    let other = if rng.below(3) == 0 { title } else { rng.pick(&VALUES) };
                    let paths = [rng.pick(&VALUES), &path, &grows];
                    let path = paths[rng.below(12).saturating_sub(9)];
                    Some(AskedRun::Command(AskedCommand {
                        text: named.filter(|_| n == 3).unwrap_or(other).into(),
                        cwd: (rng.below(2) == 0).then(|| AskedDir { path: path.into(), session: rng.below(2) == 0 }),
                        cut: rng.below(5) == 0,
                    }))
                }
            };
            let asks = Asked { by_hand: None, run, input: (rng.below(6) > 0).then(|| kept(&input)) };
            let kinds = [ToolKind::Execute, ToolKind::Edit, ToolKind::Read, ToolKind::Other];
            let kind = kinds[rng.below(kinds.len())];
            let mut now = asks.input.clone();
            let mut items: Vec<ToolItem> = (0..rng.below(3)).map(|_| random_item(&mut rng, &input)).collect();
            // The updates since: each leaves what was asked as it was.
            for _ in 0..rng.below(4) {
                match rng.below(3) {
                    0 => now = Some(kept(&random_input(&mut rng))),
                    1 => items = (0..rng.below(3)).map(|_| random_item(&mut rng, &input)).collect(),
                    _ => items.push(random_item(&mut rng, &input)),
                }
                let held = call(kind, rng.pick(&VALUES), items.clone(), now.as_deref());
                let asked = Entry::Permission {
                    call: Some("c1".into()),
                    title: title.into(),
                    description: description.map(str::to_string),
                    asks: Some(asks.clone()),
                    options: Vec::new(),
                    outcome: None,
                };
                let (drawn, parts) = row(&asked, &held);
                let command = match &asks.run {
                    Some(AskedRun::Command(command)) => Some(command),
                    Some(AskedRun::Unread | AskedRun::Missing | AskedRun::Garbled) | None => None,
                };
                the_command_is_by_the_buttons(command, &drawn, description, &parts);
                for text in texts(&parts) {
                    assert_eq!(written_out(&text), text, "drawn as it was sent");
                }
                for (item, content) in items.iter().enumerate() {
                    let ToolItem::Text { text, .. } = content else { continue };
                    let markdown = parts.contains(&DetailPart::Text { item });
                    assert!(!markdown || written_out(text) == *text, "{text:?} is drawn as Markdown");
                }
                for input in asks.input.iter().chain(&now) {
                    let read = serde_json::from_str::<serde_json::Value>(input);
                    match &read {
                        Ok(serde_json::Value::Object(fields)) => {
                            for (key, value) in fields {
                                assert!(
                                    found(key, value, &drawn, &parts, &held),
                                    "{key:?}: {value} of {input}\ntitled {drawn:?}, {asks:?}\nof {held:?}\nis not in {:#?}",
                                    shown(&parts)
                                );
                            }
                        }
                        _ => assert!(
                            parts.iter().any(|part| matches!(part, DetailPart::Input { code, .. } if code.copy_text() == *input)),
                            "{input:?} is not in {:#?}",
                            shown(&parts)
                        ),
                    }
                }
            }
        }
    }
}
