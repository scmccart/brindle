//! Where the relative paths in a command lead, for `mentions` (OpenSpec change
//! `agents-rules-joined-commands`, decision 7).
//!
//! `cd /w/config && cat prod.env` reads what a rule calls `config/prod.env`,
//! and that stands nowhere in its text. So each word that may be a relative
//! path is seen from the directory that its command runs in too, and the rule's
//! word is looked for where the two meet.
//!
//! **Only there.** What stands in the command alone is found without this, and
//! what stands in the directory alone isn't said by the command: else a rule
//! about `rm` would match all that runs in `/w/rm-tools`. So only a word with a
//! divider in it can be found, and only when it reaches from the directory
//! into the path.
//!
//! The session's own directory says even less, since every command runs there:
//! a rule about `config/` isn't about all that a session in `/w/config` does.
//! The rule's word has to reach a name of the path there.

use crate::command::{self, BESIDE_A_WORD, joins};
use crate::path::{self, Style};
use crate::shell::Written;

/// The directory that a command's relative paths are seen from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Base {
    /// Its names with a `/` before each, in small letters and with no `.` or
    /// `..`.
    There { folded: String, is_the_sessions: bool },
    Unknown,
}

/// What a command's relative paths say of a rule's word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leads {
    There,
    /// The word may reach one, by a directory that isn't known.
    InDoubt,
    Elsewhere,
}

impl Base {
    /// The directory that a request or a `cd` names, or else the session's,
    /// `cwd`.
    pub(crate) fn of(directory: Option<&str>, cwd: &str, style: Style) -> Base {
        let is_the_sessions = directory.is_none_or(|directory| path::is_at(directory, cwd, style));
        let whole = match directory {
            Some(directory) if is_rooted(directory) => directory.to_owned(),
            Some(directory) => format!("{cwd}/{directory}"),
            None => cwd.to_owned(),
        };
        let whole = with_slashes(&whole);
        let (_, names) = walk("", &whole);
        let share = if whole.starts_with("//") { "/" } else { "" };
        Base::There { folded: format!("{share}{names}"), is_the_sessions }
    }
}

/// Whether `path` says where it starts: at a root, a drive, or a home.
pub(crate) fn is_rooted(path: &str) -> bool {
    path.starts_with(['/', '\\', '~']) || path.chars().nth(1) == Some(':')
}

fn with_slashes(text: &str) -> String {
    command::lower(text).replace('\\', "/")
}

/// Goes from `base` along `path`: how much of `base` is left after every `..`,
/// and the names after that, with a `/` before each.
fn walk(base: &str, path: &str) -> (usize, String) {
    let (mut kept, mut names) = (base.len(), String::new());
    for name in path.split('/') {
        match name {
            "" | "." => {}
            ".." if names.is_empty() => kept = base.get(..kept).and_then(|base| base.rfind('/')).unwrap_or(0),
            ".." => names.truncate(names.rfind('/').unwrap_or(0)),
            name => names.extend(["/", name]),
        }
    }
    (kept, names)
}

/// A text that may be a relative path.
struct MayBeAPath<'t> {
    text: &'t str,
    /// It stands where a path would, and isn't only what may be left of an
    /// option's letters, or a program that is looked for elsewhere.
    is_likely: bool,
}

/// What may be a relative path in the word of a command that has `at` others
/// before it: all of it, each part of a list, a value (`if=a`), and what stands
/// right after an option's letters (`-fa`).
fn paths(at: usize, word: &str, written: Written) -> Vec<MayBeAPath<'_>> {
    let has_divider = |text: &str| text.contains(['/', '\\']);
    let mut found = Vec::new();
    if at == 0 {
        // Without a divider it is a name, which only `cmd` looks for in the
        // directory it is in.
        if has_divider(word) || written.may_be_cmds() {
            found.push(MayBeAPath { text: word, is_likely: has_divider(word) });
        }
    } else {
        let whole = Some(word).filter(|word| word.contains(BESIDE_A_WORD));
        for part in whole.into_iter().chain(word.split(BESIDE_A_WORD)) {
            if !part.starts_with('-') {
                found.push(MayBeAPath { text: part, is_likely: true });
            } else if !part.starts_with("--") {
                let values = (2..=4).filter_map(|letters| part.get(letters..));
                found.extend(values.map(|text| MayBeAPath { text, is_likely: has_divider(text) }));
            }
        }
    }
    found.retain(|path| !path.text.is_empty() && !is_rooted(path.text));
    found
}

