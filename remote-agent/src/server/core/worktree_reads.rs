//! The core's shell for the worktrees of a session's Git repository (OpenSpec
//! change `agents-rules-joined-commands`, design decision 7): the files that
//! the pure [`worktrees`](super::worktrees) reads, the threads that read them,
//! and when.
//!
//! - **When:** a session with at least one `allow` rule is read as its rules
//!   come (at its start, at its adoption, or from a client), and whenever a
//!   tool call or a turn of it ends, which may have made a worktree or removed
//!   one. What was found is stepped in ([`Input::Worktrees`]) in place of the
//!   last list.
//! - **No request waits for a read.** It is decided by the list there is.
//! - **A thread can be held for good**, by a file server that is gone. So it
//!   has one of [`PLACES`](super::worktrees::PLACES) places that only these
//!   reads have, nothing joins it, at the core's exit or before, and it shares
//!   nothing with the core but the channel that it answers on. This is
//!   `process R8`'s stated exception.
//! - **`git` is never run.** Its `config`, which the agent can write, may name
//!   programs.
//!
//! The files are as hostile as what an agent sends: each is opened by
//! `platform::follow_links`, which is told to follow no link, opens nothing but
//! a regular file, and looks at no other computer.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use brindle_remote_protocol::SessionId;

use super::worktrees::{self, Disk, FILE, Look, TIME, TooSlow, Turns, WORKTREES};
use super::{Core, log};
use crate::acp::reduce::Input;
use crate::server::event_loop::EventLoop;
use crate::server::platform;
use crate::server::platform::follow::Stopped;

/// What reads the worktrees for a session's directory.
type ReadAll = Arc<dyn Fn(&str) -> Result<Vec<String>, TooSlow> + Send + Sync>;

/// Why a session's list stays as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Failed {
    TooSlow,
    Panicked,
    NoThread,
    Held,
}

impl Failed {
    fn words(self) -> &'static str {
        match self {
            Self::TooSlow => "took too long",
            Self::Panicked => "panicked",
            Self::NoThread => "got no thread",
            Self::Held => "is held by its disk",
        }
    }
}

/// The reads that run and are due, and the channel they answer on. Memory
/// only: a new core reads each session again as it adopts it.
pub(super) struct WorktreeReads {
    turns: Turns,
    /// When each one that runs started.
    started: BTreeMap<SessionId, Instant>,
    /// What the log said already.
    said: BTreeSet<(SessionId, Failed)>,
    read: ReadAll,
    sender: Sender<(SessionId, Result<Vec<String>, Failed>)>,
    done: Receiver<(SessionId, Result<Vec<String>, Failed>)>,
}

impl Default for WorktreeReads {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        let read = Arc::new(read);
        Self { turns: Turns::default(), started: BTreeMap::new(), said: BTreeSet::new(), read, sender, done }
    }
}

impl<L: EventLoop> Core<L> {
    /// Session `id`'s worktrees may be others than they were, or it has an
    /// `allow` rule now that it hadn't.
    pub(super) fn worktrees_may_change(&mut self, id: SessionId) {
        if self.read_for(id).is_none() {
            return;
        }
        if self.worktrees.started.get(&id).is_some_and(|started| worktrees::is_held(started.elapsed())) {
            self.say_unread(id, Failed::Held);
        }
        self.worktrees.turns.ask(id);
        self.start_worktree_reads();
    }

    /// The directory to read for session `id`, if it needs that.
    fn read_for(&self, id: SessionId) -> Option<String> {
        let acp = self.sessions.get(&id)?.agent_ref()?.acp()?;
        worktrees::are_needed(acp.transcript().rules()).then(|| acp.cwd().to_owned())
    }

