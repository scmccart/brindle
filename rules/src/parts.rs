//! A command of several parts, such as `cargo test && git status`, divided so
//! that the rules can decide each of them (OpenSpec change
//! `agents-rules-joined-commands`, decisions 5, 7, and 8).
//!
//! **A text is divided only when every shell that may read it runs these
//! parts, and nothing else.** bash, zsh, fish, PowerShell, and `cmd` agree on
//! few signs, and on those only while each part is a simple command
//! ([`command::simple_words`]). `;` and a line break are read in a second way
//! too, as `cmd` takes them, and the rules have to allow both readings.
//!
//! Why a sign in quotes is never taken for one: a simple command has every
//! quote closed and no sign in it. So at each sign that is found, every quote
//! before it is closed, or the part before it isn't simple, and then nothing
//! is divided.

use std::borrow::Cow;

use serde_json::Value;

use crate::command::{self, ERRORS_TOO};
use crate::path;
use crate::relative::is_rooted;
use crate::shell::Written;

/// The most parts of a command, and the longest text that is divided. The
/// longest captured one has 3.
const PARTS: usize = 16;
const TEXT: usize = 8 * 1024;

/// The most directories that the parts of a command are looked at from, for
/// Brindle's own files: what three `cd`s one after another lead to. An ordinary
/// command has one or two. The look isn't paid for by a request's steps, so
/// this and [`TEXT`] bound it.
const PLACES: usize = 8;

/// The words of a shell's language: what starts with one is no command by
/// itself. bash's, zsh's, fish's, PowerShell's, and `cmd`'s.
const OF_THE_LANGUAGE: [&str; 54] = [
    "if", "then", "else", "elif", "elseif", "fi", "case", "esac", "for", "foreach", "select", "while", "until", "do", "done", "in",
    "function", "time", "coproc", "repeat", "noglob", "nocorrect", "and", "or", "not", "begin", "process", "end", "clean", "switch",
    "try", "catch", "finally", "trap", "return", "exit", "throw", "break", "continue", "param", "dynamicparam", "filter", "class",
    "enum", "data", "using", "workflow", "parallel", "sequence", "inlinescript", "configuration", "rem", "goto", "call",
];

/// What changes the shell for the parts after it: which program a name is, a
/// variable, or an option. No list of these is whole
/// (`docs/permission-rules.md` says so).
const CHANGES_THE_SHELL: [&str; 105] = [
    ".", "source", "eval", "exec", "builtin", "command", "export", "alias", "unalias", "abbr", "set", "unset", "setenv", "unsetenv",
    "setopt", "unsetopt", "shopt", "enable", "disable", "emulate", "zmodload", "autoload", "typeset", "declare", "local", "readonly",
    "integer", "float", "read", "mapfile", "readarray", "vared", "let", "hash", "rehash", "umask", "ulimit", "prompt", "path",
    "doskey", "setlocal", "endlocal", "subst", "assoc", "ftype", "pathext",
    // `getopts a PATH -a` makes the PATH `a`, and `wait -p PATH` empties it.
    "getopts", "wait", "sched", "private", "nameref", "limit", "unlimit", "zparseopts", "getln", "functions", "unfunction", "unhash",
    "fish_add_path", "__fish_macos_set_env",
    // zsh's that write what they find to a variable, and `shift PATH=3`, which
    // it takes for a sum. bash's `compgen -V` is alike.
    "shift", "zformat", "zstyle", "zregexparse", "strftime", "zstat", "zselect", "zgetattr", "pcre_match", "sysopen", "sysread", "sysseek", "syswrite",
    "compgen",
    // PowerShell's.
    "enter-pshostprocess", "remove-alias", "set-alias", "sal", "new-alias", "nal", "import-alias", "ipal", "set-variable", "sv", "new-variable", "nv", "set-item", "si",
    "import-module", "ipmo", "new-module", "nmo", "remove-module", "rmo", "import-pssession", "ipsn", "enter-pssession", "etsn",
    "new-psdrive", "ndr", "mount", "add-type", "update-typedata", "invoke-expression", "iex",
];

/// PowerShell's drives that hold no files, and a class's member: what is
/// written to one changes what a later part runs.
const OTHER_DRIVES: [&str; 5] = ["env:", "function:", "alias:", "variable:", "::"];

/// What goes to another directory, by any name it has.
const MOVES: [&str; 11] =
    ["cd", "chdir", "pushd", "popd", "set-location", "sl", "push-location", "pop-location", "cdh", "prevd", "nextd"];

/// The word that a part after a `|` is tried with too. It says nothing, and no
/// rule is about it.
const ONE_MORE: &str = "AnotherArgument";

/// What the directories of a command's parts go by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Around<'a> {
    pub(crate) written: Written,
    /// The session's directory.
    pub(crate) cwd: &'a str,
    /// The one that the request says the command runs in.
    pub(crate) directory: Option<&'a str>,
    /// Those of the session's repository.
    pub(crate) worktrees: &'a [String],
}

/// A command that is divided, which only [`Joined::of`] makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    /// Two at least.
    parts: Vec<Part>,
    /// The second reading, with a space for each `;` and each line break, or
    /// nothing when there is none of them.
    as_one: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    /// Its text. A JSON value, since what a filter gives borrows it.
    pub(crate) text: Value,
    pub(crate) needs: Needs,
    pub(crate) runs_in: RunsIn,
}

/// What a part needs for the whole to be allowed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Needs {
    /// An `allow` rule that matches it.
    Rule,
    /// One that matches it with one more argument too, which is this text.
    /// What comes through a `|` may be a program (`… | python`), and a rule for
    /// exactly `python` isn't about one.
    RuleWithOpenArguments(Value),
    Nothing(Free),
}

/// A part that does nothing by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Free {
    /// It goes to a directory of the session's.
    Cd,
    /// It shortens the output before it.
    CutsOutput,
}

/// The directory that a part runs in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RunsIn {
    /// The one that the request says, if it does.
    AsSent,
    There(Value),
    /// This one, or the one that the request says: the `cd` may have failed.
    Either(Value),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
    And,
    Or,
    Pipe,
    Semicolon,
    Break,
}

