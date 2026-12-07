//! A directory lookup's decisions (OpenSpec change
//! `agents-directory-picker`, design decisions 4 to 6): what a `FIND_DIRS`
//! may ask, how a typed path splits into the folder to read and the start of
//! a name, which folders match and in what order, and where the read stops.
//!
//! Pure (`fcis R1`–`R3`): [`answer`] reads through the folder reader, the
//! directory probe and the clock probe it is given, and the home directory
//! and path style as values. The core's worker (`dirs_worker` in
//! `finder.rs`) passes `server/platform/`'s `files::read_folders`,
//! `Path::is_dir` and a deadline; the tests pass a tree in memory, in either
//! style.
//!
//! `~` is the core's own home, the same user's as an agent spawned there. A
//! folder name is matched against the last part of the typed path exactly
//! on the POSIX style and without regard to case on the Windows style; the
//! names come sorted without regard to case, `.` names only when the typed
//! part starts with `.`, and at most [`MAX_DIR_NAMES`]. Nothing is
//! descended: one directory is read per lookup.

use std::io;
use std::time::Duration;

use brindle_remote_protocol::client::DirCompletion;
pub use brindle_remote_protocol::client::{MAX_DIR_CHECKS, MAX_DIR_NAMES, MAX_DIR_PATH};

pub use crate::server::platform::{Folders, PathStyle};

/// How many directory entries one lookup reads at most.
pub const DIR_ENTRIES: usize = 10_000;
/// How long one lookup runs at most (`files::SEARCH_TIME`'s).
pub const LOOKUP_TIME: Duration = Duration::from_millis(250);

impl PathStyle {
    /// Whether `c` separates names.
    pub fn is_sep(self, c: char) -> bool {
        match self {
            Self::Posix => c == '/',
            Self::Windows => c == '/' || c == '\\',
        }
    }

    /// The separator written between names.
    pub fn sep(self) -> char {
        match self {
            Self::Posix => '/',
            Self::Windows => '\\',
        }
    }

    /// Whether `path` names a place on its own: a leading `/`, or a drive
    /// letter and a separator (`C:\`, `C:/`). A UNC path is not.
    pub fn is_absolute(self, path: &str) -> bool {
        match self {
            Self::Posix => path.starts_with('/'),
            Self::Windows => {
                let mut chars = path.chars();
                matches!(
                    (chars.next(), chars.next(), chars.next()),
                    (Some(drive), Some(':'), Some(sep)) if drive.is_ascii_alphabetic() && self.is_sep(sep)
                )
            }
        }
    }

    /// Whether the start `prefix` begins `name`.
    fn starts(self, name: &str, prefix: &str) -> bool {
        match self {
            Self::Posix => name.starts_with(prefix),
            Self::Windows => name.to_lowercase().starts_with(&prefix.to_lowercase()),
        }
    }

    /// `path` without its trailing separators, except those of a root.
    fn trimmed(self, path: &str) -> &str {
        let mut end = path.len();
        while let Some(before) = path[..end].strip_suffix(|c| self.is_sep(c)) {
            if self.is_root(before, path) {
                break;
            }
            end = before.len();
        }
        &path[..end]
    }

    /// Whether `before`, `path` with one separator more cut off, leaves no
    /// name: `path`'s separator ends a root (`/`, `C:\`).
    fn is_root(self, before: &str, path: &str) -> bool {
        match self {
            Self::Posix => before.is_empty(),
            Self::Windows => before.len() == 2 && before.ends_with(':') && path.len() > before.len(),
        }
    }
}

/// A request that passed [`parse`]: what to check and what to complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    pub check: Vec<String>,
    pub complete: Option<String>,
}

/// Why a request is refused; its text is the `ERROR`'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Neither a path to check nor one to complete.
    Empty,
    TooManyChecks { count: usize },
    TooLong { bytes: usize },
    /// A path that isn't absolute and doesn't start with the home
    /// directory's `~`.
    Relative(String),
}

impl Refusal {
    pub fn text(&self) -> String {
        match self {
            Self::Empty => "a directory lookup needs a path to check or complete".to_string(),
            Self::TooManyChecks { count } => {
                format!("a directory lookup checks at most {MAX_DIR_CHECKS} paths, not {count}")
            }
            Self::TooLong { bytes } => {
                format!("a directory lookup takes paths of at most {MAX_DIR_PATH} bytes, not {bytes}")
            }
            Self::Relative(path) => format!("{} isn't an absolute path", shown(path)),
        }
    }
}

