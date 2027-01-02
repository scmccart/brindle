//! A permission request as rules see it (OpenSpec change
//! `agents-permission-rules`, decision 6), and whether it is one plain thing
//! that a rule may allow (decision 5).
//!
//! The caller says what the agent sent ([`Facts`]), before any of it is cut.
//! What that means is worked out here, once, for every agent and for both
//! sides. When in doubt it is [`Unclear`], and a person is asked. Only what a
//! capture shows is known: each act that a rule may allow has a closed list of
//! fields, and any other one leaves a doubt.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::{Map, Value, json};

use crate::command;
use crate::own::Own;
use crate::parts::{Around, Joined, RunsIn};
use crate::patch;
use crate::path::{self, Place};
use crate::run::{Directory, Form, Seen, Shown};
use crate::shell::{self, Shell, ShellSaid, Written};

/// The most text a request has in all, in bytes, for a rule to allow it.
const TEXT: usize = 64 * 1024;

/// The most paths a request names for a rule to allow it. No more than one
/// past it is looked at.
const PATHS: usize = 1000;

/// Where agents put a command, in a raw input.
pub(crate) const COMMAND: [&str; 2] = ["command", "CommandLine"];

/// Where agents put the directory that a command runs in.
pub(crate) const DIRECTORY: &str = "cwd";

/// The fields that stand beside a command in the captures, and don't change
/// what runs. Any other may, as `dangerouslyDisableSandbox` does.
const BESIDE_A_COMMAND: [&str; 12] = [
    "command", "CommandLine", "commands", "cwd", "description", "toolSummary", "timeout", "mode", "initial_wait",
    "WaitMsBeforeAsync", "NotificationTimeoutSeconds", "run_in_background",
];

/// Where agents put a path, in a raw input.
const PATH: [&str; 4] = ["file_path", "fileName", "path", "Path"];

/// The fields that stand beside a path in the captures of reads: which lines.
const OF_A_READ: [&str; 5] = ["offset", "limit", "view_range", "StartLine", "EndLine"];

/// The fields that stand beside a path in the captures of edits: what to write,
/// or in place of what. A read or a delete that has one is something else than
/// it says.
const OF_AN_EDIT: [&str; 9] =
    ["content", "Content", "old_string", "new_string", "replace_all", DIFF, "Target", "Replacement", "Overwrite"];

/// Copilot's change, with its files named in it once more.
const DIFF: &str = "diff";

/// The most values and names of fields in all inputs, for a rule to allow the
/// request. Each takes about 100 bytes while the request is kept, however short
/// its text is. Captured ones have fewer than 30.
const VALUES: usize = 4096;

/// The fields of a fetch that say what is fetched, and what to do with it once
/// it is there, from which character on. A method or a body would make it
/// another act.
const OF_A_FETCH: [&str; 3] = ["url", "prompt", "offset"];

/// The fields of a search of the web, which agents call a fetch. None of them
/// stands beside a URL.
const OF_A_WEB_SEARCH: [&str; 4] = [QUERY, "mode", "allowed_domains", "blocked_domains"];

const QUERY: &str = "query";

/// The fields of a search of files: for what, where, in which of the files
/// there, and how it is shown. None makes it write or run anything.
const OF_A_SEARCH: [&str; 15] = [
    "pattern", "path", "glob", "type", "multiline", "-i", "output_mode", "-n", "-o", "-A", "-B", "-C", "context", "head_limit", "offset",
];

/// Those of them that say which names or texts to find, and may be paths.
const PATTERNS: [&str; 2] = ["pattern", "glob"];

/// What the pattern of a search is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternSaid {
    /// The agent's program named a tool that looks for a text in files.
    Text,
    /// Nobody says it, or the tool looks for files by their names.
    MayBePaths,
}

/// What a permission request and its call say, as the agent sent them.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    /// How much of the request the caller could read.
    pub reading: Reading,
    /// Whether the agent asked about this call before.
    pub asked: Asked,
    /// The request's title, else its call's.
    pub title: String,
    /// The request's kind, else its call's.
    pub kind: ToolKind,
    /// The call's kind before the request.
    pub earlier_kind: Option<ToolKind>,
    /// The request's own raw input.
    pub raw_input: Option<Value>,
    /// What the call said before the request.
    pub earlier_input: Option<Value>,
    /// The command of the terminal that the call holds. It has to be the one
    /// that an input names, if one does. It is [`Reading::LeftOut`] when the
    /// text isn't exactly what runs: when any of it was cut, cleaned, or
    /// quoted, or when the agent gave the terminal any environment.
    pub terminal: Option<TerminalCommand>,
    /// Which shell its command is for.
    pub shell: ShellSaid,
    /// What its pattern is, if it is a search.
    pub pattern: PatternSaid,
    /// All that the request and its call name.
    pub locations: Vec<Location>,
    /// The paths of all file changes in the request's and its call's content.
    pub changes: Vec<String>,
    /// The MCP tool, when the agent names it in structured fields of the
    /// request.
    pub mcp: Option<McpTool>,
    /// The one that the call named before the request.
    pub earlier_mcp: Option<McpTool>,
    pub options: Vec<Offered>,
    pub profile: String,
    /// The session's directory.
    pub cwd: String,
    /// The directories of the Git worktrees of the repository that it is in,
    /// by their whole paths, as far as the caller knows them.
    pub worktrees: Vec<String>,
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
    /// Content, locations, or a terminal's command were left out.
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
pub struct TerminalCommand {
    pub text: String,
    pub directory: Option<String>,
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

impl OptionKind {
    fn name(&self) -> &str {
        match self {
            OptionKind::AllowOnce => "allow_once",
            OptionKind::AllowAlways => "allow_always",
            OptionKind::RejectOnce => "reject_once",
            OptionKind::RejectAlways => "reject_always",
            OptionKind::Unknown(name) => name,
        }
    }
}

/// The one plain thing that a request asks for, for each that a rule may
/// allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Running a command, and nothing beside it. `text` is what runs, which is
    /// not all that the agent sent when Codex wrapped it.
    Command { text: String, form: CommandForm },
    /// Reading, changing, or deleting the files it names, one at least. For
    /// this act alone, the paths are all there is to it.
    Files,
    /// Calling a tool of an MCP server, with any arguments.
    Mcp(McpTool),
    /// Fetching a URL, with no method or body of its own.
    Fetch,
    /// Asking a search engine, which rules see as a fetch with no URL.
    WebSearch,
    /// Searching files for a pattern, by their names or by what they hold.
    Search,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandForm {
    /// One simple command.
    Simple,
    /// Two or more of them, each of which needs a rule that allows it, unless
    /// one rule names the whole text.
    Joined(Joined),
    /// Anything else. Only a rule that names the whole text allows it.
    Compound,
}

/// Why no rule may allow a request, whatever its filter says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unclear {
    NotReadWhole(Reading),
    AskedAgain,
    TooLarge,
    /// The command isn't one text, or isn't where one is known to be, or an
    /// input has no fields to look for it in.
    NotRead,
    /// A command with a file change or an MCP tool, a patch of more files than
    /// the request names, or a request and a call, or a terminal, that say two
    /// things.
    MoreThanOne,
    /// A field that may change what is done.
    UnknownField(String),
    /// It touches files, and doesn't name them.
    NoPath,
    /// A path that may be somewhere else than it says.
    PathInDoubt,
    /// No capture shows how an agent names both places of a move.
    Move,
    /// A kind of call whose fields no list here holds, or nothing but words
    /// that the model chose.
    NothingToGoBy,
    Plan,
    /// It names a file of Brindle's own configuration or state, or may.
    OwnFiles,
    /// Two options have one id, so the agent may take either for the other.
    OptionsShareAnId,
    /// Not exactly one option that allows it once.
    NoAllowOnce,
}

impl fmt::Display for Unclear {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unclear::NotReadWhole(_) | Unclear::NotRead | Unclear::NothingToGoBy => {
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
            Unclear::OwnFiles => write!(f, "This request may reach Brindle's own files"),
            Unclear::OptionsShareAnId => write!(f, "The agent's options can't be told apart"),
            Unclear::NoAllowOnce => write!(f, "The agent offers no way to allow this once"),
        }
    }
}

/// A request that rules can be matched on.
#[derive(Clone, Debug)]
pub struct Request {
    now: Object,
    /// The same with Codex's wrapper as it was sent, when that was taken off.
    sent: Option<Object>,
    /// The same by what its call said before, and by its terminal, each only
    /// when it says something else, and with their wrappers.
    others: Vec<Object>,
    worktrees: Vec<String>,
    act: Result<Act, Unclear>,
    allow_once: Option<String>,
    reject_once: Option<String>,
}

/// What a filter sees of a request, by one of those who said something of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Object {
    /// In format 1.
    json: Value,
    written: Written,
    command: Holds,
}

/// What an object's `.command` is.
#[derive(Clone, Debug, PartialEq)]
enum Holds {
    /// The command as it was sent, or none.
    AsSent(CommandForm),
    /// What Codex's wrapper holds.
    Inner(CommandForm),
    /// That wrapper.
    Wrapper,
}

impl Object {
    /// It as a filter sees it, with `json` for what an `allow` rule sees.
    fn seen<'a>(&'a self, json: &'a Value, worktrees: &'a [String]) -> Seen<'a> {
        let (form, is_inner) = match &self.command {
            Holds::AsSent(form) => (form, false),
            Holds::Inner(form) => (form, true),
            Holds::Wrapper => return Seen { request: json, part: None, form: Form::Wrapper, written: self.written, worktrees },
        };
        let form = match form {
            CommandForm::Joined(joined) => Form::Divided(joined),
            CommandForm::Simple | CommandForm::Compound => Form::One,
        };
        let inner = json.get("command").filter(|_| is_inner);
        let part = inner.map(|command| Shown { command, directory: Directory::AsSent });
        Seen { request: json, part, form, written: self.written, worktrees }
    }

    /// The parts of its command, if it is divided.
    fn joined(&self) -> Option<&Joined> {
        match &self.command {
            Holds::AsSent(CommandForm::Joined(joined)) | Holds::Inner(CommandForm::Joined(joined)) => Some(joined),
            Holds::AsSent(_) | Holds::Inner(_) | Holds::Wrapper => None,
        }
    }
}

