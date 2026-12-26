//! A permission request as rules see it (OpenSpec change
//! `agents-permission-rules`, decision 6), and whether it is one plain thing
//! that a rule may allow (decision 5).
//!
//! The caller says what the agent sent ([`Facts`]), before any of it is cut.
//! What that means is worked out here, once, for every agent and for both
//! sides. When in doubt it is [`Unclear`], and a person is asked.

use std::collections::BTreeSet;
use std::fmt;

use serde_json::{Map, Value, json};

use crate::command;
use crate::path::{self, Place};

/// The most text a request has in all, in bytes, for a rule to allow it.
const TEXT: usize = 64 * 1024;

/// The most paths a request names for a rule to allow it: each is looked for
/// in Brindle's own directories.
const PATHS: usize = 1000;

/// Where agents put a command, in a raw input.
const COMMAND: [&str; 2] = ["command", "CommandLine"];

/// Where agents put the directory that a command runs in.
const DIRECTORY: &str = "cwd";

/// The fields that stand beside a command in the captures, and don't change
/// what runs. Any other may, as `dangerouslyDisableSandbox` does.
const BESIDE_A_COMMAND: [&str; 12] = [
    "command", "CommandLine", "commands", "cwd", "description", "toolSummary", "timeout", "mode", "initial_wait",
    "WaitMsBeforeAsync", "NotificationTimeoutSeconds", "run_in_background",
];

/// Where agents put a path, in a raw input.
const PATH: [&str; 4] = ["file_path", "fileName", "path", "Path"];

/// What a permission request and its call say, as the agent sent them.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    /// How much of the request the caller could read.
    pub reading: Reading,
    /// Whether the agent asked about this call before.
    pub asked: Asked,
    pub title: String,
    /// The request's kind, else its call's.
    pub kind: ToolKind,
    /// The request's own raw input.
    pub raw_input: Option<Value>,
    /// What the call said before the request.
    pub earlier_input: Option<Value>,
    pub locations: Vec<Location>,
    /// The paths of the file changes in the request's or its call's content.
    pub changes: Vec<String>,
    /// The MCP tool, when the agent names it in structured fields.
    pub mcp: Option<McpTool>,
    pub options: Vec<Offered>,
    pub profile: String,
    /// The session's directory.
    pub cwd: String,
    /// `local`, or the remote's name.
    pub host: String,
    /// Brindle's own directories on the session's host: its config's, its
    /// state's, and the server's.
    pub own: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Whole,
    /// The call in it doesn't decode.
    NotDecoded,
    /// Content or locations were left out.
    LeftOut,
    /// A key is given twice in one object, and readers differ on which counts.
    KeyTwice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    ForTheFirstTime,
    /// What the call said first is gone by then.
    Again,
}

/// ACP's kinds of a tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    SwitchMode,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: String,
    pub line: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpTool {
    pub server: String,
    pub tool: String,
}

/// One option of the request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub kind: OptionKind,
    /// Its id, or `None` for one that can't be sent back.
    pub id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
    /// One that ACP didn't have when this was written.
    Unknown(String),
}

/// The one plain thing that a request asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Running a command, and nothing beside it.
    Command { text: String, form: CommandForm },
    /// Reading, changing, or deleting the files it names, one at least.
    Files,
    /// Calling a tool of an MCP server.
    Mcp(McpTool),
    /// Something else, with its raw input whole.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandForm {
    /// One simple command.
    Simple,
    /// More than one, or one that may be. Only a rule that names the whole
    /// text allows it.
    Compound,
}

/// Why no rule may allow a request, whatever its filter says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unclear {
    NotReadWhole(Reading),
    AskedAgain,
    TooLarge,
    /// The command isn't one text, or isn't where one is known to be.
    CommandNotRead,
    /// A command with a file change or an MCP tool.
    MoreThanOne,
    /// A field that may change what is done.
    UnknownField(String),
    /// It touches files, and doesn't name them.
    NoPath,
    /// A path that may be somewhere else than it says.
    PathInDoubt,
    /// No capture shows how an agent names both places of a move.
    Move,
    /// Nothing but words that the model chose.
    NothingToGoBy,
    Plan,
    /// It names a file of Brindle's own configuration or state.
    OwnFiles,
    /// Not exactly one option that allows it once.
    NoAllowOnce,
}

