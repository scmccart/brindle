//! What a filter gives for a value, in counted steps (OpenSpec change
//! `agents-permission-rules`, decision 1).
//!
//! A step is one part of a filter run once, one item of a list or an object
//! looked at, or up to 64 bytes of a text read or copied. All of the work and
//! all of the memory is paid for in steps, so a bound on them bounds both.
//! How deep [`give`] calls itself is bounded by the filter's own depth, which
//! reading it bounds; a value's depth doesn't matter, since [`same`] walks two
//! of them with a list of its own.

use std::cmp::Ordering;
use std::fmt;

use serde_json::{Number, Value};

use crate::command::{self, Runs};
use crate::filter::{Comparison, Filter, Function, Join, Node, Step};
use crate::parts::Joined;
use crate::path::{self, Place};
use crate::relative::{self, Base, Leads};
use crate::request;
use crate::shell::{self, Shell, Written};

/// The steps that all rules together have for one request. They take about
/// 2 ms, and 10 ms for the texts and searches that are slowest.
const REQUEST: usize = 200_000;

/// The bytes of a text that one step pays for.
const PIECE: usize = 64;

/// How often a path is paid for when it is taken apart into its names and
/// they are compared, which takes longer than reading a text through.
const WHOLE_PATH: usize = 12;

/// The steps that are left for a request. Every rule of the request takes
/// from the same ones.
#[derive(Debug)]
pub struct Steps {
    left: usize,
}

impl Steps {
    /// The steps for one request, all its rules together.
    pub fn for_request() -> Steps {
        Steps { left: REQUEST }
    }

    #[cfg(test)]
    pub(crate) fn of(left: usize) -> Steps {
        Steps { left }
    }

    /// How many are left. None are once a filter has run out of them, so no
    /// later one runs either.
    pub fn left(&self) -> usize {
        self.left
    }

    fn spend(&mut self, steps: usize) -> Result<(), Stop> {
        match self.left.checked_sub(steps) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => {
                self.left = 0;
                Err(Failure::OutOfSteps.into())
            }
        }
    }

    fn read(&mut self, bytes: usize) -> Result<(), Stop> {
        self.spend(bytes.div_ceil(PIECE))
    }
}

/// What a filter does with a value that the request doesn't have, such as the
/// command of an edit: a `null` that the filter doesn't write itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// For an `allow` rule. Whatever looks at a missing value, or at the items
    /// of a list with none, has no answer, so nothing that follows, such as
    /// `not`, can make a match of it. Two things are answered, since the
    /// filter says what it means by them: `==` and `!=` with a `null` that it
    /// writes, and `//`, which gives a value in its place. `runs` and `inside`
    /// have no answer when they are in doubt, either.
    ///
    /// So taking a field away from a request never makes a match of an
    /// `allow` rule that has neither of the two, but for one that looks at an
    /// object as a whole (`.[]`, `any`, `all`, `length`, and `==` of two), and
    /// for `directory`: a command without one runs in the session's.
    Strict,
    /// For a `deny` or an `ask` rule. A missing value is no text, so it passes
    /// no test of one, and a rule about commands doesn't fail on every edit.
    /// `any` and `all` of an empty list are what they are in jq. A test in
    /// doubt is `false`, and a filter with one that gives no `true` has no
    /// answer, so that the person is asked.
    Lenient,
}

/// What a filter gives for a request, when nothing in it is broken.
#[derive(Debug)]
pub enum Answer<'a> {
    /// Every value it gives, in order.
    Values(Vec<Output<'a>>),
    /// It has none for this request. In [`Mode::Lenient`] that is only so when
    /// a test was in doubt and no value is `true`: what a `deny` rule can't
    /// tell must not read as a plain no.
    Unanswered(Unanswered),
}

/// Why a filter that is fine has no answer for a request: it asks about
/// something else, or a test of it can't tell. Not a [`Failure`], so that
/// nobody is told of it as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unanswered {
    /// This test got a value that the request doesn't have, only in
    /// [`Mode::Strict`].
    Missing { part: &'static str },
    /// This test's answer is in doubt. Said as `false`, it would be `true`
    /// after a `not` in an `allow` rule, and nothing at all in a `deny` rule.
    InDoubt { part: &'static str },
}

impl fmt::Display for Unanswered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unanswered::Missing { part } => write!(f, "`{part}` tested something that the request doesn't have"),
            Unanswered::InDoubt { part } => write!(f, "`{part}` isn't sure about this request"),
        }
    }
}

/// What stops a filter while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stop {
    Unanswered(Unanswered),
    Failed(Failure),
}

impl From<Unanswered> for Stop {
    fn from(unanswered: Unanswered) -> Stop {
        Stop::Unanswered(unanswered)
    }
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Stop {
        Stop::Failed(failure)
    }
}

/// What is wrong with a filter, or with running it, whatever its rule decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The request's steps ran out.
    OutOfSteps,
    /// A part of the filter got a value it does nothing with.
    WrongKind { part: &'static str, got: Kind },
    /// Two values that have no order.
    NoOrder(Kind, Kind),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::OutOfSteps => write!(f, "the rules took too many steps for one request"),
            Failure::WrongKind { part, got } => write!(f, "`{part}` can't be used on {}", got.named()),
            Failure::NoOrder(left, right) => {
                write!(f, "{} and {} can't be put in order", left.named(), right.named())
            }
        }
    }
}

/// What kind of value one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Null,
    Boolean,
    Number,
    Text,
    List,
    Object,
}

impl Kind {
    fn of(value: &Value) -> Kind {
        match value {
            Value::Null => Kind::Null,
            Value::Bool(_) => Kind::Boolean,
            Value::Number(_) => Kind::Number,
            Value::String(_) => Kind::Text,
            Value::Array(_) => Kind::List,
            Value::Object(_) => Kind::Object,
        }
    }

    /// The word that jq's `type` gives.
    fn word(self) -> &'static str {
        match self {
            Kind::Null => "null",
            Kind::Boolean => "boolean",
            Kind::Number => "number",
            Kind::Text => "string",
            Kind::List => "array",
            Kind::Object => "object",
        }
    }

    fn named(self) -> &'static str {
        match self {
            Kind::Null => "null",
            Kind::Boolean => "true or false",
            Kind::Number => "a number",
            Kind::Text => "a text",
            Kind::List => "a list",
            Kind::Object => "an object",
        }
    }
}

/// One value that a filter gave.
#[derive(Debug)]
pub struct Output<'a>(Held<'a>);

#[derive(Debug)]
enum Held<'a> {
    /// A part of the request.
    Given(&'a Value),
    /// One that the filter writes: null, a boolean, a number, or a text.
    Written(&'a Value),
    /// One that running it made: null, a boolean, a number, or a text, never
    /// a list or an object. So a value with parts is never copied.
    Made(Value),
}

impl<'a> Output<'a> {
    /// Whether this is `true`, the one value by which a rule matches. No
    /// other counts, however true jq takes it to be.
    pub fn is_true(&self) -> bool {
        *self.value() == Value::Bool(true)
    }

    fn given(value: &'a Value) -> Output<'a> {
        Output(Held::Given(value))
    }

    fn made(value: impl Into<Value>) -> Output<'a> {
        Output(Held::Made(value.into()))
    }

    fn value(&self) -> &Value {
        match &self.0 {
            Held::Given(value) | Held::Written(value) => value,
            Held::Made(value) => value,
        }
    }

    fn is_written_null(&self) -> bool {
        matches!(self.0, Held::Written(Value::Null))
    }

    /// Whether this is a value that the request doesn't have.
    fn is_missing(&self) -> bool {
        self.kind() == Kind::Null && !self.is_written_null()
    }

    /// Fails for a missing value in [`Mode::Strict`], where `part` looks at it.
    fn present(&self, part: &'static str, mode: Mode) -> Result<(), Stop> {
        match mode {
            Mode::Strict if self.is_missing() => Err(Unanswered::Missing { part }.into()),
            Mode::Strict | Mode::Lenient => Ok(()),
        }
    }

    fn kind(&self) -> Kind {
        Kind::of(self.value())
    }

    /// Whether jq takes this for true: all but `null` and `false`.
    fn holds(&self) -> bool {
        !matches!(self.value(), Value::Null | Value::Bool(false))
    }

    /// The text that the test `part` looks at, or `None` for null, which passes
    /// no test of a text. In [`Mode::Strict`], null fails.
    fn tested(&self, part: &'static str, mode: Mode) -> Result<Option<&str>, Stop> {
        tested(self.value(), part, mode)
    }

    /// The items of the list or the values of the object that this is.
    fn items(&self, part: &'static str) -> Result<Box<dyn Iterator<Item = &'a Value> + 'a>, Stop> {
        match self.0 {
            Held::Given(Value::Array(items)) => Ok(Box::new(items.iter())),
            Held::Given(Value::Object(fields)) => Ok(Box::new(fields.values())),
            Held::Given(_) | Held::Written(_) | Held::Made(_) => self.wrong(part),
        }
    }

    fn wrong<T>(&self, part: &'static str) -> Result<T, Stop> {
        Err(Failure::WrongKind { part, got: self.kind() }.into())
    }

    fn copy(&self, steps: &mut Steps) -> Result<Output<'a>, Stop> {
        match &self.0 {
            Held::Given(value) => Ok(Output::given(value)),
            Held::Written(value) => Ok(Output(Held::Written(value))),
            Held::Made(value) => {
                if let Value::String(text) = value {
                    steps.read(text.len())?;
                }
                Ok(Output::made(value.clone()))
            }
        }
    }
}

/// The text that a test of one looks at: see [`Output::tested`].
fn tested<'v>(value: &'v Value, part: &'static str, mode: Mode) -> Result<Option<&'v str>, Stop> {
    match (value, mode) {
        (Value::String(text), _) => Ok(Some(text)),
        (Value::Null, Mode::Lenient) => Ok(None),
        (Value::Null, Mode::Strict) => Err(Unanswered::Missing { part }.into()),
        (Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_), _) => {
            Err(Failure::WrongKind { part, got: Kind::of(value) }.into())
        }
    }
}

