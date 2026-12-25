//! The core's shell for file searches (OpenSpec change
//! `agents-file-mentions`, design decisions 2 and 5): `AGENT_FIND_FILES`
//! from the client that has an agent session attached starts a worker
//! thread that walks the session's working directory with
//! [`files::search`] and `server/platform/`'s directory reads, within
//! [`files::SEARCH_TIME`]; its outcome comes back on a channel, with the
//! loop's [`Waker`] woken, and each turn sends what finished to the client
//! that asked, if it is still connected. The walk's reader ([`Disk`], a
//! [`files::Tree`]) also reads the ignore files the search asks for and
//! looks at the directories above the working directory (OpenSpec change
//! `agents-file-mentions-ignore-files`, design decision 5), through
//! `std::fs`: a regular file only, never through a link, at most its bound
//! and one byte more. It decides nothing.
//!
//! `FIND_DIRS` (OpenSpec change `agents-directory-picker`, design decision
//! 4) takes the same road: a worker runs [`dirs::answer`] over the platform's
//! folder reader, within [`dirs::LOOKUP_TIME`], sharing the search workers'
//! places, so a typing storm of lookups can't outnumber them.
//!
//! The workers are `process R8`'s stated exception: at most
//! [`files::MAX_SEARCHES`] at once, searches and lookups together, each bounded in time and work, touching
//! no source, taking values in and sending one value back. A worker runs
//! the search under `catch_unwind`, so a panic answers `ERROR` and frees
//! its place (`process R3`). Nothing of a search is kept: a core restart
//! or an upgrade loses those in flight with their connections.
//!
//! The reads of an agent's own files (OpenSpec change `agents-usage-codex`,
//! `agent_files.rs`: Codex's rollout, found within `dirs::DIR_ENTRIES`
//! names and read at most 1 MiB from its end; and Copilot's event log,
//! `agents-usage-copilot`, read forward from where the last read stopped,
//! at most 64 MiB a read; and Claude's transcript, `agents-usage-ledger`)
//! take the same places ([`Finder::take_place`]), and wait for one when
//! all are taken; so do the usage ledger's saves (`usage.rs`).

use std::fs;
use std::io::{self, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use brindle_remote_protocol::client::{self, AgentFiles, Dirs, ToClient};
use brindle_remote_protocol::{RequestId, SessionId};

use super::clients::error;
use super::dirs;
use super::files::{self, Query};
use super::policy::SessionKind;
use super::{Core, log};
use crate::server::event_loop::{EventLoop, Token};
use crate::server::{fault, platform};

/// A search or lookup that ended: who asked, and what it found or why it
/// failed.
struct Done {
    client: Token,
    req: RequestId,
    result: Ended,
}

enum Ended {
    Search {
        session: SessionId,
        query: String,
        outcome: Result<files::Outcome, String>,
    },
    Lookup(Result<dirs::Found, String>),
}

/// The searches in flight and the channel their outcomes come back on.
pub(super) struct Finder {
    running: usize,
    sender: Sender<Done>,
    done: Receiver<Done>,
}

impl Default for Finder {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        Self {
            running: 0,
            sender,
            done,
        }
    }
}

impl Finder {
    /// Takes a place for a read of an agent's own files
    /// (`agents-usage-codex`, `core/agent_files.rs`), which shares the
    /// searches' places; `false` when all are taken.
    pub(super) fn take_place(&mut self) -> bool {
        let free = self.running < files::MAX_SEARCHES;
        if free {
            self.running += 1;
        }
        free
    }

    /// Frees a place [`Finder::take_place`] took.
    pub(super) fn free_place(&mut self) {
        self.running = self.running.saturating_sub(1);
    }

    /// As if a lookup ended, for a test: its answer goes to no client.
    #[cfg(test)]
    pub(super) fn end_one_for_test(&self) {
        let done = Done {
            client: Token::MAX,
            req: 0,
            result: Ended::Lookup(Err("a test's lookup".into())),
        };
        let _ = self.sender.send(done);
    }
}