impl fmt::Display for Unclear {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unclear::NotReadWhole(_) | Unclear::CommandNotRead | Unclear::NothingToGoBy => {
                write!(f, "Brindle can't read all of this request")
            }
            Unclear::AskedAgain => write!(f, "The agent asked about this call before"),
            Unclear::TooLarge => write!(f, "This request is too large for rules"),
            Unclear::MoreThanOne => write!(f, "This request asks for more than one thing"),
            Unclear::UnknownField(name) => write!(f, "This request has a field that Brindle doesn't know, `{name}`"),
            Unclear::NoPath => write!(f, "This request doesn't name its files"),
            Unclear::PathInDoubt => write!(f, "This request names a path that may be somewhere else"),
            Unclear::Move => write!(f, "Rules can't allow a move"),
            Unclear::Plan => write!(f, "Rules can't approve a plan"),
            Unclear::OwnFiles => write!(f, "This request names Brindle's own files"),
            Unclear::NoAllowOnce => write!(f, "The agent offers no way to allow this once"),
        }
    }
}

/// A request that rules can be matched on.
#[derive(Clone, Debug)]
pub struct Request {
    json: Value,
    act: Result<Act, Unclear>,
    allow_once: Option<String>,
    reject_once: Option<String>,
}

impl Request {
    pub fn new(facts: Facts) -> Request {
        let found = Found::in_inputs(&facts);
        let paths = paths(&facts);
        let act = act(&facts, &found, &paths);
        let once = |kind: &OptionKind| {
            let mut of_kind = facts.options.iter().filter(|option| option.kind == *kind);
            match (of_kind.next(), of_kind.next()) {
                (Some(option), None) => option.id.clone(),
                (Some(_), Some(_)) | (None, _) => None,
            }
        };
        let allow_once = once(&OptionKind::AllowOnce);
        let reject_once = once(&OptionKind::RejectOnce);
        let act = act.and_then(|act| if allow_once.is_some() { Ok(act) } else { Err(Unclear::NoAllowOnce) });
        Request { json: json(facts, found, paths), act, allow_once, reject_once }
    }

    /// The object that a filter sees, format 1.
    pub fn json(&self) -> &Value {
        &self.json
    }

    /// What it asks for, or why no rule may allow it.
    pub fn act(&self) -> Result<&Act, &Unclear> {
        self.act.as_ref()
    }

    /// The id of its one option that allows once.
    pub(crate) fn allow_once(&self) -> Option<&str> {
        self.allow_once.as_deref()
    }

    /// The id of its one option that rejects once.
    pub(crate) fn reject_once(&self) -> Option<&str> {
        self.reject_once.as_deref()
    }
}

/// The request's own raw input, and then what its call said before.
fn inputs(facts: &Facts) -> impl Iterator<Item = &Value> {
    [&facts.raw_input, &facts.earlier_input].into_iter().flatten()
}

fn fields(input: &Value) -> impl Iterator<Item = (&str, &Value)> {
    input.as_object().into_iter().flatten().map(|(name, value)| (name.as_str(), value)).filter(|(_, value)| !value.is_null())
}

/// The command in a request.
struct Found {
    /// Its text, when it is one.
    command: Option<String>,
    /// There is one that isn't a text, or there are two in one input.
    odd: bool,
    directory: Option<String>,
}

impl Found {
    /// The request's own fields go before its call's: an agent that says them
    /// again may have changed them.
    fn in_inputs(facts: &Facts) -> Found {
        let mut found = Found { command: None, odd: false, directory: None };
        let (mut directory, mut odd_directory) = (None, false);
        for input in inputs(facts) {
            if found.command.is_none() && !found.odd {
                let mut commands = fields(input).filter(|(name, _)| COMMAND.contains(name)).map(|(_, value)| value);
                match (commands.next(), commands.next()) {
                    (Some(Value::String(text)), None) => found.command = Some(text.clone()),
                    (Some(_), _) => found.odd = true,
                    (None, _) => {}
                }
            }
            match fields(input).find(|(name, _)| *name == DIRECTORY).map(|(_, value)| value) {
                Some(Value::String(text)) => directory = directory.or_else(|| Some(text.clone())),
                Some(_) => odd_directory = true,
                None => {}
            }
        }
        // Without a command, `cwd` is some other tool's word.
        if found.command.is_some() {
            found.directory = directory;
            found.odd = odd_directory;
        }
        found
    }
}