/// `path` as the `ERROR` quotes it: control characters left out, and cut
/// to a short length.
fn shown(path: &str) -> String {
    path.chars().filter(|c| !c.is_control()).take(80).collect()
}

/// Whether `path` is `~` or starts with `~` and a separator.
fn is_home_relative(path: &str, style: PathStyle) -> bool {
    path == "~" || path.strip_prefix('~').is_some_and(|rest| rest.starts_with(|c| style.is_sep(c)))
}

/// The request's bounds, checked: something to do, at most
/// [`MAX_DIR_CHECKS`] checks, every path within [`MAX_DIR_PATH`] and
/// absolute (or `~`'s).
pub fn parse(check: Vec<String>, complete: Option<String>, style: PathStyle) -> Result<Lookup, Refusal> {
    if check.is_empty() && complete.is_none() {
        return Err(Refusal::Empty);
    }
    if check.len() > MAX_DIR_CHECKS {
        return Err(Refusal::TooManyChecks { count: check.len() });
    }
    for path in check.iter().chain(complete.iter()) {
        if path.len() > MAX_DIR_PATH {
            return Err(Refusal::TooLong { bytes: path.len() });
        }
        if !style.is_absolute(path) && !is_home_relative(path, style) {
            return Err(Refusal::Relative(path.clone()));
        }
    }
    Ok(Lookup { check, complete })
}

/// `path` with a leading `~` replaced by `home`; `path` as written when
/// there is no home.
fn expand(path: &str, home: Option<&str>, style: PathStyle) -> String {
    let Some(home) = home else {
        return path.to_string();
    };
    if !is_home_relative(path, style) {
        return path.to_string();
    }
    let rest = &path[1..];
    let home = style.trimmed(home);
    format!("{home}{rest}")
}

/// A typed path split where its last part starts: the folder to read, with
/// its trailing separator, and the start of a name in it (empty when the
/// path ends in a separator). `~` alone reads as `~/`.
pub fn split_typed(typed: &str, style: PathStyle) -> (String, &str) {
    if typed == "~" {
        return (format!("~{}", style.sep()), "");
    }
    match typed.rfind(|c| style.is_sep(c)) {
        Some(at) => {
            let (folder, last) = typed.split_at(at + 1);
            (folder.to_string(), last)
        }
        None => (String::new(), typed),
    }
}

/// Why a lookup failed; its text is the `ERROR`'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The folder a completion reads couldn't be.
    Unreadable { path: String, why: String },
    /// The time ran out before the checks were answered.
    TooSlow,
}

impl Failure {
    pub fn text(&self) -> String {
        match self {
            Self::Unreadable { path, why } => format!("can't read {}: {why}", shown(path)),
            Self::TooSlow => "the directory lookup took too long".to_string(),
        }
    }
}

/// What a lookup found: one entry per check, in order, and the completion
/// when one was asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub checked: Vec<Option<String>>,
    pub complete: Option<DirCompletion>,
}

/// The lookup's answer. `read_folders(dir, limit)` reads the folders of an
/// absolute directory, at most `limit` entries; `is_dir` says whether an
/// absolute path is a directory; `expired` whether the time is up.
pub fn answer(
    lookup: &Lookup,
    home: Option<&str>,
    style: PathStyle,
    read_folders: impl Fn(&str, usize) -> io::Result<Folders>,
    is_dir: impl Fn(&str) -> bool,
    expired: impl Fn() -> bool,
) -> Result<Found, Failure> {
    let mut found = Found::default();
    for path in &lookup.check {
        if expired() {
            return Err(Failure::TooSlow);
        }
        found.checked.push(directory(path, home, style, &is_dir));
    }
    if let Some(typed) = &lookup.complete {
        found.complete = Some(complete(typed, home, style, &read_folders, &is_dir, &expired)?);
    }
    Ok(found)
}

