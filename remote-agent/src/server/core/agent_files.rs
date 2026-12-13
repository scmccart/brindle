//! The core's shell for what the server reads beside an agent (OpenSpec
//! change `agents-usage-codex`, decisions 3 to 5): an [`Output::read`] the
//! reducer asks for starts a worker, on the places the file searches use
//! (`finder`, `files::MAX_SEARCHES`), that finds the session's rollout
//! with [`codex::find_rollout`] within [`dirs::DIR_ENTRIES`] names, reads at
//! most [`codex::TAIL`] from its end and decodes it with
//! [`codex::tail_entry`] (the newest limits, and the conversation's token
//! total and model for the usage ledger). Its outcome comes back on a channel with the
//! loop's [`Waker`](crate::server::event_loop) woken; a found record is
//! stepped as [`Input::Files`], anything else is one log line naming the
//! session and the outcome, never the file's content.
//!
//! One read runs per session, and one more waits for it; a read that finds
//! no free place waits until a read, a search or a lookup frees one. The
//! path found is kept in memory and its folder listed first next time; a
//! core restart walks again. The worker runs under `catch_unwind`
//! (`process R3`) and within [`READ_TIME`], and is `process R8`'s stated
//! exception, as the searches are.
//!
//! Copilot's read (OpenSpec change `agents-usage-copilot`, decisions 4 and
//! 5) goes forward instead: the session's `events.jsonl`
//! ([`copilot::copilot_session_file`]) is read from where the last read
//! stopped, its kept [`copilot::Cursor`] (memory only, so a new core reads
//! from the start), in [`CHUNK`]s, up to the length it had when
//! opened, [`MAX_READ`] or [`READ_TIME`]. A read that one of
//! those bounds stopped short, after some progress, is behind
//! ([`Cursor::ending`]): nothing is stepped, and the session's next read
//! starts at once, so a sum of part of the file never reaches the
//! conversation. Each source's file is opened only when it is a
//! regular file ([`open_regular`]).
//!
//! Claude's read (OpenSpec change `agents-usage-ledger`, decision 7) takes
//! the same forward read ([`read_forward`], over the shared
//! `agent_files/forward.rs` cursor): the transcript
//! ([`claude::claude_transcript`], from the session's resolved home and
//! its conversation's directory), else the path the last read found, else
//! the first `<id>.jsonl` in a folder of `projects/`, looked for within
//! [`dirs::DIR_ENTRIES`] names and [`READ_TIME`]. Its outcomes are
//! Copilot's.
//!
//! [`Output::read`]: crate::acp::reduce::Output::read

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read as _, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::serde_json::{Map, Value};
use brindle_transcript::MAX_PATH;

use super::{Core, dirs, log};
use crate::acp::reduce::{FilesHome, Input, ReadRequest};
use crate::agent_files::forward::{CHUNK, Cursor, Ending, MAX_READ, Scan};
use crate::agent_files::{Source, claude, codex, copilot};
use crate::server::event_loop::EventLoop;
use crate::server::platform;

/// How long a read's walk runs at most (`process R8`): past it, no folder
/// more is listed and the tail isn't read ([`Outcome::TimedOut`]). Longer
/// than `files::SEARCH_TIME`, for a cold or network home; a syscall that
/// blocks isn't cut short, as with the searches.
pub(super) const READ_TIME: Duration = Duration::from_secs(1);

/// An agent session's reads: the one running or waiting, the path the
/// last one found (Codex's), and where the last one stopped (Copilot's).
/// Memory only.
#[derive(Debug, Default)]
pub(super) struct Reads {
    state: ReadState,
    found: Option<PathBuf>,
    cursor: Option<Kept>,
}

/// Where a forward read stopped, by its source: a session reads one
/// source, so one is kept.
#[derive(Debug, Clone, PartialEq)]
enum Kept {
    Copilot(copilot::Cursor),
    Claude(claude::Cursor),
}

impl Kept {
    fn copilot(kept: Option<Kept>) -> Option<copilot::Cursor> {
        match kept {
            Some(Kept::Copilot(cursor)) => Some(cursor),
            Some(Kept::Claude(_)) | None => None,
        }
    }

    fn claude(kept: Option<Kept>) -> Option<claude::Cursor> {
        match kept {
            Some(Kept::Claude(cursor)) => Some(cursor),
            Some(Kept::Copilot(_)) | None => None,
        }
    }
}

#[derive(Debug, Default)]
enum ReadState {
    #[default]
    Idle,
    /// Asked for, waiting for a free place.
    Waiting(ReadRequest),
    /// Running, with the one asked for since, which starts when it ends.
    Running { pending: Option<ReadRequest> },
}

/// What a read found.
#[derive(Debug)]
enum Outcome {
    /// The source's entry for the conversation: the newest `token_count`
    /// record's and model (Codex), or the sums of every usage record
    /// (Copilot).
    Found(Map<String, Value>),
    /// The rollout's tail holds no record with limits, a token total or a
    /// model.
    NoLimits,
    /// Copilot's log, read to its end, holds no usage record yet.
    NoRecords,
    /// Copilot's log was read only in part ([`MAX_READ`] or
    /// [`READ_TIME`]): the next read goes on at once, nothing stepped.
    Behind,
    /// No file of the session: no rollout in the folders looked in, no
    /// `events.jsonl` in its folder.
    NoFile,
    /// The session's file is not a regular file (a FIFO, a device, a
    /// folder): it isn't opened, so it can't block the worker.
    NotAFile,
    /// No folder to look in: no home, nor an absolute `CODEX_HOME` or
    /// `COPILOT_HOME`.
    NoHome,
    /// The session id isn't a single file name, so it names no log in
    /// Copilot's folder: nothing is opened.
    BadId,
    /// The walk ran past [`READ_TIME`] (`process R8`): what it found, if
    /// anything, is kept and tried first next time, unread.
    TimedOut,
    Failed(io::ErrorKind),
    /// The worker panicked (`process R3`).
    Panicked,
}

