//! A directory's git state, decided (OpenSpec change `agents-git-status`,
//! design decisions 1, 3 and 5): which `git` commands a read runs, after
//! the program and leading arguments a client's `GIT_STATUS` named, and
//! with what environment ([`Command`], [`invocation`], [`run_env`]), how
//! their outcomes fold into the wire's [`GitState`] ([`plan`], the `-uno`
//! retry included), the parsers of `git status --porcelain=v2 -z`, `git
//! rev-parse` and `git diff-index --shortstat` ([`parse_status`],
//! [`parse_rev_parse`], [`parse_shortstat`]), which of an agent's events
//! end a piece of its work ([`ends_work`]), when a directory is read
//! ([`GitSchedule`]: its triggers, the 5 s spacing and the trailing read),
//! and who watches which directory, which reads wait for a place and which
//! are dropped ([`GitWatchers`]). Pure (`fcis R1`–`R3`): the shell runs the
//! commands through the platform's `run_bounded`, gathers the clients
//! attached to agent sessions, and passes the clock in.
//!
//! The parsers take bytes from outside the process: a malformed record is
//! a [`ParseError`], never a panic (`railway R5`). Paths are never kept, so
//! their bytes needn't be UTF-8; the texts kept (a branch, a commit, a
//! path from `rev-parse`) are read lossily and cut at
//! [`MAX_GIT_TEXT`](client::MAX_GIT_TEXT).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::time::{Duration, Instant};

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::{self, GitLines, GitRepo, GitState, Head, Upstream, Worktree};
use brindle_transcript::{Entry, Event, ToolStatus};

use super::dirs::PathStyle;
use crate::program::RunOutcome;

/// How long one git command may run before it is killed with its tree.
pub(super) const GIT_TIME: Duration = Duration::from_secs(2);

/// The most of a command's stdout read; a status past it is `partial`.
pub(super) const MAX_GIT_OUTPUT: usize = 1024 * 1024;

/// At most one read of a directory starts in this time, start to start.
pub(super) const GIT_SPACING: Duration = Duration::from_secs(5);

/// The most directories one client watches by `GIT_STATUS`; past it, its
/// oldest watch is dropped.
pub(super) const MAX_GIT_WATCHES: usize = 64;

/// Why a `GIT_STATUS` for `dir` is refused: a path over
/// [`MAX_DIR_PATH`](client::MAX_DIR_PATH) bytes, or one that isn't
/// absolute in this host's `style`.
pub(super) fn check_dir(dir: &str, style: PathStyle) -> Result<(), String> {
    if dir.len() > client::MAX_DIR_PATH {
        return Err(format!("a git state read takes a path of at most {} bytes, not {}", client::MAX_DIR_PATH, dir.len()));
    }
    if !style.is_absolute(dir) {
        let shown: String = dir.chars().filter(|c| !c.is_control()).take(80).collect();
        return Err(format!("{shown} isn't an absolute path"));
    }
    Ok(())
}

/// A command a read runs, in the directory, with [`run_env`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    /// The status, with untracked files unless a first try was too slow.
    Status { untracked: bool },
    /// The top level, the git directories and the prefix.
    RevParse,
    /// The lines changed against `HEAD`; never for an unborn branch.
    Diff,
}

impl Command {
    /// The command's arguments to `git`. `--no-optional-locks` keeps git
    /// from taking `index.lock` to refresh its stat data, so a read never
    /// makes the agent's own `git commit` fail.
    pub(super) fn args(self) -> &'static [&'static str] {
        match self {
            Self::Status { untracked: true } => {
                &["--no-optional-locks", "status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal"]
            }
            Self::Status { untracked: false } => {
                &["--no-optional-locks", "status", "--porcelain=v2", "--branch", "-z", "--untracked-files=no"]
            }
            Self::RevParse => {
                &["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir", "--show-prefix"]
            }
            // The plumbing `diff-index`: porcelain `diff` refreshes the
            // index and writes it back, taking `index.lock` whatever
            // `--no-optional-locks` says (git 2.53).
            Self::Diff => &["--no-optional-locks", "diff-index", "--shortstat", "HEAD"],
        }
    }
}

/// The program and arguments that run `step` with `command`, a client's
/// checked git command ([`client::check_git_command`]): its first word is
/// the program, and its other words go before the step's own arguments,
/// so `["git", "-c", "core.fsmonitor=false"]` and a wrapper script both
/// work. An empty command (never checked so) runs `git`.
pub(super) fn invocation(command: &[String], step: Command) -> (&str, Vec<&str>) {
    let (program, leading) = match command.split_first() {
        Some((program, leading)) => (program.as_str(), leading),
        None => (client::DEFAULT_GIT_COMMAND, &[][..]),
    };
    let args = leading.iter().map(String::as_str).chain(step.args().iter().copied()).collect();
    (program, args)
}

/// The variables that would point git at another repository than the
/// directory's, or set its config: git's own list of them (`git rev-parse
/// --local-env-vars`, which a hook's environment has), and the namespace.
/// A core started from inside a git hook would have them.
const REDIRECTS: [&str; 16] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
];

/// The prefixes of the numbered config variables `GIT_CONFIG_COUNT` names.
const REDIRECT_PREFIXES: [&str; 2] = ["GIT_CONFIG_KEY_", "GIT_CONFIG_VALUE_"];

/// Whether `key` is a variable [`run_env`] leaves out, case aside.
fn redirects(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    REDIRECTS.contains(&upper.as_str()) || REDIRECT_PREFIXES.iter().any(|prefix| upper.starts_with(prefix))
}

/// The environment a read runs with: the core's, without the variables
/// that redirect git, with `LC_ALL=C` (git's messages as this module reads
/// them), `GIT_OPTIONAL_LOCKS=0` and `GIT_TERMINAL_PROMPT=0` (decision 1).
pub(super) fn run_env(core: impl IntoIterator<Item = (String, String)>) -> BTreeMap<String, String> {
    let mut merged: BTreeMap<String, String> = core.into_iter().filter(|(key, _)| !redirects(key)).collect();
    for (key, value) in [("LC_ALL", "C"), ("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0")] {
        merged.insert(key.into(), value.into());
    }
    merged
}

/// One read of a directory's git state, running each command through
/// `run` (decisions 1 and 3): the status (retried once without untracked
/// files when it is too slow), then `rev-parse` and the diff, whose
/// failures only leave their fields out.
pub(super) fn plan(mut run: impl FnMut(Command) -> RunOutcome) -> GitState {
    let (ran, untracked) = match run(Command::Status { untracked: true }) {
        RunOutcome::TimedOut => match run(Command::Status { untracked: false }) {
            RunOutcome::TimedOut => return GitState::TimedOut,
            other @ (RunOutcome::Exited { .. } | RunOutcome::Killed | RunOutcome::NotFound | RunOutcome::Failed(_)) => (other, false),
        },
        other @ (RunOutcome::Exited { .. } | RunOutcome::Killed | RunOutcome::NotFound | RunOutcome::Failed(_)) => (other, true),
    };
    let (stdout, truncated) = match ran {
        // Cut is the stdout read to its cap: a cut stderr (many warnings)
        // leaves a whole status.
        RunOutcome::Exited { code: Some(0), stdout, truncated, .. } => {
            let cut = truncated && stdout.len() >= MAX_GIT_OUTPUT;
            (stdout, cut)
        }
        RunOutcome::Exited { code, stderr, .. } => return refusal(code, &stderr),
        RunOutcome::Killed => return refusal(None, &[]),
        RunOutcome::NotFound => return GitState::NoGit,
        RunOutcome::Failed(reason) => return GitState::Refused { message: cut(reason, client::MAX_GIT_MESSAGE) },
        RunOutcome::TimedOut => return GitState::TimedOut,
    };
    let status = match parse_status(&stdout, !truncated) {
        Ok(status) => status,
        Err(error) => {
            return GitState::Refused { message: cut(format!("git status printed what couldn't be read: {error}"), client::MAX_GIT_MESSAGE) };
        }
    };
    let found = match run(Command::RevParse) {
        RunOutcome::Exited { code: Some(0), stdout, .. } => parse_rev_parse(&stdout).ok(),
        RunOutcome::Exited { .. } | RunOutcome::Killed | RunOutcome::NotFound | RunOutcome::TimedOut | RunOutcome::Failed(_) => None,
    };
    let lines = match status.head {
        Head::Unborn { .. } => None,
        Head::Branch { .. } | Head::Detached { .. } => match run(Command::Diff) {
            RunOutcome::Exited { code: Some(0), stdout, .. } => parse_shortstat(&stdout).ok(),
            RunOutcome::Exited { .. } | RunOutcome::Killed | RunOutcome::NotFound | RunOutcome::TimedOut | RunOutcome::Failed(_) => None,
        },
    };
    let (top, prefix, worktree) = match found {
        Some(RevParse { top, prefix, worktree }) => (Some(top), Some(prefix), worktree),
        None => (None, None, None),
    };
    GitState::Repo(Box::new(GitRepo {
        head: status.head,
        oid: status.oid,
        upstream: status.upstream,
        worktree,
        top,
        prefix,
        staged: status.staged,
        unstaged: status.unstaged,
        conflicted: status.conflicted,
        untracked: untracked.then_some(status.untracked),
        changed: status.changed,
        lines,
        partial: truncated,
    }))
}

