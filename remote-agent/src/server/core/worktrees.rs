//! Which directories are worktrees of a session's Git repository, for the
//! user's permission rules (OpenSpec change `agents-rules-joined-commands`,
//! design decision 7), and when they are read.
//!
//! A command may go to such a directory without a rule for that, so the list
//! is as much as a rule, and the agent can write most of what it is read from.
//! What holds here whatever Git's files say:
//!
//! - **Both sides name each other.** A worktree counts when the repository
//!   names it and a `.git` *file* in it names the repository back. What is
//!   written in the repository alone, or in the project alone, makes no
//!   directory count that it isn't written in too.
//! - **No link is followed**, in any part of any path. What is read is at the
//!   very names that are compared and given to the rules. With links followed,
//!   a link at `.git/worktrees/x` to another repository's entry would make that
//!   one's worktrees this one's. Git writes paths with no link in them, so
//!   this costs only the sessions that themselves run in a path through one.
//! - **No name of another computer is looked at.** On Windows that alone would
//!   send it the user's credentials. A path starts at a root of this host.
//! - **None is around the repository's main checkout.** `git worktree repair`
//!   writes the other side for an entry that an agent made up, and one such
//!   directory would hold all that is beside the project.
//! - **Doubt is no worktree**, and then a person is asked about the command.
//!
//! [`worktrees`] reads through the [`Disk`] that it is given, and [`Turns`]
//! says which session is read next. A whole pure module (`fcis` R1–R3;
//! `PURE_MODULES`): `worktree_reads.rs` has the files and the threads.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use brindle_remote_protocol::SessionId;
use brindle_transcript::RulesState;

use crate::server::platform::PathStyle;

/// How many directories up from the session's the repository is looked for.
pub const LEVELS: usize = 64;

/// How many of a repository's worktrees are looked at.
pub const WORKTREES: usize = 64;

/// The longest of Git's files that is read, in bytes. Each holds one line.
pub const FILE: usize = 4096;

/// How long one read runs, looked at before each name of a path.
pub const TIME: Duration = Duration::from_millis(250);

/// How many reads run at once, each of another session. One may be held by a
/// disk for good, and then the other goes on.
pub const PLACES: usize = 2;

/// How long a read runs until the log says that it is held.
const HELD: Duration = Duration::from_secs(10);

/// Whether a session with these rules needs its worktrees: without one that
/// allows, no request is decided by them.
pub fn are_needed(rules: Option<&RulesState>) -> bool {
    rules.is_some_and(|rules| rules.allow > 0)
}

/// Whether a read that has run for `time` is held by its disk, and not slow.
pub fn is_held(time: Duration) -> bool {
    time >= HELD
}

/// What is at a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// A regular file with this text.
    Text(String),
    /// A directory, or anything else that isn't a regular file, at these very
    /// names.
    NotAFile,
    /// Nothing.
    Missing,
    /// A link is on the way, or it can't be read, is too long, is no text, or
    /// is another user's.
    Refused,
}

/// The time was up before all was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooSlow;

/// What Git's files are read through.
pub trait Disk {
    fn look(&self, path: &str) -> Result<Look, TooSlow>;
    /// Names in the directory `dir`, at most [`WORKTREES`] of them, and none
    /// when it can't be read. It was looked at right before.
    fn names(&self, dir: &str) -> Result<Vec<String>, TooSlow>;
}

/// A whole path by its names, with no `..` in it.
#[derive(Debug, Clone)]
struct Whole {
    style: PathStyle,
    /// `/`, or `C:\`.
    root: String,
    names: Vec<String>,
}

impl Whole {
    /// `path`, when it starts at a root of this host.
    fn of(path: &str, style: PathStyle) -> Option<Whole> {
        if !style.is_absolute(path) {
            return None;
        }
        let (root, rest) = match style {
            PathStyle::Posix => ("/".to_owned(), path),
            PathStyle::Windows => (format!("{}:\\", path.get(..1)?.to_ascii_uppercase()), path.get(3..)?),
        };
        Whole { style, root, names: Vec::new() }.then(rest)
    }

    /// Where `path`, a line of a file in this directory, leads. Its `..` are
    /// taken off the names before them, which is where the disk goes too, since
    /// none of those may be a link.
    fn to(&self, path: &str) -> Option<Whole> {
        if self.style.is_absolute(path) {
            return Whole::of(path, self.style);
        }
        // `\dir` and `\\host\share`, and nothing at all.
        if path.is_empty() || path.starts_with(|c| self.style.is_sep(c)) { None } else { self.clone().then(path) }
    }