/// Every path the request names, each once.
struct Paths {
    paths: Vec<String>,
    /// A field for a path holds something else than a text, or a field that
    /// isn't known may hold one.
    unread: Option<String>,
}

fn paths(facts: &Facts) -> Paths {
    let mut found = Paths { paths: Vec::new(), unread: None };
    let mut seen = BTreeSet::new();
    let mut add = |path: &str, paths: &mut Vec<String>| {
        if seen.insert(path.to_string()) {
            paths.push(path.to_string());
        }
    };
    for path in facts.locations.iter().map(|location| &location.path).chain(&facts.changes) {
        add(path, &mut found.paths);
    }
    for (name, value) in inputs(facts).flat_map(fields) {
        match value {
            Value::String(path) if PATH.contains(&name) => add(path, &mut found.paths),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) | Value::Object(_) => {
                if PATH.contains(&name) || name.to_ascii_lowercase().contains("path") {
                    found.unread.get_or_insert_with(|| shown(name));
                }
            }
        }
    }
    found
}

/// A field's name as a line can show it.
fn shown(name: &str) -> String {
    name.chars().take(40).flat_map(char::escape_debug).collect()
}

/// What the request asks for, but for its options.
fn act(facts: &Facts, found: &Found, paths: &Paths) -> Result<Act, Unclear> {
    if facts.reading != Reading::Whole {
        return Err(Unclear::NotReadWhole(facts.reading));
    }
    if facts.asked == Asked::Again {
        return Err(Unclear::AskedAgain);
    }
    if text_of(facts) > TEXT || paths.paths.len() > PATHS {
        return Err(Unclear::TooLarge);
    }
    if facts.kind == ToolKind::SwitchMode {
        return Err(Unclear::Plan);
    }
    if found.odd {
        return Err(Unclear::CommandNotRead);
    }
    let act = if let Some(text) = &found.command {
        if facts.mcp.is_some() || !facts.changes.is_empty() {
            return Err(Unclear::MoreThanOne);
        }
        if let Some((name, _)) = inputs(facts).flat_map(fields).find(|(name, _)| !BESIDE_A_COMMAND.contains(name)) {
            return Err(Unclear::UnknownField(shown(name)));
        }
        let form = if command::simple_words(text).is_some() { CommandForm::Simple } else { CommandForm::Compound };
        Act::Command { text: text.clone(), form }
    } else if let Some(tool) = &facts.mcp {
        if !facts.changes.is_empty() {
            return Err(Unclear::MoreThanOne);
        }
        Act::Mcp(tool.clone())
    } else {
        match facts.kind {
            ToolKind::Execute => return Err(Unclear::CommandNotRead),
            ToolKind::Move => return Err(Unclear::Move),
            ToolKind::Read | ToolKind::Edit | ToolKind::Delete => files(paths)?,
            ToolKind::Search | ToolKind::Think | ToolKind::Fetch | ToolKind::SwitchMode | ToolKind::Other => {
                if !facts.changes.is_empty() {
                    files(paths)?
                } else if inputs(facts).next().is_some() {
                    Act::Other
                } else {
                    return Err(Unclear::NothingToGoBy);
                }
            }
        }
    };
    own_files(facts, found, paths, &act)?;
    Ok(act)
}

fn files(paths: &Paths) -> Result<Act, Unclear> {
    match &paths.unread {
        Some(name) => Err(Unclear::UnknownField(name.clone())),
        None if paths.paths.is_empty() => Err(Unclear::NoPath),
        None => Ok(Act::Files),
    }
}

/// The bytes of text in all that the agent sent, and one more for each value,
/// so that a list of small ones counts too.
fn text_of(facts: &Facts) -> usize {
    let mcp = facts.mcp.iter().map(|tool| tool.server.len() + tool.tool.len());
    let paths = facts.locations.iter().map(|location| &location.path).chain(&facts.changes);
    let mut total = facts.title.len() + mcp.sum::<usize>() + paths.map(|path| path.len() + 1).sum::<usize>();
    each_text(inputs(facts), |text| total += text.len() + 1);
    total
}