    fn start_worktree_reads(&mut self) {
        while let Some(id) = self.worktrees.turns.start() {
            // It may have ended since it was asked for.
            let Some(cwd) = self.read_for(id) else {
                self.worktrees.turns.ended(id);
                continue;
            };
            let (read, sender, waker) = (self.worktrees.read.clone(), self.worktrees.sender.clone(), self.ev.waker());
            let worker = std::thread::Builder::new().name("worktrees".into()).spawn(move || {
                let found = catch_unwind(AssertUnwindSafe(|| read(&cwd)));
                let found = found.map_or(Err(Failed::Panicked), |found| found.map_err(|TooSlow| Failed::TooSlow));
                // A core that went has nothing to hear.
                if sender.send((id, found)).is_ok() {
                    let _ = waker.wake();
                }
            });
            match worker {
                Ok(_) => {
                    self.worktrees.started.insert(id, Instant::now());
                }
                Err(_) => {
                    self.worktrees.turns.ended(id);
                    self.say_unread(id, Failed::NoThread);
                }
            }
        }
    }

    /// Each turn: what the reads found is stepped in, and the next ones start.
    pub(super) fn take_worktree_reads(&mut self) {
        while let Ok((id, found)) = self.worktrees.done.try_recv() {
            self.worktrees.turns.ended(id);
            self.worktrees.started.remove(&id);
            match found {
                Ok(found) => self.worktrees_found(id, &found),
                Err(failed) => self.say_unread(id, failed),
            }
            self.start_worktree_reads();
        }
    }

    /// Session `id`'s rules go by `found` from now on. The log says when that is
    /// another list, and no path of it.
    fn worktrees_found(&mut self, id: SessionId, found: &[String]) {
        let known = |core: &Self| core.sessions.get(&id).and_then(|session| session.agent_ref()?.acp()).is_some_and(|acp| acp.worktrees() == found);
        if known(self) {
            return;
        }
        self.agent_step(id, Input::Worktrees(found));
        if known(self) {
            log!("session {id}: permission rules go by {} worktree(s) of its repository", found.len());
        }
    }

    /// Says once for each session that a read of it failed, and why.
    fn say_unread(&mut self, id: SessionId, failed: Failed) {
        let sessions = &self.sessions;
        self.worktrees.said.retain(|(id, _)| sessions.contains_key(id));
        if self.worktrees.said.insert((id, failed)) {
            log!("session {id}: reading its repository's worktrees {}; permission rules go by the last list", failed.words());
        }
    }
}

/// The worktrees for a session in `cwd`, read now, on a worker.
fn read(cwd: &str) -> Result<Vec<String>, TooSlow> {
    worktrees::worktrees(cwd, platform::PATH_STYLE, &Files { until: Instant::now() + TIME })
}

/// This host's files, until a time.
struct Files {
    until: Instant,
}

impl Files {
    fn expired(&self) -> bool {
        Instant::now() >= self.until
    }
}

impl Disk for Files {
    fn look(&self, path: &str) -> Result<Look, TooSlow> {
        /// A link leads on.
        struct Link;
        match platform::follow_links(path, |_| Err(Link), || self.expired()) {
            Ok(followed) => Ok(text(&followed.file).map_or(Look::Refused, Look::Text)),
            Err(Stopped::Missing) => Ok(Look::Missing),
            Err(Stopped::NotAFile) => Ok(Look::NotAFile),
            Err(Stopped::Refused(Link) | Stopped::Unreadable | Stopped::Network { .. }) => Ok(Look::Refused),
            Err(Stopped::TooSlow) => Err(TooSlow),
        }
    }

    fn names(&self, dir: &str) -> Result<Vec<String>, TooSlow> {
        if self.expired() {
            return Err(TooSlow);
        }
        // By its path, and not through the handle that `look` had on it, which
        // each platform would need unsafe code of its own for. A link that was
        // put in its place since gives another directory's names, and each of
        // them is opened with no link followed, so they make nothing count. On
        // Windows a link to a share would sign in there. Only a program that
        // runs beside the core right then can put one, and it could go there
        // itself.
        let entries = fs::read_dir(dir).into_iter().flatten().take(WORKTREES);
        Ok(entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).collect())
    }
}