/// A status that git ended with an error: not a repository (exit 128 and
/// git's own words, in the C locale), or a refusal with git's message.
fn refusal(code: Option<i32>, stderr: &[u8]) -> GitState {
    let text = String::from_utf8_lossy(stderr);
    if code == Some(128) && text.contains("not a git repository") {
        return GitState::NotARepo;
    }
    let message: String = text
        .chars()
        .map(|c| match c.is_control() && c != '\n' && c != '\t' {
            true => ' ',
            false => c,
        })
        .collect();
    let message = message.trim().to_owned();
    let message = match (message.is_empty(), code) {
        (false, _) => message,
        (true, Some(code)) => format!("git status exited with code {code}"),
        (true, None) => "git status was ended by a signal".into(),
    };
    GitState::Refused { message: cut(message, client::MAX_GIT_MESSAGE) }
}

/// `text` cut to at most `max` bytes, at a character's end.
fn cut(mut text: String, max: usize) -> String {
    if text.len() > max {
        let end = (0..=max).rev().find(|&end| text.is_char_boundary(end)).unwrap_or(0);
        text.truncate(end);
    }
    text
}

/// Bytes git printed, as kept text: lossy, cut at [`client::MAX_GIT_TEXT`].
fn text(bytes: &[u8]) -> String {
    cut(String::from_utf8_lossy(bytes).into_owned(), client::MAX_GIT_TEXT)
}

/// Why git's output couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParseError(&'static str);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// What a status says: the head, the commit (none for an unborn branch),
/// the upstream, and the counts, saturating; `changed` is its entries, each
/// changed file once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Status {
    pub head: Head,
    pub oid: Option<String>,
    pub upstream: Option<Upstream>,
    pub staged: u32,
    pub unstaged: u32,
    pub conflicted: u32,
    pub untracked: u32,
    pub changed: u32,
}

/// Reads `git status --porcelain=v2 --branch -z`: the `# branch.*`
/// headers (others ignored), and entries `1` and `2` (`XY`: `X` not `.` is
/// staged, `Y` not `.` unstaged; a `2` takes its original path's record
/// too), `u` (conflicted), `?` (untracked) and `!` (ignored, not counted).
/// A branch with an upstream and no `branch.ab` has lost it. Each `1`, `2`,
/// `u` and `?` entry is one changed file (`changed`), however many of the
/// staged and unstaged counts it adds to. `complete` is false for output
/// cut at its cap: the record cut short is left out.
pub(super) fn parse_status(bytes: &[u8], complete: bool) -> Result<Status, ParseError> {
    let body = match complete {
        true => bytes,
        false => bytes.iter().rposition(|&byte| byte == 0).map_or(&bytes[..0], |end| &bytes[..=end]),
    };
    if !body.is_empty() && body.last() != Some(&0) {
        return Err(ParseError("its last record has no end"));
    }
    let mut records: Vec<&[u8]> = body.split(|&byte| byte == 0).collect();
    // The split's last piece follows the last record's end.
    records.pop();
    let mut oid: Option<&[u8]> = None;
    let mut head: Option<&[u8]> = None;
    let mut upstream: Option<&[u8]> = None;
    let mut ab: Option<(u32, u32)> = None;
    let (mut staged, mut unstaged, mut conflicted, mut untracked, mut changed) = (0u32, 0u32, 0u32, 0u32, 0u32);
    let mut records = records.into_iter();
    while let Some(record) = records.next() {
        let (kind, rest) = match record {
            [kind, b' ', rest @ ..] => (*kind, rest),
            _ => return Err(ParseError("a record has no kind")),
        };
        match kind {
            b'#' => {
                let (key, value) = split_once(rest, b' ').unwrap_or((rest, b""));
                match key {
                    b"branch.oid" => oid = Some(value),
                    b"branch.head" => head = Some(value),
                    b"branch.upstream" => upstream = Some(value),
                    b"branch.ab" => ab = Some(ahead_behind(value)?),
                    _ => {}
                }
            }
            b'1' | b'2' | b'u' => {
                let fields = match kind {
                    b'1' => 8,
                    b'2' => 9,
                    _ => 10,
                };
                let mut parts = rest.splitn(fields, |&byte| byte == b' ');
                let xy = parts.next().unwrap_or_default();
                let [x, y] = xy else {
                    return Err(ParseError("an entry's XY isn't two letters"));
                };
                if parts.count() != fields - 1 {
                    return Err(ParseError("an entry has too few fields"));
                }
                match kind {
                    b'u' => conflicted = conflicted.saturating_add(1),
                    _ => {
                        staged = staged.saturating_add(u32::from(*x != b'.'));
                        unstaged = unstaged.saturating_add(u32::from(*y != b'.'));
                    }
                }
                changed = changed.saturating_add(1);
                // A rename's or copy's original path is a record of its own.
                if kind == b'2' && records.next().is_none() && complete {
                    return Err(ParseError("a rename has no original path"));
                }
            }
            b'?' => {
                untracked = untracked.saturating_add(1);
                changed = changed.saturating_add(1);
            }
            b'!' => {}
            _ => return Err(ParseError("an entry of a kind git doesn't print")),
        }
    }
    let head = head.ok_or(ParseError("it names no branch"))?;
    let oid = oid.ok_or(ParseError("it names no commit"))?;
    let (head, oid) = match (head, oid) {
        (b"(detached)", b"(initial)") => return Err(ParseError("a detached head has no commit")),
        (b"(detached)", oid) => (Head::Detached { oid: text(oid) }, Some(text(oid))),
        (name, b"(initial)") => (Head::Unborn { name: text(name) }, None),
        (name, oid) => (Head::Branch { name: text(name) }, Some(text(oid))),
    };
    let upstream = upstream.map(|name| {
        let (ahead, behind) = ab.unwrap_or((0, 0));
        Upstream { name: text(name), ahead, behind, gone: ab.is_none() }
    });
    Ok(Status { head, oid, upstream, staged, unstaged, conflicted, untracked, changed })
}

