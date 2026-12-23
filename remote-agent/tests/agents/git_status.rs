// OpenSpec change `agents-git-status`, tasks 1.2, 3.1 and 3.2: a
// directory's git state read by a real core, in temporary repositories made
// with the test machine's own `git` (never one of the user's), through a
// shim on a temporary `PATH` that counts the core's status runs and can
// hold one in flight. Linux only: the shim is a shell script, and Windows'
// paths (git's `C:/…` against the test's `C:\…`) are a Windows check.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::process::Command;

use brindle_remote_protocol::client::{GitRepo, GitState, Head, Upstream, Worktree};

use super::*;

/// The machine's `git`, or `None` (the test skips, `testing R18`).
fn real_git() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join("git")).find(|git| git.is_file())
}

/// A test's repositories, shim and core.
struct Repos {
    dir: TempDir,
    client: TestClient,
    git: PathBuf,
}

/// The variables that keep every `git` here, the test's and the core's,
/// away from the user's and the system's configuration and from any
/// repository above the test's directory.
fn hermetic(dir: &Path) -> Vec<(String, String)> {
    let config = dir.join("gitconfig");
    if !config.exists() {
        fs::write(&config, "").unwrap();
    }
    vec![
        ("GIT_CONFIG_GLOBAL".into(), config.display().to_string()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("GIT_CEILING_DIRECTORIES".into(), dir.display().to_string()),
    ]
}

/// A core whose `PATH` finds the shim `dir/bin/git` first: it adds a line
/// to `dir/status-runs` for each `status`, and while `dir/hold` exists a
/// status writes the shim's pid and a sleeping child's to `dir/pids` and
/// waits for `dir/gate` before it runs git, the read in flight. Gives
/// `None` when the machine has no `git`.
fn repos(tag: &str) -> Option<Repos> {
    let Some(git) = real_git() else {
        skip(Capability::Git, "no git on PATH: install git");
        return None;
    };
    let dir = TempDir::new(tag);
    let bin = dir.path.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let shim = format!(
        "#!/bin/sh\n\
         case \" $* \" in *\" status \"*)\n\
         echo \"$*\" >> '{root}/status-runs'\n\
         if [ -e '{root}/hold' ]; then\n\
         sleep 600 & echo $$ $! > '{root}/pids.tmp'; mv '{root}/pids.tmp' '{root}/pids'\n\
         while [ ! -e '{root}/gate' ]; do sleep 0.05; done\n\
         kill $!\n\
         fi;;\n\
         esac\n\
         exec '{git}' \"$@\"\n",
        root = dir.path.display(),
        git = git.display(),
    );
    let path = bin.join("git");
    fs::write(&path, shim).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let mut env = hermetic(&dir.path);
    env.push(("PATH".into(), format!("{}:/usr/bin:/bin", bin.display())));
    let env: Vec<(&str, &str)> = env.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
    let mut dir = dir;
    start_core(&dir.path, &env).unwrap();
    let client = TestClient::hello(&dir.path, &format!("token-{tag}"));
    dir.track(client.core_pid());
    Some(Repos { dir, client, git })
}

impl Repos {
    /// Runs the machine's `git` with `args` in `cwd`, hermetically, as the
    /// test's own steps; it must succeed.
    fn git(&self, cwd: &Path, args: &[&str]) {
        let output = self.git_output(cwd, args);
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    }

    fn git_output(&self, cwd: &Path, args: &[&str]) -> std::process::Output {
        Command::new(&self.git)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .args(["-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(cwd)
            .envs(hermetic(&self.dir.path))
            .output()
            .unwrap()
    }

    /// `dir/<name>`, made.
    fn folder(&self, name: &str) -> PathBuf {
        let path = self.dir.path.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// A repository at `dir/<name>` on `main` with `a.txt` committed, its
    /// upstream `origin/main` a bare repository beside it, and one commit
    /// more not pushed.
    fn repository(&self, name: &str) -> PathBuf {
        let origin = self.folder(&format!("{name}-origin.git"));
        self.git(&origin, &["init", "--bare", "-q"]);
        let repo = self.folder(name);
        self.git(&repo, &["init", "-q"]);
        fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
        self.git(&repo, &["add", "a.txt"]);
        self.git(&repo, &["commit", "-q", "-m", "first"]);
        self.git(&repo, &["remote", "add", "origin", &origin.display().to_string()]);
        self.git(&repo, &["push", "-q", "-u", "origin", "main"]);
        fs::write(repo.join("b.txt"), "b\n").unwrap();
        self.git(&repo, &["add", "b.txt"]);
        self.git(&repo, &["commit", "-q", "-m", "second"]);
        repo
    }

    /// How many statuses the core ran so far.
    fn status_runs(&self) -> usize {
        fs::read_to_string(self.dir.path.join("status-runs")).map(|text| text.lines().count()).unwrap_or(0)
    }

    /// Holds the core's next status in flight ([`repos`]).
    fn hold(&self) {
        fs::write(self.dir.path.join("hold"), "").unwrap();
    }

    /// Lets a held status go on.
    fn release(&self) {
        fs::write(self.dir.path.join("gate"), "").unwrap();
    }

    /// The shim's pid and its sleeping child's, once a held status runs.
    fn held_pids(&self) -> Vec<u32> {
        let pids = self.dir.path.join("pids");
        until("a status is held in flight", TIMEOUT, || {
            let text = fs::read_to_string(&pids).ok()?;
            let pids: Vec<u32> = text.split_whitespace().filter_map(|pid| pid.parse().ok()).collect();
            (pids.len() == 2).then_some(pids)
        })
    }
}

/// The repository's state in an answer.
fn repo_of(state: GitState) -> GitRepo {
    match state {
        GitState::Repo(repo) => *repo,
        other => panic!("expected a repository, got {other:?}"),
    }
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

/// Spec "A repository": the branch, its upstream one commit ahead, the
/// changes staged, unstaged and untracked, the lines against `HEAD`, and
/// the top level with nothing below it; `WELCOME` says the core reads git
/// state.
#[test]
fn git_a_repositorys_state_answers_the_ask() {
    let Some(mut repos) = repos("git-repo") else { return };
    assert!(repos.client.welcome().git, "protocol 4 offers git state");
    let repo = repos.repository("app");
    fs::write(repo.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    fs::write(repo.join("c.txt"), "c\n").unwrap();
    repos.git(&repo, &["add", "c.txt"]);
    fs::write(repo.join("new.txt"), "new\n").unwrap();

    let state = repos.client.git_status(&text(&repo)).unwrap();
    let found = repo_of(state);
    assert_eq!(found.head, Head::Branch { name: "main".into() });
    assert_eq!(found.upstream, Some(Upstream { name: "origin/main".into(), ahead: 1, behind: 0, gone: false }));
    assert_eq!((found.staged, found.unstaged, found.conflicted, found.untracked), (1, 1, 0, Some(1)));
    let lines = found.lines.expect("the lines against HEAD");
    assert_eq!((lines.added, lines.removed), (3, 1));
    assert_eq!(found.top.as_deref(), Some(text(&repo).as_str()));
    assert_eq!(found.prefix.as_deref(), Some(""));
    assert_eq!(found.worktree, None);
    assert!(!found.partial);
    assert_eq!(found.oid.map(|oid| oid.len()), Some(40));
}

/// Spec "A subdirectory": the top level, and the path below it.
#[test]
fn git_a_subdirectory_gives_its_top_level_and_the_path_below() {
    let Some(mut repos) = repos("git-subdir") else { return };
    let repo = repos.repository("app");
    let lib = repo.join("src").join("lib");
    fs::create_dir_all(&lib).unwrap();
    let found = repo_of(repos.client.git_status(&text(&lib)).unwrap());
    assert_eq!(found.top.as_deref(), Some(text(&repo).as_str()));
    assert_eq!(found.prefix.as_deref(), Some("src/lib"));
}

/// Spec "A linked worktree": its name, its path, the main worktree, and
/// its own top level.
#[test]
fn git_a_linked_worktree_is_named_with_its_main_worktree() {
    let Some(mut repos) = repos("git-worktree") else { return };
    let repo = repos.repository("app");
    let worktree = repos.dir.path.join("feature-x");
    repos.git(&repo, &["worktree", "add", "-q", "-b", "feature-x", &text(&worktree)]);
    let found = repo_of(repos.client.git_status(&text(&worktree)).unwrap());
    assert_eq!(
        found.worktree,
        Some(Worktree { name: "feature-x".into(), path: text(&worktree), main: text(&repo) })
    );
    assert_eq!(found.top.as_deref(), Some(text(&worktree).as_str()));
    assert_eq!(found.head, Head::Branch { name: "feature-x".into() });
}

/// Spec "Not a repository" and "A relative path".
#[test]
fn git_a_plain_directory_is_not_a_repository_and_a_relative_path_is_refused() {
    let Some(mut repos) = repos("git-plain") else { return };
    let plain = repos.folder("plain");
    assert_eq!(repos.client.git_status(&text(&plain)).unwrap(), GitState::NotARepo);
    let refusal = repos.client.git_status("src/app").unwrap_err();
    assert_eq!(refusal.message, "src/app isn't an absolute path");
    // A protocol 3 client is offered none, and refused one.
    let mut old = TestClient::hello_with(&repos.dir.path, "old", |hello| hello.max = 3);
    assert!(!old.welcome().git);
    assert_eq!(old.git_status(&text(&plain)).unwrap_err().message, "GIT_STATUS needs client protocol 4");
}

/// Spec "No git": a core whose `PATH` has no `git` says so.
#[test]
fn git_a_core_without_git_on_its_path_says_so() {
    let mut dir = TempDir::new("git-none");
    let empty = dir.path.join("empty-bin");
    fs::create_dir_all(&empty).unwrap();
    start_core(&dir.path, &[("PATH", &empty.display().to_string())]).unwrap();
    let mut client = TestClient::hello(&dir.path, "token-git-none");
    dir.track(client.core_pid());
    assert_eq!(client.git_status(&text(&dir.path)).unwrap(), GitState::NoGit);
}

/// Spec "The command a read runs": a `GIT_STATUS` naming `git -c
/// core.fsmonitor=false` runs each command with those words first, so a
/// repository's fsmonitor hook doesn't run, where the default command runs
/// it as any `git status` does; a program that can't be started is
/// `no_git`; a command with no program is refused.
#[test]
fn git_the_command_an_ask_names_runs_before_each_commands_arguments() {
    let Some(mut repos) = repos("git-command") else { return };
    let hook = repos.dir.path.join("fsmonitor-hook");
    let marker = repos.dir.path.join("hook-ran");
    fs::write(&hook, format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", marker.display())).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let watched = repos.repository("watched");
    let plain = repos.repository("plain");
    for repo in [&watched, &plain] {
        repos.git(repo, &["config", "core.fsmonitor", &text(&hook)]);
    }

    let req = repos.client.send_git_status_running(&text(&watched), &["git", "-c", "core.fsmonitor=false"]);
    let answer = repos.client.git_reply(req).unwrap();
    assert_eq!(repo_of(answer.state).head, Head::Branch { name: "main".into() });
    assert!(!marker.exists(), "the hook ran under core.fsmonitor=false");
    let runs = fs::read_to_string(repos.dir.path.join("status-runs")).unwrap();
    assert!(runs.starts_with("-c core.fsmonitor=false --no-optional-locks status "), "{runs}");

    repo_of(repos.client.git_status(&text(&plain)).unwrap());
    assert!(marker.exists(), "the default command runs the repository's hook");

    let missing = repos.dir.path.join("no-such-git");
    let req = repos.client.send_git_status_running(&text(&plain), &[&text(&missing)]);
    // Inside the plain directory's 5 s: answered by its trailing read.
    assert_eq!(repos.client.git_reply(req).unwrap().state, GitState::NoGit);
    let req = repos.client.send_git_status_running(&text(&plain), &[]);
    assert_eq!(repos.client.git_reply(req).unwrap_err().message, "a git command names its program first, and this one is empty");
}

/// Spec "Two clients, one directory" and the trailing read: a second
/// client's ask inside the first read's 5 s is answered by one more read,
/// which also goes, unasked, to the first client; two reads in all.
#[test]
fn git_two_clients_asking_about_one_directory_each_get_an_answer() {
    let Some(mut repos) = repos("git-two") else { return };
    let repo = repos.repository("app");
    let dir_text = text(&repo);
    let first = repo_of(repos.client.git_status(&dir_text).unwrap());
    assert_eq!(first.untracked, Some(0));
    fs::write(repo.join("new.txt"), "new\n").unwrap();
    let mut second = TestClient::hello(&repos.dir.path, "second");
    let answer = repo_of(second.git_status(&dir_text).unwrap());
    assert_eq!(answer.untracked, Some(1), "the second read saw the new file");
    let pushed = repos.client.pushed_git(&dir_text);
    assert_eq!(repo_of(pushed.state), answer, "the first client got the same read");
    assert_eq!(repos.status_runs(), 2);
}

/// A client that leaves takes its watches with it: a read due for a
/// directory no one watches any more is dropped, and never runs.
#[test]
fn git_a_read_due_for_a_directory_no_one_watches_is_dropped() {
    let Some(mut repos) = repos("git-dropped") else { return };
    let repo = repos.repository("app");
    let dir_text = text(&repo);
    let mut asker = TestClient::hello(&repos.dir.path, "asker");
    repo_of(asker.git_status(&dir_text).unwrap());
    // Inside the 5 s, the next ask waits for the trailing read; its
    // client goes before then.
    asker.send_git_status(&dir_text);
    drop(asker);
    // The core says when it drops the read, its positive marker.
    let dropped = format!("git: the read due for {dir_text} dropped: no client watches it");
    until("the core drops the read", limit(TIMEOUT), || {
        core_messages(&repos.dir).contains(&dropped).then_some(())
    });
    assert_eq!(repos.status_runs(), 1, "only the first read ran");
    // The directory is read again for the next client that asks.
    repo_of(repos.client.git_status(&dir_text).unwrap());
    assert_eq!(repos.status_runs(), 2);
}

/// Task 1.2: a core that stops with a read in flight kills `git` and what
/// it started, which outlive the worker in their own process group.
#[test]
fn git_a_core_that_stops_mid_read_leaves_no_git_behind() {
    let Some(mut repos) = repos("git-stop") else { return };
    let repo = repos.repository("app");
    repos.hold();
    repos.client.send_git_status(&text(&repo));
    let pids = repos.held_pids();
    let core = repos.client.core_pid();
    repos.client.send(client::ToCore::Stop(client::Request { req: 900 }));
    assert!(repos.client.closes());
    assert!(support::gone(core), "the core stopped");
    for pid in pids {
        assert!(support::gone(pid), "process {pid} still runs");
    }
}

/// Issue #337 (`process R8`): with both child places taken by reads whose
/// `git` never answers, one silent from its start and one flooding its
/// output, the core goes on serving: a prompt sent during a turn is taken
/// and shown queued while both still run. Each read then ends as too slow.
#[test]
fn git_reads_that_hang_or_flood_hold_up_no_prompt() {
    let Some(mut repos) = repos("git-hang") else { return };
    let root = repos.dir.path.clone();
    let stand_in = |name: &str, does: &str| {
        let path = root.join(name);
        let runs = root.join(format!("{name}-runs"));
        fs::write(&path, format!("#!/bin/sh\necho $$ >> '{}'\n{does}\n", runs.display())).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        (text(&path), runs)
    };
    let (silent, silent_runs) = stand_in("silent-git", "exec sleep 600");
    let (flood, flood_runs) = stand_in("flood-git", "exec yes");
    let (script, _first, _second) = working_agent(&repos.dir.path);
    let (id, _) = spawned(&mut repos.client, &mut repos.dir, client_agent(&script));
    repos.client.transcript_until(id, "is ready", ready);
    repos.client.prompt(id, "one").unwrap();

    let dirs = [repos.folder("a"), repos.folder("b")];
    let asks = [
        repos.client.send_git_status_running(&text(&dirs[0]), &[&silent]),
        repos.client.send_git_status_running(&text(&dirs[1]), &[&flood]),
    ];
    let started = [&silent_runs, &flood_runs].map(|runs| {
        until("a stand-in git runs", TIMEOUT, || fs::read_to_string(runs).ok()?.lines().next()?.parse::<u32>().ok())
    });
    repos.client.prompt(id, "two").unwrap();
    repos.client.transcript_until(id, "has the prompt waiting", slot_is(waiting("two")));
    let answered = repos.client.kept_git_answers();
    assert_eq!(answered, 0, "the prompt was shown queued before either read ended");

    for ask in asks {
        assert_eq!(repos.client.git_reply(ask).unwrap().state, GitState::TimedOut);
    }
    for pid in started {
        assert!(support::gone(pid), "process {pid} still runs");
    }
}

/// Task 3.2, spec "The agent's own commit": a commit while a read is in
/// flight succeeds, and a read never rewrites the index even when its
/// stat data is stale, so it never holds `index.lock`.
///
/// The first half (the index's bytes unchanged under stale stat data)
/// carries the property. The second half's commit runs while the shim
/// holds before it `exec`s git, so it never overlaps a real git process:
/// it shows a commit is not refused while a read waits, not that the two
/// never contend (review L6; a real overlap needs a slow git).
#[test]
fn git_a_commit_during_a_read_succeeds_and_a_read_leaves_the_index_alone() {
    let Some(mut repos) = repos("git-lock") else { return };
    let repo = repos.repository("app");
    // Stale stat data (the same bytes, a later mtime): a status that may
    // take the lock refreshes the index and writes it back.
    fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(60);
    fs::File::options().write(true).open(repo.join("a.txt")).unwrap().set_modified(later).unwrap();
    let index = repo.join(".git").join("index");
    let before = fs::read(&index).unwrap();
    repo_of(repos.client.git_status(&text(&repo)).unwrap());
    assert_eq!(fs::read(&index).unwrap(), before, "the read left the index as it was");

    repos.hold();
    fs::write(repo.join("c.txt"), "c\n").unwrap();
    repos.git(&repo, &["add", "c.txt"]);
    let req = repos.client.send_git_status(&text(&repo));
    repos.held_pids();
    let commit = repos.git_output(&repo, &["commit", "-q", "-m", "third"]);
    repos.release();
    assert!(commit.status.success(), "git commit: {}", String::from_utf8_lossy(&commit.stderr));
    repos.client.git_reply(req).unwrap();
}

/// A script whose agent, once prompted, finishes tool call `c1` at the
/// first gate, then `c2` and `c3` together at the second, and waits at a
/// third that never opens: its turn doesn't end.
fn working_agent(dir: &Path) -> (PathBuf, Gate, Gate) {
    let (mut script, _) = initialized(dir, "git-agent", NEITHER);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    script.step("expect session/prompt");
    let first = script.gate();
    script.step(tool_done("c1"));
    let second = script.gate();
    script.step(tool_done("c2")).step(tool_done("c3"));
    script.gate();
    (script.write(), first, second)
}

/// A `tool_call` for `call` that ends at once, completed.
fn tool_done(call: &str) -> String {
    update(json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Write a file", "kind": "edit",
        "status": "completed"}))
}

/// Spec "The core reads a directory's git state again as the agent works":
/// an agent session's finished tool call brings an unasked `GIT` to the
/// client watching its directory; two more finishing together inside the
/// next 5 s bring exactly one more read.
#[test]
fn git_an_agents_finished_tool_calls_bring_one_read_each_burst() {
    let Some(mut repos) = repos("git-agent") else { return };
    let repo = repos.repository("app");
    let dir_text = text(&repo);
    let first = repo_of(repos.client.git_status(&dir_text).unwrap());
    assert_eq!(first.untracked, Some(0));
    let (script, first_gate, second_gate) = working_agent(&repos.dir.path);
    let spawn = client::SpawnAgent { cwd: Some(dir_text.clone()), ..client_agent(&script) };
    let (id, _) = spawned(&mut repos.client, &mut repos.dir, spawn);
    repos.client.transcript_until(id, "is ready", ready);
    repos.client.prompt(id, "work").unwrap();

    fs::write(repo.join("one.txt"), "1\n").unwrap();
    first_gate.open();
    let pushed = repo_of(repos.client.pushed_git(&dir_text).state);
    assert_eq!(pushed.untracked, Some(1), "the read after c1 saw its file");
    let runs = repos.status_runs();

    fs::write(repo.join("two.txt"), "2\n").unwrap();
    second_gate.open();
    let trailing = repo_of(repos.client.pushed_git(&dir_text).state);
    assert_eq!(trailing.untracked, Some(2));
    assert_eq!(repos.status_runs(), runs + 1, "c2 and c3 together brought one read");
}