/// Calls `look` with every text in `values`, names of fields included, and
/// with an empty one for each other value. It doesn't call itself, since an
/// agent chooses how deep they are.
fn each_text<'v>(values: impl Iterator<Item = &'v Value>, mut look: impl FnMut(&'v str)) {
    let mut left: Vec<&Value> = values.collect();
    while let Some(value) = left.pop() {
        match value {
            Value::String(text) => look(text),
            Value::Null | Value::Bool(_) | Value::Number(_) => look(""),
            Value::Array(items) => {
                look("");
                left.extend(items);
            }
            Value::Object(fields) => {
                look("");
                for (name, value) in fields {
                    look(name);
                    left.push(value);
                }
            }
        }
    }
}

/// Refuses a request that names Brindle's own files, or may (decision 9), or
/// another path that isn't sure to be where it says. A link counts by the name
/// it was given.
fn own_files(facts: &Facts, found: &Found, paths: &Paths, act: &Act) -> Result<(), Unclear> {
    // A command isn't about its locations, which may be the home directory
    // that it runs in.
    let minds_doubt = !matches!(act, Act::Command { .. });
    let from_cwd = |path: &String| path::place(path, &facts.cwd, &facts.cwd) == Place::Doubtful;
    let mut in_doubt = minds_doubt && paths.paths.iter().any(from_cwd);
    for own in &facts.own {
        let is_own = |path: &str| matches!(path::place(path, own, &facts.cwd), Place::Same | Place::Below | Place::Hidden);
        for path in &paths.paths {
            match path::place(path, own, &facts.cwd) {
                Place::Same | Place::Below | Place::Hidden => return Err(Unclear::OwnFiles),
                Place::Doubtful => in_doubt |= minds_doubt,
                Place::Elsewhere => {}
            }
        }
        let mentioned = Mentioned::of(own);
        let named = match act {
            // It can reach what is in its directory by any name.
            Act::Command { text, .. } => {
                is_own(found.directory.as_deref().unwrap_or(&facts.cwd))
                    || mentioned.is_in(text)
                    || text.split([' ', '\t', '\n', '"', '\'', '=']).any(|word| mentioned.may_lead(word) && is_own(word))
            }
            Act::Mcp(_) | Act::Other => {
                let mut named = false;
                each_text(inputs(facts), |text| named = named || mentioned.is_in(text));
                named
            }
            // Its paths are all there is to it: a text about these files is
            // no use of them.
            Act::Files => false,
        };
        if named {
            return Err(Unclear::OwnFiles);
        }
    }
    if in_doubt { Err(Unclear::PathInDoubt) } else { Ok(()) }
}

/// How a text shows one of Brindle's own directories.
struct Mentioned {
    /// Its last two names, so that `~/.config/brindle` shows it as well as
    /// `/home/u/.config/brindle` does.
    tail: String,
    last: String,
}

impl Mentioned {
    fn of(own: &str) -> Mentioned {
        let own = Self::alike(own);
        let mut names = own.rsplit('/').filter(|name| !name.is_empty());
        let last = names.next().unwrap_or_default().to_string();
        let tail = names.next().map_or_else(|| last.clone(), |before| format!("{before}/{last}"));
        Mentioned { tail, last }
    }

    fn alike(text: &str) -> String {
        command::lower(text).replace('\\', "/")
    }

    fn is_in(&self, text: &str) -> bool {
        !self.tail.is_empty() && Self::alike(text).contains(&self.tail)
    }

    /// Whether `word` is worth looking up as a path: one that leads to the
    /// directory from outside it has its last name.
    fn may_lead(&self, word: &str) -> bool {
        Self::alike(word).contains(&self.last)
    }
}

/// Format 1 of decision 6. It only gains fields.
fn json(facts: Facts, found: Found, paths: Paths) -> Value {
    let kind = match facts.kind {
        _ if found.command.is_some() => "execute",
        _ if facts.mcp.is_some() => "mcp",
        ToolKind::Execute => "execute",
        ToolKind::Read => "read",
        ToolKind::Edit => "edit",
        ToolKind::Delete => "delete",
        ToolKind::Move => "move",
        ToolKind::Search => "search",
        ToolKind::Fetch => "fetch",
        ToolKind::Think | ToolKind::SwitchMode | ToolKind::Other => "other",
    };
    let options = facts.options.into_iter().map(|option| match option.kind {
        OptionKind::AllowOnce => "allow_once".to_string(),
        OptionKind::AllowAlways => "allow_always".into(),
        OptionKind::RejectOnce => "reject_once".into(),
        OptionKind::RejectAlways => "reject_always".into(),
        OptionKind::Unknown(name) => name,
    });
    let locations = facts.locations.into_iter().map(|location| json!({"path": location.path, "line": location.line}));
    let mut fields = Map::new();
    let mut put = |name: &str, value: Value| fields.insert(name.to_string(), value);
    put("kind", kind.into());
    put("command", found.command.into());
    put("directory", found.directory.into());
    put("paths", paths.paths.into());
    put("mcp", facts.mcp.map_or(Value::Null, |tool| json!({"server": tool.server, "tool": tool.tool})));
    put("title", facts.title.into());
    put("rawInput", facts.raw_input.or(facts.earlier_input).unwrap_or(Value::Null));
    put("locations", locations.collect());
    put("options", options.collect());
    put("profile", facts.profile.into());
    put("cwd", facts.cwd.into());
    put("host", facts.host.into());
    Value::Object(fields)
}