/// `branch.ab`'s `+A -B`, each saturating.
fn ahead_behind(value: &[u8]) -> Result<(u32, u32), ParseError> {
    let bad = ParseError("branch.ab isn't +ahead -behind");
    let (ahead, behind) = split_once(value, b' ').ok_or(bad.clone())?;
    let number = |field: &[u8], sign: u8| match field.split_first() {
        Some((first, digits)) if *first == sign => count(digits).ok_or(bad.clone()),
        _ => Err(bad.clone()),
    };
    Ok((number(ahead, b'+')?, number(behind, b'-')?))
}

/// A decimal count, saturating at `u32::MAX`; none when it isn't one.
fn count(digits: &[u8]) -> Option<u32> {
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(digits.iter().fold(0u32, |sum, digit| sum.saturating_mul(10).saturating_add(u32::from(digit - b'0'))))
}

fn split_once(bytes: &[u8], at: u8) -> Option<(&[u8], &[u8])> {
    let index = bytes.iter().position(|&byte| byte == at)?;
    Some((&bytes[..index], &bytes[index + 1..]))
}

/// What `rev-parse` says: the top level, the directory below it (empty at
/// the top level), and the worktree when it is a linked one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RevParse {
    pub top: String,
    pub prefix: String,
    pub worktree: Option<Worktree>,
}

/// Reads `git rev-parse --path-format=absolute --show-toplevel --git-dir
/// --git-common-dir --show-prefix`: four lines, the prefix's trailing `/`
/// dropped. The worktree is linked when its git directory isn't the common
/// one: named by its git directory's last component (under `worktrees/`),
/// the main worktree being the common directory's parent.
pub(super) fn parse_rev_parse(bytes: &[u8]) -> Result<RevParse, ParseError> {
    let output = String::from_utf8_lossy(bytes);
    let output = output.strip_suffix('\n').unwrap_or(&output);
    let lines: Vec<&str> = output.split('\n').map(|line| line.trim_end_matches('\r')).collect();
    let [top, git_dir, common_dir, prefix] = lines[..] else {
        return Err(ParseError("rev-parse didn't print four lines"));
    };
    if top.is_empty() || git_dir.is_empty() || common_dir.is_empty() {
        return Err(ParseError("rev-parse printed an empty path"));
    }
    let worktree = (git_dir != common_dir).then(|| Worktree {
        name: text(last_component(git_dir).as_bytes()),
        path: text(top.as_bytes()),
        main: text(parent(common_dir).as_bytes()),
    });
    Ok(RevParse { top: text(top.as_bytes()), prefix: text(prefix.trim_end_matches('/').as_bytes()), worktree })
}

/// A path's last name, `/` or `\` between names.
fn last_component(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path)
}

/// A path without its last name; the path itself when it has one name.
fn parent(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(0) => &trimmed[..1],
        Some(at) => &trimmed[..at],
        None => trimmed,
    }
}

/// Reads `git diff-index --shortstat`'s one line: `N insertions(+)` and `M
/// deletions(-)`, either absent; nothing printed is nothing changed.
pub(super) fn parse_shortstat(bytes: &[u8]) -> Result<GitLines, ParseError> {
    let output = String::from_utf8_lossy(bytes);
    let mut lines = GitLines::default();
    for part in output.trim().split(',').map(str::trim).filter(|part| !part.is_empty()) {
        let (number, what) = part.split_once(' ').ok_or(ParseError("a shortstat part has no count"))?;
        let number = count(number.as_bytes()).ok_or(ParseError("a shortstat count isn't a number"))?;
        match what {
            "insertion(+)" | "insertions(+)" => lines.added = number,
            "deletion(-)" | "deletions(-)" => lines.removed = number,
            "file changed" | "files changed" => {}
            _ => return Err(ParseError("a shortstat part git doesn't print")),
        }
    }
    Ok(lines)
}

/// Whether `events`, from one step of an agent session's reducer, end a
/// piece of the agent's work (decision 5): a tool call, of any kind and
/// any thread, that finished, completed or failed.
pub(super) fn ends_work<'a>(events: impl IntoIterator<Item = &'a Event>) -> bool {
    events.into_iter().any(|event| {
        matches!(
            event,
            Event::ToolChanged { status: Some(ToolStatus::Completed | ToolStatus::Failed), .. }
                | Event::Added { entry: Entry::Tool { status: ToolStatus::Completed | ToolStatus::Failed, .. }, .. }
        )
    })
}

/// When one directory is read (decision 5): at most one read starts every
/// [`GIT_SPACING`], start to start, never two at once, and a trigger inside
/// the spacing or during a read brings one more read at the first moment
/// the spacing allows, which later triggers join.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct GitSchedule {
    last_start: Option<Instant>,
    running: bool,
    trailing: Trailing,
}

/// The read a trigger brought that hasn't started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Trailing {
    #[default]
    None,
    /// Due once the running read finishes.
    Due,
    /// Due at this moment, the spacing's end.
    At(Instant),
}

/// What the shell does next for a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Next {
    /// Start a read now.
    Start,
    /// Call [`GitSchedule::wake`] at this moment.
    WakeAt(Instant),
    Nothing,
}

impl GitSchedule {
    /// A tool call ended, a turn ended, or a client asked.
    pub(super) fn trigger(&mut self, now: Instant) -> Next {
        if self.running {
            self.trailing = Trailing::Due;
            return Next::Nothing;
        }
        match self.trailing {
            Trailing::At(_) => Next::Nothing,
            Trailing::None | Trailing::Due => match self.spaced_from(now) {
                at if at <= now => self.start(now),
                at => {
                    self.trailing = Trailing::At(at);
                    Next::WakeAt(at)
                }
            },
        }
    }

    /// The running read answered.
    pub(super) fn finished(&mut self, now: Instant) -> Next {
        self.running = false;
        match self.trailing {
            Trailing::Due => match self.spaced_from(now) {
                at if at <= now => self.start(now),
                at => {
                    self.trailing = Trailing::At(at);
                    Next::WakeAt(at)
                }
            },
            Trailing::None | Trailing::At(_) => Next::Nothing,
        }
    }

    /// The moment a [`Next::WakeAt`] named, or later, has come.
    pub(super) fn wake(&mut self, now: Instant) -> Next {
        match self.trailing {
            Trailing::At(at) if at <= now && !self.running => self.start(now),
            Trailing::At(_) | Trailing::None | Trailing::Due => Next::Nothing,
        }
    }

    /// No one watches the directory any more: the read a trigger brought
    /// is dropped, and whether there was one is given. A running read
    /// finishes, its answer going to no one.
    pub(super) fn cancel(&mut self) -> bool {
        std::mem::replace(&mut self.trailing, Trailing::None) != Trailing::None
    }

    /// Whether a read runs.
    #[cfg(test)]
    pub(super) fn running(&self) -> bool {
        self.running
    }

    /// Whether the schedule holds nothing a fresh one wouldn't: no read
    /// runs or is due, and the spacing since the last start is over.
    pub(super) fn spent(&self, now: Instant) -> bool {
        !self.running && self.trailing == Trailing::None && self.spaced_from(now) <= now
    }

    /// The first moment a read may start: the spacing's end.
    fn spaced_from(&self, now: Instant) -> Instant {
        self.last_start.map_or(now, |start| start + GIT_SPACING)
    }

    fn start(&mut self, now: Instant) -> Next {
        self.last_start = Some(now);
        self.running = true;
        self.trailing = Trailing::None;
        Next::Start
    }
}

/// One directory's schedule, the asks its reads answer, and the command
/// they run.
#[derive(Debug, Clone)]
struct Watched<C> {
    schedule: GitSchedule,
    /// The clients that asked since the last read started, with their
    /// last ask: the next read answers them.
    asked: BTreeMap<C, RequestId>,
    /// The asks the running read answers.
    answering: BTreeMap<C, RequestId>,
    /// The command of the directory's last ask; none while only an agent
    /// session's work brought its reads, which run a watcher's.
    command: Option<Vec<String>>,
}