/// A read that ended.
struct Done {
    id: SessionId,
    request: ReadRequest,
    path: Option<PathBuf>,
    cursor: Option<Kept>,
    outcome: Outcome,
}

/// The channel the reads' outcomes come back on.
pub(super) struct Reader {
    sender: Sender<Done>,
    done: Receiver<Done>,
}

impl Default for Reader {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        Self { sender, done }
    }
}

/// Where each source keeps its files for an agent started with `env`
/// (decision 7): resolved at its spawn and each restart, Codex's sessions
/// folder and Copilot's home (`agents-usage-copilot`, decision 3). A
/// source with no folder (a relative `CODEX_HOME` or `COPILOT_HOME`, no
/// home), or one whose path isn't
/// UTF-8 or is past [`MAX_PATH`], is left out, and its files aren't read;
/// the last two are logged.
pub(super) fn files_homes(env: &BTreeMap<String, String>) -> BTreeMap<Source, String> {
    let home = platform::agent_home(env);
    Source::ALL
        .into_iter()
        .filter_map(|source| {
            let dir = source.home(env, home.as_deref())?;
            let key = source.key();
            let Ok(dir) = dir.into_os_string().into_string() else {
                log!("an agent's {key} files are in a folder whose path isn't UTF-8; they aren't read");
                return None;
            };
            if dir.len() > MAX_PATH {
                log!("an agent's {key} files are in a folder whose path is past {MAX_PATH} bytes; they aren't read");
                return None;
            }
            Some((source, dir))
        })
        .collect()
}

impl<L: EventLoop> Core<L> {
    /// The reducer asked for a read of agent session `id`'s files: started
    /// now when none runs and a place is free, else kept to start later.
    pub(super) fn request_read(&mut self, id: SessionId, request: ReadRequest) {
        let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) else {
            return;
        };
        agent.reads.state = match std::mem::take(&mut agent.reads.state) {
            ReadState::Running { .. } => ReadState::Running { pending: Some(request) },
            ReadState::Idle | ReadState::Waiting(_) => ReadState::Waiting(request),
        };
        self.start_reads();
    }

    /// Starts the waiting reads, as many as there are free places: after a
    /// request, and once a read, a file search or a lookup ended.
    pub(super) fn start_reads(&mut self) {
        let waiting: Vec<SessionId> = self
            .sessions
            .iter_mut()
            .filter_map(|(id, session)| {
                let agent = session.agent()?;
                matches!(agent.reads.state, ReadState::Waiting(_)).then_some(*id)
            })
            .collect();
        for id in waiting {
            if !self.finder.take_place() {
                return;
            }
            if !self.start_read(id) {
                self.finder.free_place();
            }
        }
    }

    /// Starts agent session `id`'s waiting read on a worker; `false` when
    /// none started.
    fn start_read(&mut self, id: SessionId) -> bool {
        let own_home = platform::files::home_directory();
        let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) else {
            return false;
        };
        let ReadState::Waiting(request) = std::mem::take(&mut agent.reads.state) else {
            return false;
        };
        let source = request.source;
        // The folder the spawn or restart resolved, none included; the
        // core's own home only for a session from before this change.
        let home = match agent.running().map(|acp| acp.files_home(source)) {
            Some(FilesHome::Resolved(home)) => home.map(PathBuf::from),
            Some(FilesHome::Unresolved) | None => source.home(&BTreeMap::new(), own_home.as_deref()),
        };
        let found = agent.reads.found.clone();
        // Moved to the worker and back: one read runs per session.
        let cursor = agent.reads.cursor.take();
        let session = request.session.clone();
        let cwd = request.cwd.clone();
        let sender = self.reader.sender.clone();
        let waker = self.ev.waker();
        let job = request.clone();
        let worker = std::thread::Builder::new().name("agent-files".into()).spawn(move || {
            let deadline = Instant::now() + READ_TIME;
            let expired = || Instant::now() >= deadline;
            let home = home.as_deref();
            let (path, cursor, outcome) = catch_unwind(AssertUnwindSafe(|| match source {
                Source::Codex => {
                    let (path, outcome) = read_codex(home, found, &session, expired);
                    (path, None, outcome)
                }
                Source::Copilot => {
                    let (cursor, outcome) = read_copilot(home, Kept::copilot(cursor), &session, MAX_READ, expired);
                    (None, cursor.map(Kept::Copilot), outcome)
                }
                Source::Claude => {
                    let read = read_claude(home, found, Kept::claude(cursor), &session, &cwd, MAX_READ, expired);
                    (read.path, read.cursor.map(Kept::Claude), read.outcome)
                }
            }))
            .unwrap_or((None, None, Outcome::Panicked));
            let done = Done { id, request: job, path, cursor, outcome };
            // A core that went has nothing to step.
            if sender.send(done).is_ok() {
                let _ = waker.wake();
            }
        });
        match worker {
            Ok(_) => {
                agent.reads.state = ReadState::Running { pending: None };
                true
            }
            Err(failure) => {
                log!("session {id}: can't start a read of its agent's files: {failure}");
                false
            }
        }
    }

    /// Each turn: the reads that ended are stepped or logged, and the
    /// waiting ones start on the places they freed.
    pub(super) fn take_reads(&mut self) {
        let mut ended = false;
        while let Ok(done) = self.reader.done.try_recv() {
            ended = true;
            self.finder.free_place();
            let Done { id, request, path, cursor, outcome } = done;
            let Some(agent) = self.sessions.get_mut(&id).and_then(|session| session.agent()) else {
                continue;
            };
            agent.reads.found = path;
            agent.reads.cursor = cursor;
            let behind = matches!(outcome, Outcome::Behind);
            agent.reads.state = match std::mem::take(&mut agent.reads.state) {
                ReadState::Running { pending: Some(next) } | ReadState::Waiting(next) => ReadState::Waiting(next),
                // A read that is behind goes on at once, as the pending one
                // (`agents-usage-copilot`, decision 4).
                ReadState::Running { pending: None } | ReadState::Idle if behind => ReadState::Waiting(request.clone()),
                ReadState::Running { pending: None } | ReadState::Idle => ReadState::Idle,
            };
            let source = request.source.key();
            match outcome {
                Outcome::Found(value) => {
                    self.agent_step(
                        id,
                        Input::Files {
                            source: request.source,
                            session: &request.session,
                            value,
                        },
                    );
                }
                Outcome::NoLimits => log!("session {id}: its {source} files hold no limits yet"),
                Outcome::NoRecords => log!("session {id}: its {source} files hold no usage record yet"),
                // Read on at once: not a line per megabyte.
                Outcome::Behind => {}
                Outcome::NoFile => log!("session {id}: no {source} file of its conversation was found"),
                Outcome::NotAFile => log!("session {id}: its {source} file is not a regular file; none is read"),
                Outcome::NoHome => log!("session {id}: there is no folder to read its {source} files in"),
                Outcome::BadId => log!("session {id}: its ACP session id names no {source} file; none is read"),
                Outcome::TimedOut => log!(
                    "session {id}: the read of its {source} files ran past {} ms; the next one goes on",
                    READ_TIME.as_millis()
                ),
                Outcome::Failed(kind) => log!("session {id}: can't read its {source} files: {kind}"),
                Outcome::Panicked => log!("session {id}: the read of its {source} files failed"),
            }
        }
        if ended {
            self.start_reads();
        }
    }
}