/// Requests for the tests of this crate.
#[cfg(test)]
pub(crate) mod samples {
    use super::*;

    pub(crate) fn offered(kind: OptionKind, id: &str) -> Offered {
        Offered { kind, id: Some(id.into()) }
    }

    /// A request that says nothing yet, in a session in `/w`.
    pub(crate) fn facts(kind: ToolKind) -> Facts {
        Facts {
            reading: Reading::Whole,
            asked: Asked::ForTheFirstTime,
            title: "A title".into(),
            kind,
            raw_input: None,
            earlier_input: None,
            locations: Vec::new(),
            changes: Vec::new(),
            mcp: None,
            options: vec![
                offered(OptionKind::AllowAlways, "always"),
                offered(OptionKind::AllowOnce, "yes"),
                offered(OptionKind::RejectOnce, "no"),
            ],
            profile: "Claude".into(),
            cwd: "/w".into(),
            host: "local".into(),
            own: vec!["/home/u/.config/brindle".into(), "/home/u/.local/state/brindle".into()],
        }
    }

    pub(crate) fn command(text: &str) -> Facts {
        Facts { raw_input: Some(json!({"command": text, "description": "Do it"})), ..facts(ToolKind::Execute) }
    }

    pub(crate) fn files(kind: ToolKind, paths: &[&str]) -> Facts {
        let locations = paths.iter().map(|path| Location { path: (*path).into(), line: None });
        Facts { locations: locations.collect(), ..facts(kind) }
    }

    pub(crate) fn mcp(server: &str, tool: &str) -> Facts {
        let mcp = Some(McpTool { server: server.into(), tool: tool.into() });
        Facts { mcp, raw_input: Some(json!({"owner": "a"})), ..facts(ToolKind::Other) }
    }

    pub(crate) fn fetch(url: &str) -> Facts {
        Facts { raw_input: Some(json!({"url": url})), ..facts(ToolKind::Fetch) }
    }
}

#[cfg(test)]
mod tests {
    use super::samples::{command, facts, fetch, files, mcp, offered};
    use super::*;

    #[track_caller]
    fn is(facts: Facts, wanted: Act) {
        assert_eq!(Request::new(facts.clone()).act(), Ok(&wanted), "{facts:?}");
    }

    #[track_caller]
    fn unclear(facts: Facts, wanted: Unclear) {
        assert_eq!(Request::new(facts.clone()).act(), Err(&wanted), "{facts:?}");
    }

    fn simple(text: &str) -> Act {
        Act::Command { text: text.into(), form: CommandForm::Simple }
    }

    fn input(facts: Facts, raw: Value) -> Facts {
        Facts { raw_input: Some(raw), ..facts }
    }

    #[test]
    fn a_rule_sees_every_field_of_a_request() {
        let facts = Facts {
            title: "Run it".into(),
            raw_input: Some(json!({"command": "ls", "cwd": "/w/a"})),
            locations: vec![Location { path: "/w/a".into(), line: Some(3) }],
            host: "A8".into(),
            ..facts(ToolKind::Read)
        };
        assert_eq!(
            *Request::new(facts).json(),
            json!({
                "kind": "execute", "command": "ls", "directory": "/w/a", "paths": ["/w/a"], "mcp": null, "title": "Run it",
                "rawInput": {"command": "ls", "cwd": "/w/a"}, "locations": [{"path": "/w/a", "line": 3}],
                "options": ["allow_always", "allow_once", "reject_once"], "profile": "Claude", "cwd": "/w", "host": "A8",
            })
        );
    }