/// The most workers that start a program run at once (OpenSpec change
/// `agents-git-status`, decision 2, which `agents-usage-antigravity`
/// shares): two places apart from [`files::MAX_SEARCHES`], so a slow
/// program never holds a file search, a lookup, an agent file read or a
/// ledger save.
pub(super) const MAX_CHILD_READS: usize = 2;

/// What a worker on [`ChildPlaces`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChildKind {
    /// A read of an agent account's limits by its own CLI (`agy usage`):
    /// at most one place, so one is always free of them.
    Usage,
    /// A read of a directory's git state (`agents-git-status`).
    Git,
    /// A small picture of a sent image (`agents-small-thumbnails`, decision
    /// 3): one place of its own beside the two, so neither kind of read
    /// waits for a picture, nor a picture for them.
    Picture,
}

/// The places of the workers that start a program, apart from the
/// finder's: at most [`MAX_CHILD_READS`] at once, of which a usage reader
/// holds at most one. The combined worst case (`agents-git-status`
/// decision 2): file searches, lookups, agent file reads and ledger saves
/// never wait on a child-process worker; a git or usage read waits only
/// for a place to free (another git read, or a usage read, which may then
/// be waiting on git reads holding both places), in turn with the others
/// of its kind waiting, and whoever frees a place starts what waits for
/// it; and the core has at most two child processes (each with its tree)
/// running for readers, and one for a small picture, each killed with its
/// tree at its deadline and at the core's exit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ChildPlaces {
    /// Of the two that usage and git share.
    running: usize,
    usage: usize,
    picture: bool,
}

impl ChildPlaces {
    /// Takes a place for a `kind` worker: `false` when none is free for
    /// it, and the worker waits for one.
    pub(super) fn take(&mut self, kind: ChildKind) -> bool {
        let shared = self.running < MAX_CHILD_READS;
        let (free, usage) = match kind {
            ChildKind::Usage => (shared && self.usage == 0, 1),
            ChildKind::Git => (shared, 0),
            ChildKind::Picture => return !std::mem::replace(&mut self.picture, true),
        };
        if free {
            self.running += 1;
            self.usage += usage;
        }
        free
    }

    /// Frees a place a `kind` worker took.
    pub(super) fn free(&mut self, kind: ChildKind) {
        let usage = match kind {
            ChildKind::Usage => 1,
            ChildKind::Git => 0,
            ChildKind::Picture => {
                self.picture = false;
                return;
            }
        };
        self.running = self.running.saturating_sub(1);
        self.usage = self.usage.saturating_sub(usage);
    }
}

impl<L: EventLoop> Core<L> {
    /// `AGENT_FIND_FILES` from `client`: a worker searches the attached
    /// agent session's directory, or the `ERROR` says why not.
    pub(super) fn client_find_files(&mut self, client: Token, find: client::AgentFindFiles) {
        let client::AgentFindFiles { req, session: id, query } = find;
        let Some(session) = self.attached_session(client, id, Some(req)) else {
            return;
        };
        let refuse = |message: String| error(Some(req), Some(id), message);
        let root = match session.kind() {
            SessionKind::Agent => session.meta.cwd.clone(),
            SessionKind::Terminal => {
                return self.send_client(client, refuse(format!("session {id} is not an agent session")));
            }
        };
        let Some(root) = root else {
            let message = format!("session {id}: can't read the session's directory: it has none");
            return self.send_client(client, refuse(message));
        };
        let query = match Query::parse(&query) {
            Ok(query) => query,
            Err(refusal) => return self.send_client(client, refuse(format!("session {id}: {}", refusal.text()))),
        };
        if self.finder.running >= files::MAX_SEARCHES {
            let message = format!("session {id}: too many file searches are running");
            return self.send_client(client, refuse(message));
        }
        let sender = self.finder.sender.clone();
        let waker = self.ev.waker();
        let worker = std::thread::Builder::new().name("file-search".into()).spawn(move || {
            let shown = query.text().to_string();
            hold_at_gate();
            let outcome = catch_unwind(AssertUnwindSafe(|| walk(&query, &root)))
                .unwrap_or_else(|_| Err("the search failed".to_string()));
            let done = Done {
                client,
                req,
                result: Ended::Search {
                    session: id,
                    query: shown,
                    outcome: outcome.map_err(|why| format!("session {id}: {why}")),
                },
            };
            // A core that went has nothing to answer.
            if sender.send(done).is_ok() {
                let _ = waker.wake();
            }
        });
        match worker {
            Ok(_) => self.finder.running += 1,
            Err(failure) => {
                log!("session {id}: can't start a file search: {failure}");
                let message = format!("session {id}: can't start a file search: {failure}");
                self.send_client(client, refuse(message));
            }
        }
    }