/// Whether a relative path in the simple command `command` is one that `word`
/// stands for, seen from `base`. `word` has a `/` for each divider, and small
/// letters. `pay` is told how many bytes are read before they are, and ends the
/// look by its error.
pub(crate) fn leads_to<E>(
    command: &str,
    word: &str,
    base: &Base,
    written: Written,
    mut pay: impl FnMut(usize) -> Result<(), E>,
) -> Result<Leads, E> {
    // No path that is seen from a directory has a `.` or a `..` left in it.
    let has_a_name = word.split('/').any(|name| !name.is_empty());
    if !word.contains('/') || !has_a_name || word.split('/').any(|name| matches!(name, "." | "..")) {
        return Ok(Leads::Elsewhere);
    }
    pay(command.len() * 16)?;
    let Some(words) = command::simple_words(command, written) else {
        return Ok(Leads::Elsewhere);
    };
    for path in words.into_iter().enumerate().flat_map(|(at, text)| paths(at, text, written)) {
        // Any file below a directory is one of `config/`.
        if word.ends_with('/') && !path.is_likely {
            continue;
        }
        pay((word.len() + path.text.len()) * 4)?;
        let path = with_slashes(path.text);
        match base {
            Base::There { folded, is_the_sessions } => {
                if is_met(&path, word, folded, *is_the_sessions, &mut pay)? {
                    return Ok(Leads::There);
                }
            }
            Base::Unknown => {
                if may_be_met(&path, word, &mut pay)? {
                    return Ok(Leads::InDoubt);
                }
            }
        }
    }
    Ok(Leads::Elsewhere)
}

/// Whether `word` reaches from the directory `base` into `path`.
fn is_met<E>(path: &str, word: &str, base: &str, is_the_sessions: bool, pay: &mut impl FnMut(usize) -> Result<(), E>) -> Result<bool, E> {
    let (kept, names) = walk(base, path);
    let is_the_sessions = is_the_sessions && kept == base.len();
    // How far into the path the word has to go, at the least.
    let into = match (names.is_empty(), is_the_sessions) {
        // `.`, which names the directory itself.
        (true, true) => return Ok(false),
        (true, false) => 0,
        // The `/` after the directory, and so anything in it.
        (false, false) => 1,
        (false, true) => 2,
    };
    // The end of the directory is enough, with the letter before the word.
    let start = base.floor_char_boundary(kept.saturating_sub(word.len() + 4));
    let text = [base.get(start..kept).unwrap_or_default(), &names].concat();
    let meet = kept - start;
    let first = text.ceil_char_boundary((meet + into).saturating_sub(word.len()));
    // A `/` at its start is a root, and not the one before the path: `/etc`
    // isn't the `etc` in `/w`.
    let end = if word.starts_with('/') && kept > 0 { meet } else { text.len() };
    command::mentions_within(&text, word, first..end, || pay(text.len() + word.len()))
}

