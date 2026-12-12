//! The core's shell for file searches (OpenSpec change
//! `agents-file-mentions`, design decisions 2 and 5): `AGENT_FIND_FILES`
//! from the client that has an agent session attached starts a worker
//! thread that walks the session's working directory with
//! [`files::search`] and `server/platform/`'s directory reads, within
//! [`files::SEARCH_TIME`]; its outcome comes back on a channel, with the
//! loop's [`Waker`] woken, and each turn sends what finished to the client
//! that asked, if it is still connected.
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
//! at most 64 MiB a read) take the same places ([`Finder::take_place`]),
//! and wait for one when all are taken.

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
    let root = PathBuf::from(root);
    let deadline = Instant::now() + files::SEARCH_TIME;
    files::search(
        query,
        |dir| platform::files::read_dir(&below(&root, dir)),
        || Instant::now() >= deadline,
    )
    .map_err(|failure| format!("can't read the session's directory {}: {failure}", root.display()))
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

    #[test]
    fn a_relative_directory_is_joined_name_by_name() {
        let root = Path::new("/w");
        assert_eq!(below(root, ""), PathBuf::from("/w"));
        assert_eq!(below(root, "src/agent"), Path::new("/w").join("src").join("agent"));
    }
}