    /// `FIND_DIRS` from `client`: a worker answers the checks and the
    /// completion, or the `ERROR` says why not.
    pub(super) fn client_find_dirs(&mut self, client: Token, find: client::FindDirs) {
        let client::FindDirs { req, check, complete } = find;
        let refuse = |message: String| error(Some(req), None, message);
        let lookup = match dirs::parse(check, complete, platform::PATH_STYLE) {
            Ok(lookup) => lookup,
            Err(refusal) => return self.send_client(client, refuse(refusal.text())),
        };
        if self.finder.running >= files::MAX_SEARCHES {
            return self.send_client(client, refuse("too many directory lookups are running".into()));
        }
        let sender = self.finder.sender.clone();
        let waker = self.ev.waker();
        let worker = std::thread::Builder::new().name("dir-lookup".into()).spawn(move || {
            hold_at_gate();
            let outcome = catch_unwind(AssertUnwindSafe(|| look_up(&lookup)))
                .unwrap_or_else(|_| Err(dirs::Failure::Unreadable {
                    path: String::new(),
                    why: "the lookup failed".into(),
                }))
                .map_err(|failure| failure.text());
            let done = Done { client, req, result: Ended::Lookup(outcome) };
            if sender.send(done).is_ok() {
                let _ = waker.wake();
            }
        });
        match worker {
            Ok(_) => self.finder.running += 1,
            Err(failure) => {
                log!("can't start a directory lookup: {failure}");
                self.send_client(client, refuse(format!("can't start a directory lookup: {failure}")));
            }
        }
    }

    /// Each turn: the searches and lookups that ended are answered, to
    /// clients still connected, and the reads waiting for a place start
    /// on those they freed (`agents-usage-codex`).
    pub(super) fn answer_searches(&mut self) {
        let mut ended = false;
        while let Ok(done) = self.finder.done.try_recv() {
            ended = true;
            self.finder.running = self.finder.running.saturating_sub(1);
            let Done { client, req, result } = done;
            let answer = match result {
                Ended::Search { session, query, outcome } => match outcome {
                    Ok(files::Outcome { paths, partial }) => ToClient::AgentFiles(AgentFiles {
                        req,
                        session,
                        query,
                        paths,
                        partial,
                    }),
                    Err(message) => {
                        log!("{message}");
                        error(Some(req), Some(session), message)
                    }
                },
                Ended::Lookup(Ok(dirs::Found { checked, complete })) => {
                    ToClient::Dirs(Dirs { req, checked, complete })
                }
                Ended::Lookup(Err(message)) => {
                    log!("{message}");
                    error(Some(req), None, message)
                }
            };
            self.send_client(client, answer);
        }
        if ended {
            self.start_reads();
        }
    }
}

/// How long a held search waits for `BRINDLE_TEST_SEARCH_GATE`'s file
/// before it walks anyway, so a test that never opens the gate can't keep
/// a core's searches taken for good.
const GATE_LIMIT: Duration = Duration::from_secs(120);