impl<C> Default for Watched<C> {
    fn default() -> Self {
        Self { schedule: GitSchedule::default(), asked: BTreeMap::new(), answering: BTreeMap::new(), command: None }
    }
}

/// A client that sent `GIT_STATUS`: the directories it watches, oldest
/// first, and the command of its last ask.
#[derive(Debug, Clone)]
struct Watches {
    dirs: VecDeque<String>,
    command: Vec<String>,
}

/// A read to start: its directory and the command it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GitRead {
    pub dir: String,
    pub command: Vec<String>,
}

/// Who watches which directory and which reads are due (decision 5), by
/// client `C` (the loop's token): each directory's [`GitSchedule`], the
/// asks the next and the running read answer, the clients' watches (at
/// most [`MAX_GIT_WATCHES`] directories a client, its oldest dropped), the
/// reads waiting for a child place, and which are dropped when no one
/// watches their directory. The shell starts the reads [`next_read`]
/// gives, sends each answer, and passes in the clients attached to agent
/// sessions in a directory, which it alone knows.
///
/// [`next_read`]: GitWatchers::next_read
#[derive(Debug, Clone)]
pub(super) struct GitWatchers<C> {
    dirs: BTreeMap<String, Watched<C>>,
    clients: BTreeMap<C, Watches>,
    waiting: VecDeque<String>,
}

impl<C> Default for GitWatchers<C> {
    fn default() -> Self {
        Self { dirs: BTreeMap::new(), clients: BTreeMap::new(), waiting: VecDeque::new() }
    }
}

impl<C: Ord + Copy> GitWatchers<C> {
    /// `client`'s `GIT_STATUS` `req` for `dir`, with its checked `command`
    /// at `now`: the client watches `dir` (its newest watch), its ask waits
    /// for the next read, which runs `command`, and the schedule is
    /// triggered.
    pub(super) fn ask(&mut self, client: C, req: RequestId, dir: &str, command: Vec<String>, now: Instant) {
        self.watch(client, dir, command.clone());
        let watched = self.dirs.entry(dir.to_owned()).or_default();
        watched.asked.insert(client, req);
        watched.command = Some(command);
        self.trigger(dir, now);
    }

    /// An agent session's tool call or turn in `dir` ended at `now`, its
    /// directory watched by `watchers` ([`GitWatchers::watchers`]): read
    /// again when anyone watches it, with the command of the directory's
    /// last ask, else of its first watcher's.
    pub(super) fn work_ended(&mut self, dir: &str, watchers: &BTreeSet<C>, now: Instant) {
        let Some(first) = watchers.first() else {
            return;
        };
        let command = self.clients.get(first).map(|watches| watches.command.clone());
        let watched = self.dirs.entry(dir.to_owned()).or_default();
        if watched.command.is_none() {
            watched.command = command;
        }
        self.trigger(dir, now);
    }

    /// `client` is gone: its watches and asks with it.
    pub(super) fn forget(&mut self, client: C) {
        self.clients.remove(&client);
        for watched in self.dirs.values_mut() {
            watched.asked.remove(&client);
            watched.answering.remove(&client);
        }
    }

    /// Whether nothing is kept: no directory's schedule, and no read
    /// waiting (a tick has nothing to do).
    pub(super) fn is_idle(&self) -> bool {
        self.dirs.is_empty() && self.waiting.is_empty()
    }

    /// Whether a read waits for a child place.
    pub(super) fn has_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The read to start now that a child place is free, first come first.
    pub(super) fn next_read(&mut self) -> Option<GitRead> {
        let dir = self.waiting.pop_front()?;
        let command = self
            .dirs
            .get(&dir)
            .and_then(|watched| watched.command.clone())
            .unwrap_or_else(|| vec![client::DEFAULT_GIT_COMMAND.to_owned()]);
        Some(GitRead { dir, command })
    }

    /// `dir`'s read ended at `now`: the asks it answers, by client (to be
    /// sent with their `req`; the other watchers get it without), or
    /// `None` when the directory is no longer kept. The schedule then says
    /// whether a trailing read waits for a place.
    pub(super) fn finished(&mut self, dir: &str, now: Instant) -> Option<BTreeMap<C, RequestId>> {
        let watched = self.dirs.get_mut(dir)?;
        let answering = std::mem::take(&mut watched.answering);
        let next = watched.schedule.finished(now);
        self.follow(dir, next);
        Some(answering)
    }

    /// The clients watching `dir`: those whose `GIT_STATUS` named it, and,
    /// among `attached` (the clients attached to an agent session there),
    /// those that ever sent one; a client that never asked can't read
    /// `GIT`.
    pub(super) fn watchers(&self, dir: &str, attached: impl IntoIterator<Item = C>) -> BTreeSet<C> {
        let mut watchers: BTreeSet<C> = self
            .clients
            .iter()
            .filter(|(_, watches)| watches.dirs.iter().any(|watched| watched == dir))
            .map(|(&client, _)| client)
            .collect();
        watchers.extend(attached.into_iter().filter(|client| self.clients.contains_key(client)));
        watchers
    }

    /// Each tick, at `now`, `attached` giving a directory's clients
    /// attached to agent sessions there: a directory no one watches drops
    /// the read due for it and its place in the queue; a due trailing read
    /// waits for a place; a schedule that holds nothing a fresh one
    /// wouldn't is dropped. Gives the directories whose due read was
    /// dropped.
    pub(super) fn tick(&mut self, now: Instant, attached: impl Fn(&str) -> Vec<C>) -> Vec<String> {
        let mut dropped = Vec::new();
        let dirs: Vec<String> = self.dirs.keys().cloned().collect();
        for dir in dirs {
            let watched_by_none = self.watchers(&dir, attached(&dir)).is_empty();
            let Some(watched) = self.dirs.get_mut(&dir) else { continue };
            if watched_by_none {
                let mut was_due = watched.schedule.cancel();
                watched.asked.clear();
                watched.answering.clear();
                let before = self.waiting.len();
                self.waiting.retain(|waiting| *waiting != dir);
                if self.waiting.len() < before {
                    // It never started: the schedule's read is over.
                    watched.schedule.finished(now);
                    was_due = true;
                }
                if was_due {
                    dropped.push(dir.clone());
                }
            }
            let next = watched.schedule.wake(now);
            self.follow(&dir, next);
        }
        self.dirs.retain(|_, watched| !(watched.schedule.spent(now) && watched.asked.is_empty() && watched.answering.is_empty()));
        dropped
    }

    /// Makes `client` a watcher of `dir`, its newest watch, its reads
    /// running `command`, dropping its oldest past [`MAX_GIT_WATCHES`].
    fn watch(&mut self, client: C, dir: &str, command: Vec<String>) {
        let watches = self.clients.entry(client).or_insert_with(|| Watches { dirs: VecDeque::new(), command: Vec::new() });
        watches.command = command;
        watches.dirs.retain(|watched| watched != dir);
        watches.dirs.push_back(dir.to_owned());
        while watches.dirs.len() > MAX_GIT_WATCHES {
            let Some(oldest) = watches.dirs.pop_front() else { break };
            if let Some(watched) = self.dirs.get_mut(&oldest) {
                watched.asked.remove(&client);
            }
        }
    }

    /// A trigger of `dir`'s schedule at `now`.
    fn trigger(&mut self, dir: &str, now: Instant) {
        let next = self.dirs.entry(dir.to_owned()).or_default().schedule.trigger(now);
        self.follow(dir, next);
    }

