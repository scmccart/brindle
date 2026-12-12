//! A file search's decisions (OpenSpec change `agents-file-mentions`,
//! design decisions 1 to 5): what a query is, which entries are listed and
//! which directories descended, how a path ranks, and where the walk stops.
//!
//! Which ignore files apply where (OpenSpec change
//! `agents-file-mentions-ignore-files`, design decisions 2 to 5) is decided
//! here too, and what one file's patterns say in `ignore.rs`.
//!
//! Pure (`fcis R1`–`R3`): [`search`] walks through the [`Tree`] it is
//! given, which lists directories, reads ignore files, looks above the
//! working directory and probes the clock. The core's worker thread
//! (`finder.rs`) passes one over `server/platform/`'s `files::read_dir` and
//! `std::fs` on the session's working directory with a deadline; the tests
//! pass a tree in memory.
//!
//! The walk is breadth first, by depth then name, so the shallow files are
//! seen first when a bound stops it. It descends only through the names a
//! directory listed, never through a link ([`EntryKind`]), so it never
//! leaves the directory it starts in; the query is only matched against
//! what it found, never opened. Above the directory it starts in it reads
//! only ignore files, up to the repository's root.
//!
//! Each directory queued carries its [`Scope`]: the patterns of the ignore
//! files in force there. An entry is left out when the first file that has
//! a matching pattern says so, in `rg`'s order: `.ignore` files from the
//! entry's directory up, then `.gitignore` files from there up to the
//! repository's root, then that repository's `info/exclude`.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
use std::time::Duration;

pub use brindle_remote_protocol::client::{MAX_FIND_QUERY, MAX_FOUND, MAX_FOUND_PATH};

pub use super::ignore::Case;
use super::ignore::{OutOfSteps, Patterns, Steps, Verdict, IGNORE_FILE_BYTES, IGNORE_PATTERNS};
pub use crate::server::platform::{DirEntry, EntryKind};

/// How many directories above the working directory are looked at for the
/// repository it is in.
pub const ABOVE: usize = 32;

/// How many directory levels below the working directory are read.
pub const SEARCH_DEPTH: usize = 16;
/// How many directory entries one search reads at most.
pub const SEARCH_ENTRIES: usize = 50_000;
/// How long one search walks at most.
pub const SEARCH_TIME: Duration = Duration::from_millis(250);
/// How many searches may run at once in a core.
pub const MAX_SEARCHES: usize = 4;
/// How many bytes of ignore files one search keeps at most, every file it
/// reads together: eight files at [`IGNORE_FILE_BYTES`]. [`IGNORE_PATTERNS`]
/// bounds one chain of directories, but each sibling directory has its own
/// scope and every queued directory holds its scope, so without this a
/// repository of many directories, each with a large ignore file, could
/// have a search hold one per directory it reached. A file's patterns take
/// several times its bytes in memory, so this keeps a search's patterns to
/// tens of MiB at worst; real repositories' ignore files together are tens
/// of KiB, and even a monorepo's thousand small ones about 1 MiB. Once a
/// file would pass it, it is passed over, as every other bound passes one
/// over: a bound shows more files, never fewer.
pub const SEARCH_IGNORE_BYTES: usize = 2 * 1024 * 1024;
/// How many ignore patterns one search keeps at most, every file it reads
/// together: four chains at [`IGNORE_PATTERNS`], sixteen files at
/// [`IGNORE_FILE_PATTERNS`](super::ignore::IGNORE_FILE_PATTERNS). It bounds
/// what [`SEARCH_IGNORE_BYTES`] can't, many short patterns each costing a
/// rule's own allocation. Past it a file is passed over.
pub const SEARCH_IGNORE_PATTERNS: usize = 65_536;
/// Directories never descended, whatever the query: version-control
/// internals and build outputs.
pub const SKIPPED: [&str; 7] = [".git", ".hg", ".svn", ".jj", "node_modules", "target", "__pycache__"];

/// A query as a search reads it: control characters dropped, `\` read as
/// `/`, lower-cased for matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    text: String,
    lower: String,
}

/// Why a query is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryRefusal {
    /// Longer than [`MAX_FIND_QUERY`], in bytes.
    TooLong { bytes: usize },
}

impl QueryRefusal {
    /// The `ERROR`'s text after the session's name.
    pub fn text(self) -> String {
        match self {
            Self::TooLong { bytes } => {
                format!("a file search takes a query of at most {MAX_FIND_QUERY} bytes, not {bytes}")
            }
        }
    }
}

impl Query {
    pub fn parse(raw: &str) -> Result<Self, QueryRefusal> {
        if raw.len() > MAX_FIND_QUERY {
            return Err(QueryRefusal::TooLong { bytes: raw.len() });
        }
        let text: String =
            raw.chars().filter(|c| !c.is_control()).map(|c| if c == '\\' { '/' } else { c }).collect();
        let lower = text.to_lowercase();
        Ok(Self { text, lower })
    }

    /// The query as read, which the answer echoes.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether hidden entries are listed: the query starts with `.`.
    fn hidden(&self) -> bool {
        self.text.starts_with('.')
    }
}

/// How well `path` (relative, `/` between names) matches `query`: 0 when
/// the path or the file's name starts with it, 1 when the path holds it, 2
/// when the path holds its characters in order; `None` for no match. Every
/// path matches an empty query with 0. Case is ignored.
pub fn rank(query: &Query, path: &str) -> Option<u8> {
    let q = &query.lower;
    if q.is_empty() {
        return Some(0);
    }
    let lower = path.to_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if lower.starts_with(q.as_str()) || (!q.contains('/') && name.starts_with(q.as_str())) {
        Some(0)
    } else if lower.contains(q.as_str()) {
        Some(1)
    } else {
        let mut chars = lower.chars();
        q.chars().filter(|c| !c.is_whitespace()).all(|wanted| chars.any(|c| c == wanted)).then_some(2)
    }
}