/// Whether `word` may reach into `path` from some directory: whether an end of
/// it is how `path` starts.
fn may_be_met<E>(path: &str, word: &str, pay: &mut impl FnMut(usize) -> Result<(), E>) -> Result<bool, E> {
    let (_, names) = walk("", path);
    let Some(names) = names.strip_prefix('/') else {
        // The directory itself, or one above it.
        return Ok(true);
    };
    for (at, _) in word.match_indices('/') {
        let end = word.get(at + 1..).unwrap_or_default();
        pay(end.len())?;
        let after = names.strip_prefix(end);
        if after.is_some_and(|after| end.is_empty() || !(joins(end.chars().next_back()) && joins(after.chars().next()))) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::Shell;

    const LINUX: Written = Written { shell: Shell::Unknown, on_windows: false };
    const POWERSHELL: Written = Written { shell: Shell::PowerShell, on_windows: true };
    const CMD: Written = Written { shell: Shell::Unknown, on_windows: true };

    fn leads(command: &str, word: &str, base: &Base, written: Written) -> Leads {
        leads_to(command, word, base, written, |_| Ok::<(), ()>(())).expect("no end")
    }

    #[track_caller]
    fn all_lead(wanted: Leads, base: &Base, written: Written, cases: &[(&str, &str)]) {
        for (command, word) in cases {
            assert_eq!(leads(command, word, base, written), wanted, "{word:?} in {command:?} from {base:?}");
        }
    }

    #[test]
    fn a_directory_is_folded_from_where_it_starts() {
        for (directory, cwd, style, wanted, is_the_sessions) in [
            (None, "/w/App", Style::Unix, "/w/app", true),
            (Some("/w/app/"), "/w/app", Style::Unix, "/w/app", true),
            (Some("/w/x/./../config"), "/w", Style::Unix, "/w/config", false),
            (Some("a/../b"), "/w", Style::Unix, "/w/b", false),
            (Some("/"), "/w", Style::Unix, "", false),
            (Some("C:\\w\\A"), "C:\\w", Style::Windows, "/c:/w/a", false),
            (Some("\\\\s\\x"), "C:\\w", Style::Windows, "//s/x", false),
        ] {
            assert_eq!(Base::of(directory, cwd, style), Base::There { folded: wanted.into(), is_the_sessions }, "{directory:?} in {cwd}");
        }
    }

    #[test]
    fn a_word_is_found_where_a_directory_and_a_path_meet() {
        let there = Base::of(Some("/w/config"), "/w", Style::Unix);
        all_lead(Leads::There, &there, LINUX, &[
            ("cat prod.env", "config/prod.env"),
            ("cat prod.env", "w/config/prod.env"),
            ("cat prod.env", "/w/config/prod.env"),
            ("cat prod.env", "config/prod"),
            ("cat PROD.env 2>&1", "config/prod.env"),
            ("cat ./prod.env", "config/prod.env"),
            ("cat a/../prod.env", "config/prod.env"),
            ("cat ../config/./prod.env", "config/prod.env"),
            ("cat sub/../../keys/a", "w/keys"),
            ("cat prod.env", "config/"),
            ("cat prod.env", "/config/"),
            ("cat 'a b/c'", "config/a"),
            ("dd if=prod.env of=x", "config/prod.env"),
            ("x a,prod.env", "config/prod.env"),
            ("x --file=prod.env", "config/prod.env"),
            ("x -fprod.env", "config/prod.env"),
            ("x -xCsub", "config/sub"),
            ("./run.sh", "config/run.sh"),
            // The directory itself, named by the command.
            ("rm -r .", "w/config"),
            ("rm -r ../config", "w/config"),
        ]);
        all_lead(Leads::Elsewhere, &there, LINUX, &[
            ("cat prod.envs", "config/prod.env"),
            ("cat xprod.env", "config/prod.env"),
            ("cat a/prod.env", "config/prod.env"),
            ("cat ../prod.env", "config/prod.env"),
            ("cat prod.env", "onfig/prod.env"),
            // In the directory alone, and a name alone.
            ("cat prod.env", "w/config"),
            ("cat prod.env", "config"),
            ("cat prod.env", "/w/"),
            // A whole path, and what is no path.
            ("cat /prod.env", "config/prod.env"),
            ("cat ~/prod.env", "config/prod.env"),
            ("ls -la --all", "config/"),
            ("make", "config/"),
            ("run.sh", "config/run.sh"),
            // A root isn't the `/` before a path.
            ("ls etc", "/etc"),
            ("ls etc/a", "/etc/"),
            ("cat a", "/"),
            ("cat a", "//"),
            ("cat a", "./a"),
            ("cat a > b", "config/a"),
        ]);
        all_lead(Leads::There, &Base::of(Some("/"), "/w", Style::Unix), LINUX, &[("rm -r etc", "/etc"), ("rm -r etc/a", "/etc")]);
    }

    #[test]
    fn the_sessions_own_directory_alone_says_nothing() {
        let here = Base::of(None, "/w/config", Style::Unix);
        all_lead(Leads::There, &here, LINUX, &[("cat prod.env", "config/prod.env"), ("cat ../keys/a", "w/keys"), ("cat ../keys/a", "w/")]);
        all_lead(Leads::Elsewhere, &here, LINUX, &[("cat prod.env", "config/"), ("git add .", "w/config"), ("git status", "w/config/")]);
    }

    #[test]
    fn a_directory_that_is_not_known_is_in_doubt_only_where_the_ends_fit() {
        all_lead(Leads::InDoubt, &Base::Unknown, LINUX, &[
            ("cat prod.env", "config/prod.env"),
            ("cat ../prod.env", "config/prod.env"),
            ("cat config/prod.env", "w/config/prod.env"),
            ("cat prod.env", "config/"),
            ("rm -r etc", "/etc"),
            ("rm -r .", "w/config"),
            ("rm -r ..", "w/config"),
        ]);
        all_lead(Leads::Elsewhere, &Base::Unknown, LINUX, &[
            ("cat prod.envs", "config/prod.env"),
            ("cat a", "config/prod.env"),
            ("cat prod.env", "config"),
            ("git status", "config/prod.env"),
            ("make", "config/"),
            ("cat /prod.env", "config/prod.env"),
        ]);
    }

    #[test]
    fn either_divider_leads_there_on_windows() {
        let there = Base::of(Some("C:\\w\\Config"), "C:\\w", Style::Windows);
        all_lead(Leads::There, &there, POWERSHELL, &[
            (r"Get-Content sub\a", "config/sub/a"),
            (r"Get-Content ..\config\a", "config/a"),
            ("Get-Content a", "c:/w/config/a"),
        ]);
        // `cmd` runs a program from where it is.
        all_lead(Leads::There, &there, CMD, &[("deploy.bat", "config/deploy.bat")]);
        all_lead(Leads::Elsewhere, &there, POWERSHELL, &[("deploy.bat", "config/deploy.bat"), ("Get-Content C:/a", "config/a")]);
    }
}