/// What a filter is run on: a request, or a part of its command, and what is
/// known of it beside that.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen<'a> {
    /// The object that the filter starts from.
    pub(crate) request: &'a Value,
    /// What it sees in place of the request's own command, if anything.
    pub(crate) part: Option<Shown<'a>>,
    pub(crate) form: Form<'a>,
    pub(crate) written: Written,
    /// The directories beside the session's that `runs` takes for it.
    pub(crate) worktrees: &'a [String],
}

impl<'a> Seen<'a> {
    /// The same for a part of the command, which runs in `directory`.
    pub(crate) fn of_a_part(self, command: &'a Value, directory: Directory<'a>) -> Seen<'a> {
        Seen { part: Some(Shown { command, directory }), form: Form::One, ..self }
    }
}

/// A command that is only a part of what the request's fields hold: a part of
/// a joined one, or what is in Codex's wrapper.
///
/// An `allow` rule gets no answer for a field that may hold all of it, `title`
/// and `rawInput`, and none for the request as a whole. A `null` in their
/// place would be one: `.rawInput.run_in_background == null` would allow a
/// part of a request that has that field.
///
/// The other rules see all that the request has, and have to find a part as
/// they would find it alone. So `.rawInput.command | startswith("rm")` gets the
/// part there too. What the title of a part alone would be isn't known, and a
/// look at it is in doubt.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shown<'a> {
    pub(crate) command: &'a Value,
    pub(crate) directory: Directory<'a>,
}

/// The directory that a part runs in, for a filter.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Directory<'a> {
    AsSent,
    There(&'a Value),
    /// A look at it has no answer, and `runs` is in doubt.
    Unknown,
}

/// What `runs` makes of the command.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Form<'a> {
    /// It is simple, or else in doubt.
    One,
    /// All of a command whose parts are known.
    Divided(&'a Joined),
    /// Codex's wrapper. What it holds is looked at by itself.
    Wrapper,
}

/// What every part of a filter has while it runs.
struct Run<'a, 's> {
    /// What the filter runs on. `runs` and `mentions` look at it, whatever is
    /// before them in a pipe.
    seen: Seen<'a>,
    mode: Mode,
    steps: &'s mut Steps,
    /// The first test that couldn't tell, in [`Mode::Lenient`].
    doubt: Option<Unanswered>,
}