/// What a search found: at most [`MAX_FOUND`] paths, best first, and
/// whether a bound stopped it before it saw the whole tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub paths: Vec<String>,
    pub partial: bool,
}

/// A match kept while the walk goes on: its rank, its length in
/// characters, its path.
type Candidate = (u8, usize, String);

/// The best [`MAX_FOUND`] of `candidates`, best first: by rank, then the
/// shorter path, then the path.
fn best(candidates: &mut Vec<Candidate>) {
    candidates.sort();
    candidates.truncate(MAX_FOUND);
}

/// Whether `name` can be listed and sent as it is: not empty, not `.` or
/// `..`, no separator and no control character.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

/// Where an ignore file a search reads is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    /// `path` below the working directory (relative, `/` between names).
    Below(&'a str),
    /// `path` (relative, `/` between names) in the directory `up` levels
    /// above the working directory.
    Above { up: usize, path: &'a str },
}

/// A directory above the working directory, as [`Tree::above`] found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Above {
    /// The name of its directory on the way down to the working directory
    /// (for the first level up, the working directory's own name).
    pub child: String,
    /// What its `.git` entry is, `None` when it has none.
    pub git: Option<EntryKind>,
}

/// What a search reads, which the shell gives it.
pub trait Tree {
    /// What the directory `dir` (relative, `/` between names, `""` for the
    /// working directory) holds, in any order.
    fn entries(&mut self, dir: &str) -> io::Result<Vec<DirEntry>>;
    /// The bytes of the ignore file at `place`, at most `limit + 1` of
    /// them; `Err` for anything but a regular file.
    fn bytes(&mut self, place: Place<'_>, limit: usize) -> io::Result<Vec<u8>>;
    /// The directory `up` levels above the working directory (1 for its
    /// parent), `None` past the file system's root or for a name that isn't
    /// text.
    fn above(&mut self, up: usize) -> Option<Above>;
    /// Whether the search's time is up.
    fn out_of_time(&mut self) -> bool;
}

/// Where a scope's ignore files are, which their patterns are relative to,
/// named as the walk names it (the patterns fold what they compare).
#[derive(Debug)]
enum Base {
    /// A directory below the working directory (`""` for it).
    Below(String),
    /// A directory above it: the working directory's path from there.
    Above(String),
}

impl Base {
    /// `path` (relative to the working directory) relative to this
    /// directory.
    fn relative<'a>(&self, path: &'a str) -> Cow<'a, str> {
        match self {
            Self::Below(dir) if dir.is_empty() => Cow::Borrowed(path),
            Self::Below(dir) => {
                Cow::Borrowed(path.strip_prefix(dir.as_str()).and_then(|rest| rest.strip_prefix('/')).unwrap_or(path))
            }
            Self::Above(down) => Cow::Owned(format!("{down}/{path}")),
        }
    }
}

/// The ignore files in force in a directory: its own, and through
/// `parent` those of the directories above it. A directory with none of
/// its own shares its parent's.
#[derive(Debug)]
struct Scope {
    parent: Option<Rc<Scope>>,
    base: Base,
    ignore: Option<Patterns>,
    gitignore: Option<Patterns>,
    exclude: Option<Patterns>,
    /// A repository's root: `.gitignore` files above it don't apply.
    root: bool,
    /// Inside a repository, so `.gitignore` files are read.
    in_repository: bool,
    /// The patterns in force here, every scope up the chain together.
    patterns: usize,
}

impl Scope {
    /// No ignore file at all: outside any repository.
    fn none() -> Rc<Self> {
        Rc::new(Self {
            parent: None,
            base: Base::Below(String::new()),
            ignore: None,
            gitignore: None,
            exclude: None,
            root: false,
            in_repository: false,
            patterns: 0,
        })
    }

    /// A scope below `parent`, keeping each file (the repository's exclude,
    /// then `.gitignore`, then `.ignore`) only while the patterns in force
    /// stay within [`IGNORE_PATTERNS`].
    fn below(
        parent: Rc<Self>,
        base: Base,
        root: bool,
        [exclude, gitignore, ignore]: [Option<Patterns>; 3],
    ) -> Rc<Self> {
        let mut patterns = parent.patterns;
        let mut within = |file: Option<Patterns>| {
            file.filter(|file| {
                let fits = patterns + file.count() <= IGNORE_PATTERNS;
                if fits {
                    patterns += file.count();
                }
                fits
            })
        };
        let exclude = within(exclude);
        let gitignore = within(gitignore);
        let ignore = within(ignore);
        Rc::new(Self {
            in_repository: root || parent.in_repository,
            parent: Some(parent),
            base,
            ignore,
            gitignore,
            exclude,
            root,
            patterns,
        })
    }

    /// Whether the ignore files in force leave out `path` (relative to the
    /// working directory), a directory when `dir`. Matching it costs at
    /// most [`IGNORE_MATCH_STEPS`](super::ignore::IGNORE_MATCH_STEPS)
    /// against every file in force together; past that it is kept, as a
    /// file past a bound is passed over (design decision 4), so one entry
    /// can't hold the walk long past its clock.
    fn ignores(&self, path: &str, dir: bool) -> bool {
        self.decide(path, dir, &mut Steps::for_one_path()).unwrap_or(false)
    }

    fn decide(&self, path: &str, dir: bool, steps: &mut Steps) -> Result<bool, OutOfSteps> {
        let chain = || std::iter::successors(Some(self), |scope| scope.parent.as_deref());
        let mut decide = |file: Option<&Patterns>, scope: &Scope| match file {
            Some(file) => file.verdict(&scope.base.relative(path), dir, steps),
            None => Ok(None),
        };
        for scope in chain() {
            if let Some(verdict) = decide(scope.ignore.as_ref(), scope)? {
                return Ok(verdict == Verdict::Ignored);
            }
        }
        for scope in chain() {
            if let Some(verdict) = decide(scope.gitignore.as_ref(), scope)? {
                return Ok(verdict == Verdict::Ignored);
            }
            if scope.root {
                return Ok(decide(scope.exclude.as_ref(), scope)? == Some(Verdict::Ignored));
            }
        }
        Ok(false)
    }
}