    fn then(mut self, rest: &str) -> Option<Whole> {
        for name in rest.split(|c| self.style.is_sep(c)) {
            match name {
                "" | "." => {}
                ".." => {
                    self.names.pop()?;
                }
                name if self.takes(name) => self.names.push(name.to_owned()),
                _ => return None,
            }
        }
        Some(self)
    }

    /// Whether `name` means itself to the rules and to the system. On Windows
    /// `a:b` is a part of the file `a`, and most programs drop a last dot or
    /// space.
    fn takes(&self, name: &str) -> bool {
        let is_plain = !name.contains(char::is_control);
        match self.style {
            PathStyle::Posix => is_plain,
            PathStyle::Windows => is_plain && !name.contains(':') && !name.ends_with(['.', ' ']),
        }
    }

    fn with(&self, names: &[&str]) -> Whole {
        let mut whole = self.clone();
        whole.names.extend(names.iter().map(|name| (*name).to_owned()));
        whole
    }

    /// What is called `name` right in it, when that is one name.
    fn at(&self, name: &str) -> Option<Whole> {
        let is_one = !name.contains(|c| self.style.is_sep(c)) && !matches!(name, "" | "." | "..") && self.takes(name);
        is_one.then(|| self.with(&[name]))
    }

    /// The directory it is in, and its own name.
    fn split(mut self) -> Option<(Whole, String)> {
        let name = self.names.pop()?;
        Some((self, name))
    }

    /// The directory it is in, when it is called `.git` there.
    fn of_its_git(self) -> Option<Whole> {
        let style = self.style;
        self.split().filter(|(_, name)| is_same(name, ".git", style)).map(|(directory, _)| directory)
    }

    fn is(&self, other: &Whole) -> bool {
        self.names.len() == other.names.len() && self.is_on_the_way_to(other)
    }

    /// Whether `other` is in it, at any depth.
    fn is_above(&self, other: &Whole) -> bool {
        self.names.len() < other.names.len() && self.is_on_the_way_to(other)
    }

    /// Whether the names that both have are the same ones.
    fn is_on_the_way_to(&self, other: &Whole) -> bool {
        self.root == other.root && self.names.iter().zip(&other.names).all(|(a, b)| is_same(a, b, self.style))
    }

    fn text(&self) -> String {
        let sep = self.style.sep().to_string();
        format!("{}{}", self.root, self.names.join(&sep))
    }
}

/// Whether both are one name. On Windows Git may write a letter in the other
/// case than the session's directory has it. Letters past ASCII are compared as
/// written, and a difference there is another name.
fn is_same(a: &str, b: &str, style: PathStyle) -> bool {
    match style {
        PathStyle::Posix => a == b,
        PathStyle::Windows => a.eq_ignore_ascii_case(b),
    }
}

/// The one line of one of Git's files. Git takes line breaks off its end.
fn line(look: Look) -> Option<String> {
    match look {
        Look::Text(text) => Some(text.trim_end_matches(['\n', '\r']).to_owned()),
        Look::NotAFile | Look::Missing | Look::Refused => None,
    }
}

/// Git's files, as they are read.
struct Reader<'a, D> {
    disk: &'a D,
}