/// What the regular file `file` holds, when this user owns it and it is a short
/// text. Git trusts no other user's repository either: in a directory that all
/// may write, such as `/tmp` or `C:\`, anybody could make one around the
/// session's.
fn text(file: &fs::File) -> io::Result<String> {
    if !platform::is_own(file)? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut text = String::new();
    file.take(FILE as u64 + 1).read_to_string(&mut text)?;
    if text.len() > FILE { Err(io::ErrorKind::FileTooLarge.into()) } else { Ok(text) }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use brindle_remote_protocol::rules::{KeptRules, RuleDecision, RuleForm};
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{Entry, PermissionOutcome};

    use super::super::rules::tests::{adopt, bare, form};
    use super::super::worktrees::PLACES;
    use super::*;
    use crate::acp::reduce::{self, AgentSession};
    use crate::server::dir::tests::TempDir;
    use crate::server::event_loop::Loop;
    use crate::test_support::capability::{Capability, skip};
    use crate::test_support::limit;

    const NONE: [PathBuf; 0] = [];

    /// A directory with no link in its own path, written as the rules see one.
    fn temp(tag: &str) -> (TempDir, PathBuf) {
        let temp = TempDir::new(tag);
        let root = temp.0.canonicalize().expect("it is there");
        let plain = root.to_str().and_then(|root| root.strip_prefix(r"\\?\")).map(PathBuf::from);
        (temp, plain.unwrap_or(root))
    }

    fn found(cwd: &Path) -> Vec<PathBuf> {
        // More than `TIME`, which a loaded machine may take.
        let files = Files { until: Instant::now() + Duration::from_secs(30) };
        let found = worktrees::worktrees(cwd.to_str().expect("a text"), platform::PATH_STYLE, &files).expect("in time");
        let mut found: Vec<PathBuf> = found.into_iter().map(PathBuf::from).collect();
        found.sort();
        found
    }

    /// `git` in `dir`, with no configuration but its own; `None` without it.
    fn git(dir: &Path, args: &[&str]) -> Option<()> {
        let mut command = Command::new("git");
        command.arg("-C").arg(dir).args(["-c", "protocol.file.allow=always"]).args(args);
        for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("GIT_")) {
            command.env_remove(name);
        }
        let nowhere = dir.join("no-config");
        command.env("GIT_CONFIG_GLOBAL", &nowhere).env("GIT_CONFIG_NOSYSTEM", "1").stdin(Stdio::null());
        let output = command.output().ok()?;
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        Some(())
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("a parent")).expect("made");
        fs::write(path, text).expect("written");
    }

    /// Git's own files, so that what the pure module's tree says of them is
    /// so. The worktrees have no commit, which needs no name of a person.
    #[test]
    fn the_worktrees_that_git_makes_are_found() {
        let (_temp, root) = temp("worktrees-git");
        let at = |name: &str| root.join(name);
        if git(&root, &["init", "-q", "w"]).is_none() {
            skip(Capability::Git, "no git on PATH: install git");
            return;
        }
        let add = |repository: &str, more: &[&str], top: &str| {
            let top = at(top);
            let all = [&["worktree", "add", "-q"], more, &["--orphan", "-b", top.file_name().and_then(|name| name.to_str()).expect("a name")]].concat();
            git(&at(repository), &[all.as_slice(), &[top.to_str().expect("a text")]].concat());
        };
        assert_eq!(found(&at("w")), [at("w")]);
        add("w", &[], "one");
        add("one", &[], "w/.claude/worktrees/two");
        fs::create_dir(at("w/src")).expect("made");
        let all = [at("one"), at("w"), at("w/.claude/worktrees/two")];
        for cwd in ["w", "w/src", "one", "w/.claude/worktrees/two"] {
            assert_eq!(found(&at(cwd)), all, "{cwd}");
        }
        // Relative names, in newer versions of Git.
        git(&at("w"), &["config", "worktree.useRelativePaths", "true"]);
        add("w", &[], "three");
        for cwd in ["w", "three"] {
            assert_eq!(found(&at(cwd)).len(), 4, "{cwd}");
        }
        // One whose directory is gone, and one that Git took away.
        fs::remove_dir_all(at("one")).expect("removed");
        git(&at("w"), &["worktree", "remove", "--force", at("three").to_str().expect("a text")]);
        assert_eq!(found(&at("w")), [at("w"), at("w/.claude/worktrees/two")]);

        git(&root, &["init", "-q", "--bare", "bare.git"]);
        add("bare.git", &[], "of-bare");
        assert_eq!(found(&at("of-bare")), [at("of-bare")]);
        git(&root, &["init", "-q", "--separate-git-dir", at("elsewhere").to_str().expect("a text"), "separate"]);
        assert_eq!(found(&at("separate")), NONE);
        assert_eq!(found(&root), NONE);
    }

    /// A repository in `root/w` with the worktree `root/v`, as Git writes it.
    fn repository(root: &Path) -> PathBuf {
        let entry = root.join("w/.git/worktrees/v");
        write(&root.join("w/.git/HEAD"), "ref: refs/heads/main\n");
        write(&entry.join("commondir"), "../..\n");
        write(&entry.join("gitdir"), &format!("{}\n", root.join("v/.git").display()));
        write(&root.join("v/.git"), &format!("gitdir: {}\n", entry.display()));
        entry
    }

    #[test]
    fn a_file_that_is_too_long_or_no_text_is_refused() {
        let (_temp, root) = temp("worktrees-odd");
        let entry = repository(&root);
        assert_eq!(found(&root.join("v")), [root.join("v"), root.join("w")]);
        for odd in [vec![b'a'; FILE + 1], b"../..\xff".to_vec(), [b"../..".as_slice(), &vec![b'\n'; FILE]].concat()] {
            fs::write(entry.join("commondir"), odd).expect("written");
            assert_eq!(found(&root.join("v")), NONE);
        }
        let (own, late) = (Files { until: Instant::now() }, entry.join("gitdir"));
        assert_eq!(own.look(late.to_str().expect("a text")), Err(TooSlow));
        assert_eq!(own.names(entry.to_str().expect("a text")), Err(TooSlow));
    }

    /// The one that a link would bring in, if it were followed, is a worktree
    /// of another repository, and both of its sides name each other.
    #[cfg(unix)]
    #[test]
    fn a_link_in_the_repository_brings_in_no_other_ones_worktrees() {
        use std::os::unix::fs::symlink;

        let (_temp, root) = temp("worktrees-links");
        let (own, other) = (root.join("own"), root.join("other"));
        repository(&own);
        let theirs = repository(&other);
        symlink(&theirs, own.join("w/.git/worktrees/x")).expect("linked");
        fs::create_dir(own.join("w/.git/worktrees/y")).expect("made");
        symlink(theirs.join("gitdir"), own.join("w/.git/worktrees/y/gitdir")).expect("linked");
        assert_eq!(found(&own.join("w")), [own.join("v"), own.join("w")]);
        // A directory of the project's that is a link to another repository's.
        symlink(other.join("w"), own.join("w/sub")).expect("linked");
        assert_eq!(found(&own.join("w/sub")), NONE);
        fs::create_dir(own.join("w/deep")).expect("made");
        for (at, to) in [(".git", other.join("w/.git")), (".git", other.join("v/.git"))] {
            let link = own.join("w/deep").join(at);
            symlink(&to, &link).expect("linked");
            assert_eq!(found(&own.join("w/deep")), NONE, "{}", to.display());
            fs::remove_file(link).expect("removed");
        }
    }

    /// An open of a pipe would wait for a writer, past every bound.
    #[cfg(unix)]
    #[test]
    fn a_pipe_in_the_place_of_a_file_is_not_opened() {
        let (_temp, root) = temp("worktrees-pipe");
        let entry = repository(&root);
        for file in [entry.join("gitdir"), root.join("v/.git"), root.join("w/.git/HEAD"), entry.join("commondir")] {
            let text = fs::read(&file).expect("read");
            fs::remove_file(&file).expect("removed");
            let made = Command::new("mkfifo").arg(&file).status().expect("mkfifo");
            assert!(made.success());
            assert!(found(&root.join("v")).is_empty(), "{}", file.display());
            fs::remove_file(&file).expect("removed");
            fs::write(&file, text).expect("written");
        }
        assert_eq!(found(&root.join("v")).len(), 2);
    }

    /// An agent session in `cwd`, in a turn, whose core went.
    fn working(cwd: &str) -> AgentSession {
        let now = Instant::now();
        let mut before = AgentSession::new(cwd.into(), "test".into(), platform::DIRECTORY_STYLE);
        reduce::greeted(&mut before, json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1"}}), now);
        let _ = reduce::step(&mut before, Input::Stdout(format!("{}\n", json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s1"}})).as_bytes()), now);
        before
    }

    fn says(core: &mut Core<Loop>, id: SessionId, message: &Value) {
        core.agent_step(id, Input::Stdout(format!("{message}\n").as_bytes()));
    }

    fn acp(core: &Core<Loop>, id: SessionId) -> &AgentSession {
        core.sessions[&id].agent_ref().and_then(|agent| agent.acp()).expect("it runs")
    }

    /// Whether a rule allowed the request to run `command`, number `n`.
    fn is_allowed(core: &mut Core<Loop>, id: SessionId, n: u32, command: &str) -> bool {
        says(core, id, &json!({"jsonrpc": "2.0", "id": n, "method": "session/request_permission", "params": {
            "sessionId": "s1",
            "toolCall": {"toolCallId": format!("c{n}"), "title": command, "kind": "execute", "rawInput": {"command": command}},
            "options": [{"optionId": "yes", "name": "Yes", "kind": "allow_once"}, {"optionId": "no", "name": "No", "kind": "reject_once"}],
        }}));
        let last = acp(core, id).transcript().entries().rev().find_map(|(_, entry)| match entry {
            Entry::Permission { outcome, .. } => Some(outcome.clone()),
            _ => None,
        });
        matches!(last, Some(Some(PermissionOutcome::Ruled { .. })))
    }

    /// Ends tool call `call` of session `id`.
    fn ends_a_call(core: &mut Core<Loop>, id: SessionId, call: &str) {
        says(core, id, &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {
            "sessionUpdate": "tool_call", "toolCallId": call, "title": "t", "kind": "edit", "status": "completed"}}}));
    }

    fn allows(when: &str) -> KeptRules {
        let rule = RuleForm { decision: RuleDecision::Allow, name: None, number: 1, when: when.into() };
        KeptRules::Whole { paused: false, rules: form(vec![rule]) }
    }

    /// A core with the sessions `of`, each in the directory `/wN` with these
    /// rules, whose reads wait at a gate: for each, its directory comes, and it
    /// goes on with what is sent back.
    fn gated(temp: &TempDir, of: &[(SessionId, KeptRules)]) -> (Core<Loop>, Receiver<(String, Sender<Found>)>) {
        let mut core = bare(temp);
        let (arrives, arrived) = mpsc::channel();
        core.worktrees.read = Arc::new(move |cwd: &str| {
            let (open, gate) = mpsc::channel::<Found>();
            arrives.send((cwd.to_owned(), open)).expect("the test listens");
            gate.recv().unwrap_or(Err(TooSlow))
        });
        for (id, rules) in of {
            adopt(&mut core, *id, &working(&format!("/w{id}")), rules.clone());
            core.agent_adopted(*id, false, b"");
        }
        (core, arrived)
    }

    type Found = Result<Vec<String>, TooSlow>;

    /// Waits for a read's answer and takes it, as the loop does when it wakes.
    fn takes(core: &mut Core<Loop>) {
        let answer = core.worktrees.done.recv_timeout(long()).expect("a read ends");
        core.worktrees.sender.send(answer).expect("the core has both ends");
        core.take_worktree_reads();
    }

    /// Far past what any step here takes: a test that fails ends.
    fn long() -> Duration {
        limit(Duration::from_secs(30))
    }

    /// Spec "No request waits for the worktrees": with both places held for
    /// good, requests are decided by the lists there are, other sessions go on,
    /// and the core exits.
    #[test]
    fn a_read_that_hangs_holds_up_nothing() {
        let temp = TempDir::new("worktrees-gate");
        let (mut core, arrived) = gated(&temp, &[(1, allows(r#"runs("make")"#)), (2, allows(r#"runs("make")"#)), (3, allows(r#"runs("ls")"#))]);
        let held: Vec<_> = (0..PLACES).map(|_| arrived.recv_timeout(long()).expect("a read starts")).collect();
        let mut read: Vec<&str> = held.iter().map(|(cwd, _)| cwd.as_str()).collect();
        read.sort_unstable();
        assert_eq!(read, ["/w1", "/w2"]);
        assert!(is_allowed(&mut core, 1, 7, "make"));
        assert!(!is_allowed(&mut core, 1, 8, "cd /v/fix && make"));
        for call in ["d1", "d2", "d3"] {
            ends_a_call(&mut core, 1, call);
            ends_a_call(&mut core, 3, call);
        }
        assert!(is_allowed(&mut core, 3, 7, "ls"));
        assert!(arrived.try_recv().is_err(), "no place is free, and one session has one read");
        core.take_worktree_reads();
        // It comes back while both are held, or this test never ends.
        core.shutdown();
        drop(held);
    }

    #[test]
    fn a_session_has_one_read_and_one_due_and_keeps_its_list_when_one_fails() {
        let temp = TempDir::new("worktrees-due");
        let (mut core, arrived) = gated(&temp, &[(1, allows(r#"runs("make")"#))]);
        let (_, open) = arrived.recv_timeout(long()).expect("as it is adopted");
        ends_a_call(&mut core, 1, "d1");
        ends_a_call(&mut core, 1, "d2");
        assert!(arrived.try_recv().is_err());
        open.send(Ok(vec!["/v/fix".into()])).expect("it waits");
        takes(&mut core);
        assert!(is_allowed(&mut core, 1, 7, "cd /v/fix && make"));
        // The one that was due. It fails, and then one panics.
        let (_, open) = arrived.recv_timeout(long()).expect("one more");
        open.send(Err(TooSlow)).expect("it waits");
        takes(&mut core);
        assert!(is_allowed(&mut core, 1, 8, "cd /v/fix && make"));
        assert!(core.worktrees.started.is_empty() && arrived.try_recv().is_err(), "no third one");
        let read = std::mem::replace(&mut core.worktrees.read, Arc::new(|_| panic!("as a test wants it")));
        ends_a_call(&mut core, 1, "d3");
        takes(&mut core);
        assert!(is_allowed(&mut core, 1, 9, "cd /v/fix && make"));
        core.worktrees.read = read;
        // And one that finds no repository any more.
        ends_a_call(&mut core, 1, "d4");
        let (_, open) = arrived.recv_timeout(long()).expect("the place is free again");
        open.send(Ok(Vec::new())).expect("it waits");
        takes(&mut core);
        assert!(!is_allowed(&mut core, 1, 10, "cd /v/fix && make"));
    }

    /// Nothing is read for a session that has no `allow` rule, until it has one.
    #[test]
    fn a_session_without_an_allow_rule_is_never_read() {
        let temp = TempDir::new("worktrees-none");
        let deny = RuleForm { decision: RuleDecision::Deny, name: None, number: 1, when: "true".into() };
        let none = KeptRules::Whole { paused: false, rules: form(Vec::new()) };
        let (mut core, arrived) = gated(&temp, &[(1, KeptRules::Whole { paused: false, rules: form(vec![deny]) }), (2, none)]);
        for id in [1, 2] {
            ends_a_call(&mut core, id, "d1");
        }
        assert!(core.worktrees.started.is_empty() && arrived.try_recv().is_err());
        let KeptRules::Whole { rules, .. } = allows("true") else { unreachable!("as it was made") };
        core.replace_rules(2, &rules);
        assert_eq!(arrived.recv_timeout(long()).expect("its first rule came").0, "/w2");
        assert_eq!(core.worktrees.started.len(), 1);
    }

    /// Git's `.git` of another user is none to Git either. Every host has such
    /// a file, and no test can make one.
    #[cfg(unix)]
    #[test]
    fn another_users_file_is_refused() {
        let own = tempfile_of_ours();
        assert!(text(&own.1).is_ok());
        let theirs = fs::File::open("/dev/null").expect("it is there");
        // Root's, who may run the tests in a container.
        let is_ours = platform::is_own(&theirs).expect("its owner");
        let refused = text(&theirs).map_err(|error| error.kind()) == Err(io::ErrorKind::PermissionDenied);
        assert_eq!(refused, !is_ours);
    }

    #[cfg(unix)]
    fn tempfile_of_ours() -> (TempDir, fs::File) {
        let (temp, root) = temp("worktrees-owner");
        write(&root.join("a"), "a");
        let file = fs::File::open(root.join("a")).expect("open");
        (temp, file)
    }
}