/// What a whole search may still keep of ignore files: bytes and patterns,
/// from [`SEARCH_IGNORE_BYTES`] and [`SEARCH_IGNORE_PATTERNS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Budget {
    bytes: usize,
    patterns: usize,
}

impl Budget {
    fn whole() -> Self {
        Self { bytes: SEARCH_IGNORE_BYTES, patterns: SEARCH_IGNORE_PATTERNS }
    }

    /// Whether no file can be kept any more, so none is read.
    fn spent(self) -> bool {
        self.bytes == 0 || self.patterns == 0
    }

    /// The most bytes of the next file read: one file's bound, or what is
    /// left when that is less.
    fn limit(self) -> usize {
        IGNORE_FILE_BYTES.min(self.bytes)
    }

    /// `patterns`, read from `bytes` bytes, paid for when both fit in what
    /// is left; `None` (the file passed over) when they don't.
    fn keep(&mut self, bytes: usize, patterns: Patterns) -> Option<Patterns> {
        let fits = bytes <= self.bytes && patterns.count() <= self.patterns;
        fits.then(|| {
            self.bytes -= bytes;
            self.patterns -= patterns.count();
            patterns
        })
    }
}

/// The patterns of the ignore file at `place`, `None` when it can't be
/// read or is past a bound (passed over, as if it weren't there), the
/// search's [`Budget`] for ignore files is spent (not read at all), or the
/// search's time is up before it is read (the walk then stops at its next
/// entry).
fn read_patterns(tree: &mut impl Tree, place: Place<'_>, case: Case, budget: &mut Budget) -> Option<Patterns> {
    if budget.spent() || tree.out_of_time() {
        return None;
    }
    let limit = budget.limit();
    let bytes = tree.bytes(place, limit).ok()?;
    if bytes.len() > limit {
        return None;
    }
    let patterns = Patterns::parse(&bytes, case).ok()?;
    budget.keep(bytes.len(), patterns)
}

/// The scope of the directory `dir`, whose listing is `entries`, below
/// `parent`'s: a `.git` entry of any kind makes it a repository's root
/// (with its `info/exclude` read when `.git` is a directory), its
/// `.gitignore` is read inside a repository, and its `.ignore` always,
/// each only when the listing holds it as a file, and paid from `budget`.
fn enter(
    tree: &mut impl Tree,
    parent: &Rc<Scope>,
    dir: &str,
    entries: &[DirEntry],
    case: Case,
    budget: &mut Budget,
) -> Rc<Scope> {
    let kind = |name: &str| entries.iter().find(|entry| entry.name == name).map(|entry| entry.kind);
    let git = kind(".git");
    let root = git.is_some();
    let in_repository = root || parent.in_repository;
    let join = |name: &str| if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") };
    let mut read = |name: &str, wanted: bool| {
        (wanted && kind(name) == Some(EntryKind::File))
            .then(|| read_patterns(tree, Place::Below(&join(name)), case, budget))
            .flatten()
    };
    let gitignore = read(".gitignore", in_repository);
    let ignore = read(".ignore", true);
    let exclude = match git {
        Some(EntryKind::Dir) => read_patterns(tree, Place::Below(&join(".git/info/exclude")), case, budget),
        Some(EntryKind::File | EntryKind::Other) | None => None,
    };
    if !root && gitignore.is_none() && ignore.is_none() {
        return Rc::clone(parent);
    }
    Scope::below(Rc::clone(parent), Base::Below(dir.to_string()), root, [exclude, gitignore, ignore])
}

/// The scopes above the working directory, when it is inside a repository
/// whose root is at most [`ABOVE`] levels up: each level's `.gitignore`
/// and `.ignore`, outermost first, and the root's `info/exclude`. Outside
/// one, or when the search's time is up before a level is looked at, no
/// scope. The files read are paid from `budget`.
fn above(tree: &mut impl Tree, case: Case, budget: &mut Budget) -> Rc<Scope> {
    let mut names = Vec::new();
    let mut top = None;
    for up in 1..=ABOVE {
        if tree.out_of_time() {
            return Scope::none();
        }
        let Some(found) = tree.above(up) else {
            break;
        };
        names.push(found.child);
        if let Some(git) = found.git {
            top = Some((up, git));
            break;
        }
    }
    let Some((top, git)) = top else {
        return Scope::none();
    };
    let mut scope = Scope::none();
    for up in (1..=top).rev() {
        let down = names[..up].iter().rev().map(String::as_str).collect::<Vec<_>>().join("/");
        let exclude = match git {
            EntryKind::Dir if up == top => {
                read_patterns(tree, Place::Above { up, path: ".git/info/exclude" }, case, budget)
            }
            EntryKind::Dir | EntryKind::File | EntryKind::Other => None,
        };
        let gitignore = read_patterns(tree, Place::Above { up, path: ".gitignore" }, case, budget);
        let ignore = read_patterns(tree, Place::Above { up, path: ".ignore" }, case, budget);
        scope = Scope::below(scope, Base::Above(down), up == top, [exclude, gitignore, ignore]);
    }
    scope
}