/// The absolute directory `path` names, trailing separators dropped, or
/// `None` when it isn't one (or is still `~`, with no home to expand).
fn directory(path: &str, home: Option<&str>, style: PathStyle, is_dir: &impl Fn(&str) -> bool) -> Option<String> {
    let expanded = expand(path, home, style);
    if !style.is_absolute(&expanded) {
        return None;
    }
    let trimmed = style.trimmed(&expanded);
    is_dir(trimmed).then(|| trimmed.to_string())
}

fn complete(
    typed: &str,
    home: Option<&str>,
    style: PathStyle,
    read_folders: &impl Fn(&str, usize) -> io::Result<Folders>,
    is_dir: &impl Fn(&str) -> bool,
    expired: &impl Fn() -> bool,
) -> Result<DirCompletion, Failure> {
    let dir = directory(typed, home, style, is_dir);
    let (folder, start) = split_typed(typed, style);
    let read_at = expand(&folder, home, style);
    if !style.is_absolute(&read_at) {
        // A `~` with no home to expand: nothing to read.
        return Err(Failure::Unreadable { path: folder, why: "there is no home directory here".into() });
    }
    let listed = read_folders(&read_at, DIR_ENTRIES)
        .map_err(|failure| Failure::Unreadable { path: read_at.clone(), why: failure.to_string() })?;
    let mut partial = listed.truncated || expired();
    let hidden = start.starts_with('.');
    let mut names: Vec<String> = listed
        .names
        .into_iter()
        .filter(|name| name.len() <= MAX_DIR_PATH)
        .filter(|name| hidden || !name.starts_with('.'))
        .filter(|name| style.starts(name, start))
        .collect();
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    if names.len() > MAX_DIR_NAMES {
        names.truncate(MAX_DIR_NAMES);
        partial = true;
    }
    Ok(DirCompletion { path: typed.to_string(), dir, names, partial })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const POSIX: PathStyle = PathStyle::Posix;
    const WINDOWS: PathStyle = PathStyle::Windows;

    /// A tree in memory: each directory (absolute, no trailing separator)
    /// and the folder names it holds.
    struct Tree(BTreeMap<String, Vec<String>>);

    impl Tree {
        fn new(dirs: &[(&str, &[&str])]) -> Self {
            Self(
                dirs.iter()
                    .map(|(dir, names)| (dir.to_string(), names.iter().map(|n| n.to_string()).collect()))
                    .collect(),
            )
        }

        fn read(&self, dir: &str, limit: usize) -> io::Result<Folders> {
            let key = dir.trim_end_matches(['/', '\\']);
            let key = if key.is_empty() { "/" } else { key };
            let names = self
                .0
                .get(key)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No such file or directory (os error 2)"))?;
            Ok(Folders { names: names.iter().take(limit).cloned().collect(), truncated: names.len() > limit })
        }

        fn is_dir(&self, path: &str) -> bool {
            self.0.contains_key(path)
        }
    }

    fn tree() -> Tree {
        Tree::new(&[
            ("/", &["home", "srv"]),
            ("/home", &["u"]),
            ("/home/u", &[".cache", "Sites", "src", "Src2", "docs"]),
            ("/home/u/src", &["api", "web"]),
            ("/srv", &[]),
        ])
    }

    fn lookup(check: &[&str], complete: Option<&str>) -> Lookup {
        Lookup { check: check.iter().map(|p| p.to_string()).collect(), complete: complete.map(str::to_string) }
    }

    fn run(tree: &Tree, lookup: &Lookup, style: PathStyle) -> Result<Found, Failure> {
        answer(lookup, Some("/home/u"), style, |dir, limit| tree.read(dir, limit), |p| tree.is_dir(p), || false)
    }

    #[test]
    fn a_request_must_ask_something_within_its_bounds() {
        let ask = |check: Vec<String>, complete: Option<&str>| parse(check, complete.map(str::to_string), POSIX);
        assert_eq!(ask(vec![], None), Err(Refusal::Empty));
        assert!(ask(vec!["/a".into()], None).is_ok());
        assert!(ask(vec![], Some("~/")).is_ok());
        assert!(ask(vec!["~".into()], None).is_ok());
        assert_eq!(ask(vec!["/a".into(); 33], None), Err(Refusal::TooManyChecks { count: 33 }));
        assert!(ask(vec!["/a".into(); 32], None).is_ok());
        let long = format!("/{}", "a".repeat(MAX_DIR_PATH));
        assert_eq!(ask(vec![], Some(&long)), Err(Refusal::TooLong { bytes: MAX_DIR_PATH + 1 }));
        for relative in ["src/api", "", "~user/x", "./a", "C:\\a"] {
            assert_eq!(ask(vec![], Some(relative)), Err(Refusal::Relative(relative.into())), "{relative:?}");
        }
        assert_eq!(Refusal::Relative("src/api".into()).text(), "src/api isn't an absolute path");
        assert_eq!(
            Refusal::TooManyChecks { count: 33 }.text(),
            "a directory lookup checks at most 32 paths, not 33"
        );
    }

    #[test]
    fn the_windows_style_takes_drive_letters_and_both_separators() {
        let ask = |path: &str| parse(vec![], Some(path.to_string()), WINDOWS);
        for ok in ["C:\\Users", "c:/Users", "C:\\", "~\\src", "~/src", "~"] {
            assert!(ask(ok).is_ok(), "{ok:?}");
        }
        for relative in ["\\Users", "/Users", "Users\\a", "\\\\server\\share", "C:Users", "~user"] {
            assert!(ask(relative).is_err(), "{relative:?}");
        }
    }

    #[test]
    fn a_typed_path_splits_at_its_last_separator() {
        assert_eq!(split_typed("/home/u/s", POSIX), ("/home/u/".to_string(), "s"));
        assert_eq!(split_typed("/home/u/", POSIX), ("/home/u/".to_string(), ""));
        assert_eq!(split_typed("/", POSIX), ("/".to_string(), ""));
        assert_eq!(split_typed("~", POSIX), ("~/".to_string(), ""));
        assert_eq!(split_typed("~/x", POSIX), ("~/".to_string(), "x"));
        assert_eq!(split_typed("C:\\Users\\a", WINDOWS), ("C:\\Users\\".to_string(), "a"));
        assert_eq!(split_typed("C:/Users\\a", WINDOWS), ("C:/Users\\".to_string(), "a"));
        assert_eq!(split_typed("~", WINDOWS), ("~\\".to_string(), ""));
        // A backslash is part of a POSIX name.
        assert_eq!(split_typed("/a\\b", POSIX), ("/".to_string(), "a\\b"));
    }

    #[test]
    fn checks_answer_in_order_with_absolute_directories() {
        let tree = tree();
        let found = run(&tree, &lookup(&["/home/u/src", "~/gone", "~/src/", "/", "~", "/home/u/src/api/"], None), POSIX).unwrap();
        assert_eq!(
            found.checked,
            [
                Some("/home/u/src".to_string()),
                None,
                Some("/home/u/src".to_string()),
                Some("/".to_string()),
                Some("/home/u".to_string()),
                // A name in a listing but with no directory of its own here.
                None,
            ]
        );
        assert_eq!(found.complete, None);
    }

    #[test]
    fn a_tilde_with_no_home_names_nothing() {
        let tree = tree();
        let found = answer(&lookup(&["~/src"], None), None, POSIX, |d, l| tree.read(d, l), |p| tree.is_dir(p), || false)
            .unwrap();
        assert_eq!(found.checked, [None]);
        let failed = answer(&lookup(&[], Some("~/s")), None, POSIX, |d, l| tree.read(d, l), |p| tree.is_dir(p), || false);
        assert!(matches!(failed, Err(Failure::Unreadable { .. })));
    }

    #[test]
    fn a_completion_lists_the_folders_that_start_with_the_last_part() {
        let tree = tree();
        let found = run(&tree, &lookup(&[], Some("/home/u/s")), POSIX).unwrap();
        let completion = found.complete.unwrap();
        assert_eq!(completion.path, "/home/u/s");
        assert_eq!(completion.dir, None);
        // Exact case on POSIX: `Sites` and `Src2` don't start with `s`.
        assert_eq!(completion.names, ["src"]);
        assert!(!completion.partial);

        let all = run(&tree, &lookup(&[], Some("~/")), POSIX).unwrap().complete.unwrap();
        assert_eq!(all.dir.as_deref(), Some("/home/u"));
        // Sorted without regard to case, `.cache` left out.
        assert_eq!(all.names, ["docs", "Sites", "src", "Src2"]);
    }

    #[test]
    fn a_path_that_is_a_directory_says_so_beside_its_folders() {
        let tree = tree();
        let at = run(&tree, &lookup(&[], Some("~/src/")), POSIX).unwrap().complete.unwrap();
        assert_eq!(at.dir.as_deref(), Some("/home/u/src"));
        assert_eq!(at.names, ["api", "web"]);
        // Without the separator it is still a directory, and lists its parent's matches.
        let bare = run(&tree, &lookup(&[], Some("/home/u/src")), POSIX).unwrap().complete.unwrap();
        assert_eq!(bare.dir.as_deref(), Some("/home/u/src"));
        assert_eq!(bare.names, ["src"]);
        let root = run(&tree, &lookup(&[], Some("/")), POSIX).unwrap().complete.unwrap();
        assert_eq!(root.dir.as_deref(), Some("/"));
        assert_eq!(root.names, ["home", "srv"]);
    }

    #[test]
    fn hidden_names_are_listed_only_for_a_dot() {
        let tree = tree();
        let dot = run(&tree, &lookup(&[], Some("~/.")), POSIX).unwrap().complete.unwrap();
        assert_eq!(dot.names, [".cache"]);
        let none = run(&tree, &lookup(&[], Some("~/")), POSIX).unwrap().complete.unwrap();
        assert!(!none.names.contains(&".cache".to_string()));
    }

    #[test]
    fn the_windows_style_matches_without_regard_to_case() {
        let tree = Tree::new(&[("C:\\Users\\u", &["Docs", "docs2", "src"]), ("C:\\Users", &["u"])]);
        let found = answer(
            &lookup(&["c:\\users\\u"], Some("C:\\Users\\u\\D")),
            Some("C:\\Users\\u"),
            WINDOWS,
            |dir, limit| tree.read(dir.trim_end_matches('\\'), limit),
            |p| tree.is_dir(p) || tree.is_dir(&p.replace("c:\\users", "C:\\Users")),
            || false,
        )
        .unwrap();
        assert_eq!(found.complete.unwrap().names, ["Docs", "docs2"]);
        assert_eq!(found.checked, [Some("c:\\users\\u".to_string())]);
    }

    #[test]
    fn the_read_stops_at_its_bounds_and_says_so() {
        let many: Vec<String> = (0..60).map(|n| format!("d{n:02}")).collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        let tree = Tree::new(&[("/big", &refs)]);
        let cut = run(&tree, &lookup(&[], Some("/big/")), POSIX).unwrap().complete.unwrap();
        assert_eq!(cut.names.len(), MAX_DIR_NAMES);
        assert_eq!(cut.names[0], "d00");
        assert!(cut.partial);
        // The reader's own limit.
        let truncated = answer(
            &lookup(&[], Some("/big/d0")),
            None,
            POSIX,
            |_, _| Ok(Folders { names: vec!["d01".into()], truncated: true }),
            |_| false,
            || false,
        )
        .unwrap();
        assert!(truncated.complete.unwrap().partial);
        // The clock.
        let slow = answer(&lookup(&[], Some("/big/d0")), None, POSIX, |d, l| tree.read(d, l), |_| false, || true).unwrap();
        assert!(slow.complete.unwrap().partial);
        let late = answer(&lookup(&["/big"], None), None, POSIX, |d, l| tree.read(d, l), |_| true, || true);
        assert_eq!(late, Err(Failure::TooSlow));
    }

    #[test]
    fn a_name_too_long_to_send_is_left_out() {
        let long = "a".repeat(MAX_DIR_PATH + 1);
        let found = answer(
            &lookup(&[], Some("/x/")),
            None,
            POSIX,
            |_, _| Ok(Folders { names: vec![long.clone(), "ok".into()], truncated: false }),
            |_| false,
            || false,
        )
        .unwrap();
        assert_eq!(found.complete.unwrap().names, ["ok"]);
    }

    #[test]
    fn an_unreadable_folder_is_a_failure_that_names_it() {
        let tree = tree();
        let failed = run(&tree, &lookup(&[], Some("/nope/x")), POSIX).unwrap_err();
        assert_eq!(
            failed.text(),
            "can't read /nope/: No such file or directory (os error 2)"
        );
    }
}