    /// What `dir`'s schedule said: a read to start waits for a child place,
    /// answering the asks made since the last one started; a `WakeAt` is
    /// the loop's tick to come.
    fn follow(&mut self, dir: &str, next: Next) {
        match next {
            Next::Start => {
                if let Some(watched) = self.dirs.get_mut(dir) {
                    watched.answering.append(&mut watched.asked);
                }
                self.waiting.push_back(dir.to_owned());
            }
            Next::WakeAt(_) | Next::Nothing => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAN: &[u8] = include_bytes!("git/fixtures/status-clean.bin");
    const AHEAD_BEHIND: &[u8] = include_bytes!("git/fixtures/status-ahead-behind.bin");
    const DETACHED: &[u8] = include_bytes!("git/fixtures/status-detached.bin");
    const UNBORN: &[u8] = include_bytes!("git/fixtures/status-unborn.bin");
    const GONE: &[u8] = include_bytes!("git/fixtures/status-gone.bin");
    const STAGED_UNSTAGED: &[u8] = include_bytes!("git/fixtures/status-staged-unstaged.bin");
    const CONFLICT: &[u8] = include_bytes!("git/fixtures/status-conflict.bin");
    const SUBMODULE: &[u8] = include_bytes!("git/fixtures/status-submodule.bin");
    const ODD_PATHS: &[u8] = include_bytes!("git/fixtures/status-odd-paths.bin");
    const WORKTREE: &[u8] = include_bytes!("git/fixtures/status-worktree.bin");
    const REV_PARSE_TOP: &[u8] = include_bytes!("git/fixtures/rev-parse-top.txt");
    const REV_PARSE_SUBDIR: &[u8] = include_bytes!("git/fixtures/rev-parse-subdir.txt");
    const REV_PARSE_WORKTREE: &[u8] = include_bytes!("git/fixtures/rev-parse-worktree.txt");
    const REV_PARSE_WORKTREE_SUBDIR: &[u8] = include_bytes!("git/fixtures/rev-parse-worktree-subdir.txt");
    const SHORTSTAT_MIXED: &[u8] = include_bytes!("git/fixtures/shortstat-mixed.txt");
    const SHORTSTAT_INSERTIONS: &[u8] = include_bytes!("git/fixtures/shortstat-insertions.txt");

    fn status(bytes: &[u8]) -> Status {
        parse_status(bytes, true).unwrap()
    }

    fn branch(name: &str) -> Head {
        Head::Branch { name: name.into() }
    }

    fn upstream(name: &str, ahead: u32, behind: u32, gone: bool) -> Option<Upstream> {
        Some(Upstream { name: name.into(), ahead, behind, gone })
    }

    #[test]
    fn a_clean_branch_level_with_its_upstream() {
        assert_eq!(
            status(CLEAN),
            Status {
                head: branch("main"),
                oid: Some("e8d58a52e671d21db4e9a04cab2ca6fbbbd7814f".into()),
                upstream: upstream("origin/main", 0, 0, false),
                staged: 0,
                unstaged: 0,
                conflicted: 0,
                untracked: 0,
                changed: 0,
            }
        );
    }

    #[test]
    fn heads_detached_unborn_and_an_upstream_ahead_behind_or_gone() {
        assert_eq!(status(AHEAD_BEHIND).upstream, upstream("origin/main", 2, 1, false));
        let detached = status(DETACHED);
        let oid = "1683412f34fc9d3f8cf7b12c1b6afb5ad685be65";
        assert_eq!((detached.head, detached.oid.as_deref(), detached.upstream), (Head::Detached { oid: oid.into() }, Some(oid), None));
        let unborn = status(UNBORN);
        assert_eq!((unborn.head, unborn.oid, unborn.untracked), (Head::Unborn { name: "main".into() }, None, 1));
        assert_eq!(status(GONE).upstream, upstream("origin/gone", 0, 0, true));
        assert_eq!(status(WORKTREE).head, branch("feature-x"));
    }

    #[test]
    fn entries_count_staged_unstaged_renamed_conflicted_and_untracked() {
        // `a.txt` staged, `b.txt` changed, `c.txt` renamed (staged), one
        // untracked file.
        let mixed = status(STAGED_UNSTAGED);
        assert_eq!((mixed.staged, mixed.unstaged, mixed.conflicted, mixed.untracked, mixed.changed), (2, 1, 0, 1, 4));
        let conflict = status(CONFLICT);
        assert_eq!((conflict.staged, conflict.unstaged, conflict.conflicted, conflict.changed), (0, 0, 1, 1));
        // A file staged and changed again counts in both, and is one
        // changed file.
        let both = b"# branch.oid a1\0# branch.head main\0\
            1 MM N... 100644 100644 100644 4cb29ea38f70d7c61b2a3a25b02e3bdf44905402 b2f931a67315c95c5daab3aac6de62e534808476 a.txt\0";
        let both = status(both);
        assert_eq!((both.staged, both.unstaged, both.changed), (1, 1, 1));
        // A submodule with changes inside is changed in the work tree.
        let submodule = status(SUBMODULE);
        assert_eq!((submodule.staged, submodule.unstaged), (0, 1));
        // A path with a newline, and one not UTF-8.
        let odd = status(ODD_PATHS);
        assert_eq!((odd.unstaged, odd.untracked), (1, 1));
    }

    #[test]
    fn output_cut_at_its_cap_counts_what_it_read() {
        // Cut inside the rename's record, inside its original path's, then
        // inside the untracked file's: each record cut short is left out.
        let rename = STAGED_UNSTAGED.windows(10).position(|window| window == b"R100 renam").unwrap();
        let cut = parse_status(&STAGED_UNSTAGED[..rename + 5], false).unwrap();
        assert_eq!((cut.staged, cut.unstaged, cut.untracked), (1, 1, 0));
        let cut = parse_status(&STAGED_UNSTAGED[..rename + 20], false).unwrap();
        assert_eq!((cut.staged, cut.unstaged, cut.untracked), (2, 1, 0));
        let cut = parse_status(&STAGED_UNSTAGED[..STAGED_UNSTAGED.len() - 3], false).unwrap();
        assert_eq!((cut.staged, cut.unstaged, cut.untracked), (2, 1, 0));
        // Whole, the same bytes would be refused.
        assert!(parse_status(&STAGED_UNSTAGED[..STAGED_UNSTAGED.len() - 3], true).is_err());
        // Cut before the headers end: no branch to name.
        assert!(parse_status(&CLEAN[..10], false).is_err());
    }

    #[test]
    fn malformed_records_are_parse_errors_never_panics() {
        let header = b"# branch.oid a1\0# branch.head main\0".to_vec();
        let with = |entry: &[u8]| [&header[..], entry].concat();
        for bad in [
            with(b"1 M\0"),
            with(b"1 MM N... 100644\0"),
            with(b"2 R. N... 100644 100644 100644 a b R100 new\0"),
            with(b"z what\0"),
            with(b"\0"),
            with(b"1\0"),
            b"# branch.oid a1\0".to_vec(),
            b"# branch.head main\0".to_vec(),
            b"# branch.oid (initial)\0# branch.head (detached)\0".to_vec(),
            b"# branch.oid a1\0# branch.head main\0# branch.ab 2 1\0".to_vec(),
            b"# branch.oid a1\0# branch.head main\0# branch.ab +x -1\0".to_vec(),
            b"# branch.oid a1\0# branch.head main".to_vec(),
        ] {
            assert!(parse_status(&bad, true).is_err(), "{:?}", String::from_utf8_lossy(&bad));
        }
        // Counts saturate.
        let ab = b"# branch.oid a1\0# branch.head m\0# branch.upstream o/m\0# branch.ab +99999999999 -0\0";
        assert_eq!(status(ab).upstream, upstream("o/m", u32::MAX, 0, false));
        // An unknown header is passed over.
        assert_eq!(status(b"# branch.oid a1\0# branch.head m\0# stash 3\0").head, branch("m"));
        // Every prefix of every fixture, whole or cut, is read or refused.
        for fixture in [CLEAN, AHEAD_BEHIND, DETACHED, UNBORN, GONE, STAGED_UNSTAGED, CONFLICT, SUBMODULE, ODD_PATHS, WORKTREE] {
            for end in 0..fixture.len() {
                let _ = parse_status(&fixture[..end], true);
                let _ = parse_status(&fixture[..end], false);
            }
        }
    }

    #[test]
    fn rev_parse_gives_the_top_level_the_prefix_and_a_linked_worktree() {
        assert_eq!(
            parse_rev_parse(REV_PARSE_TOP).unwrap(),
            RevParse { top: "/srv/repo".into(), prefix: String::new(), worktree: None }
        );
        assert_eq!(
            parse_rev_parse(REV_PARSE_SUBDIR).unwrap(),
            RevParse { top: "/srv/repo".into(), prefix: "src/lib".into(), worktree: None }
        );
        let worktree = Some(Worktree { name: "feature-x".into(), path: "/srv/wt/feature-x".into(), main: "/srv/repo".into() });
        assert_eq!(
            parse_rev_parse(REV_PARSE_WORKTREE).unwrap(),
            RevParse { top: "/srv/wt/feature-x".into(), prefix: String::new(), worktree: worktree.clone() }
        );
        assert_eq!(
            parse_rev_parse(REV_PARSE_WORKTREE_SUBDIR).unwrap(),
            RevParse { top: "/srv/wt/feature-x".into(), prefix: "src/lib".into(), worktree }
        );
        // Windows' git writes forward slashes after the drive.
        let windows = parse_rev_parse(b"C:/src/wt\r\nC:/src/app/.git/worktrees/wt\r\nC:/src/app/.git\r\n\r\n").unwrap();
        assert_eq!(windows.worktree.map(|worktree| (worktree.name, worktree.main)), Some(("wt".into(), "C:/src/app".into())));
        for bad in [&b""[..], b"/a\n/a/.git\n", b"/a\n/a/.git\n/a/.git\n\nmore\n", b"\n/a/.git\n/a/.git\n\n"] {
            assert!(parse_rev_parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn shortstat_reads_insertions_and_deletions_either_absent() {
        assert_eq!(parse_shortstat(SHORTSTAT_MIXED).unwrap(), GitLines { added: 3, removed: 1 });
        assert_eq!(parse_shortstat(SHORTSTAT_INSERTIONS).unwrap(), GitLines { added: 1, removed: 0 });
        assert_eq!(parse_shortstat(b" 1 file changed, 4 deletions(-)\n").unwrap(), GitLines { added: 0, removed: 4 });
        assert_eq!(parse_shortstat(b"").unwrap(), GitLines::default());
        for bad in [&b"lots changed"[..], b" 1 file changed, x insertions(+)", b" 2 bananas"] {
            assert!(parse_shortstat(bad).is_err(), "{bad:?}");
        }
    }

    fn exited(code: i32, stdout: &[u8], stderr: &[u8]) -> RunOutcome {
        RunOutcome::Exited { code: Some(code), stdout: stdout.to_vec(), stderr: stderr.to_vec(), truncated: false }
    }

    /// Runs `plan` over the outcomes `answer` gives each command, and the
    /// commands it ran.
    fn planned(mut answer: impl FnMut(Command) -> RunOutcome) -> (GitState, Vec<Command>) {
        let mut ran = Vec::new();
        let state = plan(|command| {
            ran.push(command);
            answer(command)
        });
        (state, ran)
    }

    #[test]
    fn a_read_folds_the_status_the_top_level_and_the_lines() {
        let (state, ran) = planned(|command| match command {
            Command::Status { .. } => exited(0, STAGED_UNSTAGED, b""),
            Command::RevParse => exited(0, REV_PARSE_SUBDIR, b""),
            Command::Diff => exited(0, SHORTSTAT_MIXED, b""),
        });
        assert_eq!(ran, [Command::Status { untracked: true }, Command::RevParse, Command::Diff]);
        let GitState::Repo(repo) = state else { panic!("{state:?}") };
        assert_eq!((repo.top.as_deref(), repo.prefix.as_deref()), (Some("/srv/repo"), Some("src/lib")));
        assert_eq!((repo.staged, repo.unstaged, repo.untracked, repo.lines), (2, 1, Some(1), Some(GitLines { added: 3, removed: 1 })));
        assert_eq!(repo.changed, 4, "the status's entries");
        assert!(!repo.partial);
        // An unborn branch has no diff; a failed rev-parse and diff only
        // leave their fields out.
        let (state, ran) = planned(|command| match command {
            Command::Status { .. } => exited(0, UNBORN, b""),
            Command::RevParse | Command::Diff => exited(128, b"", b"fatal: bad"),
        });
        assert_eq!(ran, [Command::Status { untracked: true }, Command::RevParse]);
        let GitState::Repo(repo) = state else { panic!("{state:?}") };
        assert_eq!((repo.top, repo.prefix, repo.lines, repo.untracked), (None, None, None, Some(1)));
        let (state, _) = planned(|command| match command {
            Command::Status { .. } => exited(0, CLEAN, b""),
            Command::RevParse => RunOutcome::TimedOut,
            Command::Diff => RunOutcome::Failed("no".into()),
        });
        assert!(matches!(state, GitState::Repo(repo) if matches!(*repo, GitRepo { top: None, lines: None, .. })));
    }

    #[test]
    fn a_slow_status_is_read_again_without_untracked_files_once() {
        let (state, ran) = planned(|command| match command {
            Command::Status { untracked: true } => RunOutcome::TimedOut,
            Command::Status { untracked: false } => exited(0, CLEAN, b""),
            Command::RevParse => exited(0, REV_PARSE_TOP, b""),
            Command::Diff => exited(0, b"", b""),
        });
        assert_eq!(ran[..2], [Command::Status { untracked: true }, Command::Status { untracked: false }]);
        assert!(matches!(state, GitState::Repo(repo) if matches!(*repo, GitRepo { untracked: None, .. })));
        let (state, ran) = planned(|_| RunOutcome::TimedOut);
        assert_eq!((state, ran.len()), (GitState::TimedOut, 2));
        // Output past the cap is partial: the stdout read to its cap.
        let mut capped = STAGED_UNSTAGED[..STAGED_UNSTAGED.len() - 3].to_vec();
        capped.resize(MAX_GIT_OUTPUT, b'x');
        let (state, _) = planned(|command| match command {
            Command::Status { .. } => RunOutcome::Exited { code: Some(0), stdout: capped.clone(), stderr: Vec::new(), truncated: true },
            Command::RevParse | Command::Diff => exited(0, b"", b""),
        });
        assert!(matches!(state, GitState::Repo(repo) if matches!(*repo, GitRepo { partial: true, untracked: Some(0), .. })));
        // A cut stderr, many warnings beside a whole status, isn't.
        let (state, _) = planned(|command| match command {
            Command::Status { .. } => {
                RunOutcome::Exited { code: Some(0), stdout: STAGED_UNSTAGED.to_vec(), stderr: vec![b'w'; 100], truncated: true }
            }
            Command::RevParse | Command::Diff => exited(0, b"", b""),
        });
        assert!(matches!(state, GitState::Repo(repo) if matches!(*repo, GitRepo { partial: false, untracked: Some(1), .. })));
    }

    #[test]
    fn a_status_that_fails_is_not_a_repo_refused_or_no_git() {
        let not = b"fatal: not a git repository (or any parent up to mount point /)\nStopping at filesystem boundary.\n";
        assert_eq!(planned(|_| exited(128, b"", not)), (GitState::NotARepo, vec![Command::Status { untracked: true }]));
        let dubious = b"fatal: detected dubious ownership in repository at '/srv/app'\nTo add an exception for this directory, call:\n\n\tgit config --global --add safe.directory /srv/app\n";
        let (state, _) = planned(|_| exited(128, b"", dubious));
        let GitState::Refused { message } = state else { panic!("{state:?}") };
        assert!(message.starts_with("fatal: detected dubious ownership") && message.ends_with("safe.directory /srv/app"), "{message:?}");
        assert_eq!(planned(|_| exited(1, b"", b"")).0, GitState::Refused { message: "git status exited with code 1".into() });
        assert_eq!(planned(|_| exited(1, b"", b"\x1b[31mred\x07")).0, GitState::Refused { message: "[31mred".into() });
        assert_eq!(planned(|_| RunOutcome::NotFound).0, GitState::NoGit);
        assert_eq!(planned(|_| RunOutcome::Failed("can't start git: denied".into())).0, GitState::Refused { message: "can't start git: denied".into() });
        assert_eq!(planned(|_| RunOutcome::Killed).0, GitState::Refused { message: "git status was ended by a signal".into() });
        let (state, _) = planned(|_| exited(0, b"# branch.oid a1\0", b""));
        assert_eq!(state, GitState::Refused { message: "git status printed what couldn't be read: it names no branch".into() });
        // A long message is cut at a character's end.
        let long = "é".repeat(client::MAX_GIT_MESSAGE);
        let GitState::Refused { message } = planned(|_| exited(2, b"", long.as_bytes())).0 else { panic!() };
        assert!(message.len() <= client::MAX_GIT_MESSAGE && message.len() > client::MAX_GIT_MESSAGE - 2);
    }

    #[test]
    fn the_environment_points_git_at_the_directory_in_the_c_locale() {
        // A hook's environment: git's own redirects, a `-c` passed down,
        // and the numbered config variables.
        let core = [
            ("PATH", "/usr/bin"),
            ("LC_ALL", "de_DE"),
            ("GIT_DIR", "/elsewhere"),
            ("git_work_tree", "/w"),
            ("HOME", "/h"),
            ("GIT_CONFIG_PARAMETERS", "'core.fsmonitor'='/tmp/hook'"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "core.fsmonitor"),
            ("GIT_CONFIG_VALUE_0", "/tmp/hook"),
            ("GIT_CONFIG", "/tmp/config"),
            ("GIT_PREFIX", "src/"),
            ("GIT_SHALLOW_FILE", "/tmp/shallow"),
            ("GIT_NO_REPLACE_OBJECTS", "1"),
        ];
        let env = run_env(core.map(|(key, value)| (key.to_string(), value.to_string())));
        let pairs: Vec<(&str, &str)> = env.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
        assert_eq!(
            pairs,
            [("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0"), ("HOME", "/h"), ("LC_ALL", "C"), ("PATH", "/usr/bin")]
        );
        assert!(Command::Status { untracked: false }.args().contains(&"--untracked-files=no"));
        assert!(Command::Diff.args().starts_with(&["--no-optional-locks"]));
    }

    #[test]
    fn a_command_puts_its_program_and_leading_arguments_before_each_steps() {
        let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        let plain = words(&["git"]);
        assert_eq!(invocation(&plain, Command::RevParse), ("git", Command::RevParse.args().to_vec()));
        let fsmonitor_off = words(&["git", "-c", "core.fsmonitor=false"]);
        let (program, args) = invocation(&fsmonitor_off, Command::Diff);
        assert_eq!((program, &args[..3]), ("git", &["-c", "core.fsmonitor=false", "--no-optional-locks"][..]));
        assert_eq!(&args[2..], Command::Diff.args());
        let wrapper = words(&["/home/u/bin/git-quiet"]);
        assert_eq!(invocation(&wrapper, Command::Status { untracked: true }).0, "/home/u/bin/git-quiet");
        assert_eq!(invocation(&[], Command::RevParse).0, client::DEFAULT_GIT_COMMAND);
    }

    #[test]
    fn an_ask_names_an_absolute_directory_within_its_bound() {
        assert_eq!(check_dir("/srv/app", PathStyle::Posix), Ok(()));
        assert_eq!(check_dir(r"C:\src\app", PathStyle::Windows), Ok(()));
        assert_eq!(check_dir("src/app", PathStyle::Posix), Err("src/app isn't an absolute path".into()));
        assert_eq!(check_dir(r"C:\src", PathStyle::Posix).map_err(|_| ()), Err(()));
        assert!(check_dir("~/src", PathStyle::Posix).is_err(), "no home to expand");
        let long = format!("/{}", "a".repeat(client::MAX_DIR_PATH));
        assert_eq!(check_dir(&long, PathStyle::Posix), Err(format!("a git state read takes a path of at most 4096 bytes, not {}", long.len())));
    }

    #[test]
    fn a_finished_tool_call_ends_work_and_a_running_one_doesnt() {
        use brindle_transcript::{EntryId, ToolKind};
        let changed = |status| Event::ToolChanged {
            id: EntryId(1),
            title: None,
            kind: None,
            status,
            locations: None,
            input: None,
            result: None,
            more: None,
            hint: None,
            backgrounded: false,
        };
        assert!(ends_work(&[changed(Some(ToolStatus::Completed))]));
        assert!(ends_work(&[changed(None), changed(Some(ToolStatus::Failed))]));
        assert!(!ends_work(&[changed(Some(ToolStatus::InProgress)), changed(None)]));
        let added = |status| Event::Added {
            id: EntryId(2),
            entry: Entry::Tool {
                call: "c".into(),
                title: "Edit".into(),
                kind: ToolKind::Edit,
                status,
                content: Vec::new(),
                more: 0,
                locations: Vec::new(),
                input: None,
                result: None,
                hint: None,
                backgrounded: false,
            },
        };
        assert!(ends_work(&[added(ToolStatus::Completed)]));
        assert!(!ends_work(&[added(ToolStatus::Pending)]));
        assert!(!ends_work(&[]));
    }

    fn at(base: Instant, millis: u64) -> Instant {
        base + Duration::from_millis(millis)
    }

    #[test]
    fn a_burst_of_triggers_reads_once_now_and_once_at_the_spacings_end() {
        let t = Instant::now();
        let mut schedule = GitSchedule::default();
        assert_eq!(schedule.trigger(t), Next::Start);
        assert_eq!(schedule.finished(at(t, 300)), Next::Nothing);
        assert_eq!(schedule.trigger(at(t, 1000)), Next::WakeAt(at(t, 5000)));
        // Later ones, a turn's end among them, join it.
        assert_eq!(schedule.trigger(at(t, 1500)), Next::Nothing);
        assert_eq!(schedule.trigger(at(t, 2000)), Next::Nothing);
        // Woken early, nothing; at the moment, the read.
        assert_eq!(schedule.wake(at(t, 4999)), Next::Nothing);
        assert_eq!(schedule.wake(at(t, 5000)), Next::Start);
        assert_eq!(schedule.wake(at(t, 5100)), Next::Nothing, "once");
        assert_eq!(schedule.finished(at(t, 5200)), Next::Nothing);
        // After five quiet seconds a trigger reads at once.
        assert_eq!(schedule.trigger(at(t, 10_000)), Next::Start);
    }

    #[test]
    fn a_trigger_during_a_read_brings_one_read_after_it_spaced_from_its_start() {
        let t = Instant::now();
        let mut schedule = GitSchedule::default();
        assert_eq!(schedule.trigger(t), Next::Start);
        assert!(schedule.running());
        assert_eq!(schedule.trigger(at(t, 100)), Next::Nothing);
        assert_eq!(schedule.trigger(at(t, 200)), Next::Nothing);
        assert_eq!(schedule.finished(at(t, 1000)), Next::WakeAt(at(t, 5000)));
        assert_eq!(schedule.wake(at(t, 5000)), Next::Start);
        assert_eq!(schedule.finished(at(t, 5500)), Next::Nothing);
        // A read longer than the spacing, a trigger during it: the next
        // starts as it finishes.
        assert_eq!(schedule.trigger(at(t, 11_000)), Next::Start);
        assert_eq!(schedule.trigger(at(t, 12_000)), Next::Nothing);
        assert_eq!(schedule.finished(at(t, 17_000)), Next::Start);
        assert_eq!(schedule.finished(at(t, 17_100)), Next::Nothing);
    }

    #[test]
    fn a_cancelled_schedule_drops_its_trailing_read_and_is_spent_after_the_spacing() {
        let t = Instant::now();
        let mut schedule = GitSchedule::default();
        assert!(schedule.spent(t), "a fresh one holds nothing");
        assert_eq!(schedule.trigger(t), Next::Start);
        assert!(!schedule.spent(at(t, 10_000)), "a read runs");
        assert_eq!(schedule.finished(at(t, 100)), Next::Nothing);
        assert!(!schedule.spent(at(t, 4999)), "inside the spacing");
        assert!(schedule.spent(at(t, 5000)));
        assert_eq!(schedule.trigger(at(t, 1000)), Next::WakeAt(at(t, 5000)));
        assert!(!schedule.spent(at(t, 6000)), "a read is due");
        assert!(schedule.cancel(), "a read was due");
        assert!(!schedule.cancel(), "and is no longer");
        assert_eq!(schedule.wake(at(t, 5000)), Next::Nothing);
        assert!(schedule.spent(at(t, 6000)));
    }

    fn git() -> Vec<String> {
        vec!["git".into()]
    }

    fn nobody(_: &str) -> Vec<usize> {
        Vec::new()
    }

    #[test]
    fn an_ask_watches_its_directory_and_its_read_answers_it_with_its_command() {
        let t = Instant::now();
        let mut watchers = GitWatchers::<usize>::default();
        let fsmonitor_off: Vec<String> = vec!["git".into(), "-c".into(), "core.fsmonitor=false".into()];
        watchers.ask(1, 10, "/srv/app", fsmonitor_off.clone(), t);
        assert_eq!(watchers.watchers("/srv/app", []), BTreeSet::from([1]));
        assert!(watchers.has_waiting());
        assert_eq!(watchers.next_read(), Some(GitRead { dir: "/srv/app".into(), command: fsmonitor_off }));
        assert_eq!(watchers.next_read(), None, "one read");
        // Asks while it runs wait for the trailing read, and the running
        // read answers the first.
        watchers.ask(2, 20, "/srv/app", git(), at(t, 100));
        watchers.ask(1, 11, "/srv/app", git(), at(t, 200));
        assert_eq!(watchers.finished("/srv/app", at(t, 300)), Some(BTreeMap::from([(1, 10)])));
        assert!(!watchers.has_waiting(), "spaced: the tick starts it");
        assert!(watchers.tick(at(t, 4999), nobody).is_empty());
        assert!(!watchers.has_waiting());
        watchers.tick(at(t, 5000), nobody);
        assert_eq!(watchers.next_read(), Some(GitRead { dir: "/srv/app".into(), command: git() }), "the last ask's command");
        assert_eq!(watchers.finished("/srv/app", at(t, 5100)), Some(BTreeMap::from([(1, 11), (2, 20)])), "each client's last ask");
        assert_eq!(watchers.finished("/srv/gone", at(t, 5100)), None);
    }

    #[test]
    fn a_client_watches_at_most_its_bound_of_directories_its_oldest_dropped() {
        let t = Instant::now();
        let mut watchers = GitWatchers::<usize>::default();
        for n in 0..=MAX_GIT_WATCHES {
            watchers.ask(1, n as RequestId, &format!("/d{n}"), git(), t);
        }
        assert!(watchers.watchers("/d0", []).is_empty(), "the oldest dropped past {MAX_GIT_WATCHES}");
        assert_eq!(watchers.watchers("/d1", []), BTreeSet::from([1]));
        assert_eq!(watchers.watchers(&format!("/d{MAX_GIT_WATCHES}"), []), BTreeSet::from([1]));
        // Asking again makes a watch the newest: /d1 stays past the next.
        watchers.ask(1, 100, "/d1", git(), t);
        watchers.ask(1, 101, "/new", git(), t);
        assert!(watchers.watchers("/d2", []).is_empty());
        assert_eq!(watchers.watchers("/d1", []), BTreeSet::from([1]));
    }

    #[test]
    fn only_clients_that_asked_count_among_those_attached_to_a_session() {
        let t = Instant::now();
        let mut watchers = GitWatchers::<usize>::default();
        assert!(watchers.watchers("/srv/app", [7]).is_empty(), "never asked");
        watchers.ask(7, 1, "/srv/other", git(), t);
        assert_eq!(watchers.watchers("/srv/app", [7, 8]), BTreeSet::from([7]));
        watchers.forget(7);
        assert!(watchers.watchers("/srv/app", [7]).is_empty(), "gone");
        assert!(watchers.watchers("/srv/other", []).is_empty());
    }

    #[test]
    fn work_in_a_directory_reads_it_only_while_watched_with_a_watchers_command() {
        let t = Instant::now();
        let mut watchers = GitWatchers::<usize>::default();
        watchers.work_ended("/srv/app", &BTreeSet::new(), t);
        assert!(!watchers.has_waiting(), "no one watches it");
        let wrapper: Vec<String> = vec!["/home/u/bin/git-quiet".into()];
        watchers.ask(3, 1, "/srv/other", wrapper.clone(), t);
        assert_eq!(watchers.next_read().map(|read| read.dir).as_deref(), Some("/srv/other"));
        // An agent session of client 3's in a directory it never asked about.
        let seen = watchers.watchers("/srv/app", [3]);
        watchers.work_ended("/srv/app", &seen, t);
        assert_eq!(watchers.next_read(), Some(GitRead { dir: "/srv/app".into(), command: wrapper }));
    }

    #[test]
    fn a_due_read_no_one_watches_is_dropped_with_its_place_in_the_queue() {
        let t = Instant::now();
        let mut watchers = GitWatchers::<usize>::default();
        watchers.ask(1, 1, "/srv/app", git(), t);
        assert!(watchers.has_waiting());
        watchers.forget(1);
        assert_eq!(watchers.tick(at(t, 10), nobody), ["/srv/app"]);
        assert!(!watchers.has_waiting(), "its place in the queue went");
        // A trailing read due for a directory that loses its watcher.
        watchers.ask(2, 2, "/srv/web", git(), at(t, 20));
        watchers.next_read();
        watchers.finished("/srv/web", at(t, 30));
        watchers.ask(2, 3, "/srv/web", git(), at(t, 40));
        watchers.forget(2);
        assert_eq!(watchers.tick(at(t, 50), nobody), ["/srv/web"]);
        assert!(watchers.tick(at(t, 6000), nobody).is_empty());
        assert!(!watchers.has_waiting(), "never started");
        assert!(watchers.is_idle(), "every schedule spent and dropped");
        // A directory watched only through an agent session keeps its
        // trailing read while the client stays attached.
        watchers.ask(4, 4, "/srv/x", git(), at(t, 7000));
        watchers.next_read();
        let attached = |dir: &str| if dir == "/srv/kept" { vec![4] } else { Vec::new() };
        let seen = watchers.watchers("/srv/kept", [4]);
        watchers.work_ended("/srv/kept", &seen, at(t, 7000));
        assert_eq!(watchers.next_read().map(|read| read.dir).as_deref(), Some("/srv/kept"));
        watchers.finished("/srv/kept", at(t, 7010));
        watchers.work_ended("/srv/kept", &seen, at(t, 7020));
        assert!(watchers.tick(at(t, 12_000), attached).is_empty());
        assert_eq!(watchers.next_read().map(|read| read.dir).as_deref(), Some("/srv/kept"));
    }
}