impl<'a> Run<'a, '_> {
    fn spend(&mut self, steps: usize) -> Result<(), Stop> {
        self.steps.spend(steps)
    }

    fn read(&mut self, bytes: usize) -> Result<(), Stop> {
        self.steps.read(bytes)
    }

    /// Whether `value` is all of the request, where that isn't all there is to
    /// see ([`Shown`]).
    fn is_all_of_a_part(&self, value: &Output<'_>) -> bool {
        matches!(value.0, Held::Given(value) if std::ptr::eq(value, self.seen.request)) && self.seen.part.is_some()
    }

    /// The items of `value`, as [`Output::items`] gives them, with what is
    /// shown in place of some of them.
    fn items(&mut self, value: &Output<'a>, part: &'static str) -> Result<Box<dyn Iterator<Item = &'a Value> + 'a>, Stop> {
        let Held::Given(Value::Object(fields)) = value.0 else {
            return value.items(part);
        };
        if self.seen.part.is_none() {
            return value.items(part);
        }
        if self.mode == Mode::Strict && self.is_all_of_a_part(value) {
            return Err(Unanswered::InDoubt { part }.into());
        }
        self.spend(fields.len())?;
        let mut shown = Vec::new();
        for (name, held) in fields {
            shown.push(self.shown(value, name)?.unwrap_or(held));
        }
        Ok(Box::new(shown.into_iter()))
    }

    /// What `.name` of `value` gives, when that is something else than what
    /// `value` holds.
    fn shown(&mut self, value: &Output<'a>, name: &str) -> Result<Option<&'a Value>, Stop> {
        let Some(part) = self.seen.part else {
            return Ok(None);
        };
        let Held::Given(held) = value.0 else {
            return Ok(None);
        };
        if std::ptr::eq(held, self.seen.request) {
            // What is in the wrapper is all that the request asks for, and its
            // title is about that.
            let is_all = held.get("command").is_some_and(|command| std::ptr::eq(command, part.command));
            return match (name, self.mode) {
                ("command", _) => Ok(Some(part.command)),
                ("directory", _) => self.directory(".directory"),
                ("title", Mode::Lenient) if is_all => Ok(None),
                // Of a part alone, the agent would have said another one.
                ("title", Mode::Strict | Mode::Lenient) => self.in_doubt(".title").map(|_| None),
                ("rawInput", Mode::Strict) => self.in_doubt(".rawInput").map(|_| None),
                _ => Ok(None),
            };
        }
        // An `allow` rule never gets here.
        if !self.seen.request.get("rawInput").is_some_and(|input| std::ptr::eq(held, input)) {
            return Ok(None);
        }
        match name {
            // An agent may leave out the directory where it is the session's,
            // and would have named another one.
            request::DIRECTORY => self.directory(".cwd"),
            _ if request::COMMAND.contains(&name) => Ok(held.get(name).filter(|command| command.is_string()).map(|_| part.command)),
            _ => Ok(None),
        }
    }

    /// The directory of a part, when it isn't the request's, for a look at it
    /// by `part`.
    fn directory(&mut self, part: &'static str) -> Result<Option<&'a Value>, Stop> {
        match self.seen.part.map(|part| part.directory) {
            Some(Directory::There(directory)) => Ok(Some(directory)),
            Some(Directory::Unknown) => self.in_doubt(part).map(|_| None),
            Some(Directory::AsSent) | None => Ok(None),
        }
    }

    /// The command that is looked at, for the test `part`.
    fn command(&self, part: &'static str) -> Result<Option<&'a str>, Stop> {
        let command = self.seen.part.map(|part| part.command).or_else(|| self.seen.request.get("command"));
        tested(command.unwrap_or(&Value::Null), part, self.mode)
    }

    /// What `runs` makes of `command`, wherever it runs.
    fn runs(&mut self, command: &str, words: &[String]) -> Result<Runs, Stop> {
        let Seen { written, form, .. } = self.seen;
        // Character by character, a list of the words, and each of them looked
        // for, which takes longer than a search. On Windows, each may be a path
        // in another form.
        let each = if written.on_windows { WHOLE_PATH } else { 1 };
        let mut of_one = |command: &str| {
            self.read((16 + words.len() * each) * command.len())?;
            Ok(command::runs(command, words, written))
        };
        match form {
            Form::One => of_one(command),
            Form::Divided(joined) => {
                let mut all = Runs::No;
                for part in joined.each() {
                    match of_one(part.text())? {
                        Runs::Yes => return Ok(Runs::Yes),
                        Runs::InDoubt => all = Runs::InDoubt,
                        Runs::No => {}
                    }
                }
                Ok(all)
            }
            Form::Wrapper => {
                let is_about_it = words.first().is_some_and(|word| command::program_name(word).eq_ignore_ascii_case(shell::WRAPPER));
                Ok(if is_about_it { Runs::InDoubt } else { Runs::No })
            }
        }
    }

    /// What `mentions` says of `command`. It looks again with `/` for each `\`:
    /// `a/b` may be `a\b`, and may not, so an `allow` rule gets no answer when
    /// only the second look finds it. The third, for the relative paths in the
    /// command as they are seen from where it runs, is the same for it.
    fn mentions(&mut self, command: &str, word: &str) -> Result<bool, Stop> {
        const PART: &str = "mentions";
        if self.is_found_in(command, word)? {
            return Ok(true);
        }
        let other = (command::with_one_divider(command), command::with_one_divider(word));
        let (other_command, other_word) = (other.0.as_deref().unwrap_or(command), other.1.as_deref().unwrap_or(word));
        let is_found = other != (None, None) && self.is_found_in(other_command, other_word)?;
        let leads = if is_found { Leads::There } else { self.leads_to(command, other_word)? };
        match (leads, self.mode) {
            (Leads::There, Mode::Lenient) => Ok(true),
            (Leads::There, Mode::Strict) | (Leads::InDoubt, _) => self.in_doubt(PART),
            (Leads::Elsewhere, Mode::Strict | Mode::Lenient) => Ok(false),
        }
    }

    /// What the relative paths in `command` say of `word`. A command that isn't
    /// one simple one says nothing: its parts are looked at by themselves, and
    /// where it has none, only a rule that names all of it can allow it.
    fn leads_to(&mut self, command: &str, word: &str) -> Result<Leads, Stop> {
        let Seen { request, part, form, written, .. } = self.seen;
        let is_one = match form {
            Form::One => true,
            Form::Divided(_) | Form::Wrapper => false,
        };
        // Any other word can't reach from a directory into a path.
        if !is_one || !word.contains('/') {
            return Ok(Leads::Elsewhere);
        }
        let text = |name| request.get(name).and_then(Value::as_str);
        let directory = match part.map(|part| part.directory) {
            Some(Directory::Unknown) => None,
            Some(Directory::There(directory)) => Some(directory.as_str()),
            Some(Directory::AsSent) | None => Some(text("directory")),
        };
        let base = match (directory, text("cwd")) {
            (None, _) => Base::Unknown,
            (Some(directory), Some(cwd)) => {
                self.read(WHOLE_PATH * (directory.map_or(0, str::len) + cwd.len()))?;
                Base::of(directory, cwd, written.paths())
            }
            // No request is without one.
            (Some(_), None) => return Ok(Leads::Elsewhere),
        };
        relative::leads_to(command, word, &base, written, |bytes| self.spend(1 + bytes.div_ceil(PIECE)))
    }

    fn is_found_in(&mut self, command: &str, word: &str) -> Result<bool, Stop> {
        // Once to make it small, and once to look through it. What isn't ASCII
        // takes longer, and so does each start of a search, which reads the
        // word first.
        self.read(command.len() * if command.is_ascii() { 2 } else { 10 })?;
        let pay = || self.spend(8 + word.len().div_ceil(8));
        command::mentions(&command::lower(command), word, pay)
    }

    /// Whether the command runs in the session's directory or below it, in one
    /// of its repository's worktrees, or doesn't say where. Both modes take a
    /// missing directory for that.
    fn is_in_session(&mut self) -> Result<bool, Stop> {
        let Seen { request, part, written, worktrees, .. } = self.seen;
        let directory = match part.map(|part| part.directory) {
            Some(Directory::Unknown) => return Ok(false),
            Some(Directory::There(directory)) => directory,
            Some(Directory::AsSent) | None => request.get("directory").unwrap_or(&Value::Null),
        };
        let text = |value| tested(value, "runs", Mode::Lenient);
        let Some(directory) = text(directory)? else {
            return Ok(true);
        };
        let cwd = text(request.get("cwd").unwrap_or(&Value::Null))?.unwrap_or_default();
        self.read(WHOLE_PATH * (directory.len() + cwd.len()))?;
        if path::is_at_or_below(directory, cwd, written.paths()) {
            return Ok(true);
        }
        for worktree in worktrees {
            self.read(WHOLE_PATH * (directory.len() + worktree.len()))?;
            if path::is_openly_in(directory, worktree, written.paths()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether every path that the request names, and there is one, is below
    /// `directory`, with no hidden name on the way.
    ///
    /// **Symbolic links aren't followed**, since rules read no disk: a path
    /// through a link in the directory counts as inside, wherever the link
    /// goes ([`path`]).
    ///
    /// In [`Mode::Strict`] only a plain yes or no is an answer: all of them
    /// below it, or all of them elsewhere. Otherwise `not` would allow an edit
    /// of `/w/a/../secret`, or of two files of which one is in the directory.
    fn is_inside(&mut self, directory: &str) -> Result<bool, Stop> {
        const PART: &str = "inside";
        let (request, mode) = (self.seen.request, self.mode);
        let field = |name| request.get(name).unwrap_or(&Value::Null);
        let paths = match field("paths") {
            Value::Array(paths) => paths.as_slice(),
            Value::Null => &[],
            other @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
                return Err(Failure::WrongKind { part: PART, got: Kind::of(other) }.into());
            }
        };
        if paths.is_empty() {
            return tested(&Value::Null, PART, mode).map(|_| false);
        }
        let Some(cwd) = tested(field("cwd"), PART, mode)? else {
            return Ok(false);
        };
        let (mut below, mut elsewhere) = (0, 0);
        for path in paths {
            let Value::String(path) = path else {
                return Err(Failure::WrongKind { part: PART, got: Kind::of(path) }.into());
            };
            self.spend(1)?;
            self.read(WHOLE_PATH * (path.len() + directory.len() + cwd.len()))?;
            match path::place(path, directory, cwd) {
                Place::Below => below += 1,
                Place::Elsewhere => elsewhere += 1,
                Place::Same | Place::Hidden | Place::Doubtful => {}
            }
        }
        if below == paths.len() {
            Ok(true)
        } else if elsewhere == paths.len() {
            Ok(false)
        } else {
            self.in_doubt(PART)
        }
    }

    /// The answer of the test `part` that can't tell. In [`Mode::Lenient`] the
    /// filter goes on with `false`, and [`Filter::run`] knows of the doubt.
    fn in_doubt(&mut self, part: &'static str) -> Result<bool, Stop> {
        let doubt = Unanswered::InDoubt { part };
        match self.mode {
            Mode::Strict => Err(doubt.into()),
            Mode::Lenient => {
                self.doubt.get_or_insert(doubt);
                Ok(false)
            }
        }
    }
}

impl Filter {
    /// Every value this gives for `request`, in order, or why it gives none.
    /// The request is the JSON object that rules see (the change's decision
    /// 6). `steps` are the request's, shared by all its rules.
    ///
    /// It knows of the request only what is in the object. What else there is
    /// to a command, [`crate::decide`] knows.
    pub fn run<'a>(&'a self, request: &'a Value, mode: Mode, steps: &mut Steps) -> Result<Answer<'a>, Failure> {
        let cwd = request.get("cwd").and_then(Value::as_str).unwrap_or_default();
        let written = Written::of(Shell::Unknown, cwd);
        self.run_on(Seen { request, part: None, form: Form::One, written, worktrees: &[] }, mode, steps)
    }

    /// The same for what `seen` says.
    pub(crate) fn run_on<'a>(&'a self, seen: Seen<'a>, mode: Mode, steps: &mut Steps) -> Result<Answer<'a>, Failure> {
        // One doubt is enough: which test it was in doesn't matter.
        let mut run = Run { seen, mode, steps, doubt: None };
        match (all_of(&self.0, &Output::given(seen.request), &mut run), run.doubt) {
            (Ok(outputs), Some(doubt)) if !outputs.iter().any(Output::is_true) => Ok(Answer::Unanswered(doubt)),
            (Ok(outputs), _) => Ok(Answer::Values(outputs)),
            (Err(Stop::Unanswered(unanswered)), _) => Ok(Answer::Unanswered(unanswered)),
            (Err(Stop::Failed(failure)), _) => Err(failure),
        }
    }
}

fn all_of<'a>(node: &'a Node, input: &Output<'a>, run: &mut Run<'a, '_>) -> Result<Vec<Output<'a>>, Stop> {
    let mut out = Vec::new();
    give(node, input, run, &mut out)?;
    Ok(out)
}

/// Puts what `node` gives for `input` after what is in `out`. It calls itself
/// for the parts of `node`, so what each part needs is in a function of its
/// own, off the stack while the next one runs.
fn give<'a>(node: &'a Node, input: &Output<'a>, run: &mut Run<'a, '_>, out: &mut Vec<Output<'a>>) -> Result<(), Stop> {
    run.spend(1)?;
    match node {
        Node::Input => {
            let copy = input.copy(run.steps)?;
            out.push(copy);
            Ok(())
        }
        Node::Literal(value) => {
            out.push(Output(Held::Written(value)));
            Ok(())
        }
        Node::At(from, path) => {
            let from = all_of(from, input, run)?;
            follow_all(path, from, run, out)
        }
        Node::Join(left, Join::Comma, right) => {
            give(left, input, run, out)?;
            give(right, input, run, out)
        }
        Node::Join(left, Join::Pipe, right) => {
            for value in all_of(left, input, run)? {
                give(right, &value, run, out)?;
            }
            Ok(())
        }
        Node::Join(left, Join::Alternative, right) => {
            if !keep_holding(all_of(left, input, run)?, run, out)? {
                give(right, input, run, out)?;
            }
            Ok(())
        }
        Node::Join(left, Join::And, right) => logic(left, right, true, input, run, out),
        Node::Join(left, Join::Or, right) => logic(left, right, false, input, run, out),
        Node::Compare(left, comparison, right) => {
            let left = all_of(left, input, run)?;
            let right = all_of(right, input, run)?;
            compare_all(&left, *comparison, &right, run, out)
        }
        Node::Call(Function::Any(filter)) => some(filter, "any", true, input, run, out),
        Node::Call(Function::All(filter)) => some(filter, "all", false, input, run, out),
        Node::Call(Function::Inside(directory)) => inside(directory, run, out),
        Node::Call(
            function @ (Function::Not
            | Function::Type
            | Function::Length
            | Function::Downcase
            | Function::StartsWith(_)
            | Function::EndsWith(_)
            | Function::Contains(_)
            | Function::Runs(_)
            | Function::Mentions(_)),
        ) => {
            let value = plain(function, input, run)?;
            out.push(value);
            Ok(())
        }
    }
}

fn follow_all<'a>(
    path: &[Step],
    from: Vec<Output<'a>>,
    run: &mut Run<'a, '_>,
    out: &mut Vec<Output<'a>>,
) -> Result<(), Stop> {
    let mut now = from;
    for step in path {
        let mut next = Vec::new();
        for value in &now {
            follow(step, value, run, &mut next)?;
        }
        now = next;
    }
    out.append(&mut now);
    Ok(())
}

fn follow<'a>(step: &Step, value: &Output<'a>, run: &mut Run<'a, '_>, out: &mut Vec<Output<'a>>) -> Result<(), Stop> {
    run.spend(1)?;
    let found = match step {
        Step::Each => {
            value.present(".[]", run.mode)?;
            let before = out.len();
            for item in run.items(value, ".[]")? {
                run.spend(1)?;
                out.push(Output::given(item));
            }
            // What the filter says of each would be left out of its answer.
            return match run.mode {
                Mode::Strict if out.len() == before => Err(Unanswered::Missing { part: ".[]" }.into()),
                Mode::Strict | Mode::Lenient => Ok(()),
            };
        }
        Step::Key(name) => {
            run.read(name.len())?;
            if let Some(shown) = run.shown(value, name)? {
                out.push(Output::given(shown));
                return Ok(());
            }
            match value.0 {
                Held::Given(Value::Object(fields)) => fields.get(name),
                Held::Given(Value::Null) | Held::Written(Value::Null) | Held::Made(Value::Null) => None,
                Held::Given(_) | Held::Written(_) | Held::Made(_) => return value.wrong(".name"),
            }
        }
        Step::Index(index) => match value.0 {
            Held::Given(Value::Array(items)) => usize::try_from(*index).ok().and_then(|index| items.get(index)),
            Held::Given(Value::Null) | Held::Written(Value::Null) | Held::Made(Value::Null) => None,
            Held::Given(_) | Held::Written(_) | Held::Made(_) => return value.wrong(".[0]"),
        },
    };
    out.push(found.map_or(Output::made(Value::Null), Output::given));
    Ok(())
}

/// Moves what holds of `values` to `out`, and says whether anything did.
fn keep_holding<'a>(values: Vec<Output<'a>>, run: &mut Run<'a, '_>, out: &mut Vec<Output<'a>>) -> Result<bool, Stop> {
    run.spend(values.len())?;
    let before = out.len();
    out.extend(values.into_iter().filter(Output::holds));
    Ok(out.len() > before)
}