impl Sign {
    /// The sign that `text` starts with, and its length. The longest go first.
    fn at_the_start_of(text: &str) -> Option<(Sign, usize)> {
        let signs = [("&&", Sign::And), ("||", Sign::Or), ("|", Sign::Pipe), (";", Sign::Semicolon), ("\n", Sign::Break)];
        signs.into_iter().find(|(written, _)| text.starts_with(written)).map(|(written, sign)| (sign, written.len()))
    }

    /// Whether `cmd` may read it as something else than an end of a command.
    fn may_be_a_space(self) -> bool {
        match self {
            Sign::Semicolon | Sign::Break => true,
            Sign::And | Sign::Or | Sign::Pipe => false,
        }
    }

    /// Whether what is after it runs only if what is before it did its work.
    fn needs_success(self) -> bool {
        match self {
            Sign::And => true,
            Sign::Or | Sign::Pipe | Sign::Semicolon | Sign::Break => false,
        }
    }
}

/// The text of a part, and the sign before it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece<'t> {
    after: Option<Sign>,
    text: Cow<'t, str>,
}

impl Joined {
    /// The parts of `text`, or `None` when it is one command, or can't be
    /// divided without a doubt.
    pub(crate) fn of(text: &str, around: &Around<'_>) -> Option<Joined> {
        let pieces = divide(text)?;
        if !(2..=PARTS).contains(&pieces.len()) {
            return None;
        }
        let parts = placed(&pieces, around)?;
        let as_one = match read_as_one(&pieces) {
            Some(pieces) => placed(&pieces, around)?,
            None => Vec::new(),
        };
        Some(Joined { parts, as_one })
    }

    /// Every part of both readings, in the order of the first and then of the
    /// second, without those of the second that are in the first too.
    pub(crate) fn each(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().chain(self.as_one.iter().filter(|part| !self.parts.contains(part)))
    }

    /// The parts of the first reading.
    pub(crate) fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The commands that bash and PowerShell run from it, in their order.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().map(Part::text)
    }

    /// Whether `is_theirs` holds for a part's text in a directory that it may
    /// run in, where `None` is the session's. Every `cd` is followed, whatever
    /// its argument is, and one that leads to an unknown place counts.
    pub(crate) fn reaches(&self, around: &Around<'_>, is_theirs: impl Fn(&str, Option<&str>) -> bool) -> bool {
        [&self.parts, &self.as_one].into_iter().any(|parts| {
            let Some(places) = places(parts, around) else {
                return true;
            };
            parts.iter().any(|part| places.iter().any(|place| is_theirs(part.text(), place.as_deref())))
        })
    }
}

impl Part {
    pub(crate) fn text(&self) -> &str {
        self.text.as_str().unwrap_or_default()
    }
}

/// The pieces of `text`, none of them empty, or `None` for a sign that isn't
/// one of [`Sign`]'s.
fn divide<'t>(text: &'t str) -> Option<Vec<Piece<'t>>> {
    if text.len() > TEXT {
        return None;
    }
    let (mut pieces, mut after, mut start, mut at) = (Vec::new(), None, 0, 0);
    let piece = |after, text: &'t str| {
        let text = text.trim_matches(' ');
        (!text.is_empty()).then_some(Piece { after, text: Cow::Borrowed(text) })
    };
    while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty()) {
        // Before the `&` in it is looked at.
        if rest.starts_with(ERRORS_TOO) {
            at += ERRORS_TOO.len();
        } else if let Some((sign, length)) = Sign::at_the_start_of(rest) {
            let piece = piece(after, text.get(start..at)?)?;
            // PowerShell goes on in the next line after a `,`.
            if sign == Sign::Break && without_errors(&piece.text).ends_with(',') {
                return None;
            }
            pieces.push(piece);
            at += length;
            (after, start) = (Some(sign), at);
        } else if rest.starts_with(['&', '\r']) {
            return None;
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    pieces.push(piece(after, text.get(start..)?)?);
    Some(pieces)
}

/// A part's text without the `2>&1` at its end.
fn without_errors(text: &str) -> &str {
    text.strip_suffix(ERRORS_TOO).unwrap_or(text).trim_end_matches(' ')
}

/// The second reading, when a sign of `pieces` has one.
fn read_as_one<'t>(pieces: &[Piece<'t>]) -> Option<Vec<Piece<'t>>> {
    let goes_on = |piece: &Piece<'_>| piece.after.is_some_and(Sign::may_be_a_space);
    if !pieces.iter().any(goes_on) {
        return None;
    }
    let mut read: Vec<Piece<'t>> = Vec::new();
    for piece in pieces {
        match read.last_mut().filter(|_| goes_on(piece)) {
            Some(before) => {
                before.text = Cow::Owned(format!("{} {}", without_errors(&before.text), piece.text));
            }
            None => read.push(piece.clone()),
        }
    }
    Some(read)
}

