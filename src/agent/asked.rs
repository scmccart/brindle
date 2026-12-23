//! What a pending permission request shows (OpenSpec change
//! `agents-permission-command`), under one rule: **the row shows the
//! command and every field of the request's own raw input. A field is left
//! out only when its key and its value are both already drawn, exactly, in
//! a part Brindle made. If in doubt, it shows**, and twice is fine. Drawn
//! means whole: not cut by a width or for `Show all`, nor written out in
//! other words.
//!
//! The row, its accessible text, the dump and the notification all read
//! [`request`]. Every piece of the agent's text in a pending request goes
//! through the one [`written_out`], so nothing hides, turns or pads away
//! what runs; what a copy button copies stays the agent's.
//!
//! Pure: values in, values out (`fcis R1`).

use brindle_ui::Code;
use gpui::SharedString;

use crate::agent::tool::{self, DETAIL_LINES, DetailPart, DiffHead, DiffRow, OutputHead, Raw};
use crate::agent::transcript::{Asked, AskedCommand, AskedRun, DiffLine, Entry, FileChange, ToolItem, draws_blank};

/// How a pending permission request says what it approves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Says {
    /// It runs nothing, or its title is the command it runs.
    #[default]
    Shown,
    /// The command it asks to run, which isn't its title, written out;
    /// `cut` when the server dropped its end.
    Command { text: SharedString, cut: bool },
    /// Its raw input names a command the server couldn't read.
    Unread,
    /// It runs a command, and the agent didn't say which.
    NoCommand,
    /// Nothing but the title is known.
    NoDetails,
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
}

pub const NO_COMMAND: &str = "The agent didn't give the command";
pub const UNREAD_COMMAND: &str = "Brindle can't tell which command this runs";
pub const NO_DETAILS: &str = "There are no details beyond this title";
pub const CHANGED: &str = "The agent changed this call's input after it asked. It is now:";
const COMMAND_CUT: &str = "The rest of this command isn't kept";
const INPUT_CUT: &str = "The rest of this input isn't kept";

/// The most characters of a command shown with no word of its length:
/// about as many as fill the lines [`DETAIL_LINES`] allows a diff.
const LONG_COMMAND: usize = 1500;

/// What the pending request titled `title`, which asked `asks` of tool call
/// `call`, shows: the command, unless the title is it, its length when it
/// is long, and its directory; the fields of its raw input; those of the
/// call's, when an update changed it since; and the call's detail. With
/// none of it, the call's own title when that is another, else that there
/// is nothing. No command is ever read from a title.
pub fn request(title: &str, asks: Option<&Asked>, call: Option<&Entry>) -> Request {
    let (content, now): (&[ToolItem], Option<&str>) = match call {
        Some(Entry::Tool { content, input, .. }) => (content, input.as_deref()),
        Some(_) | None => (&[], None),
    };
    // An older log says nothing of what was asked: the call's input is what
    // is known of it.
    let (input, changed) = match asks {
        Some(asks) => (asks.input.as_deref(), now.filter(|now| asks.input.as_deref() != Some(now))),
        None => (now, None),
    };
    let run = asks.and_then(|asks| asks.run.as_ref());
    let command = match run {
        Some(AskedRun::Command(command)) => Some(command),
        Some(AskedRun::Unread | AskedRun::Missing) | None => None,
    };

    let mut parts = Vec::new();
    let says = match run {
        Some(AskedRun::Command(command)) => command_parts(title, command, &mut parts),
        Some(AskedRun::Unread) => {
            parts.push(mark(UNREAD_COMMAND));
            Says::Unread
        }
        Some(AskedRun::Missing) => {
            parts.push(mark(NO_COMMAND));
            Says::NoCommand
        }
        None => Says::Shown,
    };
    let mut fields = input.map(|input| input_parts(input, &Drawn { command, content })).unwrap_or_default();
    if let Some(changed) = changed {
        fields.push(mark(CHANGED));
        fields.extend(input_parts(changed, &Drawn::default()));
    }
    let parameters = command.is_some() && !fields.is_empty();

    let mut detail: Vec<DetailPart> = call.map(tool::detail).unwrap_or_default();
    detail.retain(|part| match part {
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
        | DetailPart::Mark { .. } => true,
    });
    for part in &mut detail {
        // It is the agent's words, never the command.
        if let DetailPart::Title { code } = part {
            *code = Code::new(Some("title".into()), code.copy_text());
        }
    }
    // The fields stand beside the command they belong to, else after what
    // they are about.
    if run.is_some() {
        parts.extend(fields);
        parts.extend(detail);
    } else {
        parts.extend(detail);
        parts.extend(fields);
    }

    let says = if run.is_none() && !parts.iter().any(|part| tells(part, content)) {
        no_details(title, call, &mut parts)
    } else {
        says
    };
    let directory = command.and_then(|command| command.cwd.as_ref()).filter(|cwd| !cwd.session);
    Request {
        says,
        directory: directory.map(|cwd| written_out(&cwd.path).into()),
        parameters,
        parts: parts.into_iter().map(|part| spelled_text(part, content)).collect(),
    }
}