/// `and` when `goes_on` is true, else `or`: the right side is run for each
/// value of the left that doesn't settle it.
fn logic<'a>(
    left: &'a Node,
    right: &'a Node,
    goes_on: bool,
    input: &Output<'a>,
    run: &mut Run<'a, '_>,
    out: &mut Vec<Output<'a>>,
) -> Result<(), Stop> {
    let part = if goes_on { "and" } else { "or" };
    for value in all_of(left, input, run)? {
        run.spend(1)?;
        value.present(part, run.mode)?;
        if value.holds() != goes_on {
            out.push(Output::made(!goes_on));
            continue;
        }
        let first = out.len();
        give(right, input, run, out)?;
        run.spend(out.len() - first)?;
        for value in &mut out[first..] {
            value.present(part, run.mode)?;
            *value = Output::made(value.holds());
        }
    }
    Ok(())
}

/// `any` when `wanted` is true, else `all`: whether some item's filter gives a
/// value that settles it, and if so no later item is looked at. In
/// [`Mode::Strict`], nothing settles it where there is no item, so the answer
/// isn't one, whatever is made of it further on.
fn some<'a>(
    filter: &'a Node,
    part: &'static str,
    wanted: bool,
    input: &Output<'a>,
    run: &mut Run<'a, '_>,
    out: &mut Vec<Output<'a>>,
) -> Result<(), Stop> {
    input.present(part, run.mode)?;
    let mut looked_at_none = true;
    for item in run.items(input, part)? {
        looked_at_none = false;
        run.spend(1)?;
        if settles(all_of(filter, &Output::given(item), run)?, part, wanted, run.mode)? {
            out.push(Output::made(wanted));
            return Ok(());
        }
    }
    match run.mode {
        Mode::Strict if looked_at_none => Err(Unanswered::Missing { part }.into()),
        Mode::Strict | Mode::Lenient => {
            out.push(Output::made(!wanted));
            Ok(())
        }
    }
}

/// Whether one of an item's `values` settles `any` or `all`.
fn settles(values: Vec<Output<'_>>, part: &'static str, wanted: bool, mode: Mode) -> Result<bool, Stop> {
    for value in &values {
        value.present(part, mode)?;
    }
    Ok(values.iter().any(|value| value.holds() == wanted))
}

/// `inside`, for each directory that its filter gives for the request.
fn inside<'a>(directory: &'a Node, run: &mut Run<'a, '_>, out: &mut Vec<Output<'a>>) -> Result<(), Stop> {
    for directory in all_of(directory, &Output::given(run.seen.request), run)? {
        let is_inside = match directory.tested("inside", run.mode)? {
            Some(directory) => run.is_inside(directory)?,
            None => false,
        };
        out.push(Output::made(is_inside));
    }
    Ok(())
}

/// The functions that run no filter.
fn plain<'a>(function: &Function, input: &Output<'a>, run: &mut Run<'a, '_>) -> Result<Output<'a>, Stop> {
    match function {
        Function::Not => input.present("not", run.mode)?,
        Function::Type => input.present("type", run.mode)?,
        Function::Length => input.present("length", run.mode)?,
        Function::Downcase => input.present("ascii_downcase", run.mode)?,
        // These look for themselves, or at the request.
        Function::StartsWith(_)
        | Function::EndsWith(_)
        | Function::Contains(_)
        | Function::Runs(_)
        | Function::Mentions(_)
        | Function::Any(_)
        | Function::All(_)
        | Function::Inside(_) => {}
    }
    match function {
        Function::Not => Ok(Output::made(!input.holds())),
        Function::Type => Ok(Output::made(input.kind().word())),
        Function::Length => length(input, run.steps).map(Output::made),
        Function::Downcase => match input.value() {
            Value::String(text) => {
                run.read(text.len())?;
                Ok(Output::made(text.to_ascii_lowercase()))
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                input.wrong("ascii_downcase")
            }
        },
        Function::StartsWith(start) => match input.tested("startswith", run.mode)? {
            Some(text) => {
                run.read(start.len().min(text.len()))?;
                Ok(Output::made(text.starts_with(start)))
            }
            None => Ok(Output::made(false)),
        },
        Function::EndsWith(end) => match input.tested("endswith", run.mode)? {
            Some(text) => {
                run.read(end.len().min(text.len()))?;
                Ok(Output::made(text.ends_with(end)))
            }
            None => Ok(Output::made(false)),
        },
        Function::Contains(part) => match input.tested("contains", run.mode)? {
            Some(text) => {
                run.read(part.len() + text.len())?;
                Ok(Output::made(text.contains(part)))
            }
            None => Ok(Output::made(false)),
        },
        Function::Runs(words) => match run.command("runs")? {
            Some(command) => match run.runs(command, words)? {
                Runs::Yes if run.is_in_session()? => Ok(Output::made(true)),
                Runs::Yes | Runs::InDoubt => run.in_doubt("runs").map(Output::made),
                Runs::No => Ok(Output::made(false)),
            },
            None => Ok(Output::made(false)),
        },
        Function::Mentions(word) => match run.command("mentions")? {
            Some(command) => run.mentions(command, word).map(Output::made),
            None => Ok(Output::made(false)),
        },
        // `give` runs these.
        Function::Any(_) => input.wrong("any"),
        Function::All(_) => input.wrong("all"),
        Function::Inside(_) => input.wrong("inside"),
    }
}

fn length(input: &Output<'_>, steps: &mut Steps) -> Result<usize, Stop> {
    match input.value() {
        Value::Null => Ok(0),
        Value::String(text) => {
            steps.read(text.len())?;
            Ok(text.chars().count())
        }
        Value::Array(items) => Ok(items.len()),
        Value::Object(fields) => Ok(fields.len()),
        Value::Bool(_) | Value::Number(_) => input.wrong("length"),
    }
}