/// The parts that `pieces` are, with what each needs and where it runs, or
/// `None` when one of them isn't a simple command, or may be more than itself.
fn placed(pieces: &[Piece<'_>], around: &Around<'_>) -> Option<Vec<Part>> {
    let words = |piece: &Piece<'_>| -> Option<Vec<String>> {
        Some(command::simple_words(&piece.text, around.written)?.into_iter().map(str::to_owned).collect())
    };
    let words: Vec<Vec<String>> = pieces.iter().map(words).collect::<Option<_>>()?;
    let last = pieces.len().checked_sub(1)?;
    if words.iter().enumerate().any(|(at, words)| is_more_than_a_command(words, at == last)) {
        return None;
    }
    let spoken: Vec<(&Piece<'_>, &[String])> = pieces.iter().zip(words.iter().map(Vec::as_slice)).collect();
    let (mut parts, mut now) = (Vec::new(), RunsIn::AsSent);
    // The commands between which there is no `|` run one after the other.
    let mut pipes = spoken.chunk_by(|_, (next, _)| next.after == Some(Sign::Pipe)).peekable();
    while let Some(pipe) = pipes.next() {
        let sign = pipe.first().and_then(|(piece, _)| piece.after);
        if let (Some(false), RunsIn::There(directory)) = (sign.map(Sign::needs_success), &now) {
            now = RunsIn::Either(directory.clone());
        }
        let next = pipes.peek().and_then(|next| next.first()).and_then(|(piece, _)| piece.after);
        let free = match pipe {
            [(Piece { after: None, .. }, words)] if next == Some(Sign::And) => free_cd(words, around),
            _ => None,
        };
        let moves = pipe.iter().any(|(_, words)| is_a_move(words));
        // Which part of a pipe a shell runs by itself is each shell's own.
        if moves && pipe.len() > 1 {
            now = RunsIn::Unknown;
        }
        for (piece, words) in pipe {
            let needs = match piece.after {
                _ if free.is_some() => Needs::Nothing(Free::Cd),
                // Windows has none of the three, and `cmd` would run a
                // `head.bat` of the project.
                Some(Sign::Pipe) if only_cuts_output(words) && !around.written.may_be_cmds() => Needs::Nothing(Free::CutsOutput),
                Some(Sign::Pipe) => Needs::RuleWithOpenArguments(with_one_more(&piece.text).into()),
                Some(Sign::And | Sign::Or | Sign::Semicolon | Sign::Break) | None => Needs::Rule,
            };
            parts.push(Part { text: piece.text.as_ref().into(), needs, runs_in: now.clone() });
        }
        if let Some(there) = free {
            now = there;
        } else if moves {
            now = RunsIn::Unknown;
        }
    }
    Some(parts)
}

/// `text` with [`ONE_MORE`] at its end.
fn with_one_more(text: &str) -> String {
    let errors_too = if text.ends_with(ERRORS_TOO) { format!(" {ERRORS_TOO}") } else { String::new() };
    format!("{} {ONE_MORE}{errors_too}", without_errors(text))
}

/// The names that a command's first word may have: itself, what is before its
/// first sign (`cmd` ends the name of a command of its own there, as in
/// `set/p`), and its last name without the end that Windows knows a program
/// by. Each without the `@` that `cmd` takes before one.
fn names(word: &str) -> [&str; 3] {
    let word = word.trim_start_matches('@');
    [word, before_a_sign(word), command::program_name(word).trim_start_matches('@')]
}

fn before_a_sign(word: &str) -> &str {
    word.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_')).next().unwrap_or(word)
}

fn is_one_of(word: &str, known: &[&str]) -> bool {
    names(word).iter().any(|name| known.iter().any(|known| name.eq_ignore_ascii_case(known)))
}

/// Whether a part isn't, or may not be, one command that leaves the shell as
/// it was for the next.
fn is_more_than_a_command(words: &[String], is_last: bool) -> bool {
    let Some((program, arguments)) = words.split_first() else {
        return true;
    };
    // `PATH=./x` alone, or before a command. `-` is a word of zsh's.
    if program.contains('=') || program == "-" || is_one_of(program, &OF_THE_LANGUAGE) {
        return true;
    }
    let other_drive = |word: &String| {
        let word = word.to_ascii_lowercase();
        OTHER_DRIVES.iter().any(|drive| word.contains(drive))
    };
    // `print -rv PATH a`, and zsh's `test -t PATH=3`, which takes the word
    // after the `-t` for a sum.
    let sets_a_variable = is_one_of(program, &["printf", "print"]) && arguments.iter().any(|word| word.starts_with('-') && word.contains('v'))
        || is_one_of(program, &["test", "["]) && arguments.iter().any(|word| word == "-t");
    !is_last && (is_one_of(program, &CHANGES_THE_SHELL) || sets_a_variable || words.iter().any(other_drive))
}

/// A drive alone, which `cmd` and PowerShell go to.
fn is_a_drive(word: &str) -> bool {
    let word = word.trim_start_matches('@');
    word.len() == 2 && word.starts_with(|c: char| c.is_ascii_alphabetic()) && word.ends_with(':')
}

/// Whether a part may go to another directory. Some shells go to one that
/// stands alone.
fn is_a_move(words: &[String]) -> bool {
    words.first().is_some_and(|word| is_one_of(word, &MOVES) || is_a_drive(word) || word.ends_with('/') || word.ends_with(".."))
}

/// Where the parts after this `cd` run, when it is free: one to a directory of
/// the session's or of a worktree's, by its whole path. A relative one goes by
/// `CDPATH`, and starts wherever the agent's shell was left.
fn free_cd(words: &[String], around: &Around<'_>) -> Option<RunsIn> {
    let [program, directory] = words else {
        return None;
    };
    let style = around.written.paths();
    let of_the_session = std::iter::once(around.cwd).chain(around.worktrees.iter().map(String::as_str));
    let is_free = program == "cd" && of_the_session.into_iter().any(|of| path::is_openly_in(directory, of, style));
    if !is_free {
        return None;
    }
    let is_the_sessions = |directory: &str| path::is_at(directory, around.cwd, style);
    if is_the_sessions(directory) && around.directory.is_none_or(is_the_sessions) {
        return Some(RunsIn::AsSent);
    }
    // Or `cd /w/secret/` would pass a `deny` by `.directory`.
    let there = Value::from(path::plain(directory, style));
    // `cmd` stays where it is when the drive is another one, and says nothing.
    Some(if around.written.may_be_cmds() { RunsIn::Either(there) } else { RunsIn::There(there) })
}

/// Whether a part is a `head`, a `tail`, or a `wc` of its input alone: it names
/// no file, and ends.
fn only_cuts_output(words: &[String]) -> bool {
    let is_digits = |text: &str| (1..=9).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
    let is_number = |text: &str| is_digits(text.strip_prefix(['+', '-']).unwrap_or(text));
    let Some((program, arguments)) = words.split_first() else {
        return false;
    };
    match program.as_str() {
        "head" | "tail" => {
            let mut left = arguments.iter().map(String::as_str);
            while let Some(argument) = left.next() {
                let is_taken = match argument {
                    "-q" | "-v" => true,
                    // A number alone is a file's name anywhere else.
                    "-n" | "-c" => left.next().is_some_and(is_number),
                    _ => {
                        let count = ["--lines=", "--bytes=", "-n", "-c"].iter().find_map(|start| argument.strip_prefix(start));
                        count.is_some_and(is_number) || argument.strip_prefix('-').is_some_and(is_digits)
                    }
                };
                if !is_taken {
                    return false;
                }
            }
            true
        }
        "wc" => arguments.iter().all(|argument| match argument.as_str() {
            "--lines" | "--words" | "--bytes" | "--chars" => true,
            other => other.strip_prefix('-').is_some_and(|short| !short.is_empty() && short.chars().all(|c| "lwcmL".contains(c))),
        }),
        _ => false,
    }
}

/// Every directory that one of `parts` may run in, or `None` when one isn't
/// known.
fn places(parts: &[Part], around: &Around<'_>) -> Option<Vec<Option<String>>> {
    let mut places = vec![around.directory.map(str::to_owned)];
    for (at, part) in parts.iter().enumerate() {
        let words = command::simple_words(part.text(), around.written).unwrap_or_default();
        let words: Vec<String> = words.into_iter().map(str::to_owned).collect();
        // fish goes to a directory whose name stands alone. Mostly it is a
        // program, so this counts here, and not for where a part runs.
        let may_move = is_a_move(&words) || matches!(words.as_slice(), [path] if path.contains(['/', '\\']));
        // Nothing runs after the last one.
        if !may_move || at + 1 == parts.len() {
            continue;
        }
        let targets = targets(&words)?;
        let from_each = places.iter().flat_map(|place| targets.iter().map(|target| Some(seen_from(place.as_deref(), target))));
        let more: Vec<Option<String>> = from_each.take(PLACES).collect();
        for place in more {
            if !places.contains(&place) {
                places.push(place);
            }
        }
        if places.len() > PLACES {
            return None;
        }
    }
    Some(places)
}

/// Where a part that goes to another directory may go, by its words, or `None`
/// when they don't say (`cd -`, `popd`, `D:`).
fn targets(words: &[String]) -> Option<Vec<String>> {
    let (first, arguments) = words.split_first()?;
    let first = first.trim_start_matches('@');
    let goes_back = is_one_of(first, &["popd", "pop-location", "cdh", "prevd", "nextd"]);
    if goes_back || is_a_drive(first) {
        return None;
    }
    // `cd..` and `cd/d` have the argument in the word.
    let name = before_a_sign(first);
    let in_the_word = if MOVES.iter().any(|known| name.eq_ignore_ascii_case(known)) {
        first.get(name.len()..).unwrap_or_default()
    } else if is_one_of(first, &MOVES) {
        ""
    } else {
        first
    };
    let mut targets = Vec::new();
    for argument in std::iter::once(in_the_word).chain(arguments.iter().map(String::as_str)).filter(|argument| !argument.is_empty()) {
        let is_switch = argument == "--"
            || argument.eq_ignore_ascii_case("/d")
            || argument.strip_prefix('-').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic()) && !rest.contains([':', '=']));
        if is_switch {
            continue;
        }
        if argument.starts_with(['-', '+']) {
            return None;
        }
        targets.push(argument.to_owned());
    }
    if targets.is_empty() {
        // `cd` alone goes home, and `pushd` alone to where it was before.
        let goes_home = !is_one_of(first, &["pushd", "push-location"]);
        return goes_home.then(|| vec!["~".to_owned()]);
    }
    Some(targets)
}