/// The files under the working directory that match `query`, walking
/// breadth first through `tree`, and stopping when its clock says so
/// (checked before each directory, each entry, each ignore file read and
/// each level looked at above the working directory), after
/// [`SEARCH_ENTRIES`] entries or below [`SEARCH_DEPTH`] levels (the
/// outcome is then `partial`). Hidden entries are left out unless the
/// query starts with `.`, the [`SKIPPED`] directories are never descended,
/// what the ignore files in force leave out is neither listed nor
/// descended (patterns compared as `case` says; past the search's
/// [`SEARCH_IGNORE_BYTES`] or [`SEARCH_IGNORE_PATTERNS`] the files left are
/// passed over, and the outcome isn't `partial` for it), a directory that
/// can't be read is passed over, and a path longer than [`MAX_FOUND_PATH`]
/// is left out. `Err` when the working directory can't be read.
pub fn search(query: &Query, case: Case, tree: &mut impl Tree) -> io::Result<Outcome> {
    let mut queue: VecDeque<(String, usize, Rc<Scope>)> = VecDeque::from([(String::new(), 0, Scope::none())]);
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut seen = 0usize;
    let mut partial = false;
    let mut budget = Budget::whole();
    'walk: while let Some((dir, depth, parent)) = queue.pop_front() {
        if tree.out_of_time() {
            partial = true;
            break;
        }
        let mut entries = match tree.entries(&dir) {
            Ok(entries) => entries,
            Err(error) if dir.is_empty() => return Err(error),
            Err(_) => continue,
        };
        let parent = if dir.is_empty() && !entries.iter().any(|entry| entry.name == ".git") {
            above(tree, case, &mut budget)
        } else {
            parent
        };
        let scope = enter(tree, &parent, &dir, &entries, case, &mut budget);
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        for entry in entries {
            if tree.out_of_time() {
                partial = true;
                break 'walk;
            }
            seen += 1;
            if seen > SEARCH_ENTRIES {
                partial = true;
                break 'walk;
            }
            if !plain(&entry.name) || (entry.hidden && !query.hidden()) {
                continue;
            }
            let path = if dir.is_empty() { entry.name.clone() } else { format!("{dir}/{}", entry.name) };
            if path.len() > MAX_FOUND_PATH {
                continue;
            }
            let is_dir = match entry.kind {
                EntryKind::Dir if SKIPPED.contains(&entry.name.as_str()) => continue,
                EntryKind::Dir => true,
                EntryKind::File => false,
                EntryKind::Other => continue,
            };
            if scope.ignores(&path, is_dir) {
                continue;
            }
            match entry.kind {
                EntryKind::Dir if depth < SEARCH_DEPTH => queue.push_back((path, depth + 1, Rc::clone(&scope))),
                EntryKind::Dir => partial = true,
                EntryKind::File => {
                    if let Some(class) = rank(query, &path) {
                        candidates.push((class, path.chars().count(), path));
                        if candidates.len() >= 4 * MAX_FOUND {
                            best(&mut candidates);
                        }
                    }
                }
                EntryKind::Other => {}
            }
        }
    }
    best(&mut candidates);
    Ok(Outcome {
        paths: candidates.into_iter().map(|(_, _, path)| path).collect(),
        partial,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::ignore::{IGNORE_FILE_PATTERNS, IGNORE_LINE_BYTES};
    use super::*;

    /// A tree in memory: each directory's relative path and its entries,
    /// the ignore files' bytes below and above it, the directories above,
    /// what can't be read, and a clock that runs out after `ticks` probes.
    #[derive(Default)]
    struct Fake {
        dirs: BTreeMap<String, Vec<DirEntry>>,
        texts: BTreeMap<String, Vec<u8>>,
        above: Vec<Above>,
        above_texts: BTreeMap<(usize, String), Vec<u8>>,
        unreadable: Vec<String>,
        ticks: Option<usize>,
        probes: usize,
        /// The ignore files read, as `path` or `up:path`.
        read: Vec<String>,
    }

    impl Fake {
        /// Adds `path` (`/` between names) as a file, with its directories.
        fn file(mut self, path: &str) -> Self {
            self.add(path, EntryKind::File);
            self
        }

        fn with(mut self, path: &str, kind: EntryKind) -> Self {
            self.add(path, kind);
            self
        }

        /// Adds `path` as a file holding `text`.
        fn text(mut self, path: &str, text: &str) -> Self {
            self.add(path, EntryKind::File);
            self.texts.insert(path.into(), text.as_bytes().to_vec());
            self
        }

        /// Adds a `.git` directory at `dir` (`""` for the working directory).
        fn repository(self, dir: &str) -> Self {
            self.with(&if dir.is_empty() { ".git".into() } else { format!("{dir}/.git") }, EntryKind::Dir)
        }

        /// Adds the next directory up, named `child` on the way down, and
        /// its `.git`.
        fn up(mut self, child: &str, git: Option<EntryKind>) -> Self {
            self.above.push(Above { child: child.into(), git });
            self
        }

        /// Adds the ignore file `path` holding `text`, `up` levels above.
        fn up_text(mut self, up: usize, path: &str, text: &str) -> Self {
            self.above_texts.insert((up, path.into()), text.as_bytes().to_vec());
            self
        }

        fn unreadable(mut self, path: &str) -> Self {
            self.unreadable.push(path.into());
            self
        }

        fn add(&mut self, path: &str, kind: EntryKind) {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
            if !dir.is_empty() && !self.dirs.contains_key(dir) {
                self.add(dir, EntryKind::Dir);
            }
            self.dirs.entry(dir.to_string()).or_default().push(DirEntry {
                name: name.into(),
                kind,
                hidden: name.starts_with('.'),
            });
            if kind == EntryKind::Dir {
                self.dirs.entry(path.to_string()).or_default();
            }
        }

        fn search(&mut self, query: &str) -> Outcome {
            self.search_as(query, Case::Exact)
        }

        fn search_as(&mut self, query: &str, case: Case) -> Outcome {
            let query = Query::parse(query).unwrap();
            self.probes = 0;
            search(&query, case, self).unwrap()
        }
    }

    impl Tree for Fake {
        fn entries(&mut self, dir: &str) -> io::Result<Vec<DirEntry>> {
            if self.unreadable.iter().any(|path| path == dir) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            self.dirs.get(dir).cloned().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }

        fn bytes(&mut self, place: Place<'_>, limit: usize) -> io::Result<Vec<u8>> {
            let (name, text) = match place {
                Place::Below(path) => (path.to_string(), self.texts.get(path)),
                Place::Above { up, path } => (format!("{up}:{path}"), self.above_texts.get(&(up, path.to_string()))),
            };
            if self.unreadable.contains(&name) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let text = text.cloned().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            self.read.push(name);
            Ok(text.into_iter().take(limit + 1).collect())
        }

        fn above(&mut self, up: usize) -> Option<Above> {
            self.above.get(up - 1).cloned()
        }

        fn out_of_time(&mut self) -> bool {
            self.probes += 1;
            self.ticks.is_some_and(|ticks| self.probes > ticks)
        }
    }

    fn paths(outcome: &Outcome) -> Vec<&str> {
        outcome.paths.iter().map(String::as_str).collect()
    }

    #[test]
    fn matches_rank_by_name_then_path_then_in_order_and_shorter_first() {
        let mut tree = Fake::default()
            .file("src/main.rs")
            .file("docs/domain.md")
            .file("a/b/main.rs")
            .file("main.rs")
            .file("my/archive/notes.txt")
            .file("README.md");
        let found = tree.search("main");
        // Names first (equal lengths by path), then a path holding it, then
        // one holding m…a…i…n in order.
        assert_eq!(paths(&found), ["main.rs", "a/b/main.rs", "src/main.rs", "docs/domain.md", "my/archive/notes.txt"]);
        assert!(!found.partial);
        assert_eq!(paths(&tree.search("mnr")), ["main.rs", "a/b/main.rs", "src/main.rs"]);
        // A path's start ranks as a name's does, and `\` is `/`.
        assert_eq!(paths(&tree.search("src\\ma")), ["src/main.rs"]);
        assert_eq!(paths(&tree.search("MAIN.RS"))[0], "main.rs", "case is ignored");
        assert!(tree.search("zzz").paths.is_empty());
    }

    #[test]
    fn an_empty_query_lists_every_file_the_shortest_first() {
        let mut tree = Fake::default().file("src/lib.rs").file("Cargo.toml").file("a.rs");
        assert_eq!(paths(&tree.search("")), ["a.rs", "Cargo.toml", "src/lib.rs"]);
    }

    #[test]
    fn hidden_entries_show_only_for_a_query_that_starts_with_a_dot() {
        let mut tree = Fake::default().file(".env/main.txt").file("src/main.rs").file(".mainrc");
        assert_eq!(paths(&tree.search("main")), ["src/main.rs"]);
        assert_eq!(paths(&tree.search(".env")), [".env/main.txt"]);
        assert_eq!(paths(&tree.search(".main")), [".mainrc", ".env/main.txt"]);
    }

    #[test]
    fn version_control_and_build_directories_are_never_descended() {
        let mut tree = Fake::default().file("src/main.rs");
        for dir in SKIPPED {
            tree = tree.file(&format!("{dir}/main.rs"));
        }
        assert_eq!(paths(&tree.search("main")), ["src/main.rs"]);
        assert_eq!(paths(&tree.search(".git")), Vec::<&str>::new(), "not even when asked for");
    }

    #[test]
    fn links_to_files_are_listed_and_nothing_else_but_files_is() {
        let mut tree = Fake::default()
            .file("src/main.rs")
            .with("main-link.rs", EntryKind::File)
            .with("outside", EntryKind::Other)
            .with("src/maindir", EntryKind::Dir);
        assert_eq!(paths(&tree.search("main")), ["src/main.rs", "main-link.rs"]);
    }

    #[test]
    fn names_that_cant_be_sent_are_skipped() {
        let mut tree = Fake::default().file("ok.rs").file("bad\u{7}.rs").file("a\\b.rs");
        assert_eq!(paths(&tree.search(".rs")), ["ok.rs"]);
    }

    #[test]
    fn a_query_past_its_bound_is_refused_and_control_characters_are_dropped() {
        let long = "a".repeat(MAX_FIND_QUERY + 1);
        assert_eq!(Query::parse(&long), Err(QueryRefusal::TooLong { bytes: MAX_FIND_QUERY + 1 }));
        assert_eq!(
            QueryRefusal::TooLong { bytes: 300 }.text(),
            "a file search takes a query of at most 256 bytes, not 300"
        );
        assert!(Query::parse(&"a".repeat(MAX_FIND_QUERY)).is_ok());
        assert_eq!(Query::parse("ma\u{1b}in").unwrap().text(), "main");
    }

    #[test]
    fn at_most_the_best_fifty_are_kept() {
        let mut tree = Fake::default();
        for n in 0..300 {
            tree = tree.file(&format!("d{}/f{n:03}.rs", n % 7));
        }
        tree = tree.file("f.rs");
        let found = tree.search("f");
        assert_eq!(found.paths.len(), MAX_FOUND);
        assert_eq!(found.paths[0], "f.rs");
        assert!(!found.partial);
    }

    #[test]
    fn the_depth_bound_stops_the_walk_and_says_so() {
        let deep = (0..=SEARCH_DEPTH).map(|n| format!("d{n}")).collect::<Vec<_>>().join("/");
        let mut tree = Fake::default().file(&format!("{deep}/main.rs")).file("main.rs");
        let found = tree.search("main");
        assert_eq!(paths(&found), ["main.rs"]);
        assert!(found.partial);
        // One level less is read.
        let shallower = (0..SEARCH_DEPTH).map(|n| format!("d{n}")).collect::<Vec<_>>().join("/");
        let mut tree = Fake::default().file(&format!("{shallower}/main.rs"));
        let found = tree.search("main");
        assert_eq!(found.paths.len(), 1);
        assert!(!found.partial);
    }

    #[test]
    fn the_entry_bound_stops_the_walk_and_says_so() {
        let mut tree = Fake::default();
        tree.dirs.insert(
            String::new(),
            (0..SEARCH_ENTRIES + 10)
                .map(|n| DirEntry { name: format!("f{n:06}"), kind: EntryKind::File, hidden: false })
                .collect(),
        );
        let found = tree.search("f0000");
        assert!(found.partial);
        assert_eq!(found.paths.len(), MAX_FOUND);
        // The last ten were never read.
        assert!(found.paths.iter().all(|path| path.as_str() < "f050000"), "{:?}", found.paths);
    }

    #[test]
    fn the_time_bound_stops_the_walk_breadth_first_and_says_so() {
        // The clock is probed before each directory and each entry: the
        // root, the first level above it (no repository there), its two
        // entries, `a` and its two, then `a/b`.
        let mut tree = Fake::default().file("main.rs").file("a/main.rs").file("a/b/main.rs");
        tree.ticks = Some(7);
        let found = tree.search("main");
        assert_eq!(paths(&found), ["main.rs", "a/main.rs"]);
        assert!(found.partial);
    }

    #[test]
    fn the_time_bound_stops_the_walk_inside_a_large_directory() {
        let mut tree = Fake::default();
        for n in 0..100 {
            tree = tree.file(&format!("f{n:03}.rs"));
        }
        // The root's probe, the level above's, then ten entries.
        tree.ticks = Some(12);
        let found = tree.search("f");
        assert_eq!(found.paths.len(), 10);
        assert_eq!(found.paths.last().map(String::as_str), Some("f009.rs"));
        assert!(found.partial);
    }

    #[test]
    fn an_unreadable_start_fails_and_an_unreadable_directory_below_is_passed_over() {
        let query = Query::parse("main").unwrap();
        let mut tree = Fake::default().file("main.rs").unreadable("");
        let failed = search(&query, Case::Exact, &mut tree);
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        let mut tree = Fake::default().file("main.rs").file("locked/main.rs").unreadable("locked");
        let found = tree.search("main");
        assert_eq!(paths(&found), ["main.rs"]);
        assert!(!found.partial);
    }

    #[test]
    fn a_path_past_its_bound_is_left_out() {
        let long = "x".repeat(MAX_FOUND_PATH);
        let mut tree = Fake::default().file(&format!("d/{long}")).file("x.rs");
        assert_eq!(paths(&tree.search("x")), ["x.rs"]);
    }

    // --- Ignore files (OpenSpec change `agents-file-mentions-ignore-files`)

    #[test]
    fn a_repositorys_gitignore_leaves_files_and_directories_out() {
        let mut tree = Fake::default()
            .repository("")
            .text(".gitignore", "dist/\n*.log\n")
            .file("dist/main.js")
            .file("main.log")
            .file("src/main.rs")
            .file("src/dist/main.c");
        assert_eq!(paths(&tree.search("main")), ["src/main.rs"]);
        assert!(!tree.read.iter().any(|path| path.starts_with("dist")), "{:?}", tree.read);
    }

    #[test]
    fn a_deeper_file_takes_a_pattern_back_but_never_inside_an_ignored_directory() {
        let mut tree = Fake::default()
            .repository("")
            .text(".gitignore", "*.log\nbuild/\n!build/keep.rs\n")
            .text("src/.gitignore", "!keep.log\n")
            .file("a.log")
            .file("src/a.log")
            .file("src/keep.log")
            .file("build/keep.rs");
        assert_eq!(paths(&tree.search("log")), ["src/keep.log"]);
        assert!(tree.search("keep.rs").paths.is_empty());
    }

    #[test]
    fn dot_ignore_wins_over_gitignore_at_any_depth() {
        let mut tree = Fake::default()
            .repository("")
            .text(".ignore", "!*.gen.rs\nnotes.md\n")
            .text("src/.gitignore", "*.gen.rs\n!notes.md\n")
            .file("src/a.gen.rs")
            .file("src/notes.md");
        assert_eq!(paths(&tree.search("src")), ["src/a.gen.rs"]);
    }

    #[test]
    fn outside_a_repository_only_dot_ignore_is_read() {
        let mut tree = Fake::default()
            .text(".gitignore", "*.txt\n")
            .text(".ignore", "*.md\n")
            .file("a.txt")
            .file("a.md");
        assert_eq!(paths(&tree.search("a.")), ["a.txt"]);
        assert_eq!(tree.read, [".ignore"]);
    }

    #[test]
    fn a_nested_repository_starts_afresh() {
        let mut tree = Fake::default()
            .repository("")
            .text(".gitignore", "*.tmp\n")
            .text(".ignore", "*.bak\n")
            .repository("vendor/lib")
            .text("vendor/lib/.gitignore", "n.txt\n")
            .file("a.tmp")
            .file("vendor/lib/a.tmp")
            .file("vendor/lib/a.bak")
            .file("vendor/lib/n.txt")
            .file("vendor/lib/deep/c.tmp");
        // The outer `.gitignore` stops at the inner repository; `.ignore`
        // isn't git's, so it still applies.
        assert_eq!(paths(&tree.search("tmp")), ["vendor/lib/a.tmp", "vendor/lib/deep/c.tmp"]);
        assert!(tree.search("n.txt").paths.is_empty());
        assert!(tree.search("bak").paths.is_empty());
    }

    #[test]
    fn info_exclude_is_read_for_a_git_directory_and_comes_last() {
        let mut tree = Fake::default()
            .repository("")
            .text(".git/info/exclude", "*.local\nkept.rs\n")
            .text(".gitignore", "!kept.rs\n")
            .file("a.local")
            .file("kept.rs");
        assert_eq!(paths(&tree.search("")), ["kept.rs"]);
        // A worktree's `.git` file: a repository, but no exclude read.
        let mut tree = Fake::default()
            .with(".git", EntryKind::File)
            .text(".gitignore", "*.log\n")
            .file("a.log")
            .file("a.local");
        assert_eq!(paths(&tree.search("a")), ["a.local"]);
        assert!(!tree.read.iter().any(|path| path.contains("exclude")), "{:?}", tree.read);
    }

    #[test]
    fn the_repository_above_the_working_directory_applies() {
        // The session in `crates/core` of a repository two levels up.
        let mut tree = Fake::default()
            .file("lib.rs")
            .file("lib.gen.rs")
            .file("dist/x.rs")
            .file("core.txt")
            .file("only/here.rs")
            .up("core", None)
            .up("crates", Some(EntryKind::Dir))
            .up_text(2, ".gitignore", "*.gen.rs\ndist/\n/core.txt\n/crates/core/only\n")
            .up_text(2, ".git/info/exclude", "*.txt\n")
            .up_text(1, ".gitignore", "!lib.gen.rs\n")
            .up("above", None)
            .up_text(3, ".gitignore", "*.rs\n");
        // Unanchored patterns apply at any depth; anchored ones relative to
        // the root; the level between takes one back; `/core.txt` is the
        // root's own, but the exclude's `*.txt` catches it.
        assert_eq!(paths(&tree.search("")), ["lib.rs", "lib.gen.rs"]);
        // Nothing above the repository's root is read.
        assert!(!tree.read.iter().any(|path| path.starts_with("3:")), "{:?}", tree.read);
    }

    #[test]
    fn no_repository_within_reach_reads_nothing_above() {
        let mut tree = Fake::default().file("a.log");
        for n in 0..ABOVE {
            tree = tree.up(&format!("d{n}"), None);
        }
        tree = tree.up("far", Some(EntryKind::Dir)).up_text(ABOVE + 1, ".gitignore", "*.log\n");
        assert_eq!(paths(&tree.search("a")), ["a.log"]);
        assert!(tree.read.is_empty(), "{:?}", tree.read);
        // A `.gitignore` in the working directory isn't read either.
        let mut tree = tree.text(".gitignore", "*.log\n");
        assert_eq!(paths(&tree.search("a")), ["a.log"]);
        assert!(tree.read.is_empty(), "{:?}", tree.read);
        // Nor an `.ignore` above it, outside a repository.
        let mut tree = Fake::default().file("a.md").up("work", None).up_text(1, ".ignore", "*.md\n");
        assert_eq!(paths(&tree.search("a")), ["a.md"]);
        assert!(tree.read.is_empty(), "{:?}", tree.read);
    }

    #[test]
    fn the_look_above_and_the_ignore_files_stop_when_the_time_is_up() {
        let tree = || {
            let mut tree = Fake::default().file("a.log");
            for n in 0..4 {
                tree = tree.up(&format!("d{n}"), None);
            }
            tree.up("repo", Some(EntryKind::Dir)).up_text(5, ".gitignore", "*.log\n")
        };
        // The root, then three levels up: the fourth isn't looked at, and
        // nothing is read.
        let mut cut = tree();
        cut.ticks = Some(4);
        let found = cut.search("a");
        assert!(found.paths.is_empty() && found.partial);
        assert!(cut.read.is_empty(), "{:?}", cut.read);
        // The root and all five levels, but not the reads.
        let mut cut = tree();
        cut.ticks = Some(6);
        assert!(cut.search("a").partial);
        assert!(cut.read.is_empty(), "{:?}", cut.read);
        // With time, the repository five levels up leaves `a.log` out.
        let mut whole = tree();
        let found = whole.search("a");
        assert!(found.paths.is_empty() && !found.partial);
        assert_eq!(whole.read, ["5:.gitignore"]);
    }

    #[test]
    fn one_entrys_matching_is_bounded_and_past_it_the_entry_is_listed() {
        // A `.gitignore` as large as one may be, of lines as long as one
        // may be, each `*a*a…*ab`, under a first line `*.log`.
        let line = "*a".repeat(IGNORE_LINE_BYTES / 2 - 1) + "b";
        let lines = (IGNORE_FILE_BYTES - 6) / (line.len() + 1);
        let text = format!("*.log\n{}", format!("{line}\n").repeat(lines));
        let long = "a".repeat(200) + ".log";
        let mut tree = Fake::default()
            .repository("")
            .text(".gitignore", &text)
            .file("x.log")
            .file(&long)
            .file("main.rs");
        let found = tree.search("");
        // `x.log` is matched within its steps and left out; the long name
        // runs out of them before `*.log` is tried, so it is listed, and
        // the walk goes on to its end.
        assert_eq!(paths(&found), ["main.rs", long.as_str()]);
        assert!(!found.partial);
    }

    #[test]
    fn an_ignore_file_past_a_bound_or_unreadable_is_passed_over() {
        let large = format!("*.log\n{}", "#\n".repeat(IGNORE_FILE_BYTES / 2));
        let mut tree = Fake::default()
            .repository("")
            .text(".gitignore", &large)
            .text("src/.ignore", "*.rs\n")
            .unreadable("src/.ignore")
            .file("main.log")
            .file("src/main.rs");
        assert_eq!(paths(&tree.search("main")), ["main.log", "src/main.rs"]);
    }

    #[test]
    fn a_file_that_would_pass_the_patterns_in_force_is_passed_over() {
        let filler = "never\n".repeat(IGNORE_FILE_PATTERNS - 1);
        let mut tree = Fake::default().repository("").text(".ignore", "*.log\n");
        let mut dir = String::new();
        // Four full files below the root's one pattern: the fourth is one
        // pattern too many, so its `x` never applies.
        for n in 0..4 {
            dir = if dir.is_empty() { format!("d{n}") } else { format!("{dir}/d{n}") };
            let last = if n == 3 { "x\n" } else { "never\n" };
            tree = tree.text(&format!("{dir}/.gitignore"), &format!("{last}{filler}"));
        }
        tree = tree.text(&format!("{dir}/.ignore"), "!*.log\n").file(&format!("{dir}/x")).file(&format!("{dir}/a.log"));
        let found = tree.search("");
        // `x` is listed: the fourth `.gitignore` was passed over; `a.log` is
        // taken back by the deepest `.ignore`, which still fits.
        assert_eq!(paths(&found), ["d0/d1/d2/d3/x", "d0/d1/d2/d3/a.log"]);
    }

    /// A repository of `dirs` sibling directories `d00`, `d01`, …, each
    /// holding `x.log` and a `.gitignore` of `text` (which leaves `x.log`
    /// out), and a `main.rs` at its root.
    fn siblings(dirs: usize, text: &str) -> Fake {
        let mut tree = Fake::default().repository("").file("main.rs");
        for n in 0..dirs {
            tree = tree.text(&format!("d{n:02}/.gitignore"), text).file(&format!("d{n:02}/x.log"));
        }
        tree
    }

    /// The directories whose `.gitignore` was read, and those whose `x.log`
    /// was listed.
    fn read_and_listed(tree: &Fake, found: &Outcome) -> (Vec<String>, Vec<String>) {
        let dir = |path: &str| path.split('/').next().unwrap_or_default().to_string();
        let read = tree.read.iter().map(|path| dir(path)).collect();
        let listed = found.paths.iter().filter(|path| path.ends_with("/x.log")).map(|path| dir(path)).collect();
        (read, listed)
    }

    #[test]
    fn sibling_ignore_files_stop_being_read_once_the_searchs_bytes_are_spent() {
        // Each `.gitignore` exactly one file's bound: eight spend the
        // search's bytes, and the four after them are never read.
        let text = format!("x.log\n{}", "#\n".repeat((IGNORE_FILE_BYTES - 6) / 2));
        assert_eq!(text.len(), IGNORE_FILE_BYTES);
        assert_eq!(SEARCH_IGNORE_BYTES / IGNORE_FILE_BYTES, 8);
        let mut tree = siblings(12, &text);
        let found = tree.search("");
        let (read, listed) = read_and_listed(&tree, &found);
        let names = |range: std::ops::Range<usize>| range.map(|n| format!("d{n:02}")).collect::<Vec<_>>();
        assert_eq!(read, names(0..8));
        // The search still answers, and the files passed over hide nothing.
        assert_eq!(listed, names(8..12));
        assert_eq!(found.paths[0], "main.rs");
        assert!(!found.partial);
    }

    #[test]
    fn sibling_ignore_files_stop_being_read_once_the_searchs_patterns_are_spent() {
        // Each `.gitignore` one file's most patterns, a few KiB: sixteen
        // spend the search's patterns long before its bytes.
        let text = format!("x.log\n{}", (1..IGNORE_FILE_PATTERNS).map(|n| format!("n{n}\n")).collect::<String>());
        assert_eq!(SEARCH_IGNORE_PATTERNS / IGNORE_FILE_PATTERNS, 16);
        assert!(16 * text.len() < SEARCH_IGNORE_BYTES);
        let mut tree = siblings(20, &text);
        let found = tree.search("");
        let (read, listed) = read_and_listed(&tree, &found);
        let names = |range: std::ops::Range<usize>| range.map(|n| format!("d{n:02}")).collect::<Vec<_>>();
        assert_eq!(read, names(0..16));
        assert_eq!(listed, names(16..20));
        assert!(!found.partial);
    }

    #[test]
    fn a_file_larger_than_the_searchs_bytes_left_is_passed_over_and_a_smaller_one_still_fits() {
        let mut budget = Budget::whole();
        let parse = |text: &str| Patterns::parse(text.as_bytes(), Case::Exact).unwrap();
        budget.bytes = 10;
        assert_eq!(budget.limit(), 10);
        assert_eq!(budget.keep(11, parse("a\n")), None);
        assert_eq!(budget.bytes, 10, "nothing paid for a file passed over");
        assert!(budget.keep(2, parse("a\n")).is_some());
        assert_eq!((budget.bytes, budget.patterns), (8, SEARCH_IGNORE_PATTERNS - 1));
        budget.patterns = 1;
        assert_eq!(budget.keep(4, parse("a\nb\n")), None);
        assert!(budget.keep(2, parse("a\n")).is_some());
        assert!(budget.spent());
    }

    #[test]
    fn a_query_starting_with_a_dot_shows_hidden_files_but_not_ignored_ones() {
        let mut tree = Fake::default()
            .repository("")
            .text(".gitignore", ".env\n")
            .file(".env")
            .file(".envrc");
        assert_eq!(paths(&tree.search(".env")), [".envrc"]);
    }

    #[test]
    fn folded_case_matches_patterns_without_regard_to_case() {
        let mut tree = Fake::default()
            .repository("")
            .text(".gitignore", "*.LOG\n/Build/\n")
            .text("Src/.gitignore", "/Gen.rs\n")
            .file("Main.log")
            .file("build/main.rs")
            .file("src/gen.rs")
            .file("Src/GEN.RS")
            .file("Src/main.rs");
        assert_eq!(paths(&tree.search_as("", Case::Folded)), ["src/gen.rs", "Src/main.rs"]);
        // Exactly, none of those patterns match.
        assert_eq!(tree.search("").paths.len(), 5);
        // Above the working directory too.
        let mut tree = Fake::default()
            .file("other.rs")
            .file("main.rs")
            .up("Work", Some(EntryKind::Dir))
            .up_text(1, ".ignore", "/WORK/OTHER.rs\n");
        assert_eq!(paths(&tree.search_as("", Case::Folded)), ["main.rs"]);
        assert_eq!(tree.search("").paths.len(), 2);
    }
}