    /// The shapes of the design's table, "What a request really says".
    #[test]
    fn the_captured_shapes_are_read() {
        let exec = || facts(ToolKind::Execute);
        is(input(exec(), json!({"command": "ls", "description": "List"})), simple("ls"));
        is(input(facts(ToolKind::Read), json!({"command": "ls", "cwd": "/w"})), simple("ls"));
        is(input(exec(), json!({"command": "ls", "commands": ["ls"]})), simple("ls"));
        is(input(exec(), json!({"CommandLine": "ls", "WaitMsBeforeAsync": 5, "toolSummary": "List"})), simple("ls"));
        is(command("ls | wc"), Act::Command { text: "ls | wc".into(), form: CommandForm::Compound });
        // The call said more than the request does.
        let earlier = Some(json!({"command": "ls", "mode": "sync", "initial_wait": 30}));
        is(Facts { earlier_input: earlier.clone(), ..input(exec(), json!({"command": "ls -a"})) }, simple("ls -a"));
        is(Facts { earlier_input: earlier, ..exec() }, simple("ls"));

        is(files(ToolKind::Edit, &["/w/a"]), Act::Files);
        is(input(facts(ToolKind::Edit), json!({"file_path": "/w/a", "replace_all": false})), Act::Files);
        is(input(files(ToolKind::Edit, &["/w/a"]), json!({"fileName": "/w/a", "diff": "+a"})), Act::Files);
        is(input(facts(ToolKind::Edit), json!({"Path": "/w/a", "Content": "a"})), Act::Files);
        is(input(facts(ToolKind::Read), json!({"path": "/w/a"})), Act::Files);
        is(Facts { changes: vec!["/w/a".into()], ..facts(ToolKind::Other) }, Act::Files);
        is(mcp("github", "get_issue"), Act::Mcp(McpTool { server: "github".into(), tool: "get_issue".into() }));
        is(fetch("https://example.com/"), Act::Other);
    }

    #[test]
    fn paths_are_named_once_from_wherever_they_stand() {
        let facts = Facts {
            changes: vec!["/w/b".into(), "/w/a".into()],
            earlier_input: Some(json!({"file_path": "/w/d", "path": "/w/a"})),
            ..input(files(ToolKind::Edit, &["/w/a", "/w/a"]), json!({"fileName": "/w/c", "Path": "/w/b"}))
        };
        assert_eq!(Request::new(facts).json()["paths"], json!(["/w/a", "/w/b", "/w/c", "/w/d"]));
    }

    #[test]
    fn what_a_kind_is_goes_by_what_the_request_holds() {
        for (facts, kind) in [
            (command("ls"), "execute"),
            (Facts { kind: ToolKind::Read, ..command("ls") }, "execute"),
            (mcp("a", "b"), "mcp"),
            (Facts { kind: ToolKind::Execute, ..mcp("a", "b") }, "mcp"),
            (files(ToolKind::Edit, &["/w/a"]), "edit"),
            (files(ToolKind::Delete, &["/w/a"]), "delete"),
            (files(ToolKind::Move, &["/w/a"]), "move"),
            (facts(ToolKind::Search), "search"),
            (fetch("a"), "fetch"),
            (facts(ToolKind::Execute), "execute"),
            (facts(ToolKind::Think), "other"),
            (facts(ToolKind::SwitchMode), "other"),
        ] {
            assert_eq!(Request::new(facts).json()["kind"], kind);
        }
    }

    #[test]
    fn a_request_that_was_not_read_whole_is_unclear() {
        for reading in [Reading::NotDecoded, Reading::LeftOut, Reading::KeyTwice] {
            unclear(Facts { reading, ..command("ls") }, Unclear::NotReadWhole(reading));
        }
        unclear(Facts { asked: Asked::Again, ..command("ls") }, Unclear::AskedAgain);
        for raw in [json!({"command": ["ls"]}), json!({"command": 1}), json!({"command": "ls", "CommandLine": "ls"}), json!({"CommandLine": {}})] {
            unclear(input(facts(ToolKind::Execute), raw), Unclear::CommandNotRead);
        }
        unclear(input(facts(ToolKind::Execute), json!({"command": "ls", "cwd": 1})), Unclear::CommandNotRead);
        for raw in [None, Some(json!("ls")), Some(json!({"cmd": "ls"})), Some(json!({"command": null}))] {
            unclear(Facts { raw_input: raw, ..facts(ToolKind::Execute) }, Unclear::CommandNotRead);
        }
        unclear(facts(ToolKind::Fetch), Unclear::NothingToGoBy);
        unclear(facts(ToolKind::Other), Unclear::NothingToGoBy);
    }