fn mark(text: &str) -> DetailPart {
    DetailPart::Mark { text: text.to_string().into() }
}

/// The parts that say what `command` is, for a request titled `title`,
/// which stands for the command only when, trimmed, it is the command: the
/// agent words every other title.
fn command_parts(title: &str, command: &AskedCommand, parts: &mut Vec<DetailPart>) -> Says {
    let trimmed = |text: &str| text.trim_matches([' ', '\t', '\r', '\n']).to_string();
    // A title equal to a cut command was cut with it.
    let says = if !command.cut && trimmed(title) == trimmed(&command.text) {
        Says::Shown
    } else {
        let text = written_out(&command.text);
        parts.push(DetailPart::Title { code: Code::drawn_as(Some("command".into()), command.text.clone(), text.clone()) });
        Says::Command { text: text.into(), cut: command.cut }
    };
    if command.cut {
        parts.push(mark(COMMAND_CUT));
    }
    // Under it, near the buttons, so a start out of view isn't missed.
    let (lines, chars) = (command.text.lines().count(), command.text.chars().count());
    if lines > DETAIL_LINES {
        parts.push(mark(&format!("This command is {lines} lines long")));
    } else if chars > LONG_COMMAND {
        parts.push(mark(&format!("This command is {chars} characters long")));
    }
    if let Some(cwd) = &command.cwd {
        let path = written_out(&cwd.path);
        parts.push(mark(&if cwd.session { format!("In {path}, the session's directory") } else { format!("In {path}") }));
    }
    says
}

