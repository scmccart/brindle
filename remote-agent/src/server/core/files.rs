//! A file search's decisions (OpenSpec change `agents-file-mentions`,
//! design decisions 1 to 5): what a query is, which entries are listed and
//! which directories descended, how a path ranks, and where the walk stops.
//!
//! Pure (`fcis R1`–`R3`): [`search`] walks through the directory reader and
//! the clock probe it is given. The core's worker thread (`finder.rs`)
//! passes `server/platform/`'s `files::read_dir` on the session's working
//! directory and a deadline; the tests pass a tree in memory.
//!
//! The walk is breadth first, by depth then name, so the shallow files are
//! seen first when a bound stops it. It descends only through the names a
//! directory listed, never through a link ([`EntryKind`]), so it never
//! leaves the directory it starts in; the query is only matched against
//! what it found, never opened.

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

pub use brindle_remote_protocol::client::{MAX_FIND_QUERY, MAX_FOUND, MAX_FOUND_PATH};

pub use crate::server::platform::{DirEntry, EntryKind};

/// How many directory levels below the working directory are read.
pub const SEARCH_DEPTH: usize = 16;
/// How many directory entries one search reads at most.
pub const SEARCH_ENTRIES: usize = 50_000;
/// How long one search walks at most.
pub const SEARCH_TIME: Duration = Duration::from_millis(250);
/// How many searches may run at once in a core.
pub const MAX_SEARCHES: usize = 4;
/// Directories never descended, whatever the query: version-control
/// internals and build outputs.
pub const SKIPPED: [&str; 7] = [
    ".git",
    ".hg",
    ".svn",
    ".jj",
    "node_modules",
    "target",
    "__pycache__",
];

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
                format!(
                    "a file search takes a query of at most {MAX_FIND_QUERY} bytes, not {bytes}"
                )
            }
        }
    }
}