/// `BRINDLE_TEST_SEARCH_GATE` (debug builds only): the worker waits, before
/// its time starts, until the file the switch names exists. The test that
/// sets it holds every search it starts this way, then opens the gate.
fn hold_at_gate() {
    static GATE: OnceLock<Option<PathBuf>> = OnceLock::new();
    let Some(gate) = fault::gate(fault::SEARCH_GATE, &GATE) else {
        return;
    };
    let until = Instant::now() + GATE_LIMIT;
    while !gate.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The search of `root`, on the worker: its directories read through the
/// platform, within [`files::SEARCH_TIME`] from now.
fn walk(query: &Query, root: &str) -> Result<files::Outcome, String> {
    // Components drop a `.` inside the path, so the directories above are
    // each named once. A `..` stays: resolving it lexically would name the
    // wrong directory past a link, so the look above stops at it
    // (`Path::file_name` of `x/..` is `None`) and finds no repository,
    // which lists more files, never fewer.
    let root: PathBuf = Path::new(root).components().collect();
    let mut disk = Disk { root: &root, deadline: Instant::now() + files::SEARCH_TIME };
    files::search(query, files::Case::of(platform::PATH_STYLE), &mut disk)
        .map_err(|failure| format!("can't read the session's directory {}: {failure}", root.display()))
}

/// What a search reads under `root`, the session's working directory,
/// before `deadline`.
struct Disk<'a> {
    root: &'a Path,
    deadline: Instant,
}

impl files::Tree for Disk<'_> {
    fn entries(&mut self, dir: &str) -> io::Result<Vec<files::DirEntry>> {
        platform::files::read_dir(&below(self.root, dir))
    }

    fn bytes(&mut self, place: files::Place<'_>, limit: usize) -> io::Result<Vec<u8>> {
        let path = match place {
            files::Place::Below(path) => below(self.root, path),
            files::Place::Above { up, path } => {
                below(self.root.ancestors().nth(up).ok_or(io::ErrorKind::NotFound)?, path)
            }
        };
        read_regular(&path, limit)
    }

    fn above(&mut self, up: usize) -> Option<files::Above> {
        let dir = self.root.ancestors().nth(up)?;
        let child = self.root.ancestors().nth(up.checked_sub(1)?)?.file_name()?.to_str()?.to_string();
        let git = fs::symlink_metadata(dir.join(".git")).ok().map(|found| {
            if found.is_dir() {
                files::EntryKind::Dir
            } else if found.is_file() {
                files::EntryKind::File
            } else {
                files::EntryKind::Other
            }
        });
        Some(files::Above { child, git })
    }

    fn out_of_time(&mut self) -> bool {
        Instant::now() >= self.deadline
    }
}