/// Codex's read, on the worker: the newest rollout of the session in the
/// kept path's folder, listed again so a newer one there wins (decision
/// 3), else the one the walk finds; then its tail. Within
/// [`dirs::DIR_ENTRIES`] names in all, and only until `expired()` says the
/// time is up ([`READ_TIME`]): no folder is listed nor tail read past it.
/// Returns the path found, for next time.
fn read_codex(
    home: Option<&Path>,
    found: Option<PathBuf>,
    session: &str,
    mut expired: impl FnMut() -> bool,
) -> (Option<PathBuf>, Outcome) {
    let Some(sessions) = home else {
        return (None, Outcome::NoHome);
    };
    let mut timed_out = false;
    let mut list = |dir: &Path, limit: usize| {
        if expired() {
            timed_out = true;
            return Vec::new();
        }
        names(dir, limit)
    };
    let mut left = dirs::DIR_ENTRIES;
    let kept = found.filter(|path| path.starts_with(sessions)).and_then(|path| {
        let dir = path.parent()?;
        let listed = list(dir, left);
        left = left.saturating_sub(listed.len());
        codex::newest_rollout(listed.iter().map(String::as_str), session).map(|name| dir.join(name))
    });
    let path = kept.or_else(|| {
        codex::find_rollout(session, left, |dir, limit| list(&sessions.join(dir), limit))
            .map(|relative| sessions.join(relative))
    });
    let Some(path) = path else {
        return (None, if timed_out { Outcome::TimedOut } else { Outcome::NoFile });
    };
    if timed_out || expired() {
        return (Some(path), Outcome::TimedOut);
    }
    match tail(&path) {
        Ok(None) => (None, Outcome::NotAFile),
        Ok(Some((bytes, from_start))) => {
            let outcome = match codex::tail_entry(&bytes, from_start) {
                Some(entry) => Outcome::Found(entry),
                None => Outcome::NoLimits,
            };
            (Some(path), outcome)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (None, Outcome::NoFile),
        Err(error) => (None, Outcome::Failed(error.kind())),
    }
}

/// Copilot's read, on the worker (`agents-usage-copilot`, decision 4): the
/// session's `events.jsonl` in Copilot's `home`, from where `kept` stopped
/// while it is the same file and hasn't shrunk, else from its start, up to
/// the length it had when opened, `max_read` bytes, or until `expired()`
/// after a chunk ([`READ_TIME`]), whichever comes first. Returns the
/// cursor to go on from: the one it stopped at, the kept one when the read
/// failed, none when there is no file.
fn read_copilot(
    home: Option<&Path>,
    kept: Option<copilot::Cursor>,
    session: &str,
    max_read: u64,
    expired: impl FnMut() -> bool,
) -> (Option<copilot::Cursor>, Outcome) {
    let Some(home) = home else {
        return (None, Outcome::NoHome);
    };
    let Some(path) = copilot::copilot_session_file(home, session) else {
        return (None, Outcome::BadId);
    };
    read_forward(&path, kept, max_read, expired)
}

/// What Claude's read found: the transcript's path, kept to try first next
/// time; the cursor to go on from; and the outcome.
struct ClaudeRead {
    path: Option<PathBuf>,
    cursor: Option<claude::Cursor>,
    outcome: Outcome,
}

/// Claude's read, on the worker (`agents-usage-ledger`, decision 7): the
/// session's transcript in Claude's `home`, at
/// `projects/<cwd's folder>/<id>.jsonl`; when that isn't there, the path
/// the last read found, then each folder of `projects/` looked in for
/// `<id>.jsonl`, within [`dirs::DIR_ENTRIES`] names and until `expired()`
/// ([`READ_TIME`]). Then read forward as Copilot's log is
/// ([`read_forward`]), from where `kept` stopped while it is the same
/// file.
fn read_claude(
    home: Option<&Path>,
    found: Option<PathBuf>,
    kept: Option<claude::Cursor>,
    session: &str,
    cwd: &str,
    max_read: u64,
    mut expired: impl FnMut() -> bool,
) -> ClaudeRead {
    let ended = |cursor, outcome| ClaudeRead { path: None, cursor, outcome };
    let Some(home) = home else {
        return ended(None, Outcome::NoHome);
    };
    let (Some(name), Some(named)) = (claude::transcript_name(session), claude::claude_transcript(home, cwd, session)) else {
        return ended(None, Outcome::BadId);
    };
    let projects = home.join("projects");
    let exists = |path: &Path| fs::symlink_metadata(path).is_ok();
    let path = if exists(&named) {
        Some(named)
    } else {
        found
            .filter(|path| path.parent().and_then(Path::parent) == Some(projects.as_path()))
            .filter(|path| path.file_name().and_then(|file| file.to_str()) == Some(name.as_str()))
            .filter(|path| exists(path))
            .or_else(|| {
                let look = |folder: &str| {
                    let path = projects.join(folder).join(&name);
                    exists(&path).then_some(path)
                };
                let mut hit = None;
                for folder in names(&projects, dirs::DIR_ENTRIES) {
                    if expired() {
                        break;
                    }
                    hit = look(&folder);
                    if hit.is_some() {
                        break;
                    }
                }
                hit
            })
    };
    let Some(path) = path else {
        return ended(None, if expired() { Outcome::TimedOut } else { Outcome::NoFile });
    };
    let (cursor, outcome) = read_forward(&path, kept, max_read, expired);
    let path = cursor.is_some().then_some(path);
    ClaudeRead { path, cursor, outcome }
}

/// The forward read of the log at `path` (`agent_files/forward.rs`),
/// shared by Copilot's log and Claude's transcript: from where `kept`
/// stopped while it is the same file and hasn't shrunk, else from its
/// start, up to the length it had when opened, `max_read` bytes, or until
/// `expired()` after a chunk ([`READ_TIME`]), whichever comes first. A
/// read stopped short at a bound after some progress is behind. Returns
/// the cursor to go on from: the one it stopped at, the kept one when the
/// read failed, none when there is no file.
fn read_forward<S: Scan>(
    path: &Path,
    kept: Option<Cursor<S>>,
    max_read: u64,
    mut expired: impl FnMut() -> bool,
) -> (Option<Cursor<S>>, Outcome) {
    let (len, mut file) = match open_regular(path) {
        Ok(Some(opened)) => opened,
        Ok(None) => return (None, Outcome::NotAFile),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return (None, Outcome::NoFile),
        Err(error) => return (kept, Outcome::Failed(error.kind())),
    };
    let mut cursor = Cursor::resume(kept, path, len);
    if let Err(error) = file.seek(SeekFrom::Start(cursor.offset)) {
        return (Some(cursor), Outcome::Failed(error.kind()));
    }
    let from = cursor.offset;
    let stop = len.min(cursor.offset.saturating_add(max_read));
    let mut chunk = vec![0; CHUNK];
    let mut gave_out = false;
    while cursor.offset < stop {
        let want = usize::try_from(stop - cursor.offset).map_or(CHUNK, |left| left.min(CHUNK));
        let read = match file.read(&mut chunk[..want]) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return (Some(cursor), Outcome::Failed(error.kind())),
        };
        // Nothing more before its length (it shrank, or reports more than
        // it holds): the end of what can be read, not a bound. A shrink is
        // found by the next read, which starts over.
        if read == 0 {
            gave_out = true;
            break;
        }
        cursor.feed(&chunk[..read]);
        if expired() {
            break;
        }
    }
    let outcome = match cursor.ending(from, len, gave_out) {
        Ending::Behind => Outcome::Behind,
        Ending::NoRecords => Outcome::NoRecords,
        Ending::Found => Outcome::Found(cursor.scanner.entry()),
    };
    (Some(cursor), outcome)
}

