//! The core's shell for git state (OpenSpec change `agents-git-status`,
//! design decisions 1, 2, 4 and 5): `GIT_STATUS` (its command checked) and
//! an agent session's finished tool call or turn ([`git::ends_work`]) go to
//! the pure [`GitWatchers`], which keeps who watches which directory, each
//! directory's schedule and the reads waiting for a place; the loop's tick
//! wakes the schedules whose trailing read is due and drops the reads no
//! one watches. A read is a worker on the core's child-process places
//! (`ChildPlaces`, `process R8`) that runs [`git::plan`] with the
//! directory's command through the platform's `run_bounded`, each command
//! at most [`git::GIT_TIME`] and [`git::MAX_GIT_OUTPUT`], under
//! `catch_unwind`, held in its own [`Trees`] so the core's exit ends it; its
//! [`GitState`] comes back on a channel with the loop's waker woken, and
//! goes to every watcher of the directory, with the `req` of a client whose
//! ask it answers.
//!
//! This shell decides nothing: it gathers the clients attached to agent
//! sessions in a directory (which `GitWatchers` can't see), starts the
//! reads `GitWatchers` gives while a place is free, and sends the answers.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client::{self, Git, GitState, ToClient};

use super::clients::error;
use super::finder::ChildKind;
use super::git::{self, GitRead, GitWatchers};
use super::policy::SessionKind;
use super::{Core, log};
use crate::server::event_loop::{EventLoop, Token};
use crate::server::platform::{self, Trees};

/// The directories watched and the reads due ([`GitWatchers`]), the trees
/// of the reads running and the channel their states come back on. Memory
/// only: a restarted core starts with none, and Brindle asks again on
/// reattach (`process R2`).
pub(super) struct GitReads {
    watchers: GitWatchers<Token>,
    trees: Trees,
    sender: Sender<(String, GitState)>,
    done: Receiver<(String, GitState)>,
}

impl Default for GitReads {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        Self { watchers: GitWatchers::default(), trees: Trees::default(), sender, done }
    }
}

impl GitReads {
    /// The core exits (`process R16`): every `git` running now is killed
    /// with its tree, one a read starts after this is killed as it starts,
    /// and the reads are dropped unanswered.
    pub(super) fn end(&self) {
        self.trees.close();
    }

    /// `client` is gone: its watches and asks with it.
    pub(super) fn forget(&mut self, client: Token) {
        self.watchers.forget(client);
    }
}

impl<L: EventLoop> Core<L> {
    /// `GIT_STATUS` from `client`: a relative or over-long path, or a
    /// command [`client::check_git_command`] refuses, is refused; otherwise
    /// the client watches the directory, its ask waits for the next read,
    /// and the directory's schedule is triggered.
    pub(super) fn client_git_status(&mut self, client: Token, status: client::GitStatus) {
        let client::GitStatus { req, dir, command } = status;
        let command = command.unwrap_or_else(|| vec![client::DEFAULT_GIT_COMMAND.to_owned()]);
        let checked = git::check_dir(&dir, platform::PATH_STYLE).and_then(|()| client::check_git_command(&command));
        if let Err(refusal) = checked {
            return self.send_client(client, error(Some(req), None, refusal));
        }
        self.git.watchers.ask(client, req, &dir, command, Instant::now());
        self.start_waiting_git_reads();
    }

    /// Agent session `id`'s agent finished a tool call or a turn: its
    /// directory is read again, when anyone watches it.
    pub(super) fn git_work_ended(&mut self, id: SessionId) {
        let Some(dir) = self.sessions.get(&id).and_then(|session| session.meta.cwd.clone()) else {
            return;
        };
        let watchers = self.git_watchers(&dir);
        self.git.watchers.work_ended(&dir, &watchers, Instant::now());
        self.start_waiting_git_reads();
    }

    /// Starts the reads waiting while a child place is free for git
    /// (`process R8`; decision 2): whoever frees a place calls this.
    pub(super) fn start_waiting_git_reads(&mut self) {
        while self.git.watchers.has_waiting() && self.children.take(ChildKind::Git) {
            let Some(GitRead { dir, command }) = self.git.watchers.next_read() else {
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
                let state = catch_unwind(AssertUnwindSafe(|| read_git(&read, &command, &env, &trees)))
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
    /// `req` of its ask the read answers.
    fn finish_git_read(&mut self, dir: String, state: GitState, now: Instant) {
        let Some(answering) = self.git.watchers.finished(&dir, now) else {
            return;
        };
        for client in self.git_watchers(&dir) {
            let req = answering.get(&client).copied();
            self.send_client(client, ToClient::Git(Git { req, dir: dir.clone(), state: state.clone() }));
        }
    }

    /// Each tick: the due trailing reads wait for a place, and the reads
    /// due for a directory no one watches are dropped.
    pub(super) fn tick_git(&mut self, now: Instant) {
        if self.git.watchers.is_idle() {
            return;
        }
        let attached: BTreeMap<String, Vec<Token>> = self.attached_by_dir();
        let dropped = self.git.watchers.tick(now, |dir| attached.get(dir).cloned().unwrap_or_default());
        for dir in dropped {
            log!("git: the read due for {dir} dropped: no client watches it");
        }
        self.start_waiting_git_reads();
    }

    /// The clients watching `dir` ([`GitWatchers::watchers`]).
    fn git_watchers(&self, dir: &str) -> BTreeSet<Token> {
        let attached = self.attached_by_dir().remove(dir).unwrap_or_default();
        self.git.watchers.watchers(dir, attached)
    }

    /// The clients attached to an agent session, by the session's
    /// directory.
    fn attached_by_dir(&self) -> BTreeMap<String, Vec<Token>> {
        let mut attached: BTreeMap<String, Vec<Token>> = BTreeMap::new();
        for session in self.sessions.values().filter(|session| session.kind() == SessionKind::Agent) {
            if let (Some(dir), Some(client)) = (session.meta.cwd.as_ref(), session.ownership.client()) {
                attached.entry(dir.clone()).or_default().push(client);
            }
        }
        attached
    }
}

/// One read of `dir`'s git state, on a worker: [`git::plan`]'s commands,
/// each run with `command`'s program and leading arguments
/// ([`git::invocation`]) through `run_bounded` in `dir` with `env`, held in
/// `trees` while it runs.
fn read_git(dir: &str, command: &[String], env: &BTreeMap<String, String>, trees: &Trees) -> GitState {
    git::plan(|step| {
        let (program, args) = git::invocation(command, step);
        platform::run_bounded(program, &args, Some(Path::new(dir)), env, git::GIT_TIME, git::MAX_GIT_OUTPUT, trees)
    })
}

// `run_bounded` reads at most this much of stderr, and a refusal's message
// is cut to the wire's bound.
const _: () = assert!(client::MAX_GIT_MESSAGE <= platform::RUN_ERRORS);