/// The bytes of `path`, at most `limit + 1` of them, when it is a regular
/// file in a directory that isn't a link: a link (whatever it leads to), a
/// directory or a device is refused (`InvalidInput`), as git refuses a
/// linked `.gitignore`. The directory is looked at for `.git/info`, the one
/// directory on an ignore file's way that no listing or `.git` probe has
/// shown. The open itself refuses a link or a FIFO swapped in after the
/// look, without waiting on it (`platform::files::open_regular`).
fn read_regular(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let in_directory = match path.parent() {
        Some(parent) => fs::symlink_metadata(parent)?.is_dir(),
        None => true,
    };
    if !in_directory || !fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    let limit = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    platform::files::open_regular(path)?.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The lookup, on the worker: folders read and directories probed through
/// the platform, within [`dirs::LOOKUP_TIME`] from now.
fn look_up(lookup: &dirs::Lookup) -> Result<dirs::Found, dirs::Failure> {
    let deadline = Instant::now() + dirs::LOOKUP_TIME;
    let home = platform::files::home_directory().map(|home| home.to_string_lossy().into_owned());
    dirs::answer(
        lookup,
        home.as_deref(),
        platform::PATH_STYLE,
        |dir, limit| platform::files::read_folders(Path::new(dir), limit),
        |path| Path::new(path).is_dir(),
        || Instant::now() >= deadline,
    )
}

/// The directory `dir` (relative, `/` between names) below `root`.
fn below(root: &Path, dir: &str) -> PathBuf {
    dir.split('/').filter(|name| !name.is_empty()).fold(root.to_path_buf(), |path, name| path.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::dir::tests::TempDir;

    #[test]
    fn child_places_hold_two_and_a_usage_reader_at_most_one() {
        let mut places = ChildPlaces::default();
        assert!(places.take(ChildKind::Usage));
        // A second usage reader waits while one place is free for git.
        assert!(!places.take(ChildKind::Usage));
        assert!(places.take(ChildKind::Git));
        // A third child worker waits.
        assert!(!places.take(ChildKind::Git));
        places.free(ChildKind::Usage);
        assert!(places.take(ChildKind::Git));
        assert!(!places.take(ChildKind::Usage), "both taken by git");
        // A picture has a place of its own, one.
        assert!(places.take(ChildKind::Picture));
        assert!(!places.take(ChildKind::Picture));
        places.free(ChildKind::Picture);
        assert!(!places.take(ChildKind::Git), "which is no other's");
        assert!(places.take(ChildKind::Picture));
        places.free(ChildKind::Git);
        assert!(places.take(ChildKind::Usage));
        // The finder's places are their own.
        let mut finder = Finder::default();
        assert!((0..files::MAX_SEARCHES).all(|_| finder.take_place()));
    }

    #[test]
    fn a_relative_directory_is_joined_name_by_name() {
        let root = Path::new("/w");
        assert_eq!(below(root, ""), PathBuf::from("/w"));
        assert_eq!(below(root, "src/agent"), Path::new("/w").join("src").join("agent"));
    }

    #[test]
    fn an_ignore_file_is_read_only_when_regular_and_at_most_one_byte_past_its_limit() {
        let temp = TempDir::new("finder-read");
        let file = temp.0.join(".gitignore");
        fs::write(&file, "*.log\n").unwrap();
        assert_eq!(read_regular(&file, 100).unwrap(), b"*.log\n");
        assert_eq!(read_regular(&file, 2).unwrap(), b"*.l");
        assert_eq!(read_regular(&temp.0, 100).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(read_regular(&temp.0.join("missing"), 100).unwrap_err().kind(), io::ErrorKind::NotFound);
        #[cfg(unix)]
        {
            let link = temp.0.join("linked");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert_eq!(read_regular(&link, 100).unwrap_err().kind(), io::ErrorKind::InvalidInput);
            // A file reached through a linked directory, as `.git/info`
            // linked elsewhere would be.
            let real = temp.0.join("real");
            fs::create_dir(&real).unwrap();
            fs::write(real.join("exclude"), "x\n").unwrap();
            std::os::unix::fs::symlink(&real, temp.0.join("info")).unwrap();
            let through = temp.0.join("info").join("exclude");
            assert_eq!(read_regular(&through, 100).unwrap_err().kind(), io::ErrorKind::InvalidInput);
            assert_eq!(read_regular(&real.join("exclude"), 100).unwrap(), b"x\n");
        }
    }

    #[test]
    fn the_disk_names_the_directories_above_and_their_git() {
        use files::Tree;
        let temp = TempDir::new("finder-above");
        let work = temp.0.join("repo").join("crates").join("core");
        fs::create_dir_all(&work).unwrap();
        fs::create_dir_all(temp.0.join("repo").join(".git").join("info")).unwrap();
        fs::write(temp.0.join("repo").join(".git").join("info").join("exclude"), "x\n").unwrap();
        fs::write(temp.0.join("repo").join("crates").join(".git"), "gitdir: elsewhere\n").unwrap();
        let mut disk = Disk { root: &work, deadline: Instant::now() + Duration::from_secs(60) };
        let up = |disk: &mut Disk<'_>, up| disk.above(up).unwrap();
        assert_eq!(up(&mut disk, 1), files::Above { child: "core".into(), git: Some(files::EntryKind::File) });
        assert_eq!(up(&mut disk, 2), files::Above { child: "crates".into(), git: Some(files::EntryKind::Dir) });
        assert_eq!(up(&mut disk, 3).git, None);
        assert!(disk.above(work.ancestors().count()).is_none(), "past the root");
        let exclude = disk.bytes(files::Place::Above { up: 2, path: ".git/info/exclude" }, 100).unwrap();
        assert_eq!(exclude, b"x\n");
        assert!(!disk.out_of_time());
    }
}