impl Request {
    pub fn new(facts: Facts) -> Request {
        let found = Found::in_facts(&facts);
        let paths = paths(&facts);
        let options = Options::of(&facts.options);
        let spoken = |said| Spoken::of(found.by(said), &facts);
        let commands = Commands { now: spoken(Said::Now), before: spoken(Said::Before), by_the_terminal: spoken(Said::ByTheTerminal) };
        let act = act(&facts, &found, &commands, &paths).and_then(|act| match (&options.shared, &options.allow_once) {
            (true, _) => Err(Unclear::OptionsShareAnId),
            (false, None) => Err(Unclear::NoAllowOnce),
            (false, Some(_)) => Ok(act),
        });
        let objects = |said| objects(json(&facts, &found, &paths, said), commands.by(said), &facts);
        let (now, sent) = objects(Said::Now);
        let others = [Said::Before, Said::ByTheTerminal].into_iter().filter(|said| may_differ(&facts, &found, *said));
        let others = others.flat_map(|said| {
            let (object, wrapper) = objects(said);
            [Some(object), wrapper].into_iter().flatten()
        });
        let others = others.filter(|other| other.json != now.json && sent.as_ref().is_none_or(|sent| other.json != sent.json)).collect();
        let Options { allow_once, reject_once, .. } = options;
        Request { now, sent, others, worktrees: facts.worktrees, act, allow_once, reject_once }
    }

    /// The object that a filter sees, format 1. Its command is what runs, and
    /// not Codex's wrapper.
    pub fn json(&self) -> &Value {
        &self.now.json
    }

    /// How its command is written.
    pub(crate) fn written(&self) -> Written {
        self.now.written
    }

    /// Everything that a `deny` and an `ask` rule is tried on: the request,
    /// and what its call and its terminal say otherwise, since which of them is
    /// done isn't known. Of each, the whole of it, and then each part of its
    /// command.
    ///
    /// A `cd` takes nothing away here. Each part is tried in the directory that
    /// the request says too, or a rule about `rm` would be in doubt about
    /// `cd /etc && rm x`, and not deny it.
    pub(crate) fn each_seen(&self) -> impl Iterator<Item = Seen<'_>> {
        let objects = std::iter::once(&self.now).chain(&self.sent).chain(&self.others);
        objects.flat_map(|object| {
            let whole = object.seen(&object.json, &self.worktrees);
            let parts = object.joined().into_iter().flat_map(Joined::each);
            let parts = parts.flat_map(move |part| {
                let elsewhere = match &part.runs_in {
                    RunsIn::AsSent => None,
                    RunsIn::There(directory) | RunsIn::Either(directory) => Some(Directory::There(directory)),
                    RunsIn::Unknown => Some(Directory::Unknown),
                };
                let places = [Some(Directory::AsSent), elsewhere].into_iter().flatten();
                places.map(move |directory| whole.of_a_part(&part.text, directory))
            });
            std::iter::once(whole).chain(parts)
        })
    }

    /// The object that an `allow` rule's filter sees: [`Request::json`], but
    /// `paths` and `locations` are missing unless the request is for files. A
    /// command, an MCP call, and a fetch may name a path beside what they do,
    /// and a rule about paths would allow the rest unseen. It is made when it
    /// is asked for, so that a request that is kept isn't kept twice.
    pub(crate) fn json_for_allow(&self) -> Cow<'_, Value> {
        if self.act == Ok(Act::Files) { Cow::Borrowed(&self.now.json) } else { Cow::Owned(without_paths(&self.now.json)) }
    }

    /// What an `allow` rule is tried on, with what [`Request::json_for_allow`]
    /// gave.
    pub(crate) fn seen_by_allow<'a>(&'a self, json: &'a Value) -> Seen<'a> {
        // A rule that names the whole of a joined command is asked about the
        // whole, of which `runs` can't say one thing.
        Seen { form: Form::One, ..self.now.seen(json, &self.worktrees) }
    }

    /// The same with Codex's wrapper as it was sent, if it was taken off, for a
    /// rule that names all of it.
    pub(crate) fn sent_for_allow(&self) -> Option<Value> {
        self.sent.as_ref().map(|sent| without_paths(&sent.json))
    }

    /// What such a rule is tried on, with what [`Request::sent_for_allow`]
    /// gave.
    pub(crate) fn sent_seen_by_allow<'a>(&'a self, json: &'a Value) -> Seen<'a> {
        Seen { request: json, part: None, form: Form::One, written: self.now.written, worktrees: &self.worktrees }
    }

    /// Its command as the agent sent it, with Codex's wrapper.
    pub fn sent_command(&self) -> Option<&str> {
        self.sent.as_ref().unwrap_or(&self.now).json["command"].as_str()
    }

    /// Its command as rules see it, when that isn't the one that was sent: what
    /// Codex's wrapper holds.
    pub fn unwrapped_command(&self) -> Option<&str> {
        self.sent.as_ref().and_then(|_| self.now.json["command"].as_str())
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

fn without_paths(json: &Value) -> Value {
    let mut json = json.clone();
    for name in ["paths", "locations"] {
        if let Some(field) = json.get_mut(name) {
            *field = Value::Null;
        }
    }
    json
}

/// The object that filters see by `json`, whose command is as it was sent, and
/// the one of the wrapper that was taken off it.
fn objects(json: Value, command: Option<&Spoken>, facts: &Facts) -> (Object, Option<Object>) {
    let Some(spoken) = command else {
        let written = Written::of(Shell::Unknown, &facts.cwd);
        return (Object { json, written, command: Holds::AsSent(CommandForm::Compound) }, None);
    };
    let (form, written) = (spoken.form.clone(), spoken.written);
    if !spoken.was_wrapped {
        return (Object { json, written, command: Holds::AsSent(form) }, None);
    }
    let mut inner = json.clone();
    if let Some(command) = inner.get_mut("command") {
        *command = spoken.text.as_str().into();
    }
    (Object { json: inner, written, command: Holds::Inner(form) }, Some(Object { json, written, command: Holds::Wrapper }))
}

/// A command as its shell gets it.
struct Spoken {
    /// What runs: the text as it was sent, or what Codex's wrapper holds.
    text: String,
    was_wrapped: bool,
    written: Written,
    form: CommandForm,
}

impl Spoken {
    /// The command of `run`, if it has one.
    fn of(run: &Run, facts: &Facts) -> Option<Spoken> {
        let sent = run.command.as_deref()?;
        let (inner, shell) = match facts.shell {
            ShellSaid::ByTheTool(shell) => (None, shell),
            ShellSaid::ByCodexsWrapper => match shell::unwrapped(sent, &facts.cwd) {
                Some(inner) => (Some(inner), Shell::PowerShell),
                None => (None, Shell::Unknown),
            },
        };
        let written = Written::of(shell, &facts.cwd);
        let (was_wrapped, text) = (inner.is_some(), inner.unwrap_or_else(|| sent.to_owned()));
        let form = if command::simple_words(&text, written).is_some() {
            CommandForm::Simple
        } else {
            Joined::of(&text, &around(run, written, facts)).map_or(CommandForm::Compound, CommandForm::Joined)
        };
        Some(Spoken { text, was_wrapped, written, form })
    }
}

/// What the directories of the command of `run` go by.
fn around<'a>(run: &'a Run, written: Written, facts: &'a Facts) -> Around<'a> {
    Around { written, cwd: &facts.cwd, directory: run.directory.as_deref(), worktrees: &facts.worktrees }
}

/// The command by each of those who said one.
struct Commands {
    now: Option<Spoken>,
    before: Option<Spoken>,
    by_the_terminal: Option<Spoken>,
}

impl Commands {
    fn by(&self, said: Said) -> Option<&Spoken> {
        match said {
            Said::Now => self.now.as_ref(),
            Said::Before => self.before.as_ref(),
            Said::ByTheTerminal => self.by_the_terminal.as_ref(),
        }
    }
}

/// The options that a rule may choose.
struct Options {
    allow_once: Option<String>,
    reject_once: Option<String>,
    /// Two of them have one id. An agent may take the one that is sent for
    /// either, and so for one that decides later requests.
    shared: bool,
}

impl Options {
    fn of(options: &[Offered]) -> Options {
        let mut times: BTreeMap<&str, usize> = BTreeMap::new();
        for id in options.iter().filter_map(|option| option.id.as_deref()) {
            *times.entry(id).or_default() += 1;
        }
        let once = |kind: &OptionKind| {
            let mut of_kind = options.iter().filter(|option| option.kind == *kind);
            match (of_kind.next(), of_kind.next()) {
                (Some(option), None) => option.id.clone().filter(|id| times.get(id.as_str()) == Some(&1)),
                (Some(_), Some(_)) | (None, _) => None,
            }
        };
        Options {
            allow_once: once(&OptionKind::AllowOnce),
            reject_once: once(&OptionKind::RejectOnce),
            shared: times.values().any(|times| *times > 1),
        }
    }
}

/// The request's own raw input, and then what its call said before.
fn inputs(facts: &Facts) -> impl Iterator<Item = &Value> {
    [&facts.raw_input, &facts.earlier_input].into_iter().flatten().filter(|input| !input.is_null())
}

fn fields(input: &Value) -> impl Iterator<Item = (&str, &Value)> {
    input.as_object().into_iter().flatten().map(|(name, value)| (name.as_str(), value)).filter(|(_, value)| !value.is_null())
}

/// Where a fact about a request is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    /// The request, and its call for what it leaves out.
    Now,
    /// The call, and the request for what that left out.
    Before,
    /// The terminal of the call, for its command and directory alone.
    ByTheTerminal,
}

/// A command, and the directory it runs in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Run {
    command: Option<String>,
    directory: Option<String>,
}

impl Run {
    fn or(self, other: &Run) -> Run {
        Run { command: self.command.or_else(|| other.command.clone()), directory: self.directory.or_else(|| other.directory.clone()) }
    }
}