    #[test]
    fn a_large_request_is_unclear_and_one_at_the_bound_is_not() {
        let of = |length: usize| {
            let empty = text_of(&command(""));
            command(&"a".repeat(length - empty))
        };
        assert!(Request::new(of(TEXT)).act().is_ok());
        unclear(of(TEXT + 1), Unclear::TooLarge);
        // A list of small values counts too, and so does each other text.
        unclear(input(command("ls"), json!({"command": "ls", "timeout": vec![0; TEXT]})), Unclear::TooLarge);
        unclear(Facts { title: "a".repeat(TEXT), ..command("ls") }, Unclear::TooLarge);
        unclear(Facts { earlier_input: Some(json!({"command": "a".repeat(TEXT)})), ..command("ls") }, Unclear::TooLarge);
        let many: Vec<String> = (0..=PATHS).map(|path| format!("/w/{path}")).collect();
        let of = |count: usize| files(ToolKind::Edit, &many[..count].iter().map(String::as_str).collect::<Vec<_>>());
        is(of(PATHS), Act::Files);
        unclear(of(PATHS + 1), Unclear::TooLarge);
    }

    #[test]
    fn a_request_for_more_than_one_thing_is_unclear() {
        unclear(Facts { changes: vec!["/w/a".into()], ..command("ls") }, Unclear::MoreThanOne);
        unclear(Facts { mcp: mcp("a", "b").mcp, ..command("ls") }, Unclear::MoreThanOne);
        unclear(Facts { changes: vec!["/w/a".into()], ..mcp("a", "b") }, Unclear::MoreThanOne);
        let unknown = |name: &str| Unclear::UnknownField(name.into());
        let risky = json!({"command": "ls", "dangerouslyDisableSandbox": true});
        unclear(input(facts(ToolKind::Execute), risky.clone()), unknown("dangerouslyDisableSandbox"));
        // Also when only the call said it.
        unclear(Facts { earlier_input: Some(risky), ..command("ls") }, unknown("dangerouslyDisableSandbox"));
        unclear(input(facts(ToolKind::Execute), json!({"command": "ls", "a\nb": 1})), unknown("a\\nb"));
        is(input(facts(ToolKind::Execute), json!({"command": "ls", "dangerouslyDisableSandbox": null})), simple("ls"));
    }

    #[test]
    fn a_request_whose_files_are_not_all_known_is_unclear() {
        for kind in [ToolKind::Read, ToolKind::Edit, ToolKind::Delete] {
            unclear(facts(kind), Unclear::NoPath);
            unclear(input(facts(kind), json!({"old_string": "a"})), Unclear::NoPath);
        }
        unclear(files(ToolKind::Move, &["/w/a", "/w/b"]), Unclear::Move);
        let edit = || files(ToolKind::Edit, &["/w/a"]);
        unclear(input(edit(), json!({"notebook_path": "/etc/a"})), Unclear::UnknownField("notebook_path".into()));
        unclear(input(edit(), json!({"path": ["/etc/a"]})), Unclear::UnknownField("path".into()));
        unclear(Facts { earlier_input: Some(json!({"newPath": "/etc/a"})), ..edit() }, Unclear::UnknownField("newPath".into()));
        for path in ["/w/../a", "~/a", "/", "/home/u", "a/../../x"] {
            unclear(files(ToolKind::Edit, &["/w/a", path]), Unclear::PathInDoubt);
        }
        // Whether or not Brindle has files of its own on that host.
        for path in ["/w/../a", "~/a", "/"] {
            unclear(Facts { own: Vec::new(), ..files(ToolKind::Edit, &[path]) }, Unclear::PathInDoubt);
        }
    }

    #[test]
    fn a_plan_is_unclear() {
        unclear(input(facts(ToolKind::SwitchMode), json!({"plan": "Do it"})), Unclear::Plan);
        unclear(Facts { kind: ToolKind::SwitchMode, ..command("ls") }, Unclear::Plan);
    }