fn compare_all<'a>(
    left: &[Output<'a>],
    comparison: Comparison,
    right: &[Output<'a>],
    run: &mut Run<'a, '_>,
    out: &mut Vec<Output<'a>>,
) -> Result<(), Stop> {
    for right in right {
        for left in left {
            if run.mode == Mode::Strict && (run.is_all_of_a_part(left) || run.is_all_of_a_part(right)) {
                return Err(Unanswered::InDoubt { part: "==" }.into());
            }
            answered(left, comparison, right, run.mode)?;
            let (left, right, steps) = (left.value(), right.value(), &mut *run.steps);
            let holds = match comparison {
                Comparison::Equal => same(left, right, steps)?,
                Comparison::NotEqual => !same(left, right, steps)?,
                Comparison::Less => order(left, right, steps)?.is_lt(),
                Comparison::LessOrEqual => order(left, right, steps)?.is_le(),
                Comparison::Greater => order(left, right, steps)?.is_gt(),
                Comparison::GreaterOrEqual => order(left, right, steps)?.is_ge(),
            };
            out.push(Output::made(holds));
        }
    }
    Ok(())
}

/// Has no answer in [`Mode::Strict`] when a side is missing, whatever the
/// other one is, but for `==` and `!=` with a `null` that the filter writes:
/// then the question is whether it is missing.
fn answered(left: &Output<'_>, comparison: Comparison, right: &Output<'_>, mode: Mode) -> Result<(), Stop> {
    let (part, asks) = match comparison {
        Comparison::Equal => ("==", true),
        Comparison::NotEqual => ("!=", true),
        Comparison::Less => ("<", false),
        Comparison::LessOrEqual => ("<=", false),
        Comparison::Greater => (">", false),
        Comparison::GreaterOrEqual => (">=", false),
    };
    if asks && (left.is_written_null() || right.is_written_null()) {
        return Ok(());
    }
    left.present(part, mode)?;
    right.present(part, mode)
}

/// Whether two values are the same, whatever is in them.
fn same(left: &Value, right: &Value, steps: &mut Steps) -> Result<bool, Stop> {
    let mut pairs = vec![(left, right)];
    while let Some((left, right)) = pairs.pop() {
        steps.spend(1)?;
        let same = match (left, right) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(left), Value::Bool(right)) => left == right,
            (Value::Number(left), Value::Number(right)) => number_order(left, right) == Some(Ordering::Equal),
            (Value::String(left), Value::String(right)) => {
                left.len() == right.len() && {
                    steps.read(left.len())?;
                    left == right
                }
            }
            (Value::Array(left), Value::Array(right)) => {
                left.len() == right.len() && {
                    steps.spend(left.len())?;
                    pairs.extend(left.iter().zip(right));
                    true
                }
            }
            (Value::Object(left), Value::Object(right)) => {
                left.len() == right.len() && {
                    let mut named = true;
                    for (name, value) in left {
                        steps.spend(1)?;
                        steps.read(name.len())?;
                        match right.get(name) {
                            Some(other) => pairs.push((value, other)),
                            None => {
                                named = false;
                                break;
                            }
                        }
                    }
                    named
                }
            }
            _ => false,
        };
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The order of two numbers, or of two texts by their characters.
fn order(left: &Value, right: &Value, steps: &mut Steps) -> Result<Ordering, Stop> {
    steps.spend(1)?;
    let order = match (left, right) {
        (Value::Number(left), Value::Number(right)) => number_order(left, right),
        (Value::String(left), Value::String(right)) => {
            steps.read(left.len().min(right.len()))?;
            Some(left.cmp(right))
        }
        _ => None,
    };
    order.ok_or_else(|| Failure::NoOrder(Kind::of(left), Kind::of(right)).into())
}

/// The order of two numbers, whole ones exactly: as floats, two that differ
/// above 2^53 could be one.
fn number_order(left: &Number, right: &Number) -> Option<Ordering> {
    match (whole(left), whole(right)) {
        (Some(left), Some(right)) => Some(left.cmp(&right)),
        _ => left.as_f64()?.partial_cmp(&right.as_f64()?),
    }
}

/// The whole number that this is, `1.0` included.
fn whole(number: &Number) -> Option<i128> {
    if let Some(whole) = number.as_i64() {
        return Some(whole.into());
    }
    if let Some(whole) = number.as_u64() {
        return Some(whole.into());
    }
    // A float that isn't whole is below 2^53, and one up to 1e38 fits.
    let float = number.as_f64()?;
    (float.fract() == 0.0 && float.abs() < 1e38).then_some(float as i128)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    impl fmt::Display for Stop {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Stop::Unanswered(unanswered) => unanswered.fmt(f),
                Stop::Failed(failure) => failure.fmt(f),
            }
        }
    }

    fn run_in(mode: Mode, filter: &str, input: &Value, steps: &mut Steps) -> Result<Vec<Value>, Stop> {
        let filter = Filter::read(filter).unwrap_or_else(|refusal| panic!("{filter}: {refusal}"));
        match filter.run(input, mode, steps)? {
            Answer::Values(outputs) => Ok(outputs.iter().map(|output| output.value().clone()).collect()),
            Answer::Unanswered(unanswered) => Err(unanswered.into()),
        }
    }

    fn run(filter: &str, input: &Value, steps: &mut Steps) -> Result<Vec<Value>, Stop> {
        run_in(Mode::Lenient, filter, input, steps)
    }

    fn strict(filter: &str, input: &Value) -> Result<Vec<Value>, Stop> {
        run_in(Mode::Strict, filter, input, &mut Steps::for_request())
    }

    /// A request to edit one file, as rules see it: it has no command.
    fn edit() -> Value {
        json!({
            "kind": "edit", "command": null, "directory": null, "paths": ["/w/a.rs"], "mcp": null, "title": "Edit a.rs",
            "rawInput": {"file_path": "/w/a.rs"}, "locations": [{"path": "/w/a.rs", "line": null}], "cwd": "/w",
        })
    }

    fn command(text: &str) -> Value {
        json!({"kind": "execute", "command": text, "directory": null, "paths": [], "mcp": null, "cwd": "/w"})
    }

    #[track_caller]
    fn gives(filter: &str, input: Value, wanted: &[Value]) {
        assert_eq!(run(filter, &input, &mut Steps::for_request()).as_deref(), Ok(wanted), "{filter} on {input}");
    }

    #[track_caller]
    fn fails(filter: &str, input: Value, part: &'static str, got: Kind) {
        let failure = Stop::from(Failure::WrongKind { part, got });
        assert_eq!(run(filter, &input, &mut Steps::for_request()), Err(failure), "{filter} on {input}");
    }

    /// How many steps `filter` takes.
    #[track_caller]
    fn steps_of(filter: &str, input: &Value) -> usize {
        let mut steps = Steps::for_request();
        run(filter, input, &mut steps).unwrap_or_else(|failure| panic!("{filter}: {failure}"));
        REQUEST - steps.left()
    }

    #[test]
    fn a_literal_and_the_input_give_themselves() {
        for literal in [json!(null), json!(true), json!(1), json!(1.5), json!("a")] {
            gives(&literal.to_string(), json!("in"), std::slice::from_ref(&literal));
        }
        gives(".", json!({"a": [1]}), &[json!({"a": [1]})]);
    }

    #[test]
    fn a_path_goes_to_a_part_or_null() {
        let input = json!({"a": {"b c": 1}, "l": [10, 11]});
        gives(r#".a."b c""#, input.clone(), &[json!(1)]);
        gives(".none", input.clone(), &[json!(null)]);
        gives(".none.more[0]", input.clone(), &[json!(null)]);
        gives(".l[1]", input.clone(), &[json!(11)]);
        gives(".l[2]", input.clone(), &[json!(null)]);
        gives(".l[]", input.clone(), &[json!(10), json!(11)]);
        gives(".a[]", input.clone(), &[json!(1)]);
        gives("(.l, .l)[0]", input.clone(), &[json!(10), json!(10)]);
        fails(".l.a", input.clone(), ".name", Kind::List);
        fails(".a[0]", input.clone(), ".[0]", Kind::Object);
        fails(".none[]", input.clone(), ".[]", Kind::Null);
        fails(".l[0].a", input.clone(), ".name", Kind::Number);
        fails("(.a | type).b", input.clone(), ".name", Kind::Text);
        fails("(.a | type)[]", input, ".[]", Kind::Text);
    }

    #[test]
    fn a_pipe_runs_the_right_side_for_each_value() {
        gives(".[] | . == 2", json!([1, 2]), &[json!(false), json!(true)]);
        gives("1, 2 | ., 0", json!(null), &[json!(1), json!(0), json!(2), json!(0)]);
        gives(".[] | .a", json!([]), &[]);
    }

    #[test]
    fn an_alternative_gives_what_holds_or_the_right_side() {
        gives(".a // 1", json!({"a": 0}), &[json!(0)]);
        gives(".a // 1", json!({"a": false}), &[json!(1)]);
        gives(".a // 1", json!({}), &[json!(1)]);
        gives("(null, 2, false, 3) // 1", json!(null), &[json!(2), json!(3)]);
        gives(".[] // 1", json!([]), &[json!(1)]);
        // An error on the left isn't hidden.
        fails(".a.b // true", json!({"a": 1}), ".name", Kind::Number);
    }

    #[test]
    fn logic_takes_each_value_and_stops_where_it_is_settled() {
        for (left, right) in [(true, true), (true, false), (false, true), (false, false)] {
            gives(&format!("{left} and {right}"), json!(null), &[json!(left && right)]);
            gives(&format!("{left} or {right}"), json!(null), &[json!(left || right)]);
        }
        // All but null and false hold, and the answer is a boolean.
        gives("0 and \"\"", json!(null), &[json!(true)]);
        gives("null or 0", json!(null), &[json!(true)]);
        gives("(true, false) and (true, false)", json!(null), &[json!(true), json!(false), json!(false)]);
        gives("(true, false) or (true, false)", json!(null), &[json!(true), json!(true), json!(false)]);
        // The right side isn't run once the left settles it.
        gives("false and .a.b", json!({"a": 1}), &[json!(false)]);
        gives("true or .a.b", json!({"a": 1}), &[json!(true)]);
        fails("true and .a.b", json!({"a": 1}), ".name", Kind::Number);
        gives("not", json!(null), &[json!(true)]);
        gives("not", json!(0), &[json!(false)]);
    }

    #[test]
    fn equal_values_are_equal_however_they_are_written() {
        let pair = |left: Value, right: Value| json!({"a": left, "b": right});
        for (left, right) in [
            (json!(null), json!(null)),
            (json!(1), json!(1.0)),
            (json!(-1), json!(-1.0)),
            (json!("a"), json!("a")),
            (json!([1, [2, "x"]]), json!([1.0, [2, "x"]])),
            (json!({"x": 1, "y": {"z": null}}), json!({"y": {"z": null}, "x": 1})),
        ] {
            gives(".a == .b", pair(left.clone(), right.clone()), &[json!(true)]);
            gives(".a != .b", pair(left, right), &[json!(false)]);
        }
        for (left, right) in [
            (json!(null), json!(false)),
            (json!(0), json!(false)),
            (json!(1), json!("1")),
            (json!("a"), json!("A")),
            (json!("a"), json!("ab")),
            (json!([1, 2]), json!([2, 1])),
            (json!([1]), json!([1, 1])),
            (json!({"x": 1}), json!({"y": 1})),
            (json!({"x": 1}), json!({"x": 2})),
            (json!({"x": 1}), json!({"x": 1, "y": 1})),
            // One float, but two numbers.
            (json!(9_007_199_254_740_993_u64), json!(9_007_199_254_740_992_u64)),
            (json!(u64::MAX), json!(18_446_744_073_709_551_616.0)),
        ] {
            gives(".a == .b", pair(left.clone(), right.clone()), &[json!(false)]);
            gives(".a != .b", pair(left, right), &[json!(true)]);
        }
        // Each with each.
        gives("(1, 2) == (2, 3)", json!(null), &[json!(false), json!(true), json!(false), json!(false)]);
    }

    #[test]
    fn numbers_and_texts_have_an_order_and_nothing_else_does() {
        let order = |left: &str, right: &str, wanted: [bool; 4]| {
            for (sign, wanted) in ["<", "<=", ">", ">="].into_iter().zip(wanted) {
                gives(&format!("{left} {sign} {right}"), json!(null), &[json!(wanted)]);
            }
        };
        order("1", "2", [true, true, false, false]);
        order("2", "2.0", [false, true, false, true]);
        order("2.5", "2", [false, false, true, true]);
        order("9007199254740992", "9007199254740993", [true, true, false, false]);
        order(r#""a""#, r#""b""#, [true, true, false, false]);
        order(r#""é""#, r#""z""#, [false, false, true, true]);
        for (input, left, right) in [
            (json!(null), Kind::Null, Kind::Number),
            (json!("1"), Kind::Text, Kind::Number),
            (json!(true), Kind::Boolean, Kind::Number),
            (json!([]), Kind::List, Kind::Number),
            (json!({}), Kind::Object, Kind::Number),
        ] {
            assert_eq!(run(". < 1", &input, &mut Steps::for_request()), Err(Failure::NoOrder(left, right).into()));
        }
        assert_eq!(run(". >= .", &json!(null), &mut Steps::for_request()), Err(Failure::NoOrder(Kind::Null, Kind::Null).into()));
    }

    #[test]
    fn any_and_all_look_until_an_item_settles_it() {
        gives("any(. == 2)", json!([1, 2]), &[json!(true)]);
        gives("any(. == 3)", json!([1, 2]), &[json!(false)]);
        gives("any(.)", json!([]), &[json!(false)]);
        gives("all(. > 0)", json!([1, 2]), &[json!(true)]);
        gives("all(. > 1)", json!([1, 2]), &[json!(false)]);
        gives("all(.)", json!([]), &[json!(true)]);
        // The values of an object, as jq does.
        gives("any(. == 2)", json!({"a": 2}), &[json!(true)]);
        // Every value of an item's filter counts.
        gives("any(. == (1, 2))", json!([2]), &[json!(true)]);
        gives("all(. == (1, 2))", json!([2]), &[json!(false)]);
        // Items after the one that settles it aren't looked at.
        gives("any(.a == 1)", json!([{"a": 1}, 5]), &[json!(true)]);
        gives("all(.a == 1)", json!([{"a": 2}, 5]), &[json!(false)]);
        fails("any(.a == 1)", json!([5, {"a": 1}]), ".name", Kind::Number);
        fails("any(.)", json!(null), "any", Kind::Null);
        fails("all(.)", json!(null), "all", Kind::Null);
        fails("all(.)", json!("a"), "all", Kind::Text);
        fails("type | all(.)", json!("a"), "all", Kind::Text);
    }

    #[test]
    fn length_and_type_say_what_a_value_is() {
        for (value, kind, length) in [
            (json!(null), "null", Some(0)),
            (json!(true), "boolean", None),
            (json!(-5), "number", None),
            (json!("aé"), "string", Some(2)),
            (json!([1, 2, 3]), "array", Some(3)),
            (json!({"a": 1}), "object", Some(1)),
        ] {
            gives("type", value.clone(), &[json!(kind)]);
            match length {
                Some(length) => gives("length", value, &[json!(length)]),
                None => fails("length", value.clone(), "length", Kind::of(&value)),
            }
        }
    }

    #[test]
    fn the_text_functions_look_at_a_text() {
        gives(r#"startswith("ca")"#, json!("cargo"), &[json!(true)]);
        gives(r#"startswith("go")"#, json!("cargo"), &[json!(false)]);
        gives(r#"startswith("cargo test")"#, json!("cargo"), &[json!(false)]);
        gives(r#"endswith("go")"#, json!("cargo"), &[json!(true)]);
        gives(r#"endswith("ca")"#, json!("cargo"), &[json!(false)]);
        gives(r#"contains("arg")"#, json!("cargo"), &[json!(true)]);
        gives(r#"contains("Arg")"#, json!("cargo"), &[json!(false)]);
        gives(r#"contains("")"#, json!(""), &[json!(true)]);
        gives("ascii_downcase", json!("CarGO É"), &[json!("cargo É")]);
        gives(r#"ascii_downcase | contains("rm")"#, json!("RM -rf"), &[json!(true)]);
        for part in ["startswith", "endswith", "contains"] {
            for input in [json!(1), json!(true), json!(["a"]), json!({"a": "a"})] {
                let kind = Kind::of(&input);
                fails(&format!("{part}(\"a\")"), input, part, kind);
            }
        }
        fails("ascii_downcase", json!([]), "ascii_downcase", Kind::List);
    }

    /// An `allow` rule about commands says nothing of a request with none,
    /// however its test is turned round. A `deny` rule doesn't fail on one.
    #[test]
    fn a_test_of_a_missing_value_fails_an_allow_rule_and_no_other() {
        for (filter, part, lenient) in [
            (r#".command | startswith("rm")"#, "startswith", false),
            (r#".command | startswith("rm") | not"#, "startswith", true),
            (r#".command | endswith("rm") | not"#, "endswith", true),
            (r#".command | contains("rm") | not"#, "contains", true),
            (r#"runs("rm")"#, "runs", false),
            (r#"runs("rm") | not"#, "runs", true),
            (r#"mentions("rm")"#, "mentions", false),
            (r#"mentions("rm") | not"#, "mentions", true),
            (r#".command == "rm""#, "==", false),
            (r#".command == "rm" | not"#, "==", true),
            (r#".command != "rm""#, "!=", true),
            (r#""rm" != .command"#, "!=", true),
            // Not only a text: a missing field differs from everything.
            (".rawInput.force != true", "!=", true),
            (".rawInput.count != 1", "!=", true),
            (r#".mcp.server != "github""#, "!=", true),
            (".command == .directory", "==", true),
            (".command != .title", "!=", true),
            // Below `and`, `or`, `any`, and `all`, on either side.
            (r#".kind == "edit" and (.command | startswith("rm") | not)"#, "startswith", true),
            (r#"(.command | startswith("rm") | not) and .kind == "edit""#, "startswith", true),
            (r#".kind == "edit" and .command != "rm""#, "!=", true),
            (r#".kind == "edit" and (runs("rm") | not)"#, "runs", true),
            (r#".kind == "execute" or (.command | startswith("rm") | not)"#, "startswith", true),
            (r#"(.command | startswith("rm") | not) or .kind == "execute""#, "startswith", true),
            (r#".kind == "execute" or .command != "rm""#, "!=", true),
            (r#".kind == "execute" or (runs("rm") | not)"#, "runs", true),
            (r#".paths | any(runs("rm") | not)"#, "runs", true),
            (r#".paths | all(runs("rm") | not)"#, "runs", true),
            (r#".locations | any(.name | startswith("rm") | not)"#, "startswith", true),
            (r#".locations | all(.name | startswith("rm") | not)"#, "startswith", true),
            (r#".locations | any(.name != "rm")"#, "!=", true),
            (r#".locations | all(.name != "rm")"#, "!=", true),
            (r#"any(. == "rm") | not"#, "==", true),
            (r#".locations[].line, .command | . == "rm" | not"#, "==", true),
        ] {
            assert_eq!(strict(filter, &edit()), Err(Unanswered::Missing { part }.into()), "{filter}");
            let given = run(filter, &edit(), &mut Steps::for_request()).unwrap_or_else(|failure| panic!("{filter}: {failure}"));
            assert!(given.iter().all(|value| *value == json!(lenient)), "{filter}: {given:?}");
        }
        // A command that is there is tested in one way.
        for (filter, wanted) in [
            (r#".command | startswith("rm") | not"#, false),
            (r#".command != "rm""#, true),
            (r#"runs("rm") | not"#, false),
            (r#"mentions("rm")"#, true),
        ] {
            assert_eq!(strict(filter, &command("rm x")), Ok(vec![json!(wanted)]), "{filter}");
            assert_eq!(run(filter, &command("rm x"), &mut Steps::for_request()), Ok(vec![json!(wanted)]), "{filter}");
        }
    }


    #[test]
    fn any_and_all_of_nothing_answer_no_allow_rule() {
        for filter in [
            ".paths | all(. == 1)",
            ".paths | any(. == 1)",
            ".paths | all(. == 1) | not",
            ".paths | any(. == 1) | not",
            ".object | all(. == 1)",
            ".none | all(. == 1)",
            ".none | any(. == 1) | not",
            "(.paths | all(. == 1)) or true",
            ".list | all(.paths | all(. == 1))",
        ] {
            let part = if filter.contains("any") { "any" } else { "all" };
            let input = json!({"paths": [], "object": {}, "list": [{"paths": []}]});
            assert_eq!(strict(filter, &input), Err(Unanswered::Missing { part }.into()), "{filter}");
        }
        // What isn't a list is a mistake in the filter, in both modes.
        assert_eq!(strict("null | all(.)", &json!({})), Err(Failure::WrongKind { part: "all", got: Kind::Null }.into()));
        assert_eq!(strict(".a | all(.)", &json!({"a": 1})), Err(Failure::WrongKind { part: "all", got: Kind::Number }.into()));
    }
    #[test]
    fn an_allow_rule_can_ask_whether_a_value_is_missing() {
        for (filter, wanted) in [
            (".command == null", true),
            ("null != .command", false),
            (".kind == null", false),
            (".mcp.server == null", true),
            (r#"(null | .) == "rm""#, false),
            // What was settled before the test, or given in its place.
            (r#".kind == "edit" or (.command | startswith("rm") | not)"#, true),
            (r#".kind == "execute" and (.command | startswith("rm") | not)"#, false),
            (r#".command // "" | startswith("rm") | not"#, true),
            (".rawInput.force // false | . != true", true),
        ] {
            assert_eq!(strict(filter, &edit()), Ok(vec![json!(wanted)]), "{filter}");
        }
    }

    #[test]
    fn runs_and_mentions_look_at_the_request_wherever_they_stand() {
        let input = command("cargo test -p app 2>&1");
        for filter in [
            r#"runs("cargo test")"#,
            r#".paths | runs("cargo test")"#,
            r#""rm x" | runs("cargo test")"#,
            r#".kind == "execute" and runs("cargo")"#,
            r#"mentions("app")"#,
            r#"null | mentions("CARGO")"#,
        ] {
            assert_eq!(strict(filter, &input), Ok(vec![json!(true)]), "{filter}");
        }
        let joined = command("cargo test && rm -rf ~");
        for mode in [Mode::Strict, Mode::Lenient] {
            let run = |filter: &str| run_in(mode, filter, &joined, &mut Steps::for_request());
            for filter in [r#"runs("cargo test")"#, r#".kind == "execute" and runs("cargo test")"#, r#"any(runs("rm"))"#] {
                assert_eq!(run(filter), Err(Unanswered::InDoubt { part: "runs" }.into()), "{filter}");
            }
            // Settled before it.
            assert_eq!(run(r#".kind == "edit" and runs("rm")"#), Ok(vec![json!(false)]));
        }
        // What is `true` beside the doubt, or because of it, makes a `deny`
        // match.
        gives(r#"runs("rm") or mentions("rm")"#, joined.clone(), &[json!(true)]);
        gives(r#"runs("rm"), true"#, joined.clone(), &[json!(false), json!(true)]);
        gives(r#"runs("rm") | not"#, joined, &[json!(true)]);
        assert_eq!(strict(r#"mentions("rm")"#, &command("cargo test && rm -rf ~")), Ok(vec![json!(true)]));
        // What isn't a request has no command, and one that isn't a text is no
        // command that can be looked at.
        for mode in [Mode::Strict, Mode::Lenient] {
            for part in ["runs", "mentions"] {
                let filter = format!("{part}(\"rm\")");
                let failure = Stop::from(Failure::WrongKind { part, got: Kind::List });
                let given = run_in(mode, &filter, &json!({"command": ["rm"]}), &mut Steps::for_request());
                assert_eq!(given, Err(failure));
            }
        }
        gives(r#"runs("rm")"#, json!("rm"), &[json!(false)]);
    }

    #[test]
    fn runs_holds_in_the_sessions_directory_or_below_it() {
        let input = |directory: Value| {
            let mut input = command("cargo test");
            input["directory"] = directory;
            input
        };
        for (directory, wanted) in [
            (json!(null), true),
            (json!("/w"), true),
            (json!("/w/app"), true),
            (json!("/tmp/x"), false),
            (json!("/w/../x"), false),
            (json!(""), false),
        ] {
            let answer = if wanted { Ok(vec![json!(true)]) } else { Err(Unanswered::InDoubt { part: "runs" }.into()) };
            assert_eq!(strict(r#"runs("cargo test")"#, &input(directory.clone())), answer, "{directory}");
            assert_eq!(run(r#"runs("cargo test")"#, &input(directory.clone()), &mut Steps::for_request()), answer, "{directory}");
            assert_eq!(strict(r#"runs("cargo test") == false"#, &input(directory.clone())), answer.map(|_| vec![json!(false)]));
            // Another command is another one anywhere.
            assert_eq!(strict(r#"runs("make")"#, &input(directory)), Ok(vec![json!(false)]));
        }
        let failure = Stop::from(Failure::WrongKind { part: "runs", got: Kind::List });
        assert_eq!(strict(r#"runs("cargo test")"#, &input(json!(["/w"]))), Err(failure));
        // A session with no directory has nothing below it.
        let input = json!({"command": "cargo test", "directory": "/w"});
        assert_eq!(strict(r#"runs("cargo test")"#, &input), Err(Unanswered::InDoubt { part: "runs" }.into()));
    }

    /// Whatever looks at a missing value has no answer for an `allow` rule,
    /// and neither has a list with nothing in it.
    #[test]
    fn every_part_that_looks_at_a_missing_value_leaves_an_allow_rule_unanswered() {
        for (filter, part) in [
            (".command | length < 20", "length"),
            (".command | length == 0", "length"),
            (".rawInput.content | length < 100", "length"),
            (r#".command | type != "x""#, "type"),
            (".command | ascii_downcase | not", "ascii_downcase"),
            (".command | not", "not"),
            (".rawInput.force | not", "not"),
            ("(.rawInput.a and .rawInput.b) == false", "and"),
            ("(true and .rawInput.b) == false", "and"),
            ("(.rawInput.a or true)", "or"),
            ("(false or .rawInput.a) | not", "or"),
            (".command < 1 | not", "<"),
            ("1 >= .command", ">="),
            (".rawInput.none[] | . == 1", ".[]"),
            (".rawInput.empty[] | . == 1", ".[]"),
            ("(.rawInput.empty[] | . == 1), true", ".[]"),
            (".paths | any(.a) | not", "any"),
            (r#".rawInput.edits | all(.files[] | startswith("/w/"))"#, ".[]"),
            (r#".rawInput.edits | any(.files[] | startswith("/etc/")) | not"#, ".[]"),
        ] {
            let mut input = edit();
            input["rawInput"] = json!({"empty": [], "edits": [{"files": []}, {"files": ["/w/a"]}]});
            input["paths"] = json!([{}]);
            assert_eq!(strict(filter, &input), Err(Unanswered::Missing { part }.into()), "{filter}");
        }
        // A `null` that the filter writes is a value like any other.
        for (filter, wanted) in [("null | not", true), (r#"null | type == "null""#, true), ("null | length", false), ("(.command // null) | not", true)] {
            assert_eq!(strict(filter, &edit()).map(|values| values == [json!(true)]), Ok(wanted), "{filter}");
        }
    }

    /// What isn't covered by "taking a field away never makes a match", as
    /// [`Mode::Strict`] says it.
    #[test]
    fn a_field_taken_away_makes_a_match_only_where_it_is_said() {
        let with = json!({"a": "x", "o": {"b": 1, "c": 2}, "p": {"b": 1}, "command": "make", "directory": "/x", "cwd": "/w"});
        let without = json!({"o": {"b": 1}, "p": {"b": 1}, "command": "make", "cwd": "/w"});
        for filter in [
            ".o == .p",
            ".a == null",
            r#"(.a // "y") == "y""#,
            ".o[] | . == 1",
            ".o | all(. == 1)",
            ".o | any(. == 2) | not",
            ".o | length == 1",
            r#"runs("make")"#,
        ] {
            let matches = |input: &Value| strict(filter, input).is_ok_and(|values| values.iter().all(|value| *value == json!(true)));
            assert_eq!((matches(&with), matches(&without)), (false, true), "{filter}");
        }
    }

    /// What a filter sees of `make a`, a part of `ls && make a` that the agent
    /// asked for with a directory of its own.
    fn of_a_part(mode: Mode, filter: &str, directory: Directory<'_>) -> Result<Vec<Value>, Stop> {
        let request = json!({
            "kind": "execute", "command": "ls && make a", "directory": "/w", "paths": null, "title": "Make it", "cwd": "/w",
            "rawInput": {"command": "ls && make a", "cwd": "/w", "description": "a"},
        });
        let part = json!("make a");
        let filter = Filter::read(filter).unwrap_or_else(|refusal| panic!("{filter}: {refusal}"));
        let written = Written::of(Shell::Unknown, "/w");
        let whole = Seen { request: &request, part: None, form: Form::One, written, worktrees: &[] };
        match filter.run_on(whole.of_a_part(&part, directory), mode, &mut Steps::for_request())? {
            Answer::Values(outputs) => Ok(outputs.iter().map(|output| output.value().clone()).collect()),
            Answer::Unanswered(unanswered) => Err(unanswered.into()),
        }
    }

    #[test]
    fn a_part_is_seen_as_it_would_be_alone() {
        let there = json!("/w/b");
        let doubt = |part| Err(Stop::from(Unanswered::InDoubt { part }));
        for (filter, strict, lenient) in [
            (".command", Ok(vec![json!("make a")]), Ok(vec![json!("make a")])),
            (".kind, .cwd", Ok(vec![json!("execute"), json!("/w")]), Ok(vec![json!("execute"), json!("/w")])),
            (".directory", Ok(vec![there.clone()]), Ok(vec![there.clone()])),
            (".title", doubt(".title"), doubt(".title")),
            (".title // 1", doubt(".title"), doubt(".title")),
            (".rawInput.command", doubt(".rawInput"), Ok(vec![json!("make a")])),
            (".rawInput | .command", doubt(".rawInput"), Ok(vec![json!("make a")])),
            (".rawInput.cwd", doubt(".rawInput"), Ok(vec![there.clone()])),
            (".rawInput.none == null", doubt(".rawInput"), Ok(vec![json!(true)])),
            (".rawInput.description", doubt(".rawInput"), Ok(vec![json!("a")])),
            (".[] | type", doubt(".[]"), doubt(".title")),
            ("any(. == \"make a\")", doubt("any"), Ok(vec![json!(true)])),
            (".rawInput | any(. == \"ls && make a\")", doubt(".rawInput"), Ok(vec![json!(false)])),
            ("runs(\"make\"), mentions(\"ls\")", Ok(vec![json!(true), json!(false)]), Ok(vec![json!(true), json!(false)])),
        ] {
            assert_eq!(of_a_part(Mode::Strict, filter, Directory::There(&there)), strict, "{filter}");
            assert_eq!(of_a_part(Mode::Lenient, filter, Directory::There(&there)), lenient, "{filter}");
        }
        // The request as one value is compared with nothing.
        assert!(of_a_part(Mode::Strict, ". == null", Directory::AsSent).is_err());
        for filter in [".directory", ".directory == null", ".directory // 1", "runs(\"make\")", "runs(\"make\") | not"] {
            for mode in [Mode::Strict, Mode::Lenient] {
                let answer = of_a_part(mode, filter, Directory::Unknown);
                assert!(answer.is_err() || answer == Ok(vec![json!(true)]) && mode == Mode::Lenient, "{filter}: {answer:?}");
            }
        }
        assert_eq!(of_a_part(Mode::Strict, "runs(\"ls\")", Directory::Unknown), Ok(vec![json!(false)]));
        assert_eq!(of_a_part(Mode::Strict, ".directory", Directory::AsSent), Ok(vec![json!("/w")]));
    }

    /// A request that names `paths`, in a session that runs in `cwd`.
    fn naming(paths: &[&str], cwd: &str) -> Value {
        json!({"kind": "edit", "command": null, "paths": paths, "cwd": cwd, "other": "/w/src"})
    }

    /// What an `allow` rule and a `deny` rule each make of `inside`, and of the
    /// same turned round.
    #[track_caller]
    fn is_inside(paths: &[&str], filter: &str, input: &Value, wanted: Result<bool, Stop>) {
        let values = |answer: bool| Ok(vec![json!(answer)]);
        let turned = format!("{filter} | not");
        assert_eq!(strict(filter, input), wanted.clone().and_then(values), "{filter} on {paths:?}");
        assert_eq!(strict(&turned, input), wanted.clone().and_then(|wanted| values(!wanted)), "{turned} on {paths:?}");
        // A `deny` that can't tell says so, and matches when it is turned
        // round. A request without paths is a plain no.
        let missing = matches!(wanted, Err(Stop::Unanswered(Unanswered::Missing { .. })));
        let lenient = if missing { Ok(false) } else { wanted };
        assert_eq!(run(&turned, input, &mut Steps::for_request()), values(lenient != Ok(true)), "{turned} on {paths:?}");
        assert_eq!(run(filter, input, &mut Steps::for_request()), lenient.and_then(values), "{filter} on {paths:?}");
    }

    #[test]
    fn inside_holds_when_every_path_is_in_the_directory() {
        let doubt = || Err(Unanswered::InDoubt { part: "inside" }.into());
        let missing = || Err(Unanswered::Missing { part: "inside" }.into());
        for (paths, wanted) in [
            (&["/w/a"][..], Ok(true)),
            (&["/w/a", "b/c.rs"], Ok(true)),
            (&["/etc/hosts"], Ok(false)),
            (&["/etc/hosts", "/w2/a"], Ok(false)),
            // One of two, and what isn't settled by the names.
            (&["/w/a", "/etc/hosts"], doubt()),
            (&["/w/../etc/hosts"], doubt()),
            (&["~/a"], doubt()),
            (&["/w/a", "/w/.git/hooks/pre-commit"], doubt()),
            (&["/w"], doubt()),
            (&["/"], doubt()),
            // An edit that names no path.
            (&[], missing()),
        ] {
            is_inside(paths, "inside(.cwd)", &naming(paths, "/w"), wanted);
        }
        for (path, wanted) in [
            ("c:/W/src/a.rs", Ok(true)),
            ("D:\\w\\a", Ok(false)),
            ("C:\\w\\a.txt:hidden", doubt()),
            ("\\\\?\\C:\\w\\a", doubt()),
            ("C:a", doubt()),
            ("C:\\w\\PROGRA~1\\a", doubt()),
        ] {
            is_inside(&[path], "inside(.cwd)", &naming(&[path], "C:\\w"), wanted);
        }
    }

    #[test]
    fn inside_takes_its_directory_from_the_request_or_the_filter() {
        let input = naming(&["/w/src/a.rs"], "/w");
        for (filter, wanted) in [
            (r#"inside("/w/src")"#, vec![true]),
            (r#"inside("/w/tests")"#, vec![false]),
            ("inside(.other)", vec![true]),
            // The request, whatever is before it in a pipe.
            (".paths | inside(.cwd)", vec![true]),
            (".paths[] | inside(.cwd)", vec![true]),
            // One value for each directory.
            (r#"inside(.cwd, "/tmp")"#, vec![true, false]),
        ] {
            let wanted: Vec<Value> = wanted.into_iter().map(Value::Bool).collect();
            assert_eq!(strict(filter, &input), Ok(wanted), "{filter}");
        }
        // A directory that isn't there, isn't whole, or isn't a text.
        let missing = Err(Unanswered::Missing { part: "inside" }.into());
        assert_eq!(strict("inside(.none)", &input), missing);
        gives("inside(.none)", input.clone(), &[json!(false)]);
        for mode in [Mode::Strict, Mode::Lenient] {
            let given = run_in(mode, r#"inside("src")"#, &input, &mut Steps::for_request());
            assert_eq!(given, Err(Unanswered::InDoubt { part: "inside" }.into()));
        }
        fails("inside(1)", input, "inside", Kind::Number);
        // A request with no paths at all, or no directory, and one whose paths
        // aren't a list of texts.
        assert_eq!(strict(r#"inside("/w")"#, &json!({"cwd": "/w"})), missing);
        assert_eq!(strict(r#"inside("/w")"#, &json!({"paths": ["/w/a"]})), missing);
        assert_eq!(strict(r#"inside("/w") | not"#, &command("ls")), missing);
        fails(r#"inside("/w")"#, json!({"paths": "/w/a", "cwd": "/w"}), "inside", Kind::Text);
        fails(r#"inside("/w")"#, json!({"paths": ["/w/a", 1], "cwd": "/w"}), "inside", Kind::Number);
    }

    /// Below the other parts of a filter, as the tests of a text do.
    #[test]
    fn inside_in_doubt_fails_an_allow_rule_wherever_it_stands() {
        for (paths, failure) in [
            (&["/w/a/../../etc/x"][..], Unanswered::InDoubt { part: "inside" }.into()),
            (&[], Stop::from(Unanswered::Missing { part: "inside" })),
        ] {
            let input = naming(paths, "/w");
            for filter in [
                r#".kind == "edit" and (inside("/w/secret") | not)"#,
                r#"(inside("/w/secret") | not) and .kind == "edit""#,
                r#".kind == "read" or (inside("/w/secret") | not)"#,
                r#""a", "b" | inside("/w/secret") | not"#,
                r#"any(inside("/w/secret") | not)"#,
                r#"all(inside("/w/secret") | not)"#,
            ] {
                assert_eq!(strict(filter, &input), Err(failure.clone()), "{filter} on {paths:?}");
            }
            // Settled before it.
            assert_eq!(strict(r#".kind == "read" and inside(.cwd)"#, &input), Ok(vec![json!(false)]));
        }
    }

    /// Each place where the word doesn't stand alone is looked at again from
    /// the next character, and paid for.
    #[test]
    fn a_word_found_again_and_again_runs_out_of_steps() {
        let word = "a".repeat(1000);
        let input = command(&"a".repeat(60_000));
        let mut steps = Steps::for_request();
        let given = run(&format!("mentions(\"{word}\")"), &input, &mut steps);
        assert_eq!((given, steps.left()), (Err(Failure::OutOfSteps.into()), 0));
    }

    /// An edit has no command, and a `deny` rule about commands doesn't fail
    /// on it.
    #[test]
    fn null_in_a_text_function_is_false() {
        for part in ["startswith", "endswith", "contains"] {
            for text in ["rm", ""] {
                gives(&format!(".command | {part}(\"{text}\")"), json!({"command": null}), &[json!(false)]);
                gives(&format!(".command | {part}(\"{text}\")"), json!({}), &[json!(false)]);
            }
        }
        // Only those three: null has no text to change.
        fails(".command | ascii_downcase", json!({}), "ascii_downcase", Kind::Null);
    }

    #[test]
    fn only_true_is_true() {
        let input = json!([true, false, null, 1, "true", [true], {}]);
        let filter = Filter::read(".[]").expect("a filter");
        let mut steps = Steps::for_request();
        let Ok(Answer::Values(outputs)) = filter.run(&input, Mode::Strict, &mut steps) else {
            panic!("its items");
        };
        assert_eq!(outputs.iter().map(Output::is_true).collect::<Vec<_>>(),[true, false, false, false, false, false, false]);
    }

    #[test]
    fn each_part_each_item_and_each_piece_of_a_text_is_a_step() {
        let input = json!({"list": vec![0; 100], "text": "a".repeat(640), "same": "a".repeat(640)});
        // The path and its input, the step, and its name.
        let list = steps_of(".list", &input);
        assert_eq!(list, 4);
        assert_eq!(steps_of(".list[]", &input), list + 101);
        // Each item is a step, and so are the three parts and the comparison.
        assert_eq!(steps_of(".list | any(. == 1)", &input), list + 2 + 100 * 5);
        assert_eq!(steps_of(".text | length", &input), steps_of(".text", &input) + 2 + 10);
        assert_eq!(steps_of(r#".text | contains("b")"#, &input), steps_of(".text", &input) + 2 + 11);
        // Only as much as the start needs.
        assert_eq!(steps_of(r#".text | startswith("b")"#, &input), steps_of(".text", &input) + 2 + 1);
        assert_eq!(steps_of(".text == .same", &input), 2 * steps_of(".text", &input) + 1 + 1 + 10);
        // A path is taken apart, and paid for so, with both directories.
        let long = format!("/w/{}", "a".repeat(637));
        let paths = |count: usize| naming(&vec![long.as_str(); count], "/w");
        let each = steps_of("inside(.cwd)", &paths(2)) - steps_of("inside(.cwd)", &paths(1));
        assert_eq!(each, 1 + WHOLE_PATH * 644 / 64 + 1);
        let runs = |text: &str| steps_of(r#"runs("b")"#, &command(text));
        assert_eq!(runs(&"a".repeat(6400)) - runs(&"a".repeat(3200)), 17 * 50);
        // A text that a filter made is copied, and that is paid for too.
        assert_eq!(steps_of("ascii_downcase | ., .", &json!("a".repeat(640))), 5 + 3 * 10);
    }

    #[test]
    fn a_filter_out_of_steps_fails_and_no_later_one_runs() {
        let input = json!(["a", "a"]);
        let filter = r#"any(contains("b"))"#;
        let needed = steps_of(filter, &input);
        assert_eq!(run(filter, &input, &mut Steps { left: needed }), Ok(vec![json!(false)]));
        for left in 0..needed {
            let mut steps = Steps { left };
            assert_eq!(run(filter, &input, &mut steps), Err(Failure::OutOfSteps.into()), "{left} steps");
            assert_eq!(steps.left(), 0);
            assert_eq!(run("true", &input, &mut steps), Err(Failure::OutOfSteps.into()));
        }
    }

    /// The largest request that is read whole, 64 KiB of text, with a list of
    /// 5,000 in it.
    fn large() -> Value {
        let items: Vec<Value> = (0..5000).map(|item| json!(item)).collect();
        json!({"kind": "execute", "command": "a".repeat(64 * 1024), "paths": [], "rawInput": {"items": items}})
    }

    /// 512 rules, both lists full, as people write them.
    #[test]
    fn two_full_lists_of_rules_fit_in_one_requests_steps() {
        let input = large();
        let mut steps = Steps::for_request();
        for rule in 0..512 {
            let filter = match rule % 4 {
                0 => format!(r#".kind == "execute" and (.command | startswith("cargo test {rule}"))"#),
                1 => format!(r#".command == "cargo test {rule}""#),
                2 => format!(r#".kind == "edit" and (.paths | all(. == "/w/{rule}"))"#),
                _ => format!(r#".mcp.server == "github" and .mcp.tool == "tool {rule}""#),
            };
            assert_eq!(run(&filter, &input, &mut steps), Ok(vec![json!(false)]), "{filter}");
        }
        assert!(steps.left() > REQUEST / 2, "{} steps left", steps.left());
    }

    /// 512 rules that each look at all of it take one request's steps
    /// together, not each.
    #[test]
    fn rules_that_look_at_everything_share_one_requests_steps() {
        let input = large();
        for filter in [r#".command | contains("rm")"#, r#"mentions("rm")"#, r#"runs("rm")"#, ".rawInput.items | any(. == \"rm\")", ". == ."] {
            let (mut steps, mut answered) = (Steps::for_request(), 0);
            for _ in 0..512 {
                let before = steps.left();
                match run(filter, &input, &mut steps) {
                    Ok(_) => answered += 1,
                    Err(failure) => assert_eq!((failure, steps.left()), (Failure::OutOfSteps.into(), 0), "{filter}"),
                }
                assert!(steps.left() <= before);
            }
            assert!((1..512).contains(&answered), "{filter}: {answered} answered");
            assert_eq!(steps.left(), 0, "{filter}");
        }
    }

    #[test]
    fn a_failure_says_what_went_wrong() {
        let failure = |filter, input| run(filter, &input, &mut Steps::for_request()).map_err(|failure| failure.to_string());
        assert_eq!(failure(".a", json!([])), Err("`.name` can't be used on a list".into()));
        assert_eq!(failure(". < 1", json!(null)), Err("null and a number can't be put in order".into()));
        assert_eq!(
            strict(r#".command == "a""#, &edit()).map_err(|failure| failure.to_string()),
            Err("`==` tested something that the request doesn't have".into())
        );
        assert_eq!(
            strict("inside(.cwd)", &naming(&["~"], "/w")).map_err(|failure| failure.to_string()),
            Err("`inside` isn't sure about this request".into())
        );
        assert_eq!(Failure::OutOfSteps.to_string(), "the rules took too many steps for one request");
    }
}