/// `target` as a path, seen from `place`.
fn seen_from(place: Option<&str>, target: &str) -> String {
    match place {
        Some(place) if !is_rooted(target) => format!("{place}/{target}"),
        Some(_) | None => target.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::Shell;

    const LINUX: Written = Written { shell: Shell::Unknown, on_windows: false };
    const POWERSHELL: Written = Written { shell: Shell::PowerShell, on_windows: true };
    const GIT_BASH: Written = Written { shell: Shell::Bash, on_windows: true };
    const WINDOWS: Written = Written { shell: Shell::Unknown, on_windows: true };

    fn around(written: Written) -> Around<'static> {
        Around { written, cwd: if written.on_windows { "C:\\w" } else { "/w" }, directory: None, worktrees: &[] }
    }

    fn texts(parts: &[Part]) -> Vec<&str> {
        parts.iter().map(Part::text).collect()
    }

    #[track_caller]
    fn divided(text: &str, first: &[&str], second: &[&str]) {
        for written in [LINUX, WINDOWS, POWERSHELL, GIT_BASH] {
            let joined = Joined::of(text, &around(written)).unwrap_or_else(|| panic!("{text:?} isn't divided for {written:?}"));
            assert_eq!((texts(&joined.parts), texts(&joined.as_one)), (first.to_vec(), second.to_vec()), "{text:?}");
        }
    }

    #[track_caller]
    fn not_divided(text: &str) {
        for written in [LINUX, WINDOWS, POWERSHELL, GIT_BASH] {
            assert_eq!(Joined::of(text, &around(written)), None, "{text:?} for {written:?}");
        }
    }

    /// Decision 5's table.
    #[test]
    fn a_command_is_divided_at_its_signs() {
        divided("a && b", &["a", "b"], &[]);
        divided("a&&b||c|d", &["a", "b", "c", "d"], &[]);
        divided("a || b", &["a", "b"], &[]);
        divided("a x | b 'c d'", &["a x", "b 'c d'"], &[]);
        divided("a 2>&1 && b 2>&1 | c 2>&1", &["a 2>&1", "b 2>&1", "c 2>&1"], &[]);
        divided("a 2>&1&& b", &["a 2>&1", "b"], &[]);
        // Both readings.
        divided("a; b", &["a", "b"], &["a b"]);
        divided("a\nb", &["a", "b"], &["a b"]);
        divided("a 2>&1; b 2>&1", &["a 2>&1", "b 2>&1"], &["a b 2>&1"]);
        divided("a && b; c | d\ne", &["a", "b", "c", "d", "e"], &["a", "b c", "d e"]);
        divided("a , && b", &["a ,", "b"], &[]);
        divided("a x, ; b", &["a x,", "b"], &["a x, b"]);
    }

    #[test]
    fn a_command_with_any_other_sign_is_not_divided() {
        for text in [
            // One command isn't a joined one.
            "", " ", "a", "a b", "a 2>&1",
            // `&` and what it is a part of.
            "a & b", "a &", "& a", "a && b &", "a & b && c", "a |& b", "a &> b", "a &>> b && c", "a &&& b", "a & & b", "a >& b && c", "a 2>&1& b",
            // No part is empty.
            "a &&", "&& a", "a ||", "|| a", "| a", "a |", "a ||| b", "a ;; b", "a;", "; a", "a\n", "\na", "a\n\nb", "a &&\nb", "a\n| b", "a |\n b",
            "a && && b", "a ; ; b", "a && | b", "a &&   ", ";", "&&", "\n",
            // Line breaks and spaces that aren't plain ones.
            "a\r\nb", "a\rb", "a && b\r", "a\t&& b", "a &&\tb", "a\u{a0}&& b", "a\u{2028}b && c", "a\\\nb && c", "a\u{b}&& b",
            // PowerShell goes on in the next line.
            "a x,\nb", "a x, \nb", "a x,\nb\nc", "a 'x',\nb", "a x, 2>&1\nb",
            // The redirection that is taken is at the end of a part, by itself.
            "a 2>&1 b && c", "a 2> b && c", "a > b && c", "a && b > c", "a < b | c", "a2>&1 && b", "a 2>&1 2>&1 && b", "a 2>&11 && b", "a 12>&1 && b",
            "2>&1 && a", "a 1>&2 && b", "a 2>&1- && b",
            // A part that isn't simple.
            "a $x && b", "a && $(b)", "a && (b)", "(a && b)", "{ a && b; }", "a && `b`", "a && b*", "a # b && c", "a && ~/b", "a && %b%", "a ^&& b",
            "a && 'b'", "'a' && b", "a && é", "a '' && b",
            // A sign in quotes.
            "a 'b && c'", "a \"b; c\" && d", "a 'b | c' | d", "a 'b' 'c && d", "a \" && b \"", "a 'x && b' && c", "a 'b\nc' && d", "a \"&&\" b",
            "a 'b'&&'c'", "a '\\' && b'",
        ] {
            not_divided(text);
        }
        // An escape of bash's, and a plain `\` to PowerShell on Windows.
        for text in ["a \\&& b", "a \\; b"] {
            for written in [LINUX, WINDOWS, GIT_BASH] {
                assert_eq!(Joined::of(text, &around(written)), None, "{text:?} for {written:?}");
            }
            let joined = Joined::of(text, &around(POWERSHELL)).expect("two parts");
            assert_eq!(texts(&joined.parts), ["a \\", "b"]);
        }
    }

    #[test]
    fn a_command_past_a_bound_is_not_divided() {
        let many = |count: usize| vec!["a"; count].join(" && ");
        assert_eq!(Joined::of(&many(PARTS), &around(LINUX)).map(|joined| joined.parts.len()), Some(PARTS));
        not_divided(&many(PARTS + 1));
        let long = |length: usize| format!("a && {}", "b".repeat(length - 5));
        assert!(Joined::of(&long(TEXT), &around(LINUX)).is_some());
        not_divided(&long(TEXT + 1));
    }

    #[test]
    fn a_word_of_a_shells_language_refuses_every_part() {
        for word in OF_THE_LANGUAGE {
            for text in [format!("{word} a && b"), format!("b && {word} a"), format!("b; {word}"), format!("b && {}", word.to_uppercase())] {
                not_divided(&text);
            }
        }
        for text in [
            "a && @if x", "a && if/i x", "a && for/f x", "a && rem.x", "a && /x/if b", "- a && b", "a && - b", "PATH=./x && a", "a && PATH=./x", "a && PATH=./x b",
            "@rem a && b", "a && else:", "a && if.exe x", "a && @@if x",
        ] {
            not_divided(text);
        }
        // Inside a word, or as another one, it is nothing.
        divided("echo if && diff a && a-if then", &["echo if", "diff a", "a-if then"], &[]);
    }

    /// Alone each did nothing for a later command.
    #[test]
    fn what_changes_the_shell_refuses_every_part_but_the_last() {
        for word in CHANGES_THE_SHELL {
            not_divided(&format!("{word} a && b"));
            not_divided(&format!("a && {word} b | c"));
            not_divided(&format!("{} a; b", word.to_uppercase()));
            divided(&format!("a && {word} b"), &["a", &format!("{word} b")], &[]);
        }
        for text in [
            "set/p x && a", "@set x && a", "set.x && a", "/usr/bin/env.x/export a && b", "subst.exe x && a", "C:/Windows/System32/subst.exe x: a && b",
            "set; a", "export PATH:x && a", "./source a && b",
            // zsh takes what is after `-t` for a sum, and `PATH=3` sets it.
            "test -t PATH=3; a", "[ -t PATH=3 ]; a", "test a -a -t 1 && b", "print -rv PATH a && b", "print -nv PATH a; b", "printf -rv PATH a && b",
            "printf -v PATH a && b", "printf -vPATH a && b", "print -v PATH a && b", "printf a -v b && c", "PRINTF -v a && b",
            // PowerShell's drives, in any word.
            "Set-Content env:PATH a && b", "Set-Content Env:/PATH a; b", "Set-Content function:cargo x && cargo a", "a alias:b && c",
            "Copy-Item -Path:variable:a && b", "New-Item 'Function:a' && b", "a x::y && b",
        ] {
            not_divided(text);
        }
        divided("a && printf -v b", &["a", "printf -v b"], &[]);
        divided("a && Set-Content env:x b", &["a", "Set-Content env:x b"], &[]);
        divided("Set-Content a b; Get-Content a", &["Set-Content a b", "Get-Content a"], &["Set-Content a b Get-Content a"]);
        divided("printf a && a-set b && setx c && d", &["printf a", "a-set b", "setx c", "d"], &[]);
    }

    /// Every captured command that has a sign, as its shell writes it.
    #[test]
    fn the_captured_commands_are_divided_or_not_as_they_look() {
        let captured: Vec<String> = serde_json::from_str(include_str!("../tests/fixtures/captured-commands.json")).expect("a list of texts");
        let mut divided = Vec::new();
        for text in &captured {
            let inner = crate::shell::unwrapped(text, "C:\\w");
            let is_powershell = inner.is_some() || text.starts_with("Get-");
            let text = inner.as_ref().unwrap_or(text);
            let joined = Joined::of(text, &around(if is_powershell { POWERSHELL } else { GIT_BASH }));
            divided.extend(joined.map(|joined| joined.texts().map(str::to_owned).collect::<Vec<_>>()));
        }
        let wanted: [&[&str]; 14] = [
            &["git status", "git log -1"],
            &["git status", "git log -1", "Select-Object -First 3"],
            &["Get-Content .\\src\\a.txt", "Copy-Item .\\src\\a.txt .\\src\\b.txt"],
            &["Set-Content -LiteralPath later.txt -Value 'later' -NoNewline", "Get-Content -Raw later.txt"],
            &["Get-ChildItem -Force", "Select-Object Mode,Name"],
            &["Get-ChildItem -Force", "Select-Object Name,Mode,Length"],
            &["Get-Content -Raw notes.txt", "Get-ChildItem -Force", "Select-Object -ExpandProperty Name"],
            &["Get-Content calc.py", "Get-Content test_calc.py"],
            &[
                "Get-ChildItem -LiteralPath \"C:\\Users\\user\\AppData\\Local\\Temp\\brindle-capture-air-ogb9ixq9\" -Recurse -Force",
                "Select-Object FullName, Length, Mode", "Format-Table -AutoSize", "Out-String -Width 300",
            ],
            &[
                "Get-Item -LiteralPath 'C:\\Users\\user\\AppData\\Local\\brindle-capture-085713db\\cache\\attachments\\20261128-18ec3bd5e5c93898\\1'",
                "Select-Object Length,Extension,LastWriteTime",
            ],
            &["cat \"C:/Users/user/AppData/Local/brindle-capture-83527d9f/cache/attachments/20261128-18ec3c8480c99c44/1\"", "tail -c 2000"],
            &["cd \"C:/Users/user/AppData/Local/Temp/brindle-capture-air-ogb9ixq9\"", "ls -laR", "cat -A notes.txt"],
            &["cd /c/Users/user/AppData/Local/Temp/brindle-capture-uc3frnsn", "python -m unittest 2>&1"],
            &["cd", "Get-Location"],
        ];
        for parts in wanted {
            assert!(divided.iter().any(|divided| divided == parts), "{parts:?} isn't in {divided:#?}");
        }
        assert_eq!(divided.len(), 17, "{divided:#?}");
    }

    fn random(state: &mut u64, bound: usize) -> usize {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        (*state >> 16) as usize % bound
    }

    /// Each part of a random text is simple and holds no sign, and together
    /// they are the text.
    #[test]
    fn the_parts_of_a_random_text_are_simple_and_make_it_up() {
        const PIECES: [&str; 26] = [
            "a", "b c", "cd /w", " ", " ", " && ", "&&", "||", " | ", "|", ";", "; ", "\n", "&", "2>&1", " 2>&1", "'", "\"", "'x y'", "\"z\"", "\\", ",", "\r",
            ">", "$", "if",
        ];
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut count = 0;
        for _ in 0..300_000 {
            let text: String = (0..1 + random(&mut state, 9)).map(|_| PIECES[random(&mut state, PIECES.len())]).collect();
            for written in [LINUX, POWERSHELL, GIT_BASH] {
                let Some(joined) = Joined::of(&text, &around(written)) else { continue };
                count += 1;
                assert!(joined.parts.len() >= 2, "{text:?}");
                for part in joined.each() {
                    assert!(command::simple_words(part.text(), written).is_some(), "{part:?} of {text:?}");
                    let bare = part.text().strip_suffix(ERRORS_TOO).unwrap_or(part.text());
                    assert!(!bare.contains(['&', '|', ';', '\n', '\r', '>']), "{part:?} of {text:?}");
                }
                // What is between them is one sign each, and nothing else.
                let mut left = text.as_str();
                for (at, part) in joined.texts().enumerate() {
                    if at > 0 {
                        let (_, length) = Sign::at_the_start_of(left.trim_start_matches(' ')).unwrap_or_else(|| panic!("{text:?}"));
                        left = &left.trim_start_matches(' ')[length..];
                    }
                    left = left.trim_start_matches(' ').strip_prefix(part).unwrap_or_else(|| panic!("{part:?} of {text:?}"));
                }
                assert_eq!(left.trim_matches(' '), "", "{text:?}");
                let has_two = text.contains([';', '\n']);
                assert_eq!(!joined.as_one.is_empty(), has_two, "{text:?}");
                let words = |parts: &[Part]| -> Vec<String> {
                    let words = parts.iter().flat_map(|part| command::simple_words(part.text(), written).expect("simple"));
                    words.map(str::to_owned).collect()
                };
                assert!(!has_two || words(&joined.parts) == words(&joined.as_one), "{text:?}");
            }
        }
        assert!(count > 1_000, "{count}");
    }

    /// Where each part runs: `-` as the request says, `D` there, `-|D` either,
    /// `?` unknown.
    fn places_of(text: &str, around: &Around<'_>) -> Option<Vec<String>> {
        let joined = Joined::of(text, around)?;
        let place = |part: &Part| match &part.runs_in {
            RunsIn::AsSent => "-".to_owned(),
            RunsIn::There(directory) => directory.as_str().expect("a text").to_owned(),
            RunsIn::Either(directory) => format!("-|{}", directory.as_str().expect("a text")),
            RunsIn::Unknown => "?".to_owned(),
        };
        Some(joined.parts.iter().map(place).collect())
    }

    fn is_free(part: &Part) -> bool {
        matches!(part.needs, Needs::Nothing(_))
    }

    #[test]
    fn a_cd_to_a_directory_of_the_sessions_is_free() {
        let trees = ["/trees/a".to_owned(), "/w/.claude/trees/b".to_owned(), "C:\\trees\\a".to_owned()];
        let of = |written| Around { worktrees: &trees, ..around(written) };
        let free = |text: &str, written| is_free(&Joined::of(text, &of(written)).unwrap_or_else(|| panic!("{text}")).parts[0]);
        for directory in ["/w", "/w/", "/w/a/b", "'/w/a b'", "/trees/a", "/trees/a/src", "/w/.claude/trees/b", "/w/.claude/trees/b/src"] {
            assert!(free(&format!("cd {directory} && a"), LINUX), "{directory}");
            assert!(free(&format!("cd {directory} 2>&1 && a | b; c"), LINUX), "{directory}");
            assert!(!free(&format!("cd {directory} && a"), POWERSHELL), "{directory}");
        }
        for directory in [
            // By `CDPATH`, and from wherever the shell was left.
            "a", "./a", ".", "..", "src/..", "",
            "-", "--", "-P /w", "/w -P", "/w /w", "/d /w", "+1", "~",
            "/", "/etc", "/w2", "/w/..", "/w/../etc", "/w/./a", "//w", "/trees", "/trees/ab", "/W",
            // What is hidden decides what runs later.
            "/w/.git", "/w/.claude", "/w/.claude/trees", "/trees/a/.git/hooks", "/w/.claude/trees/b/.git",
        ] {
            let text = format!("cd {directory} && a");
            assert!(Joined::of(&text, &of(LINUX)).is_none_or(|joined| !is_free(&joined.parts[0])), "{directory}");
        }
        for (directory, written, wanted) in [
            ("C:/w/a", WINDOWS, true),
            ("c:/W", WINDOWS, true),
            ("C:/trees/a/x", WINDOWS, true),
            ("/c/w/a", WINDOWS, false),
            ("/c/w/a", POWERSHELL, false),
            ("/c/w/a", GIT_BASH, true),
            ("/c/trees/a", GIT_BASH, true),
            ("/c", GIT_BASH, false),
            ("/mnt/c/w", GIT_BASH, false),
            ("/d/w", GIT_BASH, false),
            ("\"C:\\w\\a\"", GIT_BASH, true),
            ("C:\\w\\a", POWERSHELL, true),
            ("'C:\\w\\a'", POWERSHELL, true),
            ("C:a", WINDOWS, false),
            ("C:/w/PROGRA~1", WINDOWS, false),
            ("C:/w/.git", WINDOWS, false),
            ("C:/w/a.", WINDOWS, false),
        ] {
            let joined = Joined::of(&format!("cd {directory} && a"), &of(written));
            assert_eq!(joined.is_some_and(|joined| is_free(&joined.parts[0])), wanted, "{directory} for {written:?}");
        }
        // Only the first part, only `cd`, and only before an `&&`.
        for text in ["cd /w/a; b", "cd /w/a\nb", "cd /w/a || b", "cd /w/a | b", "CD /w/a && b", "chdir /w/a && b", "pushd /w/a && b", "sl /w/a && b"] {
            assert!(Joined::of(text, &of(LINUX)).is_some_and(|joined| !joined.each().any(is_free)), "{text}");
        }
        let joined = Joined::of("a && cd /w/a && b", &of(LINUX)).expect("parts");
        assert!(!joined.each().any(is_free));
    }

    #[test]
    fn each_part_runs_where_the_cds_before_it_lead() {
        let linux = around(LINUX);
        for (text, wanted) in [
            ("a && b", &["-", "-"][..]),
            // The table of decision 7.
            ("cd /w/a && b && c | d", &["-", "/w/a", "/w/a", "/w/a"]),
            ("cd /w/a && b || c && d", &["-", "/w/a", "-|/w/a", "-|/w/a"]),
            ("cd /w/a && b; c | d", &["-", "/w/a", "-|/w/a", "-|/w/a"]),
            ("cd /w/a && b\nc", &["-", "/w/a", "-|/w/a"]),
            // The session's own.
            ("cd /w && b; c", &["-", "-", "-"]),
            ("cd /w/ && b", &["-", "-"]),
            // Any other one.
            ("cd /etc && b; c", &["-", "?", "?"]),
            ("cd a && b", &["-", "?"]),
            ("cd /w/a; b", &["-", "?"]),
            ("cd && b", &["-", "?"]),
            ("cd - && b", &["-", "?"]),
            ("cd /w/a && b && cd /w/c && d", &["-", "/w/a", "/w/a", "?"]),
            ("cd /w/a && cd b && c", &["-", "/w/a", "?"]),
            ("a && CHDIR /w/a && b", &["-", "-", "?"]),
            ("pushd /w/a && b && popd && c", &["-", "?", "?", "?"]),
            ("Set-Location /w/a && b", &["-", "?"]),
            ("sl /w/a; b", &["-", "?"]),
            ("Push-Location /w/a; b", &["-", "?"]),
            ("Pop-Location; b", &["-", "?"]),
            ("prevd; b", &["-", "?"]),
            ("cd.. && b", &["-", "?"]),
            ("cd/d D:/x && b", &["-", "?"]),
            ("@cd x && b", &["-", "?"]),
            ("D: && b", &["-", "?"]),
            (".. && b", &["-", "?"]),
            ("src/ && b", &["-", "?"]),
            ("/w/.. && b", &["-", "?"]),
            // Beside one in a pipe, whichever part a shell runs by itself.
            ("a | cd x && b", &["?", "?", "?"]),
            ("cd /w/a | b && c", &["?", "?", "?"]),
            ("cd /w/a && b | cd /w/c | d && e", &["-", "?", "?", "?", "?"]),
            ("echo cd && b", &["-", "-"]),
            ("cdk x && b", &["-", "-"]),
        ] {
            assert_eq!(places_of(text, &linux).as_deref(), Some(wanted.iter().map(|place| (*place).to_owned()).collect::<Vec<_>>().as_slice()), "{text}");
        }
        // `cmd` may stay where it was.
        for (written, wanted) in [(WINDOWS, "-|C:/w/a"), (GIT_BASH, "C:/w/a"), (POWERSHELL, "C:/w/a")] {
            assert_eq!(places_of("cd C:/w/a && b", &around(written)), Some(vec!["-".into(), wanted.into()]));
            assert_eq!(places_of("cd C:/w && b", &around(written)), Some(vec!["-".into(), "-".into()]));
        }
        // The request names a directory of its own.
        for (directory, wanted) in [("/w", "-"), ("/w/", "-"), ("/w/a", "/w"), ("/etc", "/w"), ("a", "/w")] {
            let named = Around { directory: Some(directory), ..linux };
            assert_eq!(places_of("cd /w && b", &named), Some(vec!["-".into(), wanted.into()]), "{directory}");
        }
    }

    /// Decision 8's table.
    #[test]
    fn what_cuts_output_after_a_pipe_is_free() {
        let cuts = |part: &str| {
            let joined = Joined::of(&format!("a | {part}"), &around(LINUX))?;
            Some(joined.parts.last().is_some_and(|part| part.needs == Needs::Nothing(Free::CutsOutput)))
        };
        for part in [
            "head", "tail", "wc", "tail -20", "head -5", "tail -n 20", "tail -n20", "head -c 100", "head -c100", "tail -n +5", "tail -n -5", "head -n -5", "tail -n+5",
            "tail --lines=20", "tail --lines=+5", "head --bytes=100", "head -q", "tail -v -n 5", "tail -5 2>&1", "tail -999999999", "wc -l", "wc -lw", "wc -l -w",
            "wc -c", "wc -m", "wc -L", "wc --lines", "wc --words --bytes --chars", "tail \"-5\"",
        ] {
            assert_eq!(cuts(part), Some(true), "{part}");
        }
        for part in [
            // A number alone is a file's name.
            "tail 20", "head 5", "wc 5", "wc -l 5", "tail -n 5 5", "tail -5 x", "tail x", "head /etc/passwd", "wc a", "tail -n", "tail -c", "tail -n x", "tail -q x",
            "tail +5", "tail -", "wc -", "tail --", "head -- x", "tail -n 5 -",
            // What never ends, and what reads other files.
            "tail -f", "tail -F", "tail -5f", "tail -f5", "tail --follow", "tail --follow=name", "tail --pid=1", "tail -n 5 -f", "tail -s 1", "tail --retry",
            "wc --files0-from=a", "wc --files0-from=-", "wc -lx", "wc --total=never", "wc --line",
            "tail -1234567890", "tail -n 1234567890", "tail -n +", "tail -n -", "tail -n +-5", "tail --lines", "tail --lines=", "tail --lines 5", "tail -n=5", "tail -b 5", "tail -5k",
            "tail -n 5k", "head -z", "head --version", "tail -r", "tail -n ''",
            // Another program.
            "Tail -5", "HEAD", "/usr/bin/tail -5", "./tail -5", "tail.exe -5", "less", "cat", "tee x", "sort", "xargs tail -5", "@tail -5",
        ] {
            assert_ne!(cuts(part), Some(true), "{part}");
        }
        // After another sign it has no input, and waits for one.
        for text in ["a && tail -5", "a; tail -5", "a || head", "tail -5 | a", "a\nwc"] {
            assert!(Joined::of(text, &around(LINUX)).is_some_and(|joined| !joined.each().any(is_free)), "{text}");
        }
        // `cmd` reads what is after the `;` as its arguments.
        let joined = Joined::of("a | tail -5; rm x", &around(LINUX)).expect("parts");
        assert_eq!(joined.as_one.iter().map(is_free).collect::<Vec<_>>(), [false, false]);
    }

    #[test]
    fn a_part_after_a_pipe_needs_a_rule_that_leaves_its_arguments_open() {
        let joined = Joined::of("a | python 2>&1 | b x; c", &around(LINUX)).expect("parts");
        let needs: Vec<&Needs> = joined.each().map(|part| &part.needs).collect();
        let open = |text: &str| Needs::RuleWithOpenArguments(text.into());
        let wanted = [Needs::Rule, open("python AnotherArgument 2>&1"), open("b x AnotherArgument"), Needs::Rule, open("b x c AnotherArgument")];
        assert_eq!(needs, wanted.iter().collect::<Vec<_>>());
    }

    #[test]
    fn every_directory_that_a_part_may_run_in_is_known_or_is_in_doubt() {
        let of = |text: &str, directory| {
            let around = Around { directory, ..around(LINUX) };
            let joined = Joined::of(text, &around).unwrap_or_else(|| panic!("{text}"));
            places(&joined.parts, &around).map(|places| places.into_iter().map(|place| place.unwrap_or_else(|| "-".into())).collect::<Vec<_>>())
        };
        for (text, wanted) in [
            ("a && b", &["-"][..]),
            ("cd /etc && b", &["-", "/etc"]),
            ("cd x && b", &["-", "x"]),
            ("cd x; cd y; b", &["-", "x", "y", "x/y"]),
            ("cd ~x; b", &["-"]),
            ("cd && b", &["-", "~"]),
            ("cd -- && b", &["-", "~"]),
            ("cd -P /x && b", &["-", "/x"]),
            ("cd /d C:/x && b", &["-", "C:/x"]),
            ("cd/d C:/x && b", &["-", "C:/x"]),
            ("cd.. && b", &["-", ".."]),
            (".. && b", &["-", ".."]),
            ("x/ && b", &["-", "x/"]),
            ("@cd x && b", &["-", "x"]),
            ("Set-Location -Path x && b", &["-", "x"]),
            ("pushd x && b", &["-", "x"]),
            // Nothing runs after them.
            ("a && popd", &["-"]),
            ("a && cd -", &["-"]),
        ] {
            if text.contains('~') {
                not_divided(text);
                continue;
            }
            assert_eq!(of(text, None).as_deref(), Some(wanted.iter().map(|place| (*place).to_owned()).collect::<Vec<_>>().as_slice()), "{text}");
        }
        assert_eq!(of("cd x && b", Some("/v")), Some(vec!["/v".into(), "/v/x".into()]));
        for text in ["cd - && b", "popd && b", "prevd && b", "Pop-Location; b", "pushd && b", "cd +1 && b", "cd -1 && b", "D: && b", "sl -Path:x && b", "cd a && popd && b"] {
            assert_eq!(of(text, None), None, "{text}");
        }
        // Too many to look at.
        assert_eq!(of("cd a && ".repeat(10).trim_end_matches(" && "), None), None);
    }
}
