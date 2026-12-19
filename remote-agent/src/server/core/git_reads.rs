//! The core's shell for git state (OpenSpec change `agents-git-status`,
//! design decisions 1, 2, 4 and 5): `GIT_STATUS` makes its client a
//! watcher of a directory and triggers the directory's [`GitSchedule`]; an
//! agent session's finished tool call or turn ([`git::ends_work`]) triggers
//! the schedule of its directory; the loop's tick wakes the schedules whose
//! trailing read is due. A read is a worker on the core's child-process
//! places (`ChildPlaces`, `process R8`) that runs [`git::plan`] through the
//! platform's `run_bounded`, each command at most [`git::GIT_TIME`] and
//! [`git::MAX_GIT_OUTPUT`], under `catch_unwind`, held in its own [`Trees`]
//! so the core's exit ends it; its [`GitState`] comes back on a channel
//! with the loop's waker woken, and goes to every watcher of the directory,
//! with the `req` of a client whose ask it answers.
//!
//! A directory's watchers are the clients that sent `GIT_STATUS` for it (at
//! most [`git::MAX_GIT_WATCHES`] directories a client, its oldest dropped)
//! and, among the clients that ever sent one, those attached to an agent
//! session there; a client that never asked can't read `GIT`. A read due
//! for a directory no one watches is dropped, and one running finishes
//! with its answer going to no one. It decides nothing itself.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use brindle_remote_protocol::client::{self, Git, GitState, ToClient};
use brindle_remote_protocol::{RequestId, SessionId};

use super::clients::error;
use super::finder::ChildKind;
use super::git::{self, GitSchedule, Next};
use super::policy::SessionKind;
use super::{Core, log};
use crate::server::event_loop::{EventLoop, Token};
use crate::server::platform::{self, Trees};

/// One directory's schedule and the asks its reads answer.
#[derive(Default)]
struct Watched {
    schedule: GitSchedule,
    /// The clients that asked since the last read started, with their
    /// last ask: the next read answers them.
    asked: BTreeMap<Token, RequestId>,
    /// The asks the running read answers.
    answering: BTreeMap<Token, RequestId>,
}

/// The directories watched, each client's watches, the reads waiting for
/// a child place, the trees of those running and the channel their states
/// come back on. Memory only: a restarted core starts with none, and
/// Brindle asks again on reattach (`process R2`).
pub(super) struct GitReads {
    dirs: BTreeMap<String, Watched>,
    /// Each client that sent `GIT_STATUS`, with the directories it watches,
    /// oldest first.
    watches: BTreeMap<Token, VecDeque<String>>,
    waiting: VecDeque<String>,
    trees: Trees,
    sender: Sender<(String, GitState)>,
    done: Receiver<(String, GitState)>,
}

impl Default for GitReads {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        Self {
            dirs: BTreeMap::new(),
            watches: BTreeMap::new(),
            waiting: VecDeque::new(),
            trees: Trees::default(),
            sender,
            done,
        }
    }
}

impl GitReads {
    /// The core exits (`process R16`): every `git` running now is killed
    /// with its tree, and the reads are dropped unanswered.
    pub(super) fn end(&self) {
        self.trees.kill_all();
    }

    /// `client` is gone: its watches and asks with it.
    pub(super) fn forget(&mut self, client: Token) {
        self.watches.remove(&client);
        for watched in self.dirs.values_mut() {
            watched.asked.remove(&client);
            watched.answering.remove(&client);
        }
    }

    /// Makes `client` a watcher of `dir`, its newest watch, dropping its
    /// oldest past [`git::MAX_GIT_WATCHES`].
    fn watch(&mut self, client: Token, dir: &str) {
        let watches = self.watches.entry(client).or_default();
        watches.retain(|watched| watched != dir);
        watches.push_back(dir.to_owned());
        while watches.len() > git::MAX_GIT_WATCHES {
            let Some(oldest) = watches.pop_front() else { break };
            if let Some(watched) = self.dirs.get_mut(&oldest) {
                watched.asked.remove(&client);
            }
        }
    }
}

impl<L: EventLoop> Core<L> {
    /// `GIT_STATUS` from `client`: a relative or over-long path is refused;
    /// otherwise the client watches the directory, its ask waits for the
    /// next read, and the directory's schedule is triggered.
    pub(super) fn client_git_status(&mut self, client: Token, status: client::GitStatus) {
        let client::GitStatus { req, dir } = status;
        if let Err(refusal) = git::check_dir(&dir, platform::PATH_STYLE) {
            return self.send_client(client, error(Some(req), None, refusal));
        }
        self.git.watch(client, &dir);
        self.git.dirs.entry(dir.clone()).or_default().asked.insert(client, req);
        self.trigger_git(dir, Instant::now());
    }

    /// Agent session `id`'s agent finished a tool call or a turn: its
    /// directory is read again, when anyone watches it.
    pub(super) fn git_work_ended(&mut self, id: SessionId) {
        let Some(dir) = self.sessions.get(&id).and_then(|session| session.meta.cwd.clone()) else {
            return;
        };
        if self.git_watchers(&dir).is_empty() {
            return;
        }
        self.trigger_git(dir, Instant::now());
    }

    /// A trigger of `dir`'s schedule, a read starting when it says so.
    fn trigger_git(&mut self, dir: String, now: Instant) {
        let next = self.git.dirs.entry(dir.clone()).or_default().schedule.trigger(now);
        self.follow_git(dir, next);
    }