impl Query {
    pub fn parse(raw: &str) -> Result<Self, QueryRefusal> {
        if raw.len() > MAX_FIND_QUERY {
            return Err(QueryRefusal::TooLong { bytes: raw.len() });
        }
        let text: String = raw
            .chars()
            .filter(|c| !c.is_control())
            .map(|c| if c == '\\' { '/' } else { c })
            .collect();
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
        q.chars()
            .filter(|c| !c.is_whitespace())
            .all(|wanted| chars.any(|c| c == wanted))
            .then_some(2)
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

/// The files under the directory `read("")` lists that match `query`,
/// walking breadth first through `read(path)` for each directory below it
/// (`path` relative, `/` between names), and stopping when `out_of_time`
/// says so, after [`SEARCH_ENTRIES`] entries or below [`SEARCH_DEPTH`]
/// levels (the outcome is then `partial`). Hidden entries are left out
/// unless the query starts with `.`, the [`SKIPPED`] directories are never
/// descended, a directory that can't be read is passed over, and a path
/// longer than [`MAX_FOUND_PATH`] is left out. `Err` when the starting
/// directory can't be read.
pub fn search(
    query: &Query,
    mut read: impl FnMut(&str) -> io::Result<Vec<DirEntry>>,
    mut out_of_time: impl FnMut() -> bool,
) -> io::Result<Outcome> {
    let mut queue: VecDeque<(String, usize)> = VecDeque::from([(String::new(), 0)]);
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut seen = 0usize;
    let mut partial = false;
    'walk: while let Some((dir, depth)) = queue.pop_front() {
        if out_of_time() {
            partial = true;
            break;
        }
        let mut entries = match read(&dir) {
            Ok(entries) => entries,
            Err(error) if dir.is_empty() => return Err(error),
            Err(_) => continue,
        };
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        for entry in entries {
            seen += 1;
            if seen > SEARCH_ENTRIES {
                partial = true;
                break 'walk;
            }
            if !plain(&entry.name) || (entry.hidden && !query.hidden()) {
                continue;
            }
            let path = if dir.is_empty() {
                entry.name.clone()
            } else {
                format!("{dir}/{}", entry.name)
            };
            if path.len() > MAX_FOUND_PATH {
                continue;
            }
            match entry.kind {
                EntryKind::Dir if SKIPPED.contains(&entry.name.as_str()) => {}
                EntryKind::Dir if depth < SEARCH_DEPTH => queue.push_back((path, depth + 1)),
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

    use super::*;

    /// A tree in memory: each directory's relative path and its entries.
    #[derive(Default)]
    struct Tree(BTreeMap<String, Vec<DirEntry>>);

    impl Tree {
        /// Adds `path` (`/` between names) as a file, with its directories.
        fn file(mut self, path: &str) -> Self {
            self.add(path, EntryKind::File);
            self
        }

        fn with(mut self, path: &str, kind: EntryKind) -> Self {
            self.add(path, kind);
            self
        }

        fn add(&mut self, path: &str, kind: EntryKind) {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
            if !dir.is_empty() && !self.0.contains_key(dir) {
                self.add(dir, EntryKind::Dir);
            }
            self.0.entry(dir.to_string()).or_default().push(DirEntry {
                name: name.into(),
                kind,
                hidden: name.starts_with('.'),
            });
            if kind == EntryKind::Dir {
                self.0.entry(path.to_string()).or_default();
            }
        }

        fn search(&self, query: &str) -> Outcome {
            let query = Query::parse(query).unwrap();
            search(&query, |dir| self.read(dir), || false).unwrap()
        }

        fn read(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
            self.0
                .get(dir)
                .cloned()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
    }

    fn paths(outcome: &Outcome) -> Vec<&str> {
        outcome.paths.iter().map(String::as_str).collect()
    }

    #[test]
    fn matches_rank_by_name_then_path_then_in_order_and_shorter_first() {
        let tree = Tree::default()
            .file("src/main.rs")
            .file("docs/domain.md")
            .file("a/b/main.rs")
            .file("main.rs")
            .file("my/archive/notes.txt")
            .file("README.md");
        let found = tree.search("main");
        // Names first (equal lengths by path), then a path holding it, then
        // one holding m…a…i…n in order.
        assert_eq!(
            paths(&found),
            [
                "main.rs",
                "a/b/main.rs",
                "src/main.rs",
                "docs/domain.md",
                "my/archive/notes.txt"
            ]
        );
        assert!(!found.partial);
        assert_eq!(
            paths(&tree.search("mnr")),
            ["main.rs", "a/b/main.rs", "src/main.rs"]
        );
        // A path's start ranks as a name's does, and `\` is `/`.
        assert_eq!(paths(&tree.search("src\\ma")), ["src/main.rs"]);
        assert_eq!(
            paths(&tree.search("MAIN.RS"))[0],
            "main.rs",
            "case is ignored"
        );
        assert!(tree.search("zzz").paths.is_empty());
    }

    #[test]
    fn an_empty_query_lists_every_file_the_shortest_first() {
        let tree = Tree::default()
            .file("src/lib.rs")
            .file("Cargo.toml")
            .file("a.rs");
        assert_eq!(
            paths(&tree.search("")),
            ["a.rs", "Cargo.toml", "src/lib.rs"]
        );
    }

    #[test]
    fn hidden_entries_show_only_for_a_query_that_starts_with_a_dot() {
        let tree = Tree::default()
            .file(".env/main.txt")
            .file("src/main.rs")
            .file(".mainrc");
        assert_eq!(paths(&tree.search("main")), ["src/main.rs"]);
        assert_eq!(paths(&tree.search(".env")), [".env/main.txt"]);
        assert_eq!(paths(&tree.search(".main")), [".mainrc", ".env/main.txt"]);
    }

    #[test]
    fn version_control_and_build_directories_are_never_descended() {
        let mut tree = Tree::default().file("src/main.rs");
        for dir in SKIPPED {
            tree = tree.file(&format!("{dir}/main.rs"));
        }
        assert_eq!(paths(&tree.search("main")), ["src/main.rs"]);
        assert_eq!(
            paths(&tree.search(".git")),
            Vec::<&str>::new(),
            "not even when asked for"
        );
    }

    #[test]
    fn links_to_files_are_listed_and_nothing_else_but_files_is() {
        let tree = Tree::default()
            .file("src/main.rs")
            .with("main-link.rs", EntryKind::File)
            .with("outside", EntryKind::Other)
            .with("src/maindir", EntryKind::Dir);
        assert_eq!(paths(&tree.search("main")), ["src/main.rs", "main-link.rs"]);
    }

    #[test]
    fn names_that_cant_be_sent_are_skipped() {
        let tree = Tree::default()
            .file("ok.rs")
            .file("bad\u{7}.rs")
            .file("a\\b.rs");
        assert_eq!(paths(&tree.search(".rs")), ["ok.rs"]);
    }

    #[test]
    fn a_query_past_its_bound_is_refused_and_control_characters_are_dropped() {
        let long = "a".repeat(MAX_FIND_QUERY + 1);
        assert_eq!(
            Query::parse(&long),
            Err(QueryRefusal::TooLong {
                bytes: MAX_FIND_QUERY + 1
            })
        );
        assert_eq!(
            QueryRefusal::TooLong { bytes: 300 }.text(),
            "a file search takes a query of at most 256 bytes, not 300"
        );
        assert!(Query::parse(&"a".repeat(MAX_FIND_QUERY)).is_ok());
        assert_eq!(Query::parse("ma\u{1b}in").unwrap().text(), "main");
    }

    #[test]
    fn at_most_the_best_fifty_are_kept() {
        let mut tree = Tree::default();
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
        let deep = (0..=SEARCH_DEPTH)
            .map(|n| format!("d{n}"))
            .collect::<Vec<_>>()
            .join("/");
        let tree = Tree::default()
            .file(&format!("{deep}/main.rs"))
            .file("main.rs");
        let found = tree.search("main");
        assert_eq!(paths(&found), ["main.rs"]);
        assert!(found.partial);
        // One level less is read.
        let shallower = (0..SEARCH_DEPTH)
            .map(|n| format!("d{n}"))
            .collect::<Vec<_>>()
            .join("/");
        let tree = Tree::default().file(&format!("{shallower}/main.rs"));
        let found = tree.search("main");
        assert_eq!(found.paths.len(), 1);
        assert!(!found.partial);
    }

    #[test]
    fn the_entry_bound_stops_the_walk_and_says_so() {
        let mut tree = Tree::default();
        tree.0.insert(
            String::new(),
            (0..SEARCH_ENTRIES + 10)
                .map(|n| DirEntry {
                    name: format!("f{n:06}"),
                    kind: EntryKind::File,
                    hidden: false,
                })
                .collect(),
        );
        let found = tree.search("f0000");
        assert!(found.partial);
        assert_eq!(found.paths.len(), MAX_FOUND);
        // The last ten were never read.
        assert!(
            found.paths.iter().all(|path| path.as_str() < "f050000"),
            "{:?}",
            found.paths
        );
    }

    #[test]
    fn the_time_bound_stops_the_walk_breadth_first_and_says_so() {
        let tree = Tree::default()
            .file("main.rs")
            .file("a/main.rs")
            .file("a/b/main.rs");
        let query = Query::parse("main").unwrap();
        let mut reads = 0;
        // Out of time after the first two directories.
        let found = search(
            &query,
            |dir| tree.read(dir),
            || {
                reads += 1;
                reads > 2
            },
        )
        .unwrap();
        assert_eq!(paths(&found), ["main.rs", "a/main.rs"]);
        assert!(found.partial);
    }

    #[test]
    fn an_unreadable_start_fails_and_an_unreadable_directory_below_is_passed_over() {
        let query = Query::parse("main").unwrap();
        let failed = search(
            &query,
            |_| Err(io::Error::from(io::ErrorKind::PermissionDenied)),
            || false,
        );
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        let tree = Tree::default().file("main.rs").file("locked/main.rs");
        let found = search(
            &query,
            |dir| {
                if dir == "locked" {
                    Err(io::ErrorKind::PermissionDenied.into())
                } else {
                    tree.read(dir)
                }
            },
            || false,
        )
        .unwrap();
        assert_eq!(paths(&found), ["main.rs"]);
        assert!(!found.partial);
    }

    #[test]
    fn a_path_past_its_bound_is_left_out() {
        let long = "x".repeat(MAX_FOUND_PATH);
        let tree = Tree::default().file(&format!("d/{long}")).file("x.rs");
        assert_eq!(paths(&tree.search("x")), ["x.rs"]);
    }
}