/// The command in a request.
struct Found {
    /// By the request. Its own fields go before its call's, and those before
    /// the terminal's: an agent that says them again may have changed them, and
    /// a hook of the user's may have put a program before the command.
    now: Run,
    /// By its call.
    before: Run,
    by_the_terminal: Run,
    /// A command or its directory isn't a text, or there are two in one input.
    odd: bool,
    /// The terminal runs something else than an input says, or elsewhere.
    terminal_differs: bool,
}

impl Found {
    fn in_facts(facts: &Facts) -> Found {
        let (mut odd, mut odd_directory) = (false, false);
        let mut run = |input: &Option<Value>| {
            let mut run = Run::default();
            let all = || input.iter().flat_map(fields);
            let mut commands = all().filter(|(name, _)| COMMAND.contains(name)).map(|(_, value)| value);
            match (commands.next(), commands.next()) {
                (Some(Value::String(text)), None) => run.command = Some(text.clone()),
                (Some(_), _) => odd = true,
                (None, _) => {}
            }
            match all().find(|(name, _)| *name == DIRECTORY).map(|(_, value)| value) {
                Some(Value::String(text)) => run.directory = Some(text.clone()),
                Some(_) => odd_directory = true,
                None => {}
            }
            run
        };
        let (own, call) = (run(&facts.raw_input), run(&facts.earlier_input));
        let terminal = facts.terminal.as_ref();
        let terminal = terminal.map(|run| Run { command: Some(run.text.clone()), directory: run.directory.clone() }).unwrap_or_default();
        let named = own.clone().or(&call);
        // An input may name the directory alone.
        let elsewhere = match (&named.directory, &terminal.directory) {
            (Some(said), Some(runs)) => !is_same_place(said, runs, &facts.cwd),
            // It runs where the session does.
            (Some(said), None) => !is_same_place(said, &facts.cwd, &facts.cwd),
            (None, _) => false,
        };
        let another = named.command.is_some() && named.command != terminal.command;
        let terminal_differs = facts.terminal.is_some() && (another || elsewhere);
        // One that can't be read is none: another must not stand for it where
        // an `allow` rule looks.
        let mut now = if odd { own.clone() } else { named.clone().or(&terminal) };
        let (mut before, mut by_the_terminal) = (call.or(&now), terminal.or(&now));
        for run in [&mut now, &mut before, &mut by_the_terminal] {
            // Without a command, `cwd` is some other tool's word.
            if run.command.is_none() {
                run.directory = None;
            }
        }
        odd |= odd_directory && now.command.is_some();
        Found { now, before, by_the_terminal, odd, terminal_differs }
    }

    fn by(&self, said: Said) -> &Run {
        match said {
            Said::Now => &self.now,
            Said::Before => &self.before,
            Said::ByTheTerminal => &self.by_the_terminal,
        }
    }
}

/// Whether two directories are one, or the same text.
fn is_same_place(left: &str, right: &str, cwd: &str) -> bool {
    left == right || path::is_same(left, right, cwd)
}

/// A raw input with every field of `first`, and those of `second` that it
/// leaves out. What isn't an object stands alone.
fn joined(first: &Option<Value>, second: &Option<Value>) -> Value {
    let given = |input: &Option<Value>| input.clone().filter(|input| !input.is_null());
    match (given(first), second) {
        (Some(Value::Object(mut all)), Some(second)) => {
            for (name, value) in fields(second) {
                let place = all.entry(name).or_insert(Value::Null);
                if place.is_null() {
                    *place = value.clone();
                }
            }
            Value::Object(all)
        }
        (Some(first), _) => first,
        (None, _) => given(second).unwrap_or(Value::Null),
    }
}

/// Refuses a request whose fields say something else than its call's did. An
/// `allow` rule sees the request's alone.
///
/// A command is the exception: with a hook of the user's that changes it, and
/// with Codex on Windows, every request differs from its call so. The later one
/// is what the agent asks for and a person is shown, and a `deny` sees both.
fn agree(facts: &Facts, act: &Act) -> Result<(), Unclear> {
    let (Some(Value::Object(now)), Some(Value::Object(before))) = (&facts.raw_input, &facts.earlier_input) else {
        return Ok(());
    };
    let is_same = |name: &str, now: &Value, before: &Value| {
        let is_place = match act {
            Act::Command { .. } if COMMAND.contains(&name) => return true,
            Act::Command { .. } => name == DIRECTORY,
            Act::Files => PATH.contains(&name),
            Act::Mcp(_) | Act::Fetch | Act::WebSearch | Act::Search => false,
        };
        let places = now.as_str().zip(before.as_str()).filter(|_| is_place);
        now == before || places.is_some_and(|(now, before)| is_same_place(now, before, &facts.cwd))
    };
    for (name, before) in before.iter().filter(|(_, value)| !value.is_null()) {
        let agrees = match now.get(name).filter(|value| !value.is_null()) {
            Some(now) => is_same(name, now, before),
            // Its list of fields is closed, and a rule sees this one. An MCP
            // tool's are its own, and a search's may change what it is.
            None => matches!(act, Act::Command { .. } | Act::Files | Act::Fetch),
        };
        if !agrees {
            return Err(Unclear::MoreThanOne);
        }
    }
    Ok(())
}

/// Every path the request names, each once, and at most one more than a rule
/// may allow. A request with more is asked about, whatever a `deny` would have
/// found in the rest.
struct Paths {
    paths: Vec<String>,
    /// A field for a path that holds something else than a text.
    unread: Option<String>,
}

fn paths(facts: &Facts) -> Paths {
    let mut found = Paths { paths: Vec::new(), unread: None };
    let mut seen = BTreeSet::new();
    let given = facts.locations.iter().map(|location| location.path.as_str()).chain(facts.changes.iter().map(String::as_str));
    let named = inputs(facts).flat_map(fields).filter(|(name, _)| PATH.contains(name));
    let mut unread = None;
    let named = named.filter_map(|(name, value)| {
        let path = value.as_str();
        if path.is_none() {
            unread.get_or_insert_with(|| shown(name));
        }
        path
    });
    for path in given.chain(named) {
        if seen.insert(path) {
            found.paths.push(path.to_string());
        }
        if found.paths.len() > PATHS {
            break;
        }
    }
    found.unread = unread;
    found
}

/// A field's name as a line can show it.
fn shown(name: &str) -> String {
    name.chars().take(40).flat_map(char::escape_debug).collect()
}

/// What the request asks for, but for its options.
fn act(facts: &Facts, found: &Found, commands: &Commands, paths: &Paths) -> Result<Act, Unclear> {
    // First, since it says more than what else is wrong with the request.
    if facts.asked == Asked::Again {
        return Err(Unclear::AskedAgain);
    }
    if facts.reading != Reading::Whole {
        return Err(Unclear::NotReadWhole(facts.reading));
    }
    let mut values = 0;
    each_text(inputs(facts), |_| values += 1);
    if text_of(facts) > TEXT || values > VALUES || paths.paths.len() > PATHS {
        return Err(Unclear::TooLarge);
    }
    if [Some(facts.kind), facts.earlier_kind].contains(&Some(ToolKind::SwitchMode)) {
        return Err(Unclear::Plan);
    }
    if found.odd {
        return Err(Unclear::NotRead);
    }
    for input in inputs(facts) {
        if !input.is_object() {
            read_patch(facts, input, paths)?;
        }
    }
    let only = |known: &[&str]| match inputs(facts).flat_map(fields).find(|(name, _)| !known.contains(name)) {
        Some((name, _)) => Err(Unclear::UnknownField(shown(name))),
        None => Ok(()),
    };
    let has_changes = !facts.changes.is_empty();
    let mcp = facts.mcp.as_ref().or(facts.earlier_mcp.as_ref());
    if facts.earlier_mcp.as_ref().is_some_and(|before| mcp != Some(before)) {
        return Err(Unclear::MoreThanOne);
    }
    let act = if let (Some(sent), Some(spoken)) = (&found.now.command, &commands.now) {
        if mcp.is_some() || has_changes || found.terminal_differs {
            return Err(Unclear::MoreThanOne);
        }
        only(&BESIDE_A_COMMAND)?;
        // Copilot lists the programs of its command.
        for programs in inputs(facts).flat_map(fields).filter(|(name, _)| *name == "commands").map(|(_, value)| value) {
            let is_in_it = |program: &Value| program.as_str().is_some_and(|program| sent.contains(program));
            if !programs.as_array().is_some_and(|programs| programs.iter().all(is_in_it)) {
                return Err(Unclear::MoreThanOne);
            }
        }
        Act::Command { text: spoken.text.clone(), form: spoken.form.clone() }
    } else if let Some(tool) = mcp {
        if has_changes {
            return Err(Unclear::MoreThanOne);
        }
        Act::Mcp(tool.clone())
    } else {
        match facts.kind {
            // Which of the two it is decides what may stand beside its paths.
            _ if facts.earlier_kind.is_some_and(|before| before != facts.kind) => return Err(Unclear::MoreThanOne),
            ToolKind::Execute => return Err(Unclear::NotRead),
            ToolKind::Move => return Err(Unclear::Move),
            ToolKind::Read | ToolKind::Edit | ToolKind::Delete => {
                let edits = facts.kind == ToolKind::Edit;
                let beside_a_path = if edits {
                    &OF_AN_EDIT[..]
                } else if facts.kind == ToolKind::Read {
                    &OF_A_READ[..]
                } else {
                    &[]
                };
                only(&[&PATH[..], beside_a_path].concat())?;
                match &paths.unread {
                    Some(name) => return Err(Unclear::UnknownField(name.clone())),
                    // A read that changes a file isn't one.
                    None if has_changes && !edits => return Err(Unclear::MoreThanOne),
                    None if paths.paths.is_empty() => return Err(Unclear::NoPath),
                    None => {}
                }
                for diff in inputs(facts).flat_map(fields).filter(|(name, _)| *name == DIFF).map(|(_, diff)| diff) {
                    if !diff.as_str().is_some_and(|diff| patch::is_diff_of(diff, &paths.paths, &facts.cwd)) {
                        return Err(Unclear::MoreThanOne);
                    }
                }
                Act::Files
            }
            _ if has_changes => return Err(Unclear::MoreThanOne),
            ToolKind::Fetch if inputs(facts).flat_map(fields).any(|(name, _)| name == QUERY) => {
                only(&OF_A_WEB_SEARCH)?;
                if inputs(facts).flat_map(fields).any(|(name, query)| name == QUERY && !query.is_string()) {
                    return Err(Unclear::NothingToGoBy);
                }
                Act::WebSearch
            }
            ToolKind::Fetch => {
                only(&OF_A_FETCH)?;
                let urls = inputs(facts).flat_map(fields).filter(|(name, _)| *name == "url");
                let urls: Vec<Option<&str>> = urls.map(|(_, url)| url.as_str()).collect();
                match urls.as_slice() {
                    [Some(url), rest @ ..] if rest.iter().all(|other| *other == Some(url)) => Act::Fetch,
                    [] | [None, ..] | [Some(_), ..] => return Err(Unclear::NothingToGoBy),
                }
            }
            ToolKind::Search => {
                only(&OF_A_SEARCH)?;
                if let Some(name) = &paths.unread {
                    return Err(Unclear::UnknownField(name.clone()));
                }
                if let Some((name, _)) = inputs(facts).flat_map(fields).find(|(name, value)| PATTERNS.contains(name) && !value.is_string()) {
                    return Err(Unclear::UnknownField(shown(name)));
                }
                if inputs(facts).next().is_none() {
                    return Err(Unclear::NothingToGoBy);
                }
                Act::Search
            }
            ToolKind::Think | ToolKind::SwitchMode | ToolKind::Other => return Err(Unclear::NothingToGoBy),
        }
    };
    agree(facts, &act)?;
    own_files(facts, found, commands, paths, &act)?;
    Ok(act)
}