    /// What `dir`'s schedule said: a read to start, or nothing yet (the
    /// tick wakes it; the loop's tick is the deadline a `WakeAt` names).
    fn follow_git(&mut self, dir: String, next: Next) {
        match next {
            Next::Start => {
                if let Some(watched) = self.git.dirs.get_mut(&dir) {
                    watched.answering.append(&mut watched.asked);
                }
                self.git.waiting.push_back(dir);
                self.start_waiting_git_reads();
            }
            Next::WakeAt(_) | Next::Nothing => {}
        }
    }

    /// Starts the reads waiting while a child place is free for git
    /// (`process R8`; decision 2): whoever frees a place calls this.
    pub(super) fn start_waiting_git_reads(&mut self) {
        while !self.git.waiting.is_empty() && self.children.take(ChildKind::Git) {
            let Some(dir) = self.git.waiting.pop_front() else {
                self.children.free(ChildKind::Git);
                return;
            };
            // `vars` would panic on a variable that isn't UTF-8; such a
            // variable is left out of the read's environment.
            let env = git::run_env(
                std::env::vars_os().filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?))),
            );
            let trees = self.git.trees.clone();
            let sender = self.git.sender.clone();
            let waker = self.ev.waker();
            let read = dir.clone();
            let worker = std::thread::Builder::new().name("git-reader".into()).spawn(move || {
                let state = catch_unwind(AssertUnwindSafe(|| read_git(&read, &env, &trees)))
                    .unwrap_or_else(|_| GitState::Refused { message: "the read of git's state failed".into() });
                // A core that went has nothing to answer.
                if sender.send((read, state)).is_ok() {
                    let _ = waker.wake();
                }
            });
            if let Err(failure) = worker {
                self.children.free(ChildKind::Git);
                log!("can't start a read of {dir}'s git state: {failure}");
                let state = GitState::Refused { message: format!("can't start a read of git's state: {failure}") };
                self.finish_git_read(dir, state, Instant::now());
            }
        }
    }

    /// Each turn: the reads that ended are answered, and their places go to
    /// the reads waiting for one, git's and the usage readers'.
    pub(super) fn take_git_reads(&mut self) {
        let mut ended = false;
        while let Ok((dir, state)) = self.git.done.try_recv() {
            self.children.free(ChildKind::Git);
            ended = true;
            self.finish_git_read(dir, state, Instant::now());
        }
        if ended {
            self.start_waiting_git_reads();
            self.start_waiting_reads();
        }
    }

    /// `dir`'s read ended with `state`: each watcher is sent it, with the
    /// `req` of its ask the read answers; the schedule then says whether a
    /// trailing read starts.
    fn finish_git_read(&mut self, dir: String, state: GitState, now: Instant) {
        let watchers = self.git_watchers(&dir);
        let Some(watched) = self.git.dirs.get_mut(&dir) else {
            return;
        };
        let answering = std::mem::take(&mut watched.answering);
        let next = watched.schedule.finished(now);
        for client in watchers {
            let req = answering.get(&client).copied();
            self.send_client(client, ToClient::Git(Git { req, dir: dir.clone(), state: state.clone() }));
        }
        self.follow_git(dir, next);
    }

    /// Each tick: a directory no one watches drops the read due for it and
    /// its place in the queue; a due trailing read starts; a schedule that
    /// holds nothing a fresh one wouldn't is dropped.
    pub(super) fn tick_git(&mut self, now: Instant) {
        if self.git.dirs.is_empty() {
            return;
        }
        let dirs: Vec<String> = self.git.dirs.keys().cloned().collect();
        for dir in dirs {
            let watched_by_none = self.git_watchers(&dir).is_empty();
            let Some(watched) = self.git.dirs.get_mut(&dir) else { continue };
            if watched_by_none {
                let mut dropped = watched.schedule.cancel();
                watched.asked.clear();
                watched.answering.clear();
                let before = self.git.waiting.len();
                self.git.waiting.retain(|waiting| *waiting != dir);
                if self.git.waiting.len() < before {
                    // It never started: the schedule's read is over.
                    watched.schedule.finished(now);
                    dropped = true;
                }
                if dropped {
                    log!("git: the read due for {dir} dropped: no client watches it");
                }
            }
            let next = watched.schedule.wake(now);
            self.follow_git(dir, next);
        }
        self.git
            .dirs
            .retain(|_, watched| !(watched.schedule.spent(now) && watched.asked.is_empty() && watched.answering.is_empty()));
    }

    /// The clients watching `dir`: those whose `GIT_STATUS` named it, and,
    /// among the clients that ever sent one, those attached to an agent
    /// session there.
    fn git_watchers(&self, dir: &str) -> BTreeSet<Token> {
        let mut watchers: BTreeSet<Token> = self
            .git
            .watches
            .iter()
            .filter(|(_, watches)| watches.iter().any(|watched| watched == dir))
            .map(|(&client, _)| client)
            .collect();
        watchers.extend(
            self.sessions
                .values()
                .filter(|session| session.kind() == SessionKind::Agent && session.meta.cwd.as_deref() == Some(dir))
                .filter_map(|session| session.ownership.client())
                .filter(|client| self.git.watches.contains_key(client)),
        );
        watchers
    }
}

/// One read of `dir`'s git state, on a worker: [`git::plan`]'s commands,
/// each through `run_bounded` in `dir` with `env`, held in `trees` while
/// it runs.
fn read_git(dir: &str, env: &BTreeMap<String, String>, trees: &Trees) -> GitState {
    git::plan(|command| {
        platform::run_bounded(git::GIT_PROGRAM, command.args(), Some(Path::new(dir)), env, git::GIT_TIME, git::MAX_GIT_OUTPUT, trees)
    })
}

// `run_bounded` reads at most this much of stderr, and a refusal's message
// is cut to the wire's bound.
const _: () = assert!(client::MAX_GIT_MESSAGE <= platform::RUN_ERRORS);