/// The call's own title, when it says something the request's doesn't, else
/// that there is nothing more.
fn no_details(title: &str, call: Option<&Entry>, parts: &mut Vec<DetailPart>) -> Says {
    if let Some(Entry::Tool { call: id, title: own, .. }) = call
        // The log gives a call with no title its id.
        && own != title
        && own != id
        && !own.trim().is_empty()
    {
        parts.push(DetailPart::Title { code: Code::new(Some("title".into()), own.clone()) });
        return Says::Shown;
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
        | DetailPart::Raw { .. } => true,
        DetailPart::Mark { .. } => false,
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
            "cwd" => self.command.and_then(|command| command.cwd.as_ref()).is_some_and(|cwd| cwd.path == value),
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

/// Raw input `input` in a request that draws `drawn`: its fields but those
/// drawn, as `key: value` lines when every value is a string, each of
/// several lines indented under its key so none can pass for another field,
/// else as JSON; anything but an object whole; then a mark when the server
/// dropped its end. Nothing when every field is drawn.
fn input_parts(input: &str, drawn: &Drawn) -> Vec<DetailPart> {
    let whole = serde_json::from_str::<serde_json::Value>(input);
    let text = match &whole {
        Ok(serde_json::Value::Object(fields)) => {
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
    let mut parts = vec![DetailPart::Raw { which: Raw::Input, code: Code::drawn_as(Some(Raw::Input.word().into()), text, shown) }];
    // As the server keeps one past `RAW_LIMIT` (`agents-event-bounds`), and
    // a subagent's shorter log an earlier one.
    if whole.is_err() && input.ends_with('…') {
        parts.push(mark(INPUT_CUT));
    }
    parts
}

fn fields_text(fields: &serde_json::Map<String, serde_json::Value>) -> String {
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
            DetailPart::Mark { text } => vec![text.to_string()],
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
        Asked { run: Some(AskedRun::Command(command)), input: Some(input.into()) }
    }

    fn shown(parts: &[DetailPart]) -> Vec<String> {
        parts
            .iter()
            .map(|part| match part {
                DetailPart::Title { code } | DetailPart::Raw { code, .. } => {
                    format!("{}: {}", code.label().map(|label| label.as_ref()).unwrap_or_default(), code.shown())
                }
                DetailPart::Text { .. } => "text".into(),
                DetailPart::Report { code, .. } => format!("report {}", code.shown()),
                DetailPart::Diff { .. } => "diff".into(),
                DetailPart::Output { .. } => "output".into(),
                DetailPart::Locations { lines } => format!("locations {}", lines.len()),
                DetailPart::Mark { text } => format!("({text})"),
            })
            .collect()
    }

    /// N4: Codex's request names no command, and its call holds an empty
    /// terminal beside the raw input that does.
    #[test]
    fn a_command_that_isnt_the_title_comes_first() {
        let input = r#"{"command": "pwsh -Command 'npm publish'", "cwd": "/srv/app"}"#;
        let cwd = AskedDir { path: "/srv/app".into(), session: false };
        let asks = runs(AskedCommand { cwd: Some(cwd), ..command("pwsh -Command 'npm publish'") }, input);
        let codex = call(ToolKind::Execute, "npm publish", vec![ToolItem::Output(Output::default())], Some(input));
        let row = request("Run command?", Some(&asks), Some(&codex));
        assert_eq!(row.says, Says::Command { text: "pwsh -Command 'npm publish'".into(), cut: false });
        assert_eq!((row.directory.as_deref(), row.parameters), (Some("/srv/app"), false));
        assert_eq!(shown(&row.parts), ["command: pwsh -Command 'npm publish'", "(In /srv/app)", "output"]);
        // The session's own directory is said to be that.
        let Asked { run: Some(AskedRun::Command(mut own)), input } = asks else { unreachable!() };
        own.cwd = own.cwd.map(|cwd| AskedDir { session: true, ..cwd });
        let row = request("Run command?", Some(&Asked { run: Some(AskedRun::Command(own)), input }), Some(&codex));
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
        let row = request(&long, Some(&Asked { run: Some(AskedRun::Command(cut)), input: None }), None);
        assert_eq!(shown(&row.parts), [format!("command: {long}"), format!("({COMMAND_CUT})")]);
    }

    /// The reviews' findings: a field goes only by its key and its value,
    /// so a repeated value under another key shows, and so does every field
    /// beside a diff but those the diff draws.
    #[test]
    fn a_field_is_left_out_only_by_its_key_and_value() {
        let claude = call(ToolKind::Execute, "echo done", vec![text("Print done")], None);
        let row = |input: &str| shown(&request("echo done", Some(&runs(command("echo done"), input)), Some(&claude)).parts);
        assert_eq!(row(r#"{"command": "echo done", "description": "Print done"}"#), ["text"]);
        assert_eq!(row(r#"{"command": "echo done", "note": "Print done"}"#), ["input: note: Print done", "text"]);
        assert_eq!(row(r#"{"command": "echo done", "then": "echo done"}"#), ["input: then: echo done", "text"]);
        assert_eq!(
            row(r#"{"command": "echo done", "dangerouslyDisableSandbox": true}"#),
            ["input: {\n  \"dangerouslyDisableSandbox\": true\n}", "text"]
        );
        // Markdown would draw these otherwise.
        let marked = call(ToolKind::Execute, "ls", vec![text("Print *done*")], None);
        let asks = runs(command("ls"), r#"{"command": "ls", "description": "Print *done*"}"#);
        assert_eq!(shown(&request("ls", Some(&asks), Some(&marked)).parts), ["input: description: Print *done*", "text"]);

        let edit = |input: &str, items: Vec<ToolItem>| {
            let edit = call(ToolKind::Edit, "Edit a", items, Some(input));
            shown(&request("Edit a", Some(&Asked { run: None, input: Some(input.into()) }), Some(&edit)).parts)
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
            let asks = Asked { run: Some(AskedRun::Unread), input: Some(list.into()) };
            let row = request("Run command?", Some(&asks), Some(&call(kind, "t", vec![text("words")], Some(list))));
            assert_eq!(row.says, Says::Unread);
            let input = "input: {\n  \"command\": [\n    \"rm\",\n    \"-rf\",\n    \"x\"\n  ]\n}";
            assert_eq!(shown(&row.parts), [&format!("({UNREAD_COMMAND})"), input, "text"]);
        }
        let missing = Asked { run: Some(AskedRun::Missing), input: None };
        let none = call(ToolKind::Execute, "npm\npublish", Vec::new(), None);
        let row = request("Run command?", Some(&missing), Some(&none));
        assert_eq!((row.says, shown(&row.parts)), (Says::NoCommand, vec![format!("({NO_COMMAND})"), "title: npm\npublish".into()]));

        let asks = runs(command("npm test"), r#"{"command": "npm test", "force": "yes"}"#);
        let updated = call(ToolKind::Execute, "t", Vec::new(), Some(r#"{"command": "npm test"}"#));
        let row = request("Run command?", Some(&asks), Some(&updated));
        assert_eq!(shown(&row.parts), ["command: npm test", "input: force: yes", &format!("({CHANGED})"), "input: command: npm test"]);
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

    /// A value can't pass for another field, and a raw input the server cut
    /// says so.
    #[test]
    fn a_raw_input_reads_field_by_field() {
        let input = |raw: &str| shown(&input_parts(raw, &Drawn::default()));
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
        assert_eq!(shown(&row.parts), [format!("command: {out}"), "(This command is 62 lines long)".into()]);
        let DetailPart::Title { code } = &row.parts[0] else { panic!() };
        assert_eq!(code.copy_text(), padded, "copied as sent");
        let wide = request("Run command?", Some(&runs(command(&"x".repeat(5000)), "{}")), None);
        assert_eq!(shown(&wide.parts)[1], "(This command is 5000 characters long)");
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

    fn random_item(rng: &mut Rng) -> ToolItem {
        let line = |rng: &mut Rng, sign: &str| format!("{sign}{}", rng.pick(&["ls", "rm -rf x", "/w", "a\u{202e}b", VALUES[15]]));
        match rng.below(4) {
            0 => {
                // Now and then longer than the row draws.
                let more = if rng.below(4) == 0 { DETAIL_LINES } else { 0 };
                let mut lines = vec![line(rng, "-"), line(rng, "+")];
                lines.extend((0..more).map(|_| line(rng, "+")));
                diff(rng.pick(&["/w/a", "/w"]), &lines.iter().map(String::as_str).collect::<Vec<_>>())
            }
            1 => ToolItem::Output(Output { text: rng.pick(&VALUES).into(), ..Output::default() }),
            _ => text(rng.pick(&VALUES)),
        }
    }

    /// Whether `field: value` can be found in what the row titled `title`
    /// draws: in a raw input's part, with its key, written out; or letter
    /// for letter and whole in the part its key names. A diff's header and a
    /// code block's label are cut to their width, and a diff with more
    /// behind `Show all` isn't whole, so none of them counts. Its own
    /// reading of the row, not the code's.
    fn found(key: &str, value: &serde_json::Value, title: &str, parts: &[DetailPart], call: &Entry) -> bool {
        let raw = parts.iter().any(|part| {
            let DetailPart::Raw { which: Raw::Input, code } = part else { return false };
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
                let Some(ToolItem::Text { text, .. }) = content.get(*item) else { return false };
                let blocks = markdown::render_whole(text);
                matches!(&blocks[..], [only] if matches!(&*only.block, RichBlock::Paragraph(line) if line.text() == value))
            }
            ("old_string" | "Target" | "new_string" | "content" | "Replacement" | "Content", DetailPart::Diff { rows, more: false, .. }) => {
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
            let Entry::Permission { title, asks, .. } = asked else { unreachable!() };
            request(title, asks.as_ref(), Some(call)).parts
        });
    }

    /// Whatever the title, the content, the input, and the updates since,
    /// every field of the request's input is found in the parts `row` draws
    /// of it and its call, with its key, and so is every field of the input
    /// the call has now. The server's reading of the command is any of its
    /// answers, right or wrong. `row` answers for the title being drawn.
    pub(in crate::agent) fn every_field_is_in(cases: usize, mut row: impl FnMut(&Entry, &Entry) -> Vec<DetailPart>) {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for _ in 0..cases {
            let title = rng.pick(&VALUES);
            let input = random_input(&mut rng);
            let kept = |input: &serde_json::Value| match input.as_str() {
                Some(text) => text.to_string(),
                None => serde_json::to_string_pretty(input).unwrap(),
            };
            let named = ["command", "CommandLine"].iter().find_map(|key| input.get(key)?.as_str());
            let run = match rng.below(5) {
                0 => None,
                1 => Some(AskedRun::Unread),
                2 => Some(AskedRun::Missing),
                // Mostly the input's own, now and then one of a fallback.
                n => Some(AskedRun::Command(AskedCommand {
                    text: named.filter(|_| n == 3).unwrap_or(rng.pick(&VALUES)).into(),
                    cwd: (rng.below(2) == 0).then(|| AskedDir { path: rng.pick(&VALUES).into(), session: rng.below(2) == 0 }),
                    cut: rng.below(5) == 0,
                })),
            };
            let asks = Asked { run, input: (rng.below(6) > 0).then(|| kept(&input)) };
            let kinds = [ToolKind::Execute, ToolKind::Edit, ToolKind::Read, ToolKind::Other];
            let kind = kinds[rng.below(kinds.len())];
            let mut now = asks.input.clone();
            let mut items: Vec<ToolItem> = (0..rng.below(3)).map(|_| random_item(&mut rng)).collect();
            // The updates since: each leaves what was asked as it was.
            for _ in 0..rng.below(4) {
                match rng.below(3) {
                    0 => now = Some(kept(&random_input(&mut rng))),
                    1 => items = (0..rng.below(3)).map(|_| random_item(&mut rng)).collect(),
                    _ => items.push(random_item(&mut rng)),
                }
                let held = call(kind, rng.pick(&VALUES), items.clone(), now.as_deref());
                let asked = Entry::Permission {
                    call: Some("c1".into()),
                    title: title.into(),
                    description: None,
                    asks: Some(asks.clone()),
                    options: Vec::new(),
                    outcome: None,
                };
                let parts = row(&asked, &held);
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
                                    found(key, value, title, &parts, &held),
                                    "{key:?}: {value} of {input}\ntitled {title:?}, {asks:?}\nof {held:?}\nis not in {:#?}",
                                    shown(&parts)
                                );
                            }
                        }
                        _ => assert!(
                            parts.iter().any(|part| matches!(part, DetailPart::Raw { code, .. } if code.copy_text() == *input)),
                            "{input:?} is not in {:#?}",
                            shown(&parts)
                        ),
                    }
                }
            }
        }
    }
}