/// Takes the one input that isn't an object and that a capture shows: the call
/// of an edit was a patch in words, and the request says as an object which
/// file it is about. It must be the patch's only one, by its whole path.
fn read_patch(facts: &Facts, input: &Value, paths: &Paths) -> Result<(), Unclear> {
    let is_earlier = facts.earlier_input.as_ref() == Some(input) && facts.raw_input.as_ref().is_some_and(Value::is_object);
    let text = input.as_str().filter(|_| is_earlier && facts.kind == ToolKind::Edit);
    match text.filter(|text| patch::is_patch(text)) {
        Some(text) if patch::is_patch_of(text, &paths.paths, &facts.cwd) => Ok(()),
        Some(_) => Err(Unclear::MoreThanOne),
        None => Err(Unclear::NotRead),
    }
}

/// The bytes of text in all that the agent sent, and one more for each value,
/// so that a list of small ones counts too.
fn text_of(facts: &Facts) -> usize {
    let mcp = facts.mcp.iter().chain(&facts.earlier_mcp).map(|tool| tool.server.len() + tool.tool.len());
    let terminal = facts.terminal.iter().map(|run| run.text.len() + run.directory.as_ref().map_or(0, String::len));
    let options = facts.options.iter().map(|option| option.kind.name().len() + option.id.as_ref().map_or(0, String::len));
    let paths = facts.locations.iter().map(|location| &location.path).chain(&facts.changes).map(|path| path.len() + 1);
    let mut total = facts.title.len() + mcp.chain(terminal).chain(options).chain(paths).sum::<usize>();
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

/// Where the files that a pattern of paths names are.
#[derive(Debug, PartialEq, Eq)]
enum PatternStart {
    /// In this directory below the search's own path, or there if it is empty.
    Below(String),
    /// In this directory, or it is this path.
    In(String),
    /// It may start or go elsewhere.
    Unknown,
}

/// Each program reads its signs in its own way, so this takes none but `*` and
/// `?` in the names before the last one, and there only plain characters beside
/// them. The last name has no `/` in it, so it leads nowhere.
fn start_of_pattern(pattern: &str, is_on_windows: bool) -> PatternStart {
    let pattern = if is_on_windows { pattern.replace('\\', "/") } else { pattern.to_owned() };
    // On Windows, one from the root names no drive, or another computer.
    let starts_elsewhere = pattern.starts_with(['~', '$', '%']) || is_on_windows && pattern.starts_with('/');
    if starts_elsewhere || pattern.split('/').any(|name| name == "..") {
        return PatternStart::Unknown;
    }
    let Some((before, last)) = pattern.rsplit_once('/') else {
        // `C:a` is in that drive's own directory.
        return if is_on_windows && pattern.contains(':') { PatternStart::Unknown } else { PatternStart::Below(String::new()) };
    };
    let has_drive = is_on_windows && before.as_bytes().get(1) == Some(&b':') && before.as_bytes()[0].is_ascii_alphabetic();
    let (is_whole, names) = match (has_drive, before.strip_prefix('/')) {
        (true, _) => (true, before.get(2..).unwrap_or_default().strip_prefix('/')),
        (false, Some(names)) => (true, Some(names)),
        (false, None) => (before.is_empty(), Some(before)),
    };
    let is_sign = |c: char| matches!(c, '*' | '?');
    let is_plain = |name: &str| {
        let is_known = name.chars().all(|c| c.is_alphanumeric() || is_sign(c) || matches!(c, '-' | '_' | '.' | ' ' | '@' | '+' | '#' | '='));
        // `.*` and `?.` may be `..` to some.
        let may_go_up = name.contains('.') && name.contains(is_sign) && name.chars().all(|c| c == '.' || is_sign(c));
        !name.is_empty() && is_known && !may_go_up
    };
    // Nothing between the root and the last name: `/a*`, `C:/a*`.
    let is_right_below = is_whole && names.unwrap_or_default().is_empty() && (before.is_empty() || has_drive && before.len() == 2);
    if !is_right_below && !names.is_some_and(|names| names.split('/').all(is_plain)) {
        return PatternStart::Unknown;
    }
    if !is_whole {
        let plain = before.find(is_sign).map_or(before, |sign| before[..sign].rsplit_once('/').map_or("", |(names, _)| names));
        return PatternStart::Below(plain.split('/').filter(|name| *name != ".").collect::<Vec<_>>().join("/"));
    }
    let is_literal = |name: &str| name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '));
    PatternStart::In(match before.find(is_sign) {
        Some(sign) => before[..=before[..sign].rfind('/').unwrap_or_default()].to_owned(),
        None if is_literal(last) => pattern,
        None => format!("{before}/"),
    })
}

/// Refuses a request that names Brindle's own files, or may (decision 9), or
/// another path that isn't sure to be where it says. A link counts by the name
/// it was given.
fn own_files(facts: &Facts, found: &Found, commands: &Commands, paths: &Paths, act: &Act) -> Result<(), Unclear> {
    let (own, cwd) = (Own::of(&facts.own), facts.cwd.as_str());
    let mut in_doubt = false;
    for path in &paths.paths {
        // A command isn't about its locations, which may be the home directory
        // that it runs in. Another act may be about all that is in one.
        let reached = if matches!(act, Act::Command { .. }) { own.holds(path, cwd) } else { own.is_reached_by(path, cwd) };
        if reached {
            return Err(Unclear::OwnFiles);
        }
        in_doubt |= path::place(path, cwd, cwd) == Place::Doubtful;
    }
    let mut reached = false;
    match act {
        // Its paths are all there is to it: a text about these files is no
        // use of them.
        Act::Files => {}
        Act::Command { .. } => {
            let others = [Said::Before, Said::ByTheTerminal].into_iter().filter(|said| *found.by(*said) != found.now);
            for said in [Said::Now].into_iter().chain(others) {
                let (run, spoken) = (found.by(said), commands.by(said));
                let directory = run.directory.as_deref();
                reached |= own.is_run_on(run.command.as_deref().unwrap_or_default(), directory, cwd);
                let Some(spoken) = spoken else { continue };
                reached |= spoken.was_wrapped && own.is_run_on(&spoken.text, directory, cwd);
                if let CommandForm::Joined(joined) = &spoken.form {
                    reached |= joined.reaches(&around(run, spoken.written, facts), |text, place| own.is_run_on(text, place, cwd));
                }
            }
            in_doubt = false;
        }
        // It opens no file, and its query is no path: `TCP / IP`.
        Act::WebSearch => {}
        Act::Mcp(_) | Act::Fetch | Act::Search => {
            if *act == Act::Search {
                // A search that says no place is of all that is in the
                // session's directory, and may show what the files there hold.
                let says_where = inputs(facts).flat_map(fields).any(|(name, _)| PATH.contains(&name));
                reached = !says_where && own.is_reached_by(cwd, cwd);
                // Every Linux has links to its root there (`/proc/self/root`).
                let is_in_proc = |path: &str| path::place(path, "/proc", cwd) != Place::Elsewhere;
                let is_on_windows = !cwd.starts_with('/');
                in_doubt |= !is_on_windows && paths.paths.iter().map(String::as_str).chain([cwd]).any(is_in_proc);
                // Of a search by text they say no place: `glob` only narrows it.
                let patterns = inputs(facts).flat_map(fields).filter(|(name, _)| facts.pattern == PatternSaid::MayBePaths && PATTERNS.contains(name));
                let searched = || inputs(facts).flat_map(fields).filter(|(name, _)| PATH.contains(name)).filter_map(|(_, path)| path.as_str());
                for pattern in patterns.filter_map(|(_, pattern)| pattern.as_str()) {
                    // By the names in it, wherever it starts: a link may lead to
                    // the home directory by another name.
                    reached |= own.is_reached_by(pattern, cwd);
                    match start_of_pattern(pattern, is_on_windows) {
                        PatternStart::Below(names) => {
                            let here = Some(cwd).filter(|_| !says_where);
                            // An empty path is in doubt already.
                            for place in searched().chain(here).filter(|place| !place.is_empty()) {
                                let (directory, whole) = (format!("{place}/{names}"), format!("{place}/{pattern}"));
                                reached |= own.is_reached_by(&directory, cwd) || own.is_reached_by(&whole, cwd);
                                in_doubt |= !is_on_windows && is_in_proc(&directory);
                            }
                        }
                        PatternStart::In(directory) => {
                            reached |= own.is_reached_by(&directory, cwd);
                            in_doubt |= !is_on_windows && is_in_proc(&directory);
                        }
                        PatternStart::Unknown => in_doubt = true,
                    }
                }
            }
            let look = |text: &str| reached = reached || own.is_named_in(text, cwd) || own.is_reached_by(text, cwd);
            if *act == Act::Search {
                // Its patterns are looked at above.
                each_text(inputs(facts).flat_map(fields).filter(|(name, _)| !PATTERNS.contains(name)).map(|(_, value)| value), look);
            } else {
                each_text(inputs(facts), look);
            }
        }
    }
    if reached {
        Err(Unclear::OwnFiles)
    } else if in_doubt {
        Err(Unclear::PathInDoubt)
    } else {
        Ok(())
    }
}

/// Whether the call or the terminal may say something else than the request, so
/// that most requests are written once.
fn may_differ(facts: &Facts, found: &Found, said: Said) -> bool {
    let has_two = facts.raw_input.is_some() && facts.earlier_input.is_some();
    let of_the_call = has_two || facts.earlier_kind.is_some() || facts.earlier_mcp.is_some();
    *found.by(said) != found.now || (said == Said::Before && of_the_call)
}

/// Format 1 of decision 6. It only gains fields.
fn json(facts: &Facts, found: &Found, paths: &Paths, said: Said) -> Value {
    let run = found.by(said);
    let (now, before) = (&facts.raw_input, &facts.earlier_input);
    let (kind, mcp, raw_input) = match said {
        Said::Now | Said::ByTheTerminal => (facts.kind, facts.mcp.as_ref().or(facts.earlier_mcp.as_ref()), joined(now, before)),
        Said::Before => {
            let kind = facts.earlier_kind.unwrap_or(facts.kind);
            // A patch in words has no fields, so a rule about one would fail
            // on it. What it may change is looked at by [`read_patch`].
            let has_fields = before.as_ref().is_some_and(Value::is_object);
            let raw_input = if has_fields { joined(before, now) } else { joined(now, before) };
            (kind, facts.earlier_mcp.as_ref().or(facts.mcp.as_ref()), raw_input)
        }
    };
    let kind = match kind {
        _ if run.command.is_some() => "execute",
        _ if mcp.is_some() => "mcp",
        ToolKind::Execute => "execute",
        ToolKind::Read => "read",
        ToolKind::Edit => "edit",
        ToolKind::Delete => "delete",
        ToolKind::Move => "move",
        ToolKind::Search => "search",
        ToolKind::Fetch => "fetch",
        ToolKind::Think | ToolKind::SwitchMode | ToolKind::Other => "other",
    };
    let options = facts.options.iter().map(|option| option.kind.name());
    let locations = facts.locations.iter().map(|location| json!({"path": location.path, "line": location.line}));
    let mut fields = Map::new();
    let mut put = |name: &str, value: Value| fields.insert(name.to_string(), value);
    put("kind", kind.into());
    put("command", run.command.clone().into());
    // Both plain, so that they can be compared with each other and by a rule.
    // `rawInput` has the agent's own text.
    let style = path::Style::of(&facts.cwd);
    put("directory", run.directory.as_deref().map(|directory| path::plain(directory, style)).into());
    put("paths", paths.paths.clone().into());
    put("mcp", mcp.map_or(Value::Null, |tool| json!({"server": tool.server, "tool": tool.tool})));
    put("title", facts.title.clone().into());
    put("rawInput", raw_input);
    put("locations", locations.collect());
    put("options", options.collect());
    put("profile", facts.profile.clone().into());
    put("cwd", path::plain(&facts.cwd, style).into());
    put("host", facts.host.clone().into());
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
            earlier_kind: None,
            raw_input: None,
            earlier_input: None,
            terminal: None,
            shell: ShellSaid::ByTheTool(Shell::Unknown),
            pattern: PatternSaid::MayBePaths,
            locations: Vec::new(),
            changes: Vec::new(),
            mcp: None,
            earlier_mcp: None,
            options: vec![
                offered(OptionKind::AllowAlways, "always"),
                offered(OptionKind::AllowOnce, "yes"),
                offered(OptionKind::RejectOnce, "no"),
            ],
            profile: "Claude".into(),
            cwd: "/w".into(),
            worktrees: Vec::new(),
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

    /// `docs/permission-rules.md` is the reference for people who write rules
    /// (`agents-permission-rules` 8.1b): it names every field a request has.
    #[test]
    fn the_reference_names_every_field() {
        let reference = include_str!("../../docs/permission-rules.md");
        let request = Request::new(facts(ToolKind::Edit));
        let fields = request.json().as_object().expect("an object");
        assert!(!fields.is_empty());
        for field in fields.keys() {
            assert!(reference.contains(&format!("| `.{field}` |")), "{field}");
        }
    }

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
        for programs in [json!(["rm -rf /"]), json!(["ls", "rm"]), json!("rm"), json!([["ls"]])] {
            unclear(input(exec(), json!({"command": "ls", "commands": programs})), Unclear::MoreThanOne);
        }
        is(command("ls | wc > a"), Act::Command { text: "ls | wc > a".into(), form: CommandForm::Compound });
        // The call said more than the request does.
        let earlier = Some(json!({"command": "ls", "mode": "sync", "initial_wait": 30}));
        is(Facts { earlier_input: earlier.clone(), ..input(exec(), json!({"command": "ls -a"})) }, simple("ls -a"));
        is(Facts { earlier_input: earlier, ..exec() }, simple("ls"));

        is(files(ToolKind::Edit, &["/w/a"]), Act::Files);
        is(input(facts(ToolKind::Edit), json!({"file_path": "/w/a", "replace_all": false})), Act::Files);
        is(input(files(ToolKind::Edit, &["/w/a"]), json!({"fileName": "/w/a", "diff": "+a"})), Act::Files);
        is(input(facts(ToolKind::Edit), json!({"Path": "/w/a", "Content": "a"})), Act::Files);
        is(input(facts(ToolKind::Read), json!({"path": "/w/a"})), Act::Files);
        // Copilot: the call's input was a patch in words.
        let patch = "*** Begin Patch\n*** Update File: a.py\n@@\n-a\n+b\n*** End Patch\n";
        let copilot = |patch: &str| Facts {
            earlier_input: Some(json!(patch)),
            ..input(files(ToolKind::Edit, &["C:\\w\\a.py"]), json!({"fileName": "C:\\w\\a.py", "diff": "+b"}))
        };
        is(Facts { cwd: "C:\\w".into(), ..copilot(patch) }, Act::Files);
        for (patch, wanted) in [
            (patch.replace("*** End", "*** Add File: b\n+b\n*** End"), Unclear::MoreThanOne),
            (patch.replace("a.py", "b.py"), Unclear::MoreThanOne),
            (patch.replace("@@", "*** Move to: /etc/x\n@@"), Unclear::MoreThanOne),
            (patch.replace("Update", "Delete"), Unclear::MoreThanOne),
            // The same name in another directory.
            (patch.replace("a.py", "C:\\x\\a.py"), Unclear::MoreThanOne),
            (patch.replace("a.py", "sub/a.py"), Unclear::MoreThanOne),
            ("rm -rf x".into(), Unclear::NotRead),
        ] {
            unclear(Facts { cwd: "C:\\w".into(), ..copilot(&patch) }, wanted);
        }
        // The patch counts only as what an edit's call said, beside a request
        // that is an object.
        let of = |facts: Facts| Facts { cwd: "C:\\w".into(), ..facts };
        unclear(of(Facts { kind: ToolKind::Read, raw_input: Some(json!({"path": "C:\\w\\a.py"})), ..copilot(patch) }), Unclear::NotRead);
        unclear(of(Facts { raw_input: None, ..copilot(patch) }), Unclear::NotRead);
        unclear(of(Facts { raw_input: Some(json!([])), ..copilot(patch) }), Unclear::NotRead);
        unclear(of(Facts { raw_input: Some(json!(patch)), ..copilot(patch) }), Unclear::NotRead);
        // The diff is about that file too.
        let diff = |diff: Value| input(files(ToolKind::Edit, &["/w/a"]), json!({"fileName": "/w/a", "diff": diff}));
        is(diff(json!("\ndiff --git a/w/a b/w/a\n--- a/dev/null\n+++ b/w/a\n@@ -1,0 +1,1 @@\n+a\n")), Act::Files);
        unclear(diff(json!("--- a/etc/x\n+++ b/etc/x\n+a\n")), Unclear::MoreThanOne);
        unclear(diff(json!(["--- a/etc/x"])), Unclear::MoreThanOne);
        is(input(facts(ToolKind::Search), json!({"pattern": "a", "path": "/w"})), Act::Search);
        is(mcp("github", "get_issue"), Act::Mcp(McpTool { server: "github".into(), tool: "get_issue".into() }));
        is(fetch("https://example.com/"), Act::Fetch);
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
            unclear(input(facts(ToolKind::Execute), raw), Unclear::NotRead);
        }
        unclear(input(facts(ToolKind::Execute), json!({"command": "ls", "cwd": 1})), Unclear::NotRead);
        // An older command doesn't stand for one that can't be read, or for an
        // input that has no fields.
        for raw in [json!({"command": ["rm", "x"]}), json!("rm -rf /home/u"), json!(["rm", "-rf"]), json!(1)] {
            let facts = Facts { earlier_input: Some(json!({"command": "ls"})), ..input(facts(ToolKind::Execute), raw) };
            unclear(facts, Unclear::NotRead);
        }
        for earlier in [json!("a"), json!(["a"])] {
            unclear(Facts { earlier_input: Some(earlier.clone()), ..command("ls") }, Unclear::NotRead);
            unclear(Facts { earlier_input: Some(earlier), ..mcp("a", "b") }, Unclear::NotRead);
        }
        unclear(input(files(ToolKind::Edit, &["/w/a"]), json!("/etc/x")), Unclear::NotRead);
        for raw in [None, Some(json!("ls")), Some(json!({"cmd": "ls"})), Some(json!({"command": null}))] {
            unclear(Facts { raw_input: raw, ..facts(ToolKind::Execute) }, Unclear::NotRead);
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
        let values = |count: usize| input(command("ls"), json!({"command": "ls", "timeout": vec![0; count]}));
        // The input, its two names, its command, and the list count too.
        assert!(Request::new(values(VALUES - 5)).act().is_ok());
        unclear(values(VALUES - 4), Unclear::TooLarge);
        unclear(Facts { title: "a".repeat(TEXT), ..command("ls") }, Unclear::TooLarge);
        unclear(Facts { earlier_input: Some(json!({"command": "a".repeat(TEXT)})), ..command("ls") }, Unclear::TooLarge);
        let many: Vec<String> = (0..=PATHS).map(|path| format!("/w/{path}")).collect();
        let of = |count: usize| files(ToolKind::Edit, &many[..count].iter().map(String::as_str).collect::<Vec<_>>());
        is(of(PATHS), Act::Files);
        unclear(of(PATHS + 1), Unclear::TooLarge);
        // No more than one past the bound is kept, however many there are.
        let more: Vec<String> = (0..5 * PATHS).map(|path| format!("/w/{path}")).collect();
        let request = Request::new(Facts { changes: more, ..files(ToolKind::Edit, &[]) });
        assert_eq!(request.json()["paths"].as_array().map(Vec::len), Some(PATHS + 1));
        // The options are text too.
        let long = offered(OptionKind::Unknown("a".repeat(TEXT)), "a");
        unclear(Facts { options: vec![offered(OptionKind::AllowOnce, "yes"), long], ..command("ls") }, Unclear::TooLarge);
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
            unclear(input(facts(kind), json!({"path": null})), Unclear::NoPath);
        }
        unclear(input(facts(ToolKind::Edit), json!({"old_string": "a"})), Unclear::NoPath);
        unclear(files(ToolKind::Move, &["/w/a", "/w/b"]), Unclear::Move);
        let edit = || files(ToolKind::Edit, &["/w/a"]);
        unclear(input(edit(), json!({"notebook_path": "/etc/a"})), Unclear::UnknownField("notebook_path".into()));
        unclear(input(edit(), json!({"path": ["/etc/a"]})), Unclear::UnknownField("path".into()));
        unclear(Facts { earlier_input: Some(json!({"newPath": "/etc/a"})), ..edit() }, Unclear::UnknownField("newPath".into()));
        for path in ["/w/../a", "~/a", "a/../../x", "/w/a "] {
            unclear(files(ToolKind::Edit, &["/w/a", path]), Unclear::PathInDoubt);
        }
        // Whether or not Brindle has files of its own on that host.
        // A directory around Brindle's own reaches those.
        unclear(files(ToolKind::Delete, &["/home/u"]), Unclear::OwnFiles);
        for path in ["/w/../a", "~/a", "/"] {
            unclear(Facts { own: Vec::new(), ..files(ToolKind::Edit, &[path]) }, Unclear::PathInDoubt);
        }
    }

    /// Two sources that say two things about one request: an `allow` rule sees
    /// one of them only.
    #[test]
    fn a_request_that_differs_from_its_call_is_unclear() {
        let with = |facts: Facts, now: Value, before: Value| Facts { raw_input: Some(now), earlier_input: Some(before), ..facts };
        let search = || facts(ToolKind::Search);
        for (request, act) in [(mcp("a", "b"), Act::Mcp(McpTool { server: "a".into(), tool: "b".into() })), (search(), Act::Search)] {
            is(with(request.clone(), json!({"pattern": "a"}), json!({"pattern": "a"})), act.clone());
            is(with(request.clone(), json!({"pattern": "a", "path": "b"}), json!({"pattern": "a", "path": null})), act.clone());
            unclear(with(request.clone(), json!({"pattern": "a"}), json!({"pattern": "b"})), Unclear::MoreThanOne);
            unclear(with(request.clone(), json!({"pattern": "a"}), json!({"pattern": "a", "path": "/x"})), Unclear::MoreThanOne);
            // A request that leaves all of it out has its call's.
            is(Facts { raw_input: None, earlier_input: Some(json!({"pattern": "a"})), ..request }, act);
        }
        let edit = || files(ToolKind::Edit, &["/w/a"]);
        let windows = |facts: Facts| Facts { cwd: "C:\\w".into(), ..facts };
        // Claude's request and call write one path in two ways.
        let read = with(facts(ToolKind::Read), json!({"file_path": "C:\\w\\a"}), json!({"file_path": "C:/w/a"}));
        is(windows(read), Act::Files);
        is(with(edit(), json!({"file_path": "/w/a"}), json!({"file_path": "/w/a", "content": "x"})), Act::Files);
        unclear(with(edit(), json!({"file_path": "/w/a"}), json!({"file_path": "/w/b"})), Unclear::MoreThanOne);
        unclear(with(edit(), json!({"file_path": "/w/a", "content": "x"}), json!({"content": "y"})), Unclear::MoreThanOne);
        unclear(with(fetch("a"), json!({"url": "a", "prompt": "x"}), json!({"url": "a", "prompt": "y"})), Unclear::MoreThanOne);
        // What only the call said is in the object, for an `allow` too.
        let request = Request::new(with(command("ls"), json!({"command": "ls"}), json!({"command": "ls", "timeout": 5})));
        assert_eq!(request.json()["rawInput"], json!({"command": "ls", "timeout": 5}));
        assert_eq!(request.json_for_allow()["rawInput"], json!({"command": "ls", "timeout": 5}));

        // The later command counts, since a hook may have changed it.
        is(with(command("ls"), json!({"command": "rtk ls"}), json!({"command": "ls"})), simple("rtk ls"));
        unclear(with(command("ls"), json!({"command": "ls"}), json!({"command": ["rm"]})), Unclear::NotRead);
        unclear(with(command("ls"), json!({"command": "ls", "cwd": "/w/a"}), json!({"cwd": "/x"})), Unclear::MoreThanOne);
        is(with(command("ls"), json!({"command": "ls", "cwd": "/w/a"}), json!({"cwd": "/w/a/"})), simple("ls"));
        let own = with(command("ls"), json!({"command": "ls"}), json!({"command": "rm ~/.config/brindle/a"}));
        unclear(own, Unclear::OwnFiles);

        for (kind, earlier) in [(ToolKind::Read, ToolKind::Delete), (ToolKind::Read, ToolKind::Edit), (ToolKind::Edit, ToolKind::Move)] {
            unclear(Facts { earlier_kind: Some(earlier), ..files(kind, &["/w/a"]) }, Unclear::MoreThanOne);
            is(Facts { earlier_kind: Some(kind), ..files(kind, &["/w/a"]) }, Act::Files);
        }
        // Codex's request calls its command one, and its call a read.
        is(Facts { earlier_kind: Some(ToolKind::Read), ..command("ls") }, simple("ls"));
        unclear(Facts { earlier_kind: Some(ToolKind::SwitchMode), ..command("ls") }, Unclear::Plan);
        unclear(Facts { earlier_mcp: mcp("a", "c").mcp, ..mcp("a", "b") }, Unclear::MoreThanOne);
        unclear(Facts { earlier_mcp: mcp("a", "c").mcp, ..command("ls") }, Unclear::MoreThanOne);
        is(Facts { earlier_mcp: mcp("a", "b").mcp, mcp: None, ..mcp("a", "b") }, Act::Mcp(McpTool { server: "a".into(), tool: "b".into() }));
    }

    #[test]
    fn a_terminal_that_differs_from_an_input_is_unclear() {
        let run = |text: &str, directory: Option<&str>| Some(TerminalCommand { text: text.into(), directory: directory.map(str::to_string) });
        let ls = |cwd: Value| input(facts(ToolKind::Execute), json!({"command": "ls", "cwd": cwd}));
        for (cwd, terminal, clear) in [
            (Value::Null, run("ls", None), true),
            (Value::Null, run("ls", Some("/x")), true),
            (json!("/w"), run("ls", None), true),
            (json!("/w/a"), run("ls", Some("/w/a/")), true),
            (json!("/w/a"), run("ls", None), false),
            (json!("/w"), run("ls", Some("/x")), false),
            (Value::Null, run("rm x", None), false),
            (Value::Null, run("ls -a", None), false),
        ] {
            let facts = Facts { terminal, ..ls(cwd) };
            if clear { is(facts, simple("ls")) } else { unclear(facts, Unclear::MoreThanOne) }
        }
        // An input that names the directory alone, in the request or its call.
        for (cwd, there, clear) in [("/w", Some("/w"), true), ("/w", None, true), ("/w", Some("/etc"), false), ("/w/a", None, false)] {
            for earlier in [false, true] {
                let input = Some(json!({"cwd": cwd}));
                let (raw_input, earlier_input) = if earlier { (None, input) } else { (input, None) };
                let facts = Facts { terminal: run("ls", there), raw_input, earlier_input, ..facts(ToolKind::Execute) };
                if clear { is(facts, simple("ls")) } else { unclear(facts, Unclear::MoreThanOne) }
            }
        }
        // The terminal's own words and place are looked at for Brindle's files.
        for (text, there) in [("rm brindle/config.toml", Some("/home/u/.config")), ("rm config.toml", Some("/home/u/.config/brindle")), ("rm -r ~/.config", None)] {
            unclear(Facts { terminal: run(text, there), ..facts(ToolKind::Execute) }, Unclear::OwnFiles);
            let named = input(facts(ToolKind::Execute), json!({"command": text}));
            unclear(Facts { terminal: run(text, there), ..named }, Unclear::OwnFiles);
        }
        // Where it runs, when only the terminal says so.
        let there = Request::new(Facts { terminal: run("ls", Some("/x")), ..ls(Value::Null) });
        assert_eq!(there.json()["directory"], "/x");
        let called = Facts { terminal: run("rm x", None), raw_input: None, earlier_input: Some(json!({"command": "ls"})), ..facts(ToolKind::Execute) };
        unclear(called, Unclear::MoreThanOne);
    }

    /// A rule that allows reads must not let a file be written.
    #[test]
    fn a_read_or_a_delete_that_writes_is_unclear() {
        for kind in [ToolKind::Read, ToolKind::Delete] {
            let request = || input(files(kind, &["/w/a"]), json!({"file_path": "/w/a"}));
            is(request(), Act::Files);
            for name in OF_AN_EDIT {
                let raw = json!({"file_path": "/w/a", name: "x"});
                let wanted = Unclear::UnknownField(name.into());
                unclear(input(request(), raw.clone()), wanted.clone());
                unclear(Facts { earlier_input: Some(raw), ..request() }, wanted);
            }
            unclear(Facts { changes: vec!["/w/a".into()], ..request() }, Unclear::MoreThanOne);
        }
        for name in OF_A_READ {
            let raw = json!({"file_path": "/w/a", name: 1});
            is(input(facts(ToolKind::Read), raw.clone()), Act::Files);
            for kind in [ToolKind::Edit, ToolKind::Delete] {
                unclear(input(facts(kind), raw.clone()), Unclear::UnknownField(name.into()));
            }
        }
        for request in [fetch("a"), input(facts(ToolKind::Search), json!({"pattern": "a"}))] {
            unclear(Facts { changes: vec!["/w/a".into()], ..request }, Unclear::MoreThanOne);
        }
    }

    /// A call's own terminal says what runs when no input does.
    #[test]
    fn a_terminals_command_counts_when_no_input_has_one() {
        let run = |directory: Option<&str>| Some(TerminalCommand { text: "make".into(), directory: directory.map(str::to_string) });
        is(Facts { terminal: run(None), ..facts(ToolKind::Execute) }, simple("make"));
        is(Facts { terminal: run(None), ..facts(ToolKind::Other) }, simple("make"));
        let there = Request::new(Facts { terminal: run(Some("/x")), ..facts(ToolKind::Execute) });
        assert_eq!((&there.json()["command"], &there.json()["directory"]), (&json!("make"), &json!("/x")));
        // An edit that runs something is more than an edit.
        let edit = input(files(ToolKind::Edit, &["/w/a"]), json!({"file_path": "/w/a"}));
        unclear(Facts { terminal: run(None), ..edit.clone() }, Unclear::UnknownField("file_path".into()));
        unclear(Facts { terminal: run(None), changes: vec!["/w/a".into()], ..facts(ToolKind::Edit) }, Unclear::MoreThanOne);
        unclear(Facts { terminal: run(None), ..input(edit, json!({"command": 1})) }, Unclear::NotRead);
    }

    /// Each act that a rule may allow has a closed list of fields, in the
    /// request and in what its call said before.
    #[test]
    fn a_field_that_no_capture_shows_leaves_every_act_unclear() {
        let read = || files(ToolKind::Read, &["/w/a"]);
        for (request, known, more) in [
            (command("ls"), json!({"command": "ls"}), &["cmd", "script", "argv", "path", "env"][..]),
            (read(), json!({"path": "/w/a", "offset": 1}), &["cmd", "commands", "command2", "destination", "pattern", "search_path"]),
            (files(ToolKind::Edit, &["/w/a"]), json!({"file_path": "/w/a"}), &["destination", "script", "edits", "cwd"]),
            (fetch("a"), json!({"url": "a", "prompt": "b"}), &["method", "body", "headers", "cmd", "path"]),
            (facts(ToolKind::Fetch), json!({"query": "a", "mode": "standard"}), &["url", "prompt", "method", "body", "path"]),
            (facts(ToolKind::Search), json!({"pattern": "a"}), &["search_path", "paths", "command2", "query", "--pre"]),
        ] {
            let request = Facts { raw_input: Some(known.clone()), ..request };
            assert!(Request::new(request.clone()).act().is_ok(), "{known}");
            for name in more {
                let mut with = known.clone();
                with[name] = json!("x");
                let wanted = Unclear::UnknownField((*name).into());
                unclear(Facts { raw_input: Some(with.clone()), ..request.clone() }, wanted.clone());
                unclear(Facts { earlier_input: Some(with), ..request.clone() }, wanted);
            }
        }
        for kind in [ToolKind::Think, ToolKind::Other] {
            unclear(input(facts(kind), json!({"query": "a"})), Unclear::NothingToGoBy);
        }
        // Two URLs, or none.
        unclear(Facts { earlier_input: Some(json!({"url": "b"})), ..fetch("a") }, Unclear::NothingToGoBy);
        unclear(input(facts(ToolKind::Fetch), json!({"prompt": "b"})), Unclear::NothingToGoBy);
        unclear(input(facts(ToolKind::Fetch), json!({"url": ["a"]})), Unclear::NothingToGoBy);
        unclear(input(facts(ToolKind::Fetch), json!({"query": ["a"]})), Unclear::NothingToGoBy);
        unclear(input(facts(ToolKind::Search), json!({"pattern": "a", "path": ["/x"]})), Unclear::UnknownField("path".into()));
    }

    #[test]
    fn a_search_of_the_web_is_not_a_fetch_of_a_page() {
        let web = |query: &str| input(facts(ToolKind::Fetch), json!({"query": query, "mode": "standard"}));
        is(web("rust"), Act::WebSearch);
        assert_eq!(Request::new(web("rust")).json()["kind"], "fetch");
        // The call says all that the request does, and nothing else.
        is(Facts { earlier_input: Some(json!({"query": "rust", "mode": "standard"})), ..web("rust") }, Act::WebSearch);
        for before in [json!({"query": "other"}), json!({"query": "rust", "mode": "extended"})] {
            unclear(Facts { earlier_input: Some(before), ..web("rust") }, Unclear::MoreThanOne);
        }
        let without_its_mode = input(facts(ToolKind::Fetch), json!({"query": "rust"}));
        unclear(Facts { earlier_input: Some(json!({"mode": "extended"})), ..without_its_mode }, Unclear::MoreThanOne);
        unclear(Facts { changes: vec!["/w/a".into()], ..web("rust") }, Unclear::MoreThanOne);
        // One in the request, and the other in its call.
        unclear(Facts { earlier_input: Some(json!({"url": "a"})), ..web("rust") }, Unclear::UnknownField("url".into()));
        unclear(Facts { earlier_input: Some(json!({"query": "rust"})), ..fetch("a") }, Unclear::UnknownField("url".into()));
        // A query is no path.
        for query in ["TCP / IP", "what does ~ mean", "// in rust", "~/.config/brindle"] {
            is(web(query), Act::WebSearch);
        }
    }

    /// A search shows what files hold, so one of a directory around Brindle's
    /// own is a person's, and one that says no place is of the session's.
    #[test]
    fn a_search_that_reaches_brindles_own_files_is_unclear() {
        let search = |raw: Value, cwd: &str| Facts { cwd: cwd.into(), ..input(facts(ToolKind::Search), raw) };
        for path in ["/home/u/.config/brindle", "/home/u/.config/brindle/config.toml", "/home/u/.config", "/home/u", "/", "~", ".."] {
            unclear(search(json!({"pattern": "a", "path": path}), "/home/u/w"), Unclear::OwnFiles);
        }
        for raw in [json!({"pattern": "a"}), json!({"pattern": "a", "path": null})] {
            is(search(raw.clone(), "/w"), Act::Search);
            for cwd in ["/home/u", "/home/u/.config", "/home/u/.config/brindle", "/"] {
                unclear(search(raw.clone(), cwd), Unclear::OwnFiles);
            }
        }
        unclear(search(json!({"pattern": "a", "path": ""}), "/home/u"), Unclear::PathInDoubt);
        // Links to the root, which a search follows.
        for path in ["/proc/self/root", "/proc/self/root/home", "/proc/1/cwd", "//proc/self/root", "/w/../proc/self/root", "/proc"] {
            unclear(search(json!({"pattern": "a", "path": path}), "/w"), Unclear::PathInDoubt);
        }
        unclear(search(json!({"pattern": "a"}), "/proc/self/root"), Unclear::PathInDoubt);
        // `Glob`'s pattern may be a whole path, with signs in any name.
        for pattern in [
            "/proc/self/root/**", "/proc/self/root/h*/u", "/proc/*/root/**", "/pro?/self/root/**", "/{proc,x}/self/root/**", "/[p]roc/self/**",
            "/w/../proc/self/root/**", "../proc/self/root/**", "x/../../proc/**", "*/../../proc/self/root/**",
            "/w/*/../../proc/self/root/**", "/w/{a,../proc}/self/**", "{/proc,/w}/self/root/**", "\\/proc/self/root/**",
            "{,x}/proc/self/root/**", "(|x)/proc/**", "@(/proc)/self/root/**", "?(x)/proc/**", "{.,x}./proc/**", "/w/.{.,x}/proc/**", "/w/\\.\\./proc/**",
            "{.,a/b}./proc/**", "..", "/w/[.][.]/proc/**", "a{b,\\}/proc/x}", "[{]a,/proc/self/root/**", "x{a[}],/proc/self/root/**}", "//proc/self/**", "/w//../x",
            "~", "~/.conf*/brindle/**", "$HOME/.conf?g/**", "/w/.*/proc/**", "/a*", "/*",
            // Brindle's own directories, with a sign in their names.
            "/home/u/.conf?g/brindle/*", "/home/u/.c*/brindle/*", "/home/u/.confi[g]/brindle/**", "/home/[u]/.conf?g/brindl?/**", "/home/u/*", "/*/u/.config/**",
        ] {
            let request = Request::new(search(json!({"pattern": pattern, "path": "/w"}), "/w"));
            assert!(matches!(request.act(), Err(Unclear::PathInDoubt | Unclear::OwnFiles)), "{pattern}: {:?}", request.act());
        }
        for pattern in ["*.rs", "**/*.rs", "src/**", "src/**/*.{ts,tsx}", "/w/src/**", "./src/*", "node_modules/@types/**", "a..b", "src/proc/*.rs", "/home/u/w/*.rs", "/w/src/a.rs"] {
            let request = Request::new(search(json!({"pattern": pattern, "path": "/w"}), "/w"));
            assert_eq!(request.act(), Ok(&Act::Search), "{pattern}");
        }
        for path in ["/w/", "/w/src", "src", "/home/u/w"] {
            is(search(json!({"pattern": "./src/**/*.rs", "path": path}), "/w"), Act::Search);
        }
        is(search(json!({"pattern": "src/**/*.rs"}), "/w"), Act::Search);
        // The text that `Grep` looks for is no path, and its `glob` only
        // narrows the path, which counts as it does for any search.
        let grep = |raw: Value, cwd: &str| Facts { pattern: PatternSaid::Text, ..search(raw, cwd) };
        for pattern in ["// TODO", "TODO|// x", "a / b", "(a/b)", "/proc/self", "~/.config/brindle", "fn \\w+\\(", "\\.\\./x", ".."] {
            is(grep(json!({"pattern": pattern, "path": "/w", "glob": "**/*.{ts,tsx}"}), "/w"), Act::Search);
            is(grep(json!({"pattern": pattern, "path": "C:\\w"}), "C:\\w"), Act::Search);
            unclear(grep(json!({"pattern": pattern, "path": "/home/u"}), "/w"), Unclear::OwnFiles);
            unclear(grep(json!({"pattern": pattern}), "/home/u"), Unclear::OwnFiles);
            unclear(grep(json!({"pattern": pattern, "path": "/proc/self/root"}), "/w"), Unclear::PathInDoubt);
        }
        // A link may lead to the home directory by another name, and the path
        // and the pattern may each have a part of it.
        for (path, pattern) in [
            ("/var/home", "u/.config/brindle/**"), ("/var/home", "*/.config/brindle/**"), ("/w", "/var/home/*/.config/brindle/**"),
            ("/var", "home/u/.c*/**"), ("/var/home/u", ".config/b*/*"), ("/var", "home/u/*"), ("/w", "**/.config/brindle/*"),
        ] {
            unclear(search(json!({"pattern": pattern, "path": path}), "/w"), Unclear::OwnFiles);
            unclear(search(json!({"pattern": "a", "glob": pattern, "path": path}), "/w"), Unclear::OwnFiles);
        }
        unclear(search(json!({"pattern": "home/u/.c*/**"}), "/var"), Unclear::OwnFiles);
        unclear(Facts { own: Vec::new(), ..search(json!({"pattern": "proc/self/root/**", "path": "/"}), "/w") }, Unclear::PathInDoubt);
        // A pattern is one text.
        for odd in [json!(["/home/u/.config/brindle/**"]), json!({"a": "/proc/self/root/**"}), json!(1)] {
            for pattern in [PatternSaid::Text, PatternSaid::MayBePaths] {
                let of = |raw: Value| Facts { pattern, ..search(raw, "/w") };
                unclear(of(json!({"pattern": odd, "path": "/w"})), Unclear::UnknownField("pattern".into()));
                unclear(of(json!({"pattern": "a", "glob": odd, "path": "/w"})), Unclear::UnknownField("glob".into()));
            }
        }
        // Another tool's `glob` may be all that says where it looks.
        unclear(search(json!({"pattern": "a", "path": "/w", "glob": "/home/u/.conf?g/**"}), "/w"), Unclear::OwnFiles);
        let windows = |pattern: &str| {
            let own = vec!["C:\\Users\\u\\AppData\\Roaming\\brindle".to_owned()];
            let request = Request::new(Facts { own, ..search(json!({"pattern": pattern, "path": "C:\\w"}), "C:\\w") });
            request.act().cloned().map_err(Clone::clone)
        };
        for pattern in ["C:\\Users\\u\\AppData\\Roam*\\brindle\\*", "C:/Users/u/AppDat?/**", "\\Users\\u\\App*\\**", "[C]:\\Users\\u\\App*\\**", "..\\Users\\u\\App*", "C:\\w\\*\\..\\..\\Users\\u\\App*",
            "{a,\\Users\\u\\App*\\**}", "C{:,x}/Users/u/App*", "C[:]/Users/u/App*", "C@(:)/Users/u/App*", "\\\\localhost\\C$\\U*\\**", "//localhost/C$/U*", "C:App*", "C:Users/App*", "%APPDATA%\\b*", "C:\\*", "C:\\Users\\*"] {
            assert!(matches!(windows(pattern), Err(Unclear::PathInDoubt | Unclear::OwnFiles)), "{pattern}: {:?}", windows(pattern));
        }
        for pattern in ["*.rs", "**/*.rs", "src\\*.rs", "src/**", "C:\\w\\src\\*.rs", "C:/w/**/*.{ts,tsx}"] {
            assert_eq!(windows(pattern), Ok(Act::Search), "{pattern}");
        }
        is(search(json!({"pattern": "a", "path": "/process"}), "/w"), Act::Search);
        is(search(json!({"pattern": "a", "path": "C:\\x"}), "C:\\w"), Act::Search);
        // It says another place.
        is(search(json!({"pattern": "a", "path": "/home/u/w"}), "/home/u"), Act::Search);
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
        // Its directory may be one from the session's.
        let from = |cwd: &str, directory: &str, text: &str| {
            Facts { cwd: cwd.into(), ..input(facts(ToolKind::Execute), json!({"command": text, "cwd": directory})) }
        };
        unclear(from("/home/u", ".config", "rm brindle/config.toml"), Unclear::OwnFiles);
        unclear(from("/home/u", ".config/brindle", "rm config.toml"), Unclear::OwnFiles);
        unclear(from("/home/u", "x", "rm -r ../.config"), Unclear::OwnFiles);
        unclear(from("/w", "/home/u/.config", "rm brindle/config.toml"), Unclear::OwnFiles);
        unclear(from("/w", "~/.config", "rm brindle/config.toml"), Unclear::OwnFiles);
        is(from("/home/u", "app", "go test ./..."), simple("go test ./..."));
        is(Facts { cwd: "/home/u/app".into(), ..command("go test ./...") }, simple("go test ./..."));
        // At home, a command may run, whatever its locations are.
        let home = Facts { cwd: "/home/u".into(), ..command("ls") };
        is(Facts { locations: files(ToolKind::Read, &["/home/u"]).locations, ..home }, simple("ls"));
        for text in ["~/.config/brindle/a", "/home/u/.config", "See /home/u/.config/x/../brindle"] {
            unclear(input(mcp("files", "read"), json!({"a": [{"b": text}]})), Unclear::OwnFiles);
        }
        unclear(fetch("file:///home/u/.config/brindle/a"), Unclear::OwnFiles);
        // Text about them in an edit of another file is no use of them.
        is(input(files(ToolKind::Edit, &["/w/a"]), json!({"content": "See ~/.config/brindle"})), Act::Files);
        let windows = |facts: Facts| Facts { cwd: "C:\\w".into(), own: vec!["C:\\Users\\u\\AppData\\Roaming\\brindle".into()], ..facts };
        unclear(windows(files(ToolKind::Edit, &["c:/users/U/appdata/roaming/Brindle/config.toml"])), Unclear::OwnFiles);
        unclear(windows(command("type %APPDATA%\\..\\roaming\\brindle\\a")), Unclear::OwnFiles);
        // A variable in the command's directory, in every spelling, and in
        // the directory of the terminal.
        let there = |text: &str, directory: &str| windows(input(facts(ToolKind::Execute), json!({"command": text, "cwd": directory})));
        for (text, directory) in [
            ("del config.toml", "%APPDATA%\\brindle"),
            ("del config.toml", "${env:APPDATA}\\brindle"),
            ("del brindle\\config.toml", "%APPDATA%"),
            ("del a", "%CD%"),
            ("del a", "%CD%\\.."),
            ("del a", "${X:-b}/roaming/brindle"),
        ] {
            unclear(there(text, directory), Unclear::OwnFiles);
            let terminal = Some(TerminalCommand { text: text.into(), directory: Some(directory.into()) });
            unclear(windows(Facts { terminal, ..facts(ToolKind::Execute) }), Unclear::OwnFiles);
        }
        is(there("make", "%APPDATA%\\a"), simple("make"));
        let at_config = |text: &str| input(facts(ToolKind::Execute), json!({"command": text, "cwd": "%USERPROFILE%\\.config"}));
        unclear(at_config("rm brindle/config.toml"), Unclear::OwnFiles);
        for text in ["type %CD%", "del %cd%\\brindle\\config.toml", "del %CD%\\..", "del %AB%\\brindle\\config.toml"] {
            unclear(windows(command(text)), Unclear::OwnFiles);
        }
    }

    #[test]
    fn a_request_offers_exactly_one_way_to_allow_it_once() {
        let with = |options: &[Offered]| Facts { options: options.to_vec(), ..command("ls") };
        let (yes, always) = (offered(OptionKind::AllowOnce, "yes"), offered(OptionKind::AllowAlways, "always"));
        let unsendable = Offered { kind: OptionKind::AllowOnce, id: None };
        for options in [&[][..], std::slice::from_ref(&always), &[yes.clone(), offered(OptionKind::AllowOnce, "also")], std::slice::from_ref(&unsendable), &[yes.clone(), unsendable.clone()]] {
            unclear(with(options), Unclear::NoAllowOnce);
        }
        // Two with one id can't be told apart, whichever they are.
        let same = |kind| offered(kind, "x");
        for options in [
            [same(OptionKind::AllowOnce), same(OptionKind::AllowAlways)],
            [same(OptionKind::AllowOnce), same(OptionKind::RejectOnce)],
        ] {
            unclear(with(&options), Unclear::OptionsShareAnId);
            assert_eq!(Request::new(with(&options)).reject_once(), None);
        }
        let others = [yes.clone(), same(OptionKind::AllowAlways), same(OptionKind::RejectAlways)];
        unclear(with(&others), Unclear::OptionsShareAnId);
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
            (Unclear::OwnFiles, "This request may reach Brindle's own files"),
            (Unclear::UnknownField("a".into()), "This request has a field that Brindle doesn't know, `a`"),
        ] {
            assert_eq!(reason.to_string(), words);
        }
    }
}