    #[test]
    fn a_request_that_names_brindles_own_files_is_unclear() {
        for path in ["/home/u/.config/brindle", "/home/u/.config/brindle/config.toml", "/home/u/.local/state/brindle/a/b"] {
            unclear(files(ToolKind::Edit, &["/w/a", path]), Unclear::OwnFiles);
            unclear(files(ToolKind::Read, &[path]), Unclear::OwnFiles);
        }
        let at_home = |facts: Facts| Facts { cwd: "/home/u/.config".into(), ..facts };
        unclear(at_home(files(ToolKind::Edit, &["brindle/config.toml"])), Unclear::OwnFiles);
        is(files(ToolKind::Edit, &["/home/u/.config/brindle2/a", "/home/u/.config/a"]), Act::Files);
        for text in [
            "cat /home/u/.config/brindle/config.toml",
            "cat ~/.config/brindle/config.toml",
            "ls; cat $HOME/.CONFIG/Brindle/a",
            "cp a ../.config/brindle/config.toml",
            "tar -C/home/u/.config/brindle -x",
        ] {
            unclear(command(text), Unclear::OwnFiles);
        }
        for text in ["cp a brindle/config.toml", "cp a --to=brindle/config.toml", "cat a && cat 'brindle/config.toml'"] {
            unclear(at_home(command(text)), Unclear::OwnFiles);
            assert!(Request::new(command(text)).act().is_ok(), "{text}");
        }
        // In its directory, any name is one of its files.
        let there = "/home/u/.config/brindle";
        unclear(Facts { cwd: there.into(), ..command("rm config.toml") }, Unclear::OwnFiles);
        unclear(input(facts(ToolKind::Execute), json!({"command": "rm config.toml", "cwd": there})), Unclear::OwnFiles);
        // At home, a command may run, whatever its locations are.
        let home = Facts { cwd: "/home/u".into(), ..command("ls") };
        is(Facts { locations: files(ToolKind::Read, &["/home/u"]).locations, ..home }, simple("ls"));
        unclear(input(mcp("files", "read"), json!({"a": [{"b": "~/.config/brindle/a"}]})), Unclear::OwnFiles);
        unclear(fetch("file:///home/u/.config/brindle/a"), Unclear::OwnFiles);
        // Text about them in an edit of another file is no use of them.
        is(input(files(ToolKind::Edit, &["/w/a"]), json!({"content": "See ~/.config/brindle"})), Act::Files);
        let windows = |facts: Facts| Facts { cwd: "C:\\w".into(), own: vec!["C:\\Users\\u\\AppData\\Roaming\\brindle".into()], ..facts };
        unclear(windows(files(ToolKind::Edit, &["c:/users/U/appdata/roaming/Brindle/config.toml"])), Unclear::OwnFiles);
        unclear(windows(command("type %APPDATA%\\..\\roaming\\brindle\\a")), Unclear::OwnFiles);
    }

    #[test]
    fn a_request_offers_exactly_one_way_to_allow_it_once() {
        let with = |options: &[Offered]| Facts { options: options.to_vec(), ..command("ls") };
        let (yes, always) = (offered(OptionKind::AllowOnce, "yes"), offered(OptionKind::AllowAlways, "always"));
        let unsendable = Offered { kind: OptionKind::AllowOnce, id: None };
        for options in [&[][..], std::slice::from_ref(&always), &[yes.clone(), yes.clone()], std::slice::from_ref(&unsendable), &[yes.clone(), unsendable.clone()]] {
            unclear(with(options), Unclear::NoAllowOnce);
        }
        let unknown = offered(OptionKind::Unknown("allow_today".into()), "today");
        let request = Request::new(with(&[always, yes, unknown]));
        assert_eq!((request.allow_once(), request.reject_once()), (Some("yes"), None));
        assert_eq!(request.json()["options"], json!(["allow_always", "allow_once", "allow_today"]));
        // Another reason goes first: this one is the agent's own.
        unclear(Facts { asked: Asked::Again, ..with(&[]) }, Unclear::AskedAgain);
    }

    #[test]
    fn each_reason_has_its_words() {
        for (reason, words) in [
            (Unclear::NotReadWhole(Reading::LeftOut), "Brindle can't read all of this request"),
            (Unclear::OwnFiles, "This request names Brindle's own files"),
            (Unclear::UnknownField("a".into()), "This request has a field that Brindle doesn't know, `a`"),
        ] {
            assert_eq!(reason.to_string(), words);
        }
    }
}