impl<D: Disk> Reader<'_, D> {
    fn look(&self, at: &Whole) -> Result<Look, TooSlow> {
        self.disk.look(&at.text())
    }

    /// Where the file `name` in `directory` leads, whose line has `before` in
    /// front of the path.
    fn leads(&self, directory: &Whole, name: &str, before: &str) -> Result<Option<Whole>, TooSlow> {
        let line = line(self.look(&directory.with(&[name]))?);
        Ok(line.and_then(|line| directory.to(line.strip_prefix(before)?)))
    }

    /// Whether `directory` is a repository's, as far as its `HEAD` says. Git
    /// asks for it too, and a directory that is only called `.git` has none.
    fn is_a_repositorys(&self, directory: &Whole) -> Result<bool, TooSlow> {
        let is_id = |line: &str| matches!(line.len(), 40 | 64) && line.bytes().all(|byte| byte.is_ascii_hexdigit());
        let head = line(self.look(&directory.with(&["HEAD"]))?);
        Ok(head.is_some_and(|line| line.starts_with("ref: refs/") || is_id(&line)))
    }

    /// The repository's directory for the worktree `top`, whose `.git` is the
    /// file with the line `line`.
    fn of_a_worktree(&self, top: &Whole, line: &str) -> Result<Option<Whole>, TooSlow> {
        let Some(entry) = line.strip_prefix("gitdir: ").and_then(|path| top.to(path)) else {
            return Ok(None);
        };
        let Some(common) = self.leads(&entry, "commondir", "")? else {
            return Ok(None);
        };
        let Some((_, name)) = entry.clone().split() else {
            return Ok(None);
        };
        if !entry.is(&common.with(&["worktrees", &name])) {
            return Ok(None);
        }
        let back = self.leads(&entry, "gitdir", "")?;
        Ok(back.is_some_and(|back| back.is(&top.with(&[".git"]))).then_some(common))
    }

    /// The repository's directory for a session in `directory`: of the first
    /// `.git` from there upwards, whatever that is.
    fn repository(&self, mut directory: Whole) -> Result<Option<Whole>, TooSlow> {
        for _ in 0..LEVELS {
            let git = directory.with(&[".git"]);
            let found = match self.look(&git)? {
                Look::Missing => match directory.split() {
                    Some((above, _)) => {
                        directory = above;
                        continue;
                    }
                    None => None,
                },
                Look::NotAFile => Some(git),
                Look::Text(text) => match line(Look::Text(text)) {
                    Some(line) => self.of_a_worktree(&directory, &line)?,
                    None => None,
                },
                Look::Refused => None,
            };
            return match found {
                Some(found) if self.is_a_repositorys(&found)? => Ok(Some(found)),
                Some(_) | None => Ok(None),
            };
        }
        Ok(None)
    }

    /// The worktree that `entry` of a repository is for, if that one says so
    /// too.
    fn of_an_entry(&self, entry: &Whole) -> Result<Option<Whole>, TooSlow> {
        let Some(top) = self.leads(entry, "gitdir", "")?.and_then(Whole::of_its_git) else {
            return Ok(None);
        };
        let back = self.leads(&top, ".git", "gitdir: ")?;
        Ok(back.is_some_and(|back| back.is(entry)).then_some(top))
    }
}

/// The worktrees of the repository that the session's directory `cwd` is in,
/// the main checkout among them, as whole paths. None for a directory that is
/// in none, or where anything about it is in doubt.
pub fn worktrees(cwd: &str, style: PathStyle, disk: &impl Disk) -> Result<Vec<String>, TooSlow> {
    let reader = Reader { disk };
    // A `..` in it may stand after a link, and would be taken off for another
    // directory's name.
    let goes_up = cwd.split(|c| style.is_sep(c)).any(|name| name == "..");
    let Some(directory) = Whole::of(cwd, style).filter(|_| !goes_up) else {
        return Ok(Vec::new());
    };
    let Some(repository) = reader.repository(directory)? else {
        return Ok(Vec::new());
    };
    // A bare one has no checkout of its own, and is called otherwise.
    let main = repository.clone().of_its_git();
    let mut found: Vec<String> = main.iter().map(Whole::text).collect();
    let entries = repository.with(&["worktrees"]);
    if reader.look(&entries)? != Look::NotAFile {
        return Ok(found);
    }
    for name in disk.names(&entries.text())?.into_iter().take(WORKTREES) {
        let Some(entry) = entries.at(&name) else { continue };
        // Hardly anybody has one around the main checkout, and a made-up one
        // there would make everything beside the project count. (Around the
        // session's own directory is no such sign: that may be a worktree
        // below another one.)
        let top = reader.of_an_entry(&entry)?.filter(|top| !main.as_ref().is_some_and(|main| top.is_above(main)));
        found.extend(top.as_ref().map(Whole::text));
    }
    Ok(found)
}

/// Which sessions' worktrees are read now and next. A session has one read at
/// a time, and at most one more due, which sees all that happened until it
/// starts.
#[derive(Debug, Default)]
pub struct Turns {
    /// Oldest first, each once, and none that is running.
    waiting: VecDeque<SessionId>,
    running: BTreeMap<SessionId, Next>,
}

/// Whether a session is read again after the read that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    No,
    Due,
}

impl Turns {
    /// Session `id`'s worktrees may be others than they were.
    pub fn ask(&mut self, id: SessionId) {
        match self.running.get_mut(&id) {
            Some(next) => *next = Next::Due,
            None if self.waiting.contains(&id) => {}
            None => self.waiting.push_back(id),
        }
    }

    /// The session to read now, when a place is free. It has the place until
    /// [`Turns::ended`].
    pub fn start(&mut self) -> Option<SessionId> {
        if self.running.len() >= PLACES {
            return None;
        }
        let id = self.waiting.pop_front()?;
        self.running.insert(id, Next::No);
        Some(id)
    }