/// The file at `path` opened, with its length, when it is a regular file
/// (a link followed); none when it is anything else. A FIFO would block
/// the open until a writer came, past any [`READ_TIME`], and a device or
/// a folder holds no log (`process R8`). The check comes before the open,
/// so a FIFO put in the file's place between the two can still block one
/// worker: that takes a writer racing the check in the agent's own home.
fn open_regular(path: &Path) -> io::Result<Option<(u64, File)>> {
    if !fs::metadata(path)?.is_file() {
        return Ok(None);
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    Ok(metadata.is_file().then_some((metadata.len(), file)))
}

/// At most `limit` names in `dir`, those that are UTF-8; none when it
/// can't be read.
fn names(dir: &Path, limit: usize) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .take(limit)
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect()
}

/// At most [`codex::TAIL`] bytes from the end of the file at `path`, and
/// whether they start at its first byte; none when it isn't a regular
/// file ([`open_regular`]).
fn tail(path: &Path) -> io::Result<Option<(Vec<u8>, bool)>> {
    let Some((len, mut file)) = open_regular(path)? else {
        return Ok(None);
    };
    let start = len.saturating_sub(codex::TAIL);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(codex::TAIL).read_to_end(&mut bytes)?;
    Ok(Some((bytes, start == 0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    const ID: &str = "00000000-0000-7000-8000-000000000001";
    const C1: &str = include_str!("../../../tests/fixtures/rollout/codex-0.172.0-token-count.jsonl");

    fn write_rollout(sessions: &Path, day: &str, contents: &str) -> PathBuf {
        let dir = day.split('/').fold(sessions.to_path_buf(), |dir, part| dir.join(part));
        fs::create_dir_all(&dir).expect("the day folder");
        let path = dir.join(format!("rollout-2026-12-11T09-22-39-{ID}.jsonl"));
        fs::write(&path, contents).expect("the rollout");
        path
    }

    #[test]
    fn a_rollout_is_found_read_and_kept_for_next_time() {
        let temp = TempDir::new("agent-files-read");
        let sessions = temp.path().join("sessions");
        let path = write_rollout(&sessions, "2026/12/11", C1);
        let (found, outcome) = read_codex(Some(&sessions), None, ID, never);
        assert_eq!(found.as_deref(), Some(path.as_path()));
        let Outcome::Found(entry) = outcome else {
            panic!("found nothing: {outcome:?}");
        };
        assert_eq!(entry["timestamp"], "2026-12-11T14:23:10.029Z");
        assert_eq!(entry["rate_limits"]["plan_type"], "free");
        // The kept path is used; one that is no longer the session's isn't.
        let (again, _) = read_codex(Some(&sessions), found, ID, never);
        assert_eq!(again.as_deref(), Some(path.as_path()));
        let other = sessions.join("elsewhere.jsonl");
        let (walked, _) = read_codex(Some(&sessions), Some(other), ID, never);
        assert_eq!(walked.as_deref(), Some(path.as_path()));
    }

    #[test]
    fn no_file_no_record_and_no_home_are_ordinary_outcomes() {
        let temp = TempDir::new("agent-files-none");
        let sessions = temp.path().join("sessions");
        assert!(matches!(read_codex(Some(&sessions), None, ID, never), (None, Outcome::NoFile)));
        assert!(matches!(read_codex(None, None, ID, never), (None, Outcome::NoHome)));
        write_rollout(&sessions, "2026/12/11", "{\"type\":\"session_meta\"}\n");
        assert!(matches!(read_codex(Some(&sessions), None, ID, never), (Some(_), Outcome::NoLimits)));
    }

    #[test]
    fn only_the_files_end_is_read() {
        let temp = TempDir::new("agent-files-tail");
        let sessions = temp.path().join("sessions");
        let filler = format!("{{\"type\":\"response_item\",\"pad\":\"{}\"}}\n", "x".repeat(1000));
        let older = C1.lines().next().unwrap_or_default();
        let contents = format!("{older}\n{}{}", filler.repeat(1100), C1.lines().nth(1).unwrap_or_default());
        let path = write_rollout(&sessions, "2026/12/11", &format!("{contents}\n"));
        let (bytes, from_start) = tail(&path).expect("the tail").expect("a regular file");
        assert_eq!(bytes.len() as u64, codex::TAIL);
        assert!(!from_start);
        // The older record is out of reach; the newer one found.
        let (_, outcome) = read_codex(Some(&sessions), None, ID, never);
        let Outcome::Found(entry) = outcome else {
            panic!("found nothing: {outcome:?}");
        };
        assert_eq!(entry["timestamp"], "2026-12-11T14:22:52.331Z");
    }

    #[test]
    fn each_source_has_a_home_from_the_environment() {
        let mut env = BTreeMap::new();
        #[cfg(unix)]
        let codex_home = "/srv/codex";
        #[cfg(windows)]
        let codex_home = r"C:\codex";
        env.insert("CODEX_HOME".to_owned(), codex_home.to_owned());
        let homes = files_homes(&env);
        assert_eq!(homes.get(&Source::Codex), Some(&Path::new(codex_home).join("sessions").to_string_lossy().into_owned()));
        env.insert("CODEX_HOME".to_owned(), format!("{codex_home}{}", "x".repeat(MAX_PATH)));
        assert_eq!(files_homes(&env).get(&Source::Codex), None);
        // A relative one names no folder: none, not the core's own home.
        env.insert("CODEX_HOME".to_owned(), "codex".to_owned());
        assert_eq!(files_homes(&env).get(&Source::Codex), None);
        // Copilot's home beside it (`agents-usage-copilot`, decision 3).
        #[cfg(unix)]
        let copilot_home = "/srv/copilot";
        #[cfg(windows)]
        let copilot_home = r"C:\copilot";
        env.insert("COPILOT_HOME".to_owned(), copilot_home.to_owned());
        assert_eq!(files_homes(&env).get(&Source::Copilot), Some(&copilot_home.to_owned()));
        env.insert("COPILOT_HOME".to_owned(), "copilot".to_owned());
        assert_eq!(files_homes(&env).get(&Source::Copilot), None);
    }

    const COPILOT_ID: &str = "00000000-0000-4000-8000-000000000001";
    const P1: &str = include_str!("../../../tests/fixtures/agent-files/copilot/copilot-1.0.124-usage-records.jsonl");

    /// Copilot's home in `temp`, and the session's log path in it.
    fn copilot_log(temp: &TempDir) -> (PathBuf, PathBuf) {
        let home = temp.path().join(".copilot");
        let dir = home.join("session-state").join(COPILOT_ID);
        fs::create_dir_all(&dir).expect("the session's folder");
        (home, dir.join("events.jsonl"))
    }

    fn append(path: &Path, text: &str) {
        use std::io::Write as _;
        let mut file = fs::OpenOptions::new().create(true).append(true).open(path).expect("the log");
        file.write_all(text.as_bytes()).expect("written");
    }

    fn found_entry(outcome: &Outcome) -> &Map<String, Value> {
        match outcome {
            Outcome::Found(entry) => entry,
            other => panic!("found nothing: {other:?}"),
        }
    }

    #[test]
    fn copilots_log_is_read_forward_from_where_it_stopped() {
        let temp = TempDir::new("agent-files-copilot");
        let (home, log) = copilot_log(&temp);
        let mut lines = P1.lines().map(|line| format!("{line}\n"));
        append(&log, "{\"type\":\"session.start\",\"data\":{}}\n");
        let (cursor, outcome) = read_copilot(Some(&home), None, COPILOT_ID, MAX_READ, never);
        assert!(matches!(outcome, Outcome::NoRecords), "{outcome:?}");
        append(&log, &lines.next().unwrap_or_default());
        append(&log, &lines.next().unwrap_or_default());
        let (cursor, outcome) = read_copilot(Some(&home), cursor, COPILOT_ID, MAX_READ, never);
        assert_eq!(found_entry(&outcome)["credits_nano"], 208_996_000);
        assert_eq!(found_entry(&outcome)["records"], 2);
        // Nothing new: the same sums, read from the end.
        let at = cursor.as_ref().map(|cursor| cursor.offset);
        let (cursor, outcome) = read_copilot(Some(&home), cursor, COPILOT_ID, MAX_READ, never);
        assert_eq!(cursor.as_ref().map(|cursor| cursor.offset), at);
        assert_eq!(found_entry(&outcome)["records"], 2);
        // A third record half written, then finished: counted once.
        let third = lines.next().unwrap_or_default();
        let (head, tail) = third.split_at(100);
        append(&log, head);
        let (cursor, outcome) = read_copilot(Some(&home), cursor, COPILOT_ID, MAX_READ, never);
        assert_eq!(found_entry(&outcome)["records"], 2);
        append(&log, tail);
        let (cursor, outcome) = read_copilot(Some(&home), cursor, COPILOT_ID, MAX_READ, never);
        assert_eq!(found_entry(&outcome)["credits_nano"], 230_286_000);
        assert_eq!(found_entry(&outcome)["records"], 3);
        // Replaced by a shorter file: over, from its start.
        let first = P1.lines().next().unwrap_or_default();
        fs::write(&log, format!("{first}\n")).expect("replaced");
        let (_, outcome) = read_copilot(Some(&home), cursor, COPILOT_ID, MAX_READ, never);
        assert_eq!(found_entry(&outcome)["credits_nano"], 179_850_000);
        assert_eq!(found_entry(&outcome)["records"], 1);
    }

    #[test]
    fn a_long_copilot_log_is_read_in_parts_and_summed_whole() {
        let temp = TempDir::new("agent-files-copilot-long");
        let (home, log) = copilot_log(&temp);
        // Over a chunk of filler after each record: more than two chunks
        // in all, so a read stopped by the time is behind.
        let filler = format!("{{\"type\":\"tool.output\",\"pad\":\"{}\"}}\n", "x".repeat(32 * 1024));
        let lines = CHUNK / filler.len() + 1;
        let text = P1.lines().map(|line| format!("{line}\n{}", filler.repeat(lines))).collect::<String>();
        append(&log, &text);
        let len = text.len() as u64;
        let big = CHUNK as u64;
        assert!(len > 2 * big, "{len}");
        // A read of a third of it at most: behind, twice, then the whole.
        let part = len / 3 + 1;
        let (cursor, outcome) = read_copilot(Some(&home), None, COPILOT_ID, part, never);
        assert!(matches!(outcome, Outcome::Behind), "{outcome:?}");
        let (cursor, outcome) = read_copilot(Some(&home), cursor, COPILOT_ID, part, never);
        assert!(matches!(outcome, Outcome::Behind), "{outcome:?}");
        let (cursor, outcome) = read_copilot(Some(&home), cursor, COPILOT_ID, part, never);
        assert_eq!(found_entry(&outcome)["credits_nano"], 230_286_000);
        assert_eq!(cursor.map(|cursor| cursor.offset), Some(len));
        // Time up after the first chunk: behind, but a chunk read.
        let (cursor, outcome) = read_copilot(Some(&home), None, COPILOT_ID, MAX_READ, || true);
        assert!(matches!(outcome, Outcome::Behind), "{outcome:?}");
        assert_eq!(cursor.as_ref().map(|cursor| cursor.offset), Some(big));
        // And the next goes on from there, a chunk further.
        let (cursor, outcome) = read_copilot(Some(&home), cursor, COPILOT_ID, MAX_READ, || true);
        assert!(matches!(outcome, Outcome::Behind), "{outcome:?}");
        assert_eq!(cursor.map(|cursor| cursor.offset), Some(2 * big));
    }

    /// Makes a FIFO at `path`. Its readers here must refuse it before
    /// opening it: an open of one with no writer would block the worker
    /// (and the test) for good.
    #[cfg(target_os = "linux")]
    fn make_fifo(path: &Path) {
        use std::os::unix::ffi::OsStrExt as _;
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("a path without NUL");
        // SAFETY: `c_path` is a NUL-terminated path that outlives the call.
        let result = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(result, 0, "mkfifo: {}", io::Error::last_os_error());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_fifo_in_the_logs_place_is_not_opened() {
        let temp = TempDir::new("agent-files-copilot-fifo");
        let (home, log) = copilot_log(&temp);
        make_fifo(&log);
        let (cursor, outcome) = read_copilot(Some(&home), None, COPILOT_ID, MAX_READ, never);
        assert!(cursor.is_none());
        assert!(matches!(outcome, Outcome::NotAFile), "{outcome:?}");
        // A folder in its place is no log either.
        fs::remove_file(&log).expect("the FIFO removed");
        fs::create_dir(&log).expect("a folder");
        assert!(matches!(read_copilot(Some(&home), None, COPILOT_ID, MAX_READ, never).1, Outcome::NotAFile));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_fifo_in_the_rollouts_place_is_not_opened() {
        let temp = TempDir::new("agent-files-fifo");
        let sessions = temp.path().join("sessions");
        let path = write_rollout(&sessions, "2026/12/11", "");
        fs::remove_file(&path).expect("the file removed");
        make_fifo(&path);
        assert!(matches!(tail(&path), Ok(None)));
        assert!(matches!(read_codex(Some(&sessions), None, ID, never), (None, Outcome::NotAFile)));
    }

    #[test]
    fn copilots_ordinary_outcomes() {
        let temp = TempDir::new("agent-files-copilot-none");
        let (home, _) = copilot_log(&temp);
        assert!(matches!(read_copilot(None, None, COPILOT_ID, MAX_READ, never), (None, Outcome::NoHome)));
        assert!(matches!(read_copilot(Some(&home), None, COPILOT_ID, MAX_READ, never), (None, Outcome::NoFile)));
        for id in ["../x", "..", "", "a/b"] {
            assert!(matches!(read_copilot(Some(&home), None, id, MAX_READ, never), (None, Outcome::BadId)), "{id}");
        }
    }
    fn never() -> bool {
        false
    }

    #[test]
    fn a_read_stops_once_its_time_is_up() {
        let temp = TempDir::new("agent-files-time");
        let sessions = temp.path().join("sessions");
        let path = write_rollout(&sessions, "2026/12/11", C1);
        // Up before the first folder: nothing listed, nothing read.
        assert!(matches!(read_codex(Some(&sessions), None, ID, || true), (None, Outcome::TimedOut)));
        let kept = Some(path.clone());
        assert!(matches!(read_codex(Some(&sessions), kept, ID, || true), (None, Outcome::TimedOut)));
        // Up once the file is found (after the kept path's folder is
        // listed): the path is kept for next time, its tail unread.
        let mut asked = 0;
        let up_after_one = || {
            asked += 1;
            asked > 1
        };
        let (found, outcome) = read_codex(Some(&sessions), Some(path.clone()), ID, up_after_one);
        assert_eq!(found.as_deref(), Some(path.as_path()));
        assert!(matches!(outcome, Outcome::TimedOut), "{outcome:?}");
        // The same walk with time left reads it.
        assert!(matches!(read_codex(Some(&sessions), found, ID, never), (Some(_), Outcome::Found(_))));
    }

    #[test]
    fn a_newer_rollout_beside_the_kept_one_wins() {
        let temp = TempDir::new("agent-files-newer");
        let sessions = temp.path().join("sessions");
        let older = write_rollout(&sessions, "2026/12/11", "{\"type\":\"session_meta\"}\n");
        let newer = older.with_file_name(format!("rollout-2026-12-11T10-00-00-{ID}.jsonl"));
        fs::write(&newer, C1).expect("the newer rollout");
        let (found, outcome) = read_codex(Some(&sessions), Some(older), ID, never);
        assert_eq!(found.as_deref(), Some(newer.as_path()));
        assert!(matches!(outcome, Outcome::Found(_)), "{outcome:?}");
    }

    const CLAUDE_ID: &str = "8c66e1bb-6d76-4da2-8b46-bbce7ef74e35";
    const U1: &str = include_str!("../../../tests/fixtures/agent-files/claude/claude-code-2.1.341-usage.jsonl");

    /// Claude's home in `temp`, and the folder its transcripts of `cwd`
    /// go in.
    fn claude_folder(temp: &TempDir, cwd: &str) -> (PathBuf, PathBuf) {
        let home = temp.path().join(".claude");
        let dir = home.join("projects").join(claude::claude_project_folder(cwd));
        fs::create_dir_all(&dir).expect("the project folder");
        (home, dir)
    }

    fn read_claude_now(home: Option<&Path>, found: Option<PathBuf>, kept: Option<claude::Cursor>, id: &str, cwd: &str) -> ClaudeRead {
        read_claude(home, found, kept, id, cwd, MAX_READ, never)
    }

    /// `agents-usage-ledger`, decision 7: the transcript in the folder its
    /// conversation's directory names, read forward from where it stopped.
    #[test]
    fn claudes_transcript_is_read_forward_from_where_it_stopped() {
        let temp = TempDir::new("agent-files-claude");
        let cwd = "/w/my project.v2";
        let (home, dir) = claude_folder(&temp, cwd);
        let log = dir.join(format!("{CLAUDE_ID}.jsonl"));
        let mut lines = U1.lines().map(|line| format!("{line}\n"));
        append(&log, "{\"type\":\"user\",\"message\":{\"content\":\"<redacted>\"}}\n");
        let read = read_claude_now(Some(&home), None, None, CLAUDE_ID, cwd);
        assert!(matches!(read.outcome, Outcome::NoRecords), "{:?}", read.outcome);
        assert_eq!(read.path.as_deref(), Some(log.as_path()));
        append(&log, &lines.next().unwrap_or_default());
        append(&log, &lines.next().unwrap_or_default());
        let read = read_claude_now(Some(&home), read.path, read.cursor, CLAUDE_ID, cwd);
        assert_eq!(found_entry(&read.outcome)["requests"], 2);
        // The rest, appended by a continue in a new agent (U1): counted on.
        for line in lines {
            append(&log, &line);
        }
        let read = read_claude_now(Some(&home), read.path, read.cursor, CLAUDE_ID, cwd);
        assert_eq!(found_entry(&read.outcome)["requests"], 4);
        assert_eq!(found_entry(&read.outcome)["models"]["claude-opus-5-5"]["cache_read"], 120_384);
    }

    /// The transcript in a folder the rule doesn't name is found by a look
    /// through `projects/`, and kept for next time.
    #[test]
    fn claudes_transcript_in_another_folder_is_looked_for() {
        let temp = TempDir::new("agent-files-claude-look");
        let (home, _) = claude_folder(&temp, "/w/elsewhere");
        fs::create_dir_all(home.join("projects").join("unrelated")).expect("another folder");
        let (_, dir) = claude_folder(&temp, "/w/truncated-by-claude");
        let log = dir.join(format!("{CLAUDE_ID}.jsonl"));
        append(&log, U1);
        let read = read_claude_now(Some(&home), None, None, CLAUDE_ID, "/w/somewhere/else");
        assert_eq!(found_entry(&read.outcome)["requests"], 4);
        assert_eq!(read.path.as_deref(), Some(log.as_path()));
        // The kept path is tried first: no look needed, even when the time
        // is up at once.
        let again = read_claude(Some(&home), read.path, read.cursor, CLAUDE_ID, "/w/somewhere/else", MAX_READ, || true);
        assert_eq!(found_entry(&again.outcome)["requests"], 4);
        // The time up before the look: nothing found yet.
        let late = read_claude(Some(&home), None, None, CLAUDE_ID, "/w/somewhere/else", MAX_READ, || true);
        assert!(matches!(late.outcome, Outcome::TimedOut), "{:?}", late.outcome);
    }

    /// The spec's "No file", "An id that names another folder", and no
    /// home: ordinary outcomes, nothing opened outside Claude's folder.
    #[test]
    fn claudes_ordinary_outcomes() {
        let temp = TempDir::new("agent-files-claude-none");
        let (home, _) = claude_folder(&temp, "/w");
        assert!(matches!(read_claude_now(None, None, None, CLAUDE_ID, "/w").outcome, Outcome::NoHome));
        assert!(matches!(read_claude_now(Some(&home), None, None, CLAUDE_ID, "/w").outcome, Outcome::NoFile));
        // A file one folder up from `projects/` named as the id would reach.
        fs::write(home.join("other.jsonl"), U1).expect("a file outside");
        for id in ["../other", "..", "", "a/b", r"a\b", "c:x"] {
            let read = read_claude_now(Some(&home), None, None, id, "/w");
            assert!(matches!(read.outcome, Outcome::BadId), "{id}: {:?}", read.outcome);
            assert!(read.cursor.is_none() && read.path.is_none());
        }
    }

    /// The core's side: a read that found no free place starts when a
    /// file search or lookup frees one (design, Risks), not only when
    /// another read ends.
    mod places {
        use brindle_remote_protocol::holder::{self as h1, HeldSession, SessionMeta};

        use super::*;
        use crate::server::core::agents::Agent;
        use crate::server::core::sessions::Session;
        use crate::server::core::{Claim, Paths, claim};
        use crate::server::dir::tests::TempDir;
        use crate::server::event_loop::Loop;
        use crate::server::platform::listen::Identity;

        const SESSION: SessionId = 3;

        /// A core in a fresh directory with agent session [`SESSION`],
        /// whose agent's `CODEX_HOME` is relative: its files have no
        /// folder, so a read opens nothing.
        fn core_with_agent(temp: &TempDir) -> Core<Loop> {
            let paths = Paths::new(&temp.0).expect("the paths");
            let Claim::Core(lock) = claim(&paths).expect("the lock") else {
                panic!("another core holds the lock");
            };
            let ev = Loop::new().expect("the loop");
            let usage = crate::server::core::usage::Usage::open(&temp.0, None, 0);
            let mut core = Core::new(ev, temp.0.clone(), paths, lock, "test".into(), Identity::own(), usage).expect("the core");
            let held = HeldSession {
                session: SESSION,
                pid: 42,
                cols: 0,
                rows: 0,
                exit: None,
                meta: SessionMeta::default().to_value(),
                truncated: false,
                mode: h1::SpawnMode::Pipes,
            };
            let (mut session, _) = Session::adopted(7, held, Instant::now()).expect("adopted");
            let env = [("CODEX_HOME".to_owned(), "codex".to_owned())].into();
            if let Some(agent) = session.agent() {
                *agent = Agent::new("/w".into(), Vec::new()).reading(&env);
            }
            core.sessions.insert(SESSION, session);
            core
        }

        fn state(core: &mut Core<Loop>) -> &ReadState {
            let agent = core.sessions.get_mut(&SESSION).and_then(|session| session.agent());
            &agent.expect("the agent session").reads.state
        }

        #[test]
        fn a_waiting_read_starts_when_a_search_frees_a_place() {
            let temp = TempDir::new("agent-files-places");
            let mut core = core_with_agent(&temp);
            while core.finder.take_place() {}
            core.request_read(
                SESSION,
                ReadRequest {
                    source: Source::Codex,
                    session: ID.into(),
                    cwd: "/w".into(),
                },
            );
            assert!(matches!(state(&mut core), ReadState::Waiting(_)), "{:?}", state(&mut core));
            // A lookup ends: its answer goes to no client, and the read
            // takes the place it freed.
            core.finder.end_one_for_test();
            core.answer_searches();
            assert!(matches!(state(&mut core), ReadState::Running { pending: None }), "{:?}", state(&mut core));
            // The relative `CODEX_HOME` read nothing, not the core's home.
            let done = core.reader.done.recv_timeout(Duration::from_secs(10)).expect("the read ends");
            assert!(matches!(done.outcome, Outcome::NoHome), "{:?}", done.outcome);
        }

        /// `agents-usage-copilot`, decision 4: a read that is behind keeps
        /// its cursor and goes on at once, stepping nothing; one that
        /// reached the end leaves the session idle.
        #[test]
        fn a_read_behind_goes_on_at_once() {
            let temp = TempDir::new("agent-files-behind");
            let mut core = core_with_agent(&temp);
            let request = ReadRequest {
                source: Source::Copilot,
                session: COPILOT_ID.into(),
                cwd: "/w".into(),
            };
            let cursor = Kept::Copilot(copilot::Cursor::new(temp.0.join("events.jsonl")));
            let ended = |outcome, cursor| Done {
                id: SESSION,
                request: request.clone(),
                path: None,
                cursor,
                outcome,
            };
            // As a running read's place is taken.
            assert!(core.finder.take_place());
            if let Some(agent) = core.sessions.get_mut(&SESSION).and_then(|session| session.agent()) {
                agent.reads.state = ReadState::Running { pending: None };
            }
            core.reader.sender.send(ended(Outcome::Behind, Some(cursor.clone()))).expect("sent");
            core.take_reads();
            // Started again: running, the cursor moved to the worker.
            assert!(matches!(state(&mut core), ReadState::Running { pending: None }), "{:?}", state(&mut core));
            // The agent's environment names no home, so Copilot's read
            // finds none; whatever it finds, it ends.
            let done = core.reader.done.recv_timeout(Duration::from_secs(10)).expect("the read ends");
            assert_eq!(done.request, request);
            assert!(!matches!(done.outcome, Outcome::Panicked), "{:?}", done.outcome);
            // A read that found its sums leaves the session idle.
            core.reader.sender.send(ended(Outcome::NoRecords, Some(cursor))).expect("sent");
            core.take_reads();
            assert!(matches!(state(&mut core), ReadState::Idle), "{:?}", state(&mut core));
            let agent = core.sessions.get_mut(&SESSION).and_then(|session| session.agent());
            assert!(agent.is_some_and(|agent| agent.reads.cursor.is_some()), "the cursor is kept");
        }
    }
}