    /// The read of session `id` is over.
    pub fn ended(&mut self, id: SessionId) {
        match self.running.remove(&id) {
            Some(Next::Due) => self.waiting.push_back(id),
            Some(Next::No) | None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// Files by their paths, each directory above one being there. A name in
    /// `links` is a link to what it names.
    #[derive(Default)]
    struct Tree {
        style: Option<PathStyle>,
        files: BTreeMap<String, String>,
        links: BTreeMap<String, String>,
        refused: Vec<String>,
        looked: RefCell<Vec<String>>,
        steps: Cell<Option<usize>>,
    }

    impl Tree {
        fn new(style: PathStyle, files: &[(&str, &str)]) -> Tree {
            let files = files.iter().map(|(path, text)| ((*path).to_owned(), (*text).to_owned())).collect();
            Tree { style: Some(style), files, ..Tree::default() }
        }

        fn posix(files: &[(&str, &str)]) -> Tree {
            Tree::new(PathStyle::Posix, files)
        }

        fn set(mut self, path: &str, text: &str) -> Tree {
            self.files.insert(path.to_owned(), text.to_owned());
            self
        }

        fn without(mut self, path: &str) -> Tree {
            self.files.retain(|file, _| file != path && !file.starts_with(&format!("{path}/")));
            self
        }

        fn link(mut self, path: &str, to: &str) -> Tree {
            self.links.insert(path.to_owned(), to.to_owned());
            self
        }

        fn style(&self) -> PathStyle {
            self.style.unwrap_or(PathStyle::Posix)
        }

        fn key(&self, path: &str) -> String {
            match self.style() {
                PathStyle::Posix => path.to_owned(),
                PathStyle::Windows => path.to_ascii_lowercase().replace('\\', "/"),
            }
        }

        fn is_under(&self, path: &str, above: &str) -> bool {
            self.key(path).strip_prefix(&self.key(above)).is_some_and(|rest| rest.starts_with('/'))
        }

        fn step(&self) -> Result<(), TooSlow> {
            match self.steps.get() {
                Some(0) => Err(TooSlow),
                left => {
                    self.steps.set(left.map(|left| left - 1));
                    Ok(())
                }
            }
        }

        fn read(&self, cwd: &str) -> Vec<String> {
            worktrees(cwd, self.style(), self).expect("in time")
        }
    }

    impl Disk for Tree {
        fn look(&self, path: &str) -> Result<Look, TooSlow> {
            self.step()?;
            self.looked.borrow_mut().push(path.to_owned());
            assert!(self.style().is_absolute(path) && !path.contains(".."), "{path}");
            let is = |other: &String| self.key(other) == self.key(path);
            if self.links.keys().any(|link| is(link) || self.is_under(path, link)) || self.refused.iter().any(is) {
                return Ok(Look::Refused);
            }
            if let Some((_, text)) = self.files.iter().find(|(file, _)| is(file)) {
                return Ok(Look::Text(text.clone()));
            }
            Ok(if self.files.keys().any(|file| self.is_under(file, path)) { Look::NotAFile } else { Look::Missing })
        }

        fn names(&self, dir: &str) -> Result<Vec<String>, TooSlow> {
            self.step()?;
            let mut names: Vec<String> = Vec::new();
            for path in self.files.keys().chain(self.links.keys()).filter(|path| self.is_under(path, dir)) {
                let name = path[dir.len() + 1..].split(['/', '\\']).next().unwrap_or_default().to_owned();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            Ok(names)
        }
    }

    const HEAD: &str = "ref: refs/heads/main\n";

    /// A repository in `/w` with the worktree `/v/fix`.
    fn repository() -> Tree {
        Tree::posix(&[
            ("/w/.git/HEAD", HEAD),
            ("/w/src/main.rs", ""),
            ("/w/.git/worktrees/fix/HEAD", HEAD),
            ("/w/.git/worktrees/fix/commondir", "../..\n"),
            ("/w/.git/worktrees/fix/gitdir", "/v/fix/.git\n"),
            ("/v/fix/.git", "gitdir: /w/.git/worktrees/fix\n"),
            ("/v/fix/src/main.rs", ""),
        ])
    }

    /// Another repository, which the agent can't write: `/r`, with the worktree
    /// `/o/wt`.
    fn with_another(tree: Tree) -> Tree {
        tree.set("/r/.git/HEAD", HEAD)
            .set("/r/.git/worktrees/wt/HEAD", HEAD)
            .set("/r/.git/worktrees/wt/commondir", "../..\n")
            .set("/r/.git/worktrees/wt/gitdir", "/o/wt/.git\n")
            .set("/o/wt/.git", "gitdir: /r/.git/worktrees/wt\n")
            .set("/home/u/notes.txt", "")
    }

    #[test]
    fn a_checkout_and_its_worktrees_count_from_each_of_them() {
        let tree = repository();
        for cwd in ["/w", "/w/", "/w/src", "/w/src/not/there", "/w//./src", "/v/fix", "/v/fix/src"] {
            assert_eq!(tree.read(cwd), ["/w", "/v/fix"], "{cwd}");
        }
        for cwd in ["/", "/v", "/home/u", "w", "", "/w/../v/fix", "/v/fix/.."] {
            assert_eq!(tree.read(cwd), [""; 0], "{cwd}");
        }
    }

    /// What `git worktree repair` writes for an entry that an agent made up
    /// looks like a real worktree. One around the repository would make all
    /// that is beside it count.
    #[test]
    fn a_worktree_above_the_main_checkout_does_not_count() {
        let linked = |tree: Tree, top: &str| {
            let entry = "/home/u/src/w/.git/worktrees/x";
            tree.set("/home/u/src/w/.git/HEAD", HEAD)
                .set(&format!("{entry}/commondir"), "../..\n")
                .set(&format!("{entry}/gitdir"), &format!("{top}/.git\n"))
                .set(&format!("{top}/.git"), &format!("gitdir: {entry}\n"))
        };
        let of = |top: &str| linked(Tree::posix(&[]), top).read("/home/u/src/w");
        for above in ["/home/u/src", "/home/u", "/home"] {
            assert_eq!(of(above), ["/home/u/src/w"], "{above}");
        }
        for elsewhere in ["/home/u/src/fix", "/home/u/src/w/.claude/worktrees/a", "/home/u/src/w2", "/v"] {
            assert_eq!(of(elsewhere), ["/home/u/src/w", elsewhere]);
        }
        // Above the session's directory, and not above the main checkout.
        let nested = repository()
            .set("/w/.git/worktrees/b/commondir", "../..\n")
            .set("/w/.git/worktrees/b/gitdir", "/v/fix/.claude/worktrees/b/.git\n")
            .set("/v/fix/.claude/worktrees/b/.git", "gitdir: /w/.git/worktrees/b\n");
        assert_eq!(nested.read("/v/fix/.claude/worktrees/b"), ["/w", "/v/fix/.claude/worktrees/b", "/v/fix"]);
        // A bare repository has no main checkout.
        let bare = Tree::posix(&[
            ("/b/r.git/HEAD", HEAD),
            ("/b/r.git/worktrees/one/commondir", "../..\n"),
            ("/b/r.git/worktrees/one/gitdir", "/b/.git\n"),
            ("/b/.git", "gitdir: /b/r.git/worktrees/one\n"),
        ]);
        assert_eq!(bare.read("/b"), ["/b"]);
        let on_windows = on_windows().set(r"C:\.git", "gitdir: C:/w/.git/worktrees/x\n").set(r"C:\w\.git\worktrees\x\gitdir", "c:/.git\n");
        assert_eq!(on_windows.read(r"C:\W"), [r"C:\W", r"D:\v\Fix"]);
    }

    #[test]
    fn worktrees_written_by_relative_paths_count() {
        let tree = repository()
            .set("/w/.git/worktrees/fix/gitdir", "../../../../v/fix/.git\n")
            .set("/v/fix/.git", "gitdir: ../../w/.git/worktrees/fix\n");
        for cwd in ["/w", "/v/fix/src"] {
            assert_eq!(tree.read(cwd), ["/w", "/v/fix"], "{cwd}");
        }
        // Further up than there is.
        let tree = tree.set("/w/.git/worktrees/fix/gitdir", "../../../../../v/fix/.git\n");
        assert_eq!(tree.read("/w"), ["/w"]);
    }

    #[test]
    fn a_bare_repository_has_no_checkout_of_its_own() {
        let tree = Tree::posix(&[
            ("/b/r.git/HEAD", HEAD),
            ("/b/r.git/worktrees/one/commondir", "../..\n"),
            ("/b/r.git/worktrees/one/gitdir", "/v/one/.git\n"),
            ("/v/one/.git", "gitdir: /b/r.git/worktrees/one\n"),
        ]);
        assert_eq!(tree.read("/v/one"), ["/v/one"]);
        assert_eq!(tree.read("/b"), [""; 0]);
    }

    /// Neither's `.git` file names an entry of a repository's `worktrees`, so
    /// only the session's own directory is left.
    #[test]
    fn a_submodule_and_a_git_directory_elsewhere_have_none() {
        let tree = repository()
            .set("/w/.git/modules/sub/HEAD", HEAD)
            .set("/w/sub/.git", "gitdir: ../.git/modules/sub\n")
            .set("/g/HEAD", HEAD)
            .set("/s/.git", "gitdir: /g\n");
        for cwd in ["/w/sub", "/s"] {
            assert_eq!(tree.read(cwd), [""; 0], "{cwd}");
        }
    }

    #[test]
    fn a_worktree_that_is_gone_or_was_moved_does_not_count() {
        assert_eq!(repository().without("/v/fix").read("/w"), ["/w"]);
        let moved = repository().without("/v/fix").set("/v/new/.git", "gitdir: /w/.git/worktrees/fix\n");
        assert_eq!(moved.read("/w"), ["/w"]);
        assert_eq!(moved.read("/v/new"), [""; 0], "its repository names another place");
    }

    /// What an agent can write is in `/w`. Nothing of it makes a directory
    /// outside count.
    #[test]
    fn nothing_written_in_the_project_makes_another_directory_count() {
        let entry = |tree: Tree, gitdir: &str| {
            tree.set("/w/.git/worktrees/x/HEAD", HEAD).set("/w/.git/worktrees/x/commondir", "../..\n").set("/w/.git/worktrees/x/gitdir", gitdir)
        };
        let base = || with_another(repository());
        // An entry for a directory that has no `.git`, for another repository's
        // worktree and its checkout, and for what isn't a `.git` at all.
        for gitdir in [
            "/home/u/.git\n", "/o/wt/.git\n", "/r/.git\n", "/home/u/notes.txt\n", "/home/u\n", "/\n", "/.git\n", "\n", "", "/o/wt/.git\n/v/fix/.git\n",
            "/v/fix/../../o/wt/.git\n", "/v/fix/.git\n/home/u/.git\n", "~/.git\n", "../../../../o/wt/.git\n",
        ] {
            assert_eq!(entry(base(), gitdir).read("/w"), ["/w", "/v/fix"], "{gitdir:?}");
        }
        // The project's own `.git` made a file, for an entry that it made up
        // and for one of another repository.
        let as_file = |line: &str| base().without("/w/.git").set("/w/.git", line);
        assert_eq!(as_file("gitdir: /r/.git/worktrees/wt\n").read("/w"), [""; 0]);
        assert_eq!(as_file("gitdir: /r/.git\n").read("/w"), [""; 0]);
        for commondir in ["/r/.git\n", "../../r/.git\n", "/r/.git/worktrees/..\n"] {
            let made_up = as_file("gitdir: /w/g/worktrees/wt\n").set("/w/g/worktrees/wt/gitdir", "/w/.git\n");
            assert_eq!(made_up.set("/w/g/worktrees/wt/commondir", commondir).read("/w"), [""; 0], "{commondir:?}");
        }
        // A whole repository made up in the project counts for the project, and
        // for nothing outside.
        let made_up = as_file("gitdir: /w/g/worktrees/a\n")
            .set("/w/g/HEAD", HEAD)
            .set("/w/g/worktrees/a/gitdir", "/w/.git\n")
            .set("/w/g/worktrees/a/commondir", "../..\n")
            .set("/w/g/worktrees/b/gitdir", "/o/wt/.git\n")
            .set("/w/g/worktrees/c/gitdir", "/home/u/.git\n");
        assert_eq!(made_up.read("/w"), ["/w"]);
    }

    /// A link in the project leads anywhere. The first of these would make
    /// another repository's worktrees count if links were followed: each side
    /// names the other then.
    #[test]
    fn no_link_is_followed() {
        let base = || with_another(repository());
        for (at, to) in [("/w/.git/worktrees/x", "/r/.git/worktrees/wt"), ("/w/.git/worktrees/x/gitdir", "/r/.git/worktrees/wt/gitdir")] {
            assert_eq!(base().link(at, to).read("/w"), ["/w", "/v/fix"], "{at}");
        }
        assert_eq!(base().link("/w/.git/worktrees", "/r/.git/worktrees").read("/w"), ["/w"]);
        for (at, to) in [("/w/.git", "/r/.git"), ("/w/.git/HEAD", "/r/.git/HEAD")] {
            assert_eq!(base().link(at, to).read("/w"), [""; 0], "{at}");
        }
        // The session's directory itself, which the agent may have made a link.
        let tree = base().link("/w/sub", "/r");
        assert_eq!(tree.read("/w/sub"), [""; 0]);
        assert_eq!(tree.read("/w/sub/deep"), [""; 0]);
        assert!(tree.looked.borrow().iter().all(|path| path.starts_with("/w/sub")), "{:?}", tree.looked.borrow());
        // A `..` after one is taken off the names, so what is named is what
        // would count, and it has no `.git` file.
        let tree = base().link("/w/l", "/w/a/b").set("/w/a/home/u/.git", "gitdir: /w/.git/worktrees/x\n");
        assert_eq!(tree.set("/w/.git/worktrees/x/gitdir", "/w/l/../../home/u/.git\n").read("/w"), ["/w", "/v/fix"]);
    }

    /// Git's own test for a directory called `.git`, as far as it is cheap. A
    /// rule that allows `mkdir` makes no directory a checkout.
    #[test]
    fn a_directory_called_git_is_no_repository_by_its_name() {
        for (head, expected) in [
            (HEAD, vec!["/home/u"]),
            ("ref: refs/heads/.invalid\n", vec!["/home/u"]),
            ("da31ed5dda31ed5dda31ed5dda31ed5dda31ed5d\n", vec!["/home/u"]),
            ("", vec![]),
            ("ref: ", vec![]),
            ("da31ed5d\n", vec![]),
        ] {
            assert_eq!(Tree::posix(&[("/home/u/.git/HEAD", head)]).read("/home/u/a"), expected, "{head:?}");
        }
        assert_eq!(Tree::posix(&[("/home/u/.git/a", "")]).read("/home/u/a"), [""; 0]);
        // The first `.git` is the one, also when it is no good.
        let tree = repository().set("/w/src/.git/a", "");
        assert_eq!(tree.read("/w/src"), [""; 0]);
        let tree = repository().set("/w/src/.git", "gitdir: /nowhere\n");
        assert_eq!(tree.read("/w/src"), [""; 0]);
        let mut tree = repository();
        tree.refused.push("/w/src/.git".into());
        assert_eq!(tree.read("/w/src"), [""; 0]);
    }

    #[test]
    fn a_line_that_is_not_as_git_writes_it_names_nothing() {
        for line in [
            "gitdir:/w/.git/worktrees/fix", "/w/.git/worktrees/fix", "GITDIR: /w/.git/worktrees/fix", "gitdir: /w/.git/worktrees/fix\nx", "gitdir: ",
            "gitdir: /w/.git/worktrees/fix/a", "gitdir: /w/.git/worktrees", "gitdir: /w/.git\t/worktrees/fix",
        ] {
            let tree = repository().set("/v/fix/.git", line);
            assert_eq!(tree.read("/w"), ["/w"], "{line:?}");
            assert_eq!(tree.read("/v/fix"), [""; 0], "{line:?}");
        }
        // As Git reads one: a Windows editor's line break is taken off too.
        let tree = repository().set("/v/fix/.git", "gitdir: /w/.git/worktrees/fix/\r\n");
        assert_eq!(tree.read("/v/fix"), ["/w", "/v/fix"]);
    }

    fn on_windows() -> Tree {
        Tree::new(
            PathStyle::Windows,
            &[
                (r"C:\w\.git\HEAD", HEAD),
                (r"C:\w\.git\worktrees\fix\commondir", "../..\n"),
                (r"C:\w\.git\worktrees\fix\gitdir", "D:/v/Fix/.git\n"),
                (r"D:\v\Fix\.git", "gitdir: C:/w/.git/worktrees/fix\n"),
            ],
        )
    }

    #[test]
    fn windows_paths_are_compared_without_their_case_and_named_with_a_backslash() {
        for cwd in [r"C:\w", "c:/W/src", r"D:\v\Fix", "d:/v/fix/src"] {
            let found = on_windows().read(cwd);
            assert!(found.iter().zip([r"C:\w", r"D:\v\Fix"]).all(|(a, b)| a.eq_ignore_ascii_case(b)) && found.len() == 2, "{cwd}: {found:?}");
        }
    }

    /// Of these, looking at the first three alone would do harm: the system
    /// signs in to the other computer.
    #[test]
    fn a_path_that_leaves_this_computer_or_is_odd_is_never_looked_at() {
        for to in [
            "//host/share/.git", r"\\host\share\.git", r"\\?\UNC\host\share\.git", r"\\?\C:\v\.git", r"\\.\pipe\a\.git", r"\v\.git", "/v/.git", "C:v/.git", "D:",
            "D:/v/a:b/.git", "D:/v/a./.git", "D:/v/a /.git", "/mnt/d/v/Fix/.git", "/d/v/Fix/.git",
        ] {
            let tree = on_windows().set(r"C:\w\.git\worktrees\x\gitdir", to);
            assert_eq!(tree.read(r"C:\w"), [r"C:\w", r"D:\v\Fix"], "{to}");
            let outside = |path: &String| !path.starts_with(r"C:\w\") && !path.starts_with(r"D:\v\Fix\");
            assert!(!tree.looked.borrow().iter().any(outside), "{to}: {:?}", tree.looked.borrow());
            // The same for the project's own file, and for a repository's.
            for file in [r"C:\n\.git", r"C:\w\.git\worktrees\y\commondir"] {
                let tree = Tree::new(PathStyle::Windows, &[(file, &format!("gitdir: {to}"))]);
                assert_eq!(tree.read(r"C:\n"), [""; 0], "{to}");
                assert!(tree.looked.borrow().iter().all(|path| path.starts_with(r"C:\")), "{to}: {:?}", tree.looked.borrow());
            }
        }
    }

    #[test]
    fn every_bound_ends_a_read() {
        // Levels: the session's own directory is the first of them.
        let deep = |names: usize| format!("/w{}", "/d".repeat(names));
        assert_eq!(repository().read(&deep(LEVELS - 1)).len(), 2);
        assert_eq!(repository().read(&deep(LEVELS)), [""; 0]);
        // Worktrees.
        let mut tree = repository().without("/w/.git/worktrees").without("/v");
        for at in 0..WORKTREES + 10 {
            let (entry, top) = (format!("/w/.git/worktrees/n{at}"), format!("/v/n{at}"));
            tree = tree.set(&format!("{entry}/gitdir"), &format!("{top}/.git\n")).set(&format!("{top}/.git"), &format!("gitdir: {entry}\n"));
        }
        assert_eq!(tree.read("/w").len(), WORKTREES + 1);
        // The time, wherever it ends.
        let tree = repository();
        tree.steps.set(Some(100));
        tree.read("/v/fix/src");
        let taken = 100 - tree.steps.get().expect("counted");
        for steps in 0..taken {
            tree.steps.set(Some(steps));
            assert_eq!(worktrees("/v/fix/src", PathStyle::Posix, &tree), Err(TooSlow), "{steps} of {taken}");
        }
    }

    /// A name of an entry that leads out of `worktrees`, which no disk gives.
    #[test]
    fn an_entrys_name_is_one_name() {
        struct Odd(Tree);
        impl Disk for Odd {
            fn look(&self, path: &str) -> Result<Look, TooSlow> {
                self.0.look(path)
            }
            fn names(&self, _: &str) -> Result<Vec<String>, TooSlow> {
                Ok(["..", ".", "", "../../../r/.git/worktrees/wt", "/r/.git/worktrees/wt", "fix/a", "fix"].map(str::to_owned).to_vec())
            }
        }
        let found = worktrees("/w", PathStyle::Posix, &Odd(with_another(repository())));
        assert_eq!(found, Ok(vec!["/w".to_owned(), "/v/fix".to_owned()]));
    }

    #[test]
    fn only_a_rule_that_allows_needs_the_worktrees() {
        let state = |allow, paused| RulesState { allow, ask: 1, deny: 1, paused, broken: Vec::new() };
        assert!(!are_needed(None) && !are_needed(Some(&state(0, false))));
        // A pause may end before the next read would.
        assert!(are_needed(Some(&state(1, false))) && are_needed(Some(&state(1, true))));
        assert!(!is_held(TIME * 2) && is_held(HELD));
    }

    #[test]
    fn a_session_has_one_read_and_at_most_one_due() {
        let mut turns = Turns::default();
        assert_eq!(turns.start(), None);
        for id in [1, 1, 2, 3, 1] {
            turns.ask(id);
        }
        assert_eq!([turns.start(), turns.start(), turns.start()], [Some(1), Some(2), None]);
        // Asked again while it runs, more than once: one more, after those that
        // waited before it.
        turns.ask(1);
        turns.ask(1);
        turns.ended(1);
        assert_eq!([turns.start(), turns.start()], [Some(3), None]);
        turns.ended(3);
        assert_eq!([turns.start(), turns.start()], [Some(1), None]);
        turns.ended(1);
        // 2 is held for good: the others go on, and it isn't read twice.
        turns.ask(2);
        turns.ask(4);
        assert_eq!([turns.start(), turns.start()], [Some(4), None]);
        turns.ended(4);
        assert_eq!(turns.start(), None);
        turns.ended(2);
        assert_eq!(turns.start(), Some(2));
        // One that isn't running.
        turns.ended(9);
        assert_eq!(turns.start(), None);
    }
}
