//! `brindle-remote serve`, driven by test clients over the client protocol,
//! with real holders under it (task groups 4 and 5, and the takeover, linger,
//! owner and process info of `terminal-server-remote`).
//!
//! Most tests run on both platforms with the platform's own programs
//! ([`programs`]). Those that need a Unix shell, exact PTY bytes, signals
//! or `/proc` are Linux's, and Windows has its own beside them
//! ([`on_windows`]) for the same behaviour over a pseudoconsole. Its output
//! carries the console host's own escape sequences, so where Linux compares
//! a replay with the bytes a program printed, Windows compares it with what
//! an attached client saw.

#![cfg(any(target_os = "linux", windows))]

mod support;

#[cfg(unix)]
use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client::{self, ToClient};

use support::*;

/// The sessions' programs, as a Unix shell runs them.
#[cfg(unix)]
mod programs {
    use std::path::Path;

    use brindle_remote_protocol::SessionId;
    use brindle_remote_protocol::client::Spawn;

    use super::support::{TestClient, client_shell, client_spawn, reported_pid};

    /// What ends a line of input.
    pub const ENTER: &[u8] = b"\n";
    /// A program that doesn't exist, and what the error says of it.
    pub const MISSING: (&str, &str) = ("/nonexistent/brindle-no-such-program", "No such file");
    /// How many bytes [`flood`] prints.
    const FLOOD: usize = 6 * 1024 * 1024;

    /// Exits with `code`.
    pub fn exits(code: i32) -> Spawn {
        client_shell(&format!("exit {code}"))
    }

    /// Waits for a line of input, then exits with `code`.
    pub fn exits_after_a_line(code: i32) -> Spawn {
        client_shell(&format!("read x; exit {code}"))
    }

    /// Waits for a line of input.
    pub fn waits() -> Spawn {
        client_shell("read x")
    }

    /// Runs until it is ended.
    pub fn sleeps() -> Spawn {
        client_shell("sleep 1000")
    }

    /// Answers every line of input with [`echo_of`] it.
    pub fn echoer() -> Spawn {
        client_spawn("cat", &[])
    }

    /// What [`echoer`]'s session prints for the line `word`: the PTY's
    /// echo, then `cat`'s.
    pub fn echo_of(word: &str) -> Vec<u8> {
        format!("{word}\r\n{word}\r\n").into_bytes()
    }

    /// Prints a flood and exits with 0. No newlines, so the PTY passes the
    /// bytes through unchanged.
    pub fn flood(_dir: &Path) -> Spawn {
        client_shell(&format!(
            "head -c {FLOOD} /dev/zero | tr '\\0' x; exit 0"
        ))
    }

    /// Fails unless `output` is all of [`flood`]'s.
    pub fn check_flood(output: &[u8]) {
        assert!(output.iter().all(|&byte| byte == b'x'));
        assert_eq!(output.len(), FLOOD, "every byte of output");
    }

    /// Prints lines until it is ended.
    pub fn floods() -> Spawn {
        client_shell("exec yes xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx")
    }

    /// Starts a child that runs until it is ended, and waits for it.
    pub fn with_a_child() -> Spawn {
        client_shell("sleep 1000 & echo \"bg=$!.\"; wait")
    }

    /// The child of [`with_a_child`]'s program `pid`, in `session`.
    pub fn child_of(client: &mut TestClient, session: SessionId, _pid: u32) -> u32 {
        reported_pid(&client.output_until(session, b"."), "bg")
    }

    /// Sets the title `build`, prints `ready.` and waits.
    pub fn titled() -> Spawn {
        client_shell("printf '\\033]2;build\\007ready.'; exec cat")
    }

    /// The title [`titled`]'s session gets for `text`.
    pub fn title(text: &str) -> String {
        text.to_string()
    }
}

/// The sessions' programs, as `cmd.exe` runs them.
#[cfg(windows)]
mod programs {
    use std::path::Path;

    use brindle_remote_protocol::SessionId;
    use brindle_remote_protocol::client::Spawn;

    use super::support::{
        TIMEOUT, TestClient, check_lines, children_named, client_shell, client_spawn, cmd_title,
        eventually, numbered_lines,
    };

    /// What ends a line of input.
    pub const ENTER: &[u8] = b"\r";
    /// A program that doesn't exist, and what the error says of it.
    pub const MISSING: (&str, &str) = (r"C:\nonexistent\brindle-no-such-program.exe", "cannot find");
    /// How many lines [`flood`] prints: about 6 MB.
    const FLOOD_LINES: usize = 85_000;

    /// Exits with `code`.
    pub fn exits(code: i32) -> Spawn {
        client_shell(&format!("exit {code}"))
    }

    /// Waits for a line of input, then exits with `code`.
    pub fn exits_after_a_line(code: i32) -> Spawn {
        client_shell(&format!("set /p x=& exit {code}"))
    }

    /// Waits for a line of input.
    pub fn waits() -> Spawn {
        exits_after_a_line(0)
    }

    /// Runs until it is ended. It is the session's own program, not a
    /// shell's child: a program that joins a console while it closes isn't
    /// told to end, and these sessions are closed as soon as they start.
    pub fn sleeps() -> Spawn {
        client_spawn("ping.exe", &["-n", "1000", "127.0.0.1"])
    }

    /// Answers every line of input with [`echo_of`] it.
    pub fn echoer() -> Spawn {
        client_shell("for /l %i in (0,0,1) do @(set /p x=& echo got:!x!)")
    }

    /// What [`echoer`]'s session prints for the line `word`, after the
    /// console's echo of it.
    pub fn echo_of(word: &str) -> Vec<u8> {
        format!("got:{word}").into_bytes()
    }

    /// Prints a flood and exits with 0.
    pub fn flood(dir: &Path) -> Spawn {
        let file = numbered_lines(dir, FLOOD_LINES);
        client_shell(&format!("type {}& exit 0", file.display()))
    }

    /// Fails unless `output` is all of [`flood`]'s.
    pub fn check_flood(output: &[u8]) {
        check_lines(output, FLOOD_LINES);
    }

    /// Prints lines until it is ended.
    pub fn floods() -> Spawn {
        client_shell(
            "for /l %i in (0,0,1) do @echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        )
    }

    /// Starts a child that runs until it is ended, and waits for it.
    pub fn with_a_child() -> Spawn {
        client_shell("ping -t 127.0.0.1 >nul")
    }

    /// The child of [`with_a_child`]'s program `pid`.
    pub fn child_of(_client: &mut TestClient, _session: SessionId, pid: u32) -> u32 {
        let mut children = Vec::new();
        assert!(
            eventually(TIMEOUT, || {
                children = children_named(pid, "ping");
                !children.is_empty()
            }),
            "the program started no child"
        );
        children[0]
    }

    /// Sets the title `build`, prints `ready.` and waits.
    pub fn titled() -> Spawn {
        client_shell("title build& echo ready.& set /p x=")
    }

    /// The title [`titled`]'s session gets for `text`: cmd's, which is
    /// prefixed when the tests run elevated.
    pub fn title(text: &str) -> String {
        cmd_title(text)
    }
}

/// A core in a fresh directory, with a connected client.
fn core(tag: &str) -> (TempDir, TestClient) {
    let mut dir = TempDir::new(tag);
    start_core(&dir.path, &[]).unwrap();
    let client = TestClient::hello(&dir.path, &format!("token-{tag}"));
    dir.track(client.core_pid());
    (dir, client)
}

/// Sends the line `word` to an [`programs::echoer`] session and waits for
/// its answer.
fn say(client: &mut TestClient, session: SessionId, word: &str) {
    client.input(session, &[word.as_bytes(), programs::ENTER].concat());
    client.output_until(session, &programs::echo_of(word));
}

// 4.1

#[test]
fn racing_starts_leave_one_detached_core() {
    let mut dir = TempDir::new("race");
    let starts: Vec<_> = (0..2)
        .map(|_| {
            let path = dir.path.clone();
            thread::spawn(move || start_core(&path, &[]))
        })
        .collect();
    for start in starts {
        // Both starters are told a core is listening.
        start.join().unwrap().unwrap();
    }
    let client = TestClient::hello(&dir.path, "t");
    let pid = client.core_pid();
    dir.track(pid);
    assert!(
        eventually(TIMEOUT, || server_processes(&dir.path, "serve") == [pid]),
        "cores: {:?}",
        server_processes(&dir.path, "serve")
    );
    assert_ne!(parent(pid), Some(std::process::id()));

    let welcome = client.welcome.as_ref().unwrap();
    assert_eq!(welcome.protocol, brindle_remote_protocol::client::PROTOCOLS.max);
    assert_eq!(welcome.core_version, env!("CARGO_PKG_VERSION"));
    assert!(!welcome.core_build.is_empty());
    assert!(welcome.holder_protocols.is_empty(), "no holder yet");
}

#[test]
fn sessions_share_one_holder_that_is_neither_the_core_nor_the_client() {
    let (mut dir, mut client) = core("share");
    let core_pid = client.core_pid();
    let pids: Vec<u32> = (0..3)
        .map(|_| client.spawn(programs::waits()).1)
        .collect();
    let holder = parent(pids[0]).unwrap();
    dir.track(holder);
    assert!(pids.iter().all(|&pid| parent(pid) == Some(holder)));
    assert_eq!(server_processes(&dir.path, "hold"), [holder]);
    assert_eq!(dir.holder_endpoints().len(), 1);
    for pid in [core_pid, holder] {
        let parent = parent(pid);
        assert_ne!(parent, Some(std::process::id()));
        assert_ne!(parent, Some(core_pid));
    }

    // The next client hears of the holder's protocol.
    let other = TestClient::hello(&dir.path, "other");
    assert_eq!(other.welcome.as_ref().unwrap().holder_protocols, [brindle_remote_protocol::holder::PROTOCOLS.max]);
}

#[test]
fn an_unused_core_and_its_holder_exit_and_remove_their_sockets() {
    // Never used at all.
    let idle = TempDir::new("unused-idle");
    start_core(&idle.path, &[]).unwrap();
    let pid = server_processes(&idle.path, "serve")[0];
    let started = Instant::now();
    assert!(gone(pid));
    assert!(started.elapsed() >= Duration::from_secs(4));
    assert!(core_endpoint_gone(&idle.path));

    // Used, then left.
    let (dir, mut client) = core("unused");
    let core_pid = client.core_pid();
    let (session, _) = client.spawn(programs::exits_after_a_line(0));
    let holder = server_processes(&dir.path, "hold")[0];
    client.input(session, programs::ENTER);
    assert_eq!(client.exit_code(session), Some(0));
    drop(client);
    assert!(gone(holder) && gone(core_pid));
    assert!(core_endpoint_gone(&dir.path));
    assert!(dir.holder_endpoints().is_empty());
}

#[test]
fn a_new_core_adopts_the_holder_and_continues_the_session_ids() {
    let (mut dir, mut client) = core("adopt");
    let first = client.spawn(programs::waits());
    let second = client.spawn(programs::waits());
    assert_eq!((first.0, second.0), (1, 2));
    let holder = parent(first.1).unwrap();
    dir.track(holder);

    kill(client.core_pid());
    assert!(client.closes());
    assert!(gone(client.core_pid()));
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, "someone-else");
    dir.track(client.core_pid());
    let (third, pid) = client.spawn(programs::waits());
    assert_eq!(third, 3);
    assert_eq!(parent(pid), Some(holder), "the adopted holder is reused");
    assert!(alive(first.1) && alive(second.1));
    let logs = dir.logs();
    assert!(
        logs.contains("previous core Crash) with 2 session(s)"),
        "{logs}"
    );
}

// 4.2

#[cfg(unix)]
#[test]
fn a_session_gets_exactly_the_requests_environment() {
    let mut dir = TempDir::new("env");
    // Set on the core (and so its holder): the program must not see it.
    start_core(&dir.path, &[("FOO", "1")]).unwrap();
    let mut client = TestClient::hello(&dir.path, "t");
    dir.track(client.core_pid());

    let mut request = client_spawn("env", &[]);
    request.env.insert("FOO".into(), "2".into());
    request
        .env
        .insert("HOME".into(), "/nonexistent-home".into());
    request.cwd = Some("/".into());
    let expected: Vec<String> = request
        .env
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    let (session, _) = client.spawn(request);
    let (output, code) = client.output_and_exit(session);
    assert_eq!(code, Some(0));
    let mut lines: Vec<String> = String::from_utf8_lossy(&output)
        .split("\r\n")
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect();
    lines.sort();
    assert_eq!(lines, expected);
}

#[test]
fn a_missing_command_is_an_error_naming_it() {
    let (program, reason) = programs::MISSING;
    let (_dir, mut client) = core("missing");
    match client.spawn_reply(client_spawn(program, &[])) {
        ToClient::Error(error) => {
            assert!(error.session.is_none());
            assert!(
                error.message.contains(program) && error.message.contains(reason),
                "{}",
                error.message
            );
        }
        other => panic!("{other:?}"),
    }
    // The core and its holder still work.
    let (session, _) = client.spawn(programs::exits(0));
    assert_eq!(client.exit_code(session), Some(0));
}

/// A client session that prints its working directory and exits, in `cwd`,
/// required when `required`, with `home` as its home directory.
fn printing_cwd(cwd: &std::path::Path, required: bool, home: &std::path::Path) -> client::Spawn {
    #[cfg(unix)]
    let (mut spawn, home_var) = (client_shell("pwd"), "HOME");
    #[cfg(windows)]
    let (mut spawn, home_var) = (client_shell("cd"), "USERPROFILE");
    spawn.cwd = Some(cwd.display().to_string());
    spawn.cwd_required = required;
    spawn.env.insert(home_var.into(), home.display().to_string());
    spawn
}

/// `SPAWN`'s `cwd_required` (OpenSpec change `profiles-ask-directory`,
/// task 3.1; the transcripts `client-spawn-cwd-required` and
/// `client-spawn-cwd-required-missing`): a required directory that is one
/// is the program's; one that isn't is refused naming it and no session
/// starts; unrequired, a missing directory still starts the program in its
/// home directory.
#[test]
fn a_required_terminal_directory_is_used_or_refused_never_swapped_for_home() {
    let (dir, mut client) = core("required-cwd");
    let (work, home, gone) = (dir.path.join("work-here"), dir.path.join("home-here"), dir.path.join("gone-here"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let said = |output: &[u8]| String::from_utf8_lossy(output).into_owned();

    let (session, _) = client.spawn(printing_cwd(&work, true, &home));
    let (output, code) = client.output_and_exit(session);
    assert_eq!(code, Some(0));
    assert!(said(&output).contains("work-here"), "{}", said(&output));

    match client.spawn_reply(printing_cwd(&gone, true, &home)) {
        ToClient::Error(error) => {
            assert_eq!((error.session, error.message), (None, format!("{} isn't a directory here", gone.display())));
        }
        other => panic!("expected ERROR, got {other:?}"),
    }
    assert!(client.list().is_empty(), "nothing was started");

    let (session, _) = client.spawn(printing_cwd(&gone, false, &home));
    let (output, code) = client.output_and_exit(session);
    assert_eq!(code, Some(0));
    assert!(!said(&output).contains("gone-here"), "{}", said(&output));
    // On every host: the Windows holder swaps a missing directory for home
    // as the Linux one does (`platform::windows::pty::start_directory`).
    assert!(said(&output).contains("home-here"), "{}", said(&output));
}

#[test]
fn exit_statuses_reach_the_client() {
    let (_dir, mut client) = core("exit");
    let (three, _) = client.spawn(programs::exits_after_a_line(3));
    #[cfg(unix)]
    {
        let (signalled, _) = client.spawn(client_shell("kill -TERM $$"));
        assert_eq!(client.exit_code(signalled), None, "killed by a signal");
    }
    client.input(three, programs::ENTER);
    assert_eq!(client.exit_code(three), Some(3));
    // It is gone: input for it is refused.
    client.input(three, b"x");
    match client.recv() {
        ToClient::Error(error) => assert_eq!(
            (error.session, error.message.as_str()),
            (Some(three), &*format!("no session {three}"))
        ),
        other => panic!("{other:?}"),
    }
}

/// The perf run's failure: a flood, then the program's exit, read slowly by
/// the client. The holder becomes empty as soon as the program ends, so it
/// exits while the core is still busy with the flood (paused, sending
/// checkpoints). The client must still get every byte and the exit, not a
/// lost session.
#[test]
fn a_flood_and_its_exit_reach_a_slow_client() {
    let (dir, mut client) = core("flood");
    let (session, _) = client.spawn(programs::flood(&dir.path));
    let mut output = Vec::new();
    let mut since_pause = 0usize;
    let deadline = Instant::now() + Duration::from_secs(60);
    let exit = loop {
        assert!(Instant::now() < deadline, "only {} bytes arrived", output.len());
        match client.recv() {
            ToClient::Data(data) if data.session == session => {
                since_pause += data.bytes.len();
                output.extend(data.bytes);
                if since_pause >= 64 * 1024 {
                    since_pause = 0;
                    throttle(Duration::from_millis(30));
                }
            }
            ToClient::Exit(exit) if exit.session == session => break exit,
            other => panic!("after {} bytes: {other:?}", output.len()),
        }
    };
    programs::check_flood(&output);
    assert_eq!((exit.code, exit.lost), (Some(0), None), "{}", dir.logs());
    assert!(
        eventually(TIMEOUT, || dir.holder_endpoints().is_empty()),
        "the empty holder didn't exit"
    );
    let logs = dir.logs();
    assert!(!logs.contains("lost"), "{logs}");
}

#[test]
fn spawning_as_the_last_session_ends_still_works() {
    // An empty holder exits, maybe with the next SPAWN unread; the core
    // sends it to a new holder.
    let (_dir, mut client) = core("respawn");
    for round in 0..10 {
        let (session, _) = client.spawn(programs::exits(round));
        assert_eq!(client.exit_code(session), Some(round));
    }
}

#[cfg(unix)]
#[test]
fn input_resize_and_close() {
    let (dir, mut client) = core("io");
    let (session, _) = client.spawn(client_shell(
        "read line; stty size; echo \"got $line\"; read z",
    ));
    client.send(client::ToCore::Resize(client::Resize {
        session,
        cols: 100,
        rows: 30,
        cell_w: 8,
        cell_h: 16,
    }));
    client.input(session, b"hello\n");
    let output = client.output_until(session, b"got hello");
    assert!(
        contains(&output, b"30 100"),
        "{}",
        String::from_utf8_lossy(&output)
    );

    let (closed, pid) = client.spawn(client_shell("sleep 1000"));
    client.send(client::ToCore::Close(client::SessionRef {
        session: closed,
    }));
    assert_eq!(client.exit_code(closed), None);
    assert!(!alive(pid));

    // Another client can't use these sessions.
    let mut other = TestClient::hello(&dir.path, "other");
    other.input(session, b"x");
    match other.recv() {
        ToClient::Error(error) => {
            assert_eq!(error.session, Some(session));
            assert!(
                error.message.contains("isn't attached"),
                "{}",
                error.message
            );
        }
        other => panic!("{other:?}"),
    }
}

/// The size `session` is listed with.
fn listed_size(client: &mut TestClient, session: SessionId) -> (u16, u16) {
    let listed = client.list();
    let info = listed
        .iter()
        .find(|info| info.session == session)
        .expect("the session is listed");
    (info.cols, info.rows)
}

/// A `SPAWN` or a `RESIZE` past the grid limits is taken at them, so the
/// core never builds a grid of 65535 × 65535 cells, and a size within them
/// is taken as it is.
#[test]
fn a_session_spawned_at_65535_by_65535_is_listed_at_2048_by_1024() {
    let (_dir, mut client) = core("grid-limits");
    let mut spawn = programs::waits();
    (spawn.cols, spawn.rows) = (65535, 65535);
    let (session, _) = client.spawn(spawn);
    assert_eq!(listed_size(&mut client, session), (2048, 1024));

    // A `LIST` is answered after the `RESIZE` sent before it.
    let resize = |client: &mut TestClient, cols, rows| {
        client.send(client::ToCore::Resize(client::Resize {
            session,
            cols,
            rows,
            cell_w: 0,
            cell_h: 0,
        }));
    };
    resize(&mut client, 120, 40);
    assert_eq!(listed_size(&mut client, session), (120, 40));
    resize(&mut client, 65535, 3);
    assert_eq!(listed_size(&mut client, session), (2048, 3));
    resize(&mut client, 1, 65535);
    assert_eq!(listed_size(&mut client, session), (10, 1024));
}

/// The program's terminal has the size the session is listed with.
#[cfg(unix)]
#[test]
fn a_program_spawned_past_the_grid_limits_sees_the_limits() {
    let (_dir, mut client) = core("grid-limits-pty");
    let mut spawn = client_shell("stty size; read x");
    (spawn.cols, spawn.rows) = (65535, 65535);
    let (session, _) = client.spawn(spawn);
    client.output_until(session, b"1024 2048");
    assert_eq!(listed_size(&mut client, session), (2048, 1024));
}

#[cfg(unix)]
#[test]
fn a_stalled_client_doesnt_delay_another_clients_session() {
    let (dir, mut stalled) = core("stall");
    let (flood, flood_pid) = stalled.spawn(client_shell("exec yes flood"));
    // From here on it stops reading.
    let mut reader = TestClient::hello(&dir.path, "reader");
    let (echo, _) = reader.spawn(client_shell(
        "while read line; do echo \"pong $line\"; done",
    ));

    // The flood's program ends up blocked, not the core: the holder stops
    // reading its terminal once the core pauses the session.
    let holder = parent(flood_pid).unwrap();
    assert!(stays_blocked(flood_pid, holder), "the flooding program never blocked");
    let core_rss = rss_kib(stalled.core_pid());
    assert!(core_rss < 128 * 1024, "the core holds {core_rss} KiB");

    // A core the stalled client blocked would never answer a round.
    for round in 0..5 {
        reader.input(echo, format!("{round}\n").as_bytes());
        reader.output_until(echo, format!("pong {round}\r\n").as_bytes());
    }

    // Once the stalled client reads again, its session flows again: far
    // more arrives than was queued when it was paused.
    let mut received = 0usize;
    let deadline = Instant::now() + TIMEOUT;
    while received < 32 * 1024 * 1024 {
        assert!(Instant::now() < deadline, "only {received} bytes resumed");
        match stalled.recv() {
            ToClient::Data(data) if data.session == flood => received += data.bytes.len(),
            _ => {}
        }
    }
}

// 4.3

/// A sentinel for the end of a restarted core's grace period: a `kill`
/// session of a client (token `never`) that won't come back. The new core
/// hangs it up when the grace period ends, logging
/// [`Decision::OwnerGone`], and it decides for every adopted session in that
/// one pass (`end_grace`), so once the line is there the others' fate is
/// settled too. Call it before the core is killed, and keep the client
/// until then: a client that leaves earlier takes its session with it.
fn grace_sentinel(dir: &TempDir) -> (TestClient, SessionId) {
    let mut never = TestClient::hello(&dir.path, "never");
    let (sentinel, _) = never.spawn(programs::echoer());
    (never, sentinel)
}

fn detach(mut spawn: client::Spawn) -> client::Spawn {
    spawn.policy = client::Policy::Detach;
    spawn
}

/// Kills the client's core (SIGKILL, or `TerminateProcess`) and waits until
/// another core (the holders' own) accepts connections.
fn kill_core_and_wait_for_another(dir: &TempDir, client: &mut TestClient) {
    let old = client.core_pid();
    kill(old);
    assert!(client.closes());
    assert!(
        eventually(Duration::from_secs(60), || {
            server_processes(&dir.path, "serve")
                .iter()
                .any(|&pid| pid != old)
                && core_listens(&dir.path)
        }),
        "no new core: {}",
        dir.logs()
    );
}

#[test]
fn a_sigkilled_clients_kill_session_ends_with_its_children_and_detach_survives() {
    let (mut dir, mut client) = core("sigkill");
    let core_pid = client.core_pid();
    let (with_child, pid) = client.spawn(programs::with_a_child());
    let background = programs::child_of(&mut client, with_child, pid);
    let echoer = programs::echoer();
    let command = [echoer.command.clone().unwrap_or_default()]
        .into_iter()
        .chain(echoer.args.iter().cloned())
        .collect::<Vec<_>>()
        .join(" ");
    let (kept, kept_pid) = client.spawn(detach(echoer));
    dir.track(parent(pid).unwrap());

    let mut process = client.into_process();
    process.kill().unwrap();
    process.wait().unwrap();
    assert!(
        eventually(Duration::from_secs(5), || !alive(pid) && !alive(background)),
        "the kill session outlived its client"
    );
    core_logged(&dir, kept, Decision::Detached);
    assert!(alive(kept_pid), "the detach session ended with its client");
    assert!(alive(core_pid), "the core keeps the detach session");

    // Listed as detached, through the holder (LIST is task 6.2): with the
    // core gone, a test core takes the holder over and reads its list.
    kill(core_pid);
    assert!(gone(core_pid));
    let mut holder = TestCore::connect_to(&dir);
    let adopted = holder.hello(99);
    let sessions = &adopted.welcome().sessions;
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    let held = &sessions[0];
    assert_eq!((held.session, held.pid, held.exit), (kept, kept_pid, None));
    let meta = held.meta.as_object().unwrap();
    let keys: Vec<&str> = meta.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["command", "cwd", "key", "owner", "policy", "profile", "scrollback", "started"]
    );
    assert_eq!(meta["policy"], "detach");
    assert_eq!(meta["owner"], "token-sigkill");
    assert_eq!(meta["command"], command);
    assert_eq!(meta["scrollback"], 1000);
}

#[test]
fn a_detach_session_goes_back_to_its_owners_token() {
    let (dir, mut client) = core("detach");
    let (session, pid) = client.spawn(detach(programs::echoer()));
    drop(client);
    core_logged(&dir, session, Decision::Detached);
    assert!(alive(pid));

    let mut stranger = TestClient::hello(&dir.path, "stranger");
    stranger.input(session, b"x\n");
    match stranger.recv() {
        ToClient::Error(error) => assert_eq!(error.session, Some(session)),
        other => panic!("{other:?}"),
    }
    let mut owner = TestClient::hello(&dir.path, "token-detach");
    say(&mut owner, session, "back");
}

#[test]
fn a_client_back_within_the_grace_period_keeps_its_kill_sessions() {
    let mut dir = TempDir::new("grace-back");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut client = TestClient::hello(&dir.path, "back");
    let old_core = client.core_pid();
    let (session, pid) = client.spawn(programs::echoer());
    dir.track(parent(pid).unwrap());
    let (never, sentinel) = grace_sentinel(&dir);

    kill_core_and_wait_for_another(&dir, &mut client);
    drop(never);
    let mut client = TestClient::hello(&dir.path, "back");
    assert_ne!(client.core_pid(), old_core);
    say(&mut client, session, "still here");

    core_logged(&dir, sentinel, Decision::OwnerGone);
    assert!(alive(pid));
    say(&mut client, session, "later");
}

#[test]
fn kill_sessions_whose_owner_doesnt_come_back_end_after_the_grace_period() {
    let mut dir = TempDir::new("grace-gone");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut client = TestClient::hello(&dir.path, "away");
    let (_, pid) = client.spawn(programs::echoer());
    let (kept, kept_pid) = client.spawn(detach(programs::echoer()));
    dir.track(parent(pid).unwrap());

    kill_core_and_wait_for_another(&dir, &mut client);
    // Someone else's client keeps no session alive.
    let _observer = TestClient::hello(&dir.path, "someone-else");
    let adopted = Instant::now();
    assert!(alive(pid) && alive(kept_pid));
    assert!(gone(pid));
    assert!(
        adopted.elapsed() >= Duration::from_secs(8),
        "hung up after {:?}",
        adopted.elapsed()
    );
    assert!(alive(kept_pid), "a detach session waits for its owner");

    let mut owner = TestClient::hello(&dir.path, "away");
    say(&mut owner, kept, "x");
}

/// A stored meta the next core can't read whole (here an owner that isn't
/// a string, and nothing else) leaves the session detached with no owner
/// and its program running, rather than a `kill` session nobody owns, which
/// the grace period would end (`surface-swallowed-failures` 1.6).
#[test]
fn a_session_whose_meta_is_malformed_is_adopted_detached() {
    use brindle_remote_protocol::holder::{SetMeta, ToHolder};
    use brindle_remote_protocol::serde_json::json;

    let mut dir = TempDir::new("malformed-meta");
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, "first");
    let (session, pid) = client.spawn(programs::echoer());
    dir.track(parent(pid).unwrap());
    kill(client.core_pid());
    assert!(client.closes());

    // A test core stores the malformed meta in the holder.
    let mut test_core = TestCore::connect_to(&dir);
    test_core.hello(7);
    test_core.send(ToHolder::SetMeta(SetMeta {
        session,
        meta: json!({ "owner": 7 }),
    }));
    // The holder handles its core's messages in order: once the input's
    // echo is back, the meta is stored.
    test_core.input(session, &[b"stored", programs::ENTER].concat());
    test_core.output_until(session, &programs::echo_of("stored"));
    drop(test_core);

    start_core(&dir.path, &[]).unwrap();
    let mut other = TestClient::hello(&dir.path, "other");
    dir.track(other.core_pid());
    // The grace period's decision for the session is the marker: then the
    // session's fate is settled.
    let prefix = format!("session {session}: ");
    let decided = || {
        core_messages(&dir)
            .into_iter()
            .find(|line| line.starts_with(&prefix) && line.contains("its owner didn't come back"))
    };
    assert!(eventually(TIMEOUT, || decided().is_some()), "{}", dir.logs());
    assert_eq!(
        decided().unwrap(),
        format!("{prefix}detached; its owner didn't come back"),
        "{}",
        dir.logs()
    );
    let messages = core_messages(&dir);
    let repaired = format!(
        "{prefix}its stored meta is malformed (owner); adopted detached, with no owner"
    );
    assert!(messages.contains(&repaired), "{}", messages.join("\n"));
    assert!(alive(pid), "the program was ended");

    let listed = other.list();
    let info = listed
        .iter()
        .find(|info| info.session == session)
        .unwrap_or_else(|| panic!("not listed: {listed:?}"));
    assert_eq!(info.pid, pid);
    assert_eq!(info.policy, client::Policy::Detach, "{info:?}");
    assert!(!info.attached && !info.owned, "{info:?}");

    // Any client may take it: the attach replays it, and it answers.
    let (start, replay) = other.attach(session, 80, 24).unwrap();
    assert_eq!(start.pid, pid);
    assert!(!replay.is_empty());
    say(&mut other, session, "back");
}

#[test]
fn kill_and_stop_end_sessions_whatever_their_policy() {
    let (dir, mut client) = core("stop");
    let core_pid = client.core_pid();
    let (first, first_pid) = client.spawn(detach(programs::echoer()));
    client.send(client::ToCore::Kill(client::Kill {
        req: 100,
        target: client::KillTarget::Session(first),
    }));
    assert!(matches!(client.reply(100), ToClient::Ok(_)));
    client.hung_up(first);
    assert!(!alive(first_pid));

    client.send(client::ToCore::Kill(client::Kill {
        req: 101,
        target: client::KillTarget::Session(999),
    }));
    match client.reply(101) {
        ToClient::Error(error) => assert_eq!(error.message, "no session 999"),
        other => panic!("{other:?}"),
    }

    let (kept, kept_pid) = client.spawn(detach(programs::echoer()));
    let (plain, plain_pid) = client.spawn(programs::sleeps());
    let holder = parent(kept_pid).unwrap();
    client.send(client::ToCore::Stop(client::Request { req: 102 }));
    assert!(matches!(client.reply(102), ToClient::Ok(_)));
    client.hung_up(kept);
    // It doesn't read the terminal, so on Linux only the signal ends it.
    #[cfg(unix)]
    assert_eq!(client.exit_code(plain), None);
    #[cfg(windows)]
    client.hung_up(plain);
    assert!(client.closes());
    assert!(!alive(kept_pid) && !alive(plain_pid));
    assert!(gone(core_pid) && gone(holder));
    assert!(core_endpoint_gone(&dir.path));
    assert!(dir.holder_endpoints().is_empty());
}

// 5.1

#[cfg(unix)]
#[test]
fn a_cursor_position_query_gets_only_the_clients_reply() {
    let (_dir, mut client) = core("query");
    // Reads, after two seconds, everything that came back to it.
    let (session, _) = client.spawn(client_shell(
        "stty raw -echo min 0 time 20; printf 'ask\\033[6n'; sleep 2; \
         got=$(dd bs=4096 count=1 2>/dev/null | od -An -c | tr -d ' \\n'); \
         printf 'got=%s.\\r\\n' \"$got\"",
    ));
    client.output_until(session, b"ask\x1b[6n");
    client.input(session, b"\x1b[5;7R");
    let output = client.output_until(session, b".\r\n");
    let text = String::from_utf8_lossy(&output);
    assert!(text.contains("got=033[5;7R."), "{text:?}");
    assert_eq!(client.exit_code(session), Some(0));
}

/// A colour query reaches the client, and the program gets one answer:
/// the client's, since the core's emulator answers nothing (Brindle's
/// client answers OSC 10 and 11 per pane). The program reads exactly as
/// many bytes as the client's answer has and prints them, so a reply of
/// the core's, which would come first, shows in place of the client's.
/// The Windows twin is `on_windows::a_colour_query_gets_only_the_clients_reply`.
#[cfg(unix)]
#[test]
fn a_colour_query_gets_only_the_clients_reply() {
    let (_dir, mut client) = core("colour");
    let answer = b"\x1b]11;rgb:1010/1414/1818\x07";
    let (session, _) = client.spawn(client_shell(&format!(
        "stty raw -echo; printf 'ask\\033]11;?\\007'; \
         got=$(head -c {} | od -An -c | tr -d ' \\n'); printf 'got=%s.\\r\\n' \"$got\"",
        answer.len()
    )));
    client.output_until(session, b"ask\x1b]11;?\x07");
    client.input(session, answer);
    let output = client.output_until(session, b".\r\n");
    let text = String::from_utf8_lossy(&output);
    assert!(text.contains("got=033]11;rgb:1010/1414/1818\\a."), "{text:?}");
    assert_eq!(client.exit_code(session), Some(0));
}

/// What makes a session's emulator panic in a debug core.
const PANIC_MARKER: &str = "brindle-test-panic-now";

#[test]
fn a_panicking_emulator_leaves_its_session_and_the_others_running() {
    if skip_without_switch("BRINDLE_TEST_FEED_PANIC") {
        return;
    }
    let mut dir = TempDir::new("panic");
    start_core(&dir.path, &[("BRINDLE_TEST_FEED_PANIC", PANIC_MARKER)]).unwrap();
    let mut client = TestClient::hello(&dir.path, "t");
    dir.track(client.core_pid());
    let (broken, _) = client.spawn(programs::echoer());
    let (other, _) = client.spawn(programs::echoer());

    say(&mut client, broken, PANIC_MARKER);
    assert!(
        eventually(TIMEOUT, || dir.logs().contains("the emulator panicked")),
        "{}",
        dir.logs()
    );
    // Still forwarding, and not breaking again.
    say(&mut client, broken, &format!("after-{PANIC_MARKER}"));
    say(&mut client, other, "fine");
    assert_eq!(dir.logs().matches("the emulator panicked").count(), 1);

    // Its replay is just a reset; the other's is its screen. (One
    // connection's messages are handled in order, so each DETACH is.)
    client.detach(broken);
    client.detach(other);
    let (_, replay) = client.attach(broken, 80, 24).unwrap();
    assert_eq!(replay, b"\x1bc");
    let (_, replay) = client.attach(other, 80, 24).unwrap();
    assert!(contains(&replay, b"fine"));
}

/// A holder that exits before listening (the CI-only start failure seen
/// on three pull requests) tells the client why: the failure's message
/// ends with the holder's last log lines, and the harness shows every log
/// of the server directory, bounded, for the tests that wait on it.
#[test]
fn a_holder_that_exits_before_listening_says_so_with_its_log() {
    if skip_without_switch("BRINDLE_TEST_HOLDER_EXIT") {
        return;
    }
    let mut dir = TempDir::new("holder-exit");
    start_core(&dir.path, &[("BRINDLE_TEST_HOLDER_EXIT", "1")]).unwrap();
    let client = TestClient::hello(&dir.path, "t");
    dir.track(client.core_pid());
    let mut client = client;
    let ToClient::Error(failed) = client.spawn_reply(programs::echoer()) else {
        panic!("the spawn should have failed; logs:\n{}", dir.server_logs());
    };
    assert!(failed.message.contains("the holder exited before listening"), "{}", failed.message);
    assert!(
        failed.message.contains("BRINDLE_TEST_HOLDER_EXIT is set: exiting before listening"),
        "the holder's own last log line is in the failure: {}",
        failed.message
    );

    let shown = dir.server_logs();
    assert!(shown.contains("--- core.log"), "{shown}");
    assert!(shown.contains("exiting before listening"), "{shown}");
    assert!(shown.contains("the holder exited before listening"), "the core's own log: {shown}");
}

#[test]
fn a_client_refused_for_its_first_message_reads_the_error_then_the_end() {
    let (dir, mut client) = core("refuse-first");
    let opening = client::ToCore::List(client::Request { req: 1 })
        .encode()
        .unwrap();
    let answer = refused(&core_endpoint(&dir.path), &opening);
    match ToClient::decode(&answer).unwrap() {
        ToClient::Error(error) => {
            assert_eq!((error.req, error.session), (None, None));
            assert!(error.message.contains("HELLO"), "{}", error.message);
        }
        other => panic!("expected ERROR, got {other:?}"),
    }
    // The core goes on serving its other client.
    let (session, _) = client.spawn(programs::echoer());
    say(&mut client, session, "after");
}

#[test]
fn a_client_refused_for_its_versions_reads_the_error_then_the_end() {
    let (dir, mut client) = core("refuse-versions");
    let opening = client::ToCore::Hello(client::Hello {
        min: 900,
        max: 901,
        client_version: "test".into(),
        client_token: "refused".into(),
        ..Default::default()
    })
    .encode()
    .unwrap();
    let answer = refused(&core_endpoint(&dir.path), &opening);
    match ToClient::decode(&answer).unwrap() {
        ToClient::Error(error) => {
            assert!(
                error.message.contains("no common protocol version"),
                "{}",
                error.message
            );
        }
        other => panic!("expected ERROR, got {other:?}"),
    }
    let (session, _) = client.spawn(programs::echoer());
    say(&mut client, session, "after");
}

// 5.3

/// Spawns `bytes` as a detached fixture session and detaches from it.
#[cfg(unix)]
fn detached_fixture(
    dir: &TempDir,
    client: &mut TestClient,
    bytes: &[u8],
    scrollback: u32,
) -> (SessionId, u32) {
    let (session, pid) = client.spawn(fixture_spawn(dir, "fixture", bytes, scrollback));
    client.detach(session);
    (session, pid)
}

#[cfg(unix)]
#[test]
fn attaching_to_a_full_screen_session_replays_its_screen() {
    let (dir, mut client) = core("attach-full");
    let fixture = full_screen_fixture(1);
    let (session, pid) = detached_fixture(&dir, &mut client, &fixture, 1000);
    let expected = snapshot(&replayed(&fixture, 80, 24, 1000));

    let mut other = TestClient::hello(&dir.path, "other");
    let (start, screen) = other.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    assert_eq!((start.session, start.pid), (session, pid));
    let mode = *screen.term().mode();
    use brindle_term_core::alacritty_terminal::term::TermMode;
    assert!(mode.contains(TermMode::ALT_SCREEN | TermMode::MOUSE_DRAG | TermMode::SGR_MOUSE));
    assert!(!mode.contains(TermMode::SHOW_CURSOR));
    assert_eq!(screen.title().as_deref(), Some("htop-like"));
}

#[cfg(unix)]
#[test]
fn attaching_replays_the_scrollback() {
    let (dir, mut client) = core("attach-scroll");
    let lines: String = (1..=500).map(|n| format!("line {n}\r\n")).collect();
    let (session, _) = detached_fixture(&dir, &mut client, lines.as_bytes(), 1000);
    let expected = snapshot(&replayed(lines.as_bytes(), 80, 24, 1000));
    let (_, screen) = client.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    let text: Vec<String> = rows(&screen)
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect();
    let want: Vec<String> = (1..=500).map(|n| format!("line {n}")).collect();
    assert_eq!(text, want);
}

/// Three finished commands with their OSC 133 marks, then a prompt and an
/// OSC 7501 report of a working program.
fn marks_fixture() -> Vec<u8> {
    let mut fixture = Vec::new();
    for (n, exit) in [(1, 0), (2, 1), (3, 0)] {
        fixture.extend_from_slice(
            format!(
                "\x1b]133;A\x07$ \x1b]133;B\x07cmd{n}\r\n\x1b]133;C\x07output {n}\r\n\x1b]133;D;{exit}\x07"
            )
            .as_bytes(),
        );
    }
    fixture.extend_from_slice(b"\x1b]133;A\x07$ \x1b]7501;state=working:app=tests\x1b\\");
    fixture
}

#[cfg(unix)]
#[test]
fn attaching_replays_status_records_and_prompt_marks() {
    let (dir, mut client) = core("attach-marks");
    let fixture = marks_fixture();
    let (session, _) = detached_fixture(&dir, &mut client, &fixture, 1000);
    let expected = snapshot(&replayed(&fixture, 80, 24, 1000));
    let (_, screen) = client.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    use brindle_term_core::status::State;
    assert_eq!(
        screen.records().get("").map(|record| record.state),
        Some(State::Working)
    );
    let marks = screen.marks();
    assert_eq!(marks.commands().len(), 4);
    assert_eq!(marks.prompt_lines().collect::<Vec<_>>(), [0, 2, 4, 6]);
}

/// The core keeps a detached session's reported command lines (OSC 633
/// `E`) with its marks, and an attach replays them: Copy Last Command Line
/// after the attach gets `make test`.
#[cfg(unix)]
#[test]
fn attaching_replays_reported_command_lines() {
    let (dir, mut client) = core("attach-lines");
    let fixture = b"\x1b]633;A\x07$ \x1b]633;B\x07make test\r\n\x1b]633;E;make test;n0nce\x07\x1b]633;C\x07ok\r\n\
        \x1b]633;D;0\x07\x1b]633;A\x07$ \x1b]633;B\x07printf a\\x3bb\r\n\x1b]633;E;printf a\\\\x3bb\x07\x1b]633;C\x07a;b\r\n\
        \x1b]633;D;0\x07\x1b]633;A\x07$ ";
    let (session, _) = detached_fixture(&dir, &mut client, fixture, 1000);
    let expected = snapshot(&replayed(fixture, 80, 24, 1000));
    let (_, screen) = client.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    let marks = screen.marks();
    let lines: Vec<Option<&str>> = marks.commands().iter().map(|c| c.line.as_deref()).collect();
    assert_eq!(lines, [Some("make test"), Some("printf a\\x3bb"), None]);
    use brindle_term_core::shell_integration::LineSource;
    assert_eq!(
        marks.last_command_line(screen.term()),
        Some(LineSource::Reported("printf a\\x3bb".into()))
    );
}

/// The core keeps a detached session's progress (OSC 9;4) through the
/// prompt marks before it, an attach replays it, and so does a restarted
/// core: paused, keeping the 60% the program reported before.
#[cfg(unix)]
#[test]
fn attaching_replays_progress_and_so_does_a_restarted_core() {
    use brindle_term_core::progress::{Percent, Progress};
    let mut dir = TempDir::new("attach-progress");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut client = TestClient::hello(&dir.path, "first");
    // The text comes after the reports, so a screen that shows it has had
    // them.
    let fixture = b"\x1b]133;A\x07$ \x1b]133;B\x07build\r\n\x1b]133;C\x07\
        \x1b]9;4;1;60\x07\x1b]9;4;4\x1b\\paused\r\n";
    let (session, pid) = detached_fixture(&dir, &mut client, fixture, 1000);
    dir.track(parent(pid).unwrap());
    let paused = Some(Progress::Paused(Some(Percent::clamped(60))));
    let expected = snapshot(&replayed(fixture, 80, 24, 1000));
    let (_, screen) = client.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    assert_eq!(screen.progress(), paused);

    kill_core_and_wait_for_another(&dir, &mut client);
    let mut other = TestClient::hello(&dir.path, "other");
    let (start, screen) = other.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    assert_eq!(start.pid, pid);
    assert_eq!(screen.progress(), paused);
}

/// The core keeps a detached session's contexts (OSC 3008) through the
/// `ESC c` and prompt after them, and an attach replays them, as does a
/// restarted core. Once the program exits they are gone with it: the
/// client gets the `EXIT`, and an attach after it is refused rather than
/// replaying them.
#[cfg(unix)]
#[test]
fn attaching_replays_contexts_until_the_program_exits() {
    let mut dir = TempDir::new("attach-contexts");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut client = TestClient::hello(&dir.path, "first");
    // The text comes after the sequences, so a screen that shows it has
    // had them.
    let fixture = b"\x1b]3008;start=s1;type=session;user=me\x1b\\\
        \x1b]3008;start=e1;type=elevate;user=me;targetuser=root\x1b\\\
        \x1bc\x1b]133;A\x07# \x1b]3008;start=c\\x3b1;type=container;container=web\x07\
        \x1b]3008;end=c\\x3b1\x07elevated\r\n";
    let path = dir.path.join("fixture");
    fs::write(&path, fixture).unwrap();
    // It exits on the first byte it is sent.
    let mut spawn = client_shell(&format!(
        "stty raw -echo; cat '{}'; head -c 1 >/dev/null",
        path.display()
    ));
    spawn.scrollback = 1000;
    spawn.policy = client::Policy::Detach;
    let (session, pid) = client.spawn(spawn);
    client.detach(session);
    dir.track(parent(pid).unwrap());
    let expected = snapshot(&replayed(fixture, 80, 24, 1000));
    let ids = |screen: &brindle_term_core::emulator::Emulator| -> Vec<String> {
        screen.contexts().iter().map(|(id, _)| id.as_str().to_owned()).collect()
    };
    let (_, screen) = client.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    assert_eq!(ids(&screen), ["s1", "e1"]);
    let badge = screen.contexts().notable().unwrap();
    assert_eq!(badge.label(), "root");

    kill_core_and_wait_for_another(&dir, &mut client);
    let mut other = TestClient::hello(&dir.path, "other");
    let (start, screen) = other.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    assert_eq!(start.pid, pid);
    assert_eq!(ids(&screen), ["s1", "e1"]);

    other.input(session, b"x");
    other.exit_code(session);
    let mut late = TestClient::hello(&dir.path, "late");
    assert!(late.attach(session, 80, 24).is_err(), "an exited session replayed");
}

#[cfg(unix)]
#[test]
fn an_attached_session_cant_be_taken_and_the_attach_size_applies() {
    let (dir, mut owner) = core("attach-refused");
    let (session, _) = owner.spawn(detach(client_shell(
        "while read line; do stty size; done",
    )));
    let mut other = TestClient::hello(&dir.path, "other");
    let refusal = other.attach(session, 100, 30).unwrap_err();
    assert_eq!(refusal.session, Some(session));
    assert!(refusal.message.contains("attached"), "{}", refusal.message);
    assert!(
        other
            .attach(999, 80, 24)
            .unwrap_err()
            .message
            .contains("no session 999")
    );
    assert!(
        owner
            .attach(session, 80, 24)
            .unwrap_err()
            .message
            .contains("already attached")
    );

    owner.detach(session);
    // The DETACH may not have been read yet.
    let (start, _) = until("an attach after the DETACH", TIMEOUT, || {
        other.attach(session, 100, 30).ok()
    });
    assert_eq!(start.session, session);
    other.input(session, b"\n");
    other.output_until(session, b"30 100");
    // The first client no longer has it.
    owner.input(session, b"x");
    match owner.recv() {
        ToClient::Error(error) => assert!(error.message.contains("isn't attached")),
        message => panic!("{message:?}"),
    }
}

// 5.4

#[cfg(unix)]
#[test]
fn after_a_core_restart_a_full_screen_session_rebuilds_from_checkpoint_and_tail() {
    let mut dir = TempDir::new("rebuild-full");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut client = TestClient::hello(&dir.path, "first");
    let first = full_screen_fixture(1);
    let second = full_screen_fixture(2);
    fs::write(dir.path.join("second"), &second).unwrap();
    let mut spawn = fixture_spawn(&dir, "first", &first, 1000);
    // The second frame comes after a line of input.
    spawn.args[1] = format!(
        "stty raw -echo; cat '{}'; read x; cat '{}'; exec sleep 1000",
        dir.path.join("first").display(),
        dir.path.join("second").display()
    );
    let (session, pid) = client.spawn(spawn);
    dir.track(parent(pid).unwrap());
    client.output_until(session, b"frame 1\x1b[12;30H");
    // The checkpoint, of the first frame.
    client.detach(session);
    client.attach(session, 80, 24).unwrap();
    // The tail: the second frame.
    client.input(session, b"\n");
    client.output_until(session, b"frame 2\x1b[12;30H");

    kill_core_and_wait_for_another(&dir, &mut client);
    let mut other = TestClient::hello(&dir.path, "other");
    let both = [first, second].concat();
    let expected = snapshot(&replayed(&both, 80, 24, 1000));
    let (start, screen) = other.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    assert_eq!(start.pid, pid);
    assert_eq!(snapshot(&screen), expected);
    let logs = dir.logs();
    assert!(!logs.contains("truncated"), "{logs}");
}

/// Numbered, coloured lines: about `kib` KiB of them.
#[cfg(unix)]
fn lines_fixture(kib: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut n = 0;
    while out.len() < kib * 1024 {
        out.extend_from_slice(
            format!(
                "\x1b[3{}mline {n:06}\x1b[0m {}\r\n",
                n % 8,
                "-".repeat(40 + n % 30)
            )
            .as_bytes(),
        );
        n += 1;
    }
    out.extend_from_slice(b"all printed\r\n");
    out
}

#[cfg(unix)]
#[test]
fn a_session_with_more_output_than_a_tail_holds_rebuilds_exactly() {
    let mut dir = TempDir::new("rebuild-long");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut client = TestClient::hello(&dir.path, "first");
    // More than the 1 MiB tail: only checkpoints keep it exact.
    let fixture = lines_fixture(1536);
    let mut spawn = fixture_spawn(&dir, "lines", &fixture, 1000);
    spawn.args[1] = format!(
        "stty raw -echo; cat '{}'; read x; printf 'ack\\r\\n'; exec sleep 1000",
        dir.path.join("lines").display()
    );
    let (session, pid) = client.spawn(spawn);
    dir.track(parent(pid).unwrap());
    client.output_until(session, b"all printed\r\n");
    // The core takes no checkpoint while it is behind its holder, so its
    // first one comes with the end of the flood, and is only queued for
    // the holder when the client has `all printed`. This line of input is
    // queued behind it, so its answer means the holder has the checkpoint.
    client.input(session, b"\n");
    client.output_until(session, b"ack\r\n");

    kill_core_and_wait_for_another(&dir, &mut client);
    let mut other = TestClient::hello(&dir.path, "other");
    let expected = snapshot(&replayed(&[&fixture[..], b"ack\r\n"].concat(), 80, 24, 1000));
    let (_, screen) = other.attach_until(session, 1000, |screen| snapshot(screen) == expected);
    assert_eq!(snapshot(&screen), expected);
    let logs = dir.logs();
    assert!(!logs.contains("truncated"), "{logs}");
}

#[cfg(unix)]
#[test]
fn a_truncated_tail_still_gives_a_working_session() {
    let mut dir = TempDir::new("rebuild-truncated");
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, "first");
    let (session, pid) = client.spawn(detach(client_shell(
        "stty raw -echo; while read line; do \
         head -c 1500000 /dev/zero | tr '\\0' x; printf '\\r\\nEND %s\\r\\n' \"$line\"; done",
    )));
    let holder = parent(pid).unwrap();
    dir.track(holder);
    kill(client.core_pid());
    assert!(client.closes());

    // A core that never checkpoints: the tail overflows.
    let mut test_core = TestCore::connect_to(&dir);
    test_core.hello(7);
    test_core.input(session, b"one\n");
    test_core.output_until(session, b"END one\r\n");
    drop(test_core);

    start_core(&dir.path, &[]).unwrap();
    let mut other = TestClient::hello(&dir.path, "other");
    dir.track(other.core_pid());
    let (start, screen) = other.attach_until(session, 1000, |screen| {
        rows(screen).iter().any(|row| row == "END one")
    });
    assert_eq!(start.pid, pid);
    assert!(rows(&screen).iter().any(|row| row.starts_with("xxxx")));
    assert!(dir.logs().contains("tail was truncated"), "{}", dir.logs());
    other.input(session, b"two\n");
    other.output_until(session, b"END two\r\n");
}

// 5.5

#[cfg(unix)]
#[test]
fn a_client_back_after_a_core_restart_gets_its_replay_then_live_output() {
    let mut dir = TempDir::new("reconnect-replay");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut client = TestClient::hello(&dir.path, "back");
    let first = full_screen_fixture(1);
    let second = full_screen_fixture(2);
    fs::write(dir.path.join("second"), &second).unwrap();
    // A kill session, attached all along.
    let mut spawn = fixture_spawn(&dir, "first", &first, 1000);
    spawn.policy = client::Policy::Kill;
    spawn.args[1] = format!(
        "stty raw -echo; cat '{}'; read x; cat '{}'; exec sleep 1000",
        dir.path.join("first").display(),
        dir.path.join("second").display()
    );
    let (session, pid) = client.spawn(spawn);
    dir.track(parent(pid).unwrap());
    client.output_until(session, b"frame 1\x1b[12;30H");

    kill_core_and_wait_for_another(&dir, &mut client);
    let mut client = TestClient::hello(&dir.path, "back");
    let (start, replay) = client.reconnect_replay();
    assert_eq!((start.session, start.pid, start.req), (session, pid, None));
    let mut screen = replayed(&replay, 80, 24, 1000);
    assert_eq!(snapshot(&screen), snapshot(&replayed(&first, 80, 24, 1000)));

    // Live output follows the replay.
    client.input(session, b"\n");
    let live = client.output_until(session, b"frame 2\x1b[12;30H");
    screen.feed(&live);
    let both = [first, second].concat();
    assert_eq!(snapshot(&screen), snapshot(&replayed(&both, 80, 24, 1000)));
    assert!(alive(pid));
}

/// A process's resident set, in KiB.
#[cfg(unix)]
fn rss_kib(pid: u32) -> u64 {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|value| value.split_whitespace().next()?.parse().ok())
        .unwrap()
}

// terminal-server-on-close 2.1–2.4

/// Input to `session` is refused because the session isn't attached to
/// `client`: the core gave it no replay of it.
fn not_given_back(client: &mut TestClient, session: SessionId) {
    client.input(session, b"x");
    loop {
        match client.recv() {
            ToClient::Error(error) if error.session == Some(session) => return,
            ToClient::ReplayStart(start) if start.session == session => {
                panic!("session {session} was given back")
            }
            _ => {}
        }
    }
}

#[test]
fn sessions_list_their_key_title_start_and_profile_and_keys_outlive_ids() {
    let (dir, mut client) = core("keys");
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut spawn = detach(programs::titled());
    spawn.profile = Some("Shell".into());
    let reply = client.spawn_reply(spawn);
    let ToClient::Spawned(spawned) = reply else { panic!("{reply:?}") };
    assert_eq!(spawned.key.len(), 32, "{spawned:?}");
    client.output_until(spawned.session, b"ready.");
    let listed = client.list();
    let after = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let info = listed.iter().find(|s| s.session == spawned.session).unwrap();
    assert_eq!(info.key, spawned.key);
    assert_eq!(info.title, programs::title("build"));
    assert_eq!(info.profile.as_deref(), Some("Shell"));
    assert!(
        before <= info.started && info.started <= after,
        "started {} outside {before}..={after}: {info:?}",
        info.started
    );

    // A fresh server starts its ids over; the key tells the sessions apart.
    client.send(client::ToCore::Stop(client::Request { req: 900 }));
    assert!(matches!(client.reply(900), ToClient::Ok(_)));
    assert!(client.closes());
    start_core(&dir.path, &[]).unwrap();
    let mut again = TestClient::hello(&dir.path, "token-keys");
    let reply = again.spawn_reply(detach(programs::echoer()));
    let ToClient::Spawned(second) = reply else { panic!("{reply:?}") };
    assert_eq!(second.session, spawned.session);
    assert_ne!(second.key, spawned.key);
    again.send(client::ToCore::Stop(client::Request { req: 901 }));
    assert!(matches!(again.reply(901), ToClient::Ok(_)));
}

#[test]
fn an_explicit_detach_keeps_a_kill_session_and_clears_its_owner() {
    let (dir, mut client) = core("explicit-detach");
    let (session, pid) = client.spawn(programs::echoer());
    client.detach(session);
    let listed = client.list();
    let info = listed.iter().find(|s| s.session == session).unwrap();
    assert_eq!((info.attached, info.policy), (false, client::Policy::Detach));
    drop(client);
    // The core applies the close policies as it logs the departure.
    left(&dir, 1);
    assert!(alive(pid), "the detached kill session ended with its client");

    // Its old client gets nothing back; anyone may attach it.
    let mut back = TestClient::hello(&dir.path, "token-explicit-detach");
    not_given_back(&mut back, session);
    let mut other = TestClient::hello(&dir.path, "other");
    other.attach(session, 80, 24).unwrap();
}

use brindle_remote_protocol::serde_json;

fn layout_of(client: &mut TestClient, session: SessionId) -> Option<serde_json::Value> {
    let listed = client.list();
    listed
        .iter()
        .find(|s| s.session == session)
        .expect("the session is listed")
        .layout
        .clone()
}

fn tab_layout(keys: &[&str]) -> serde_json::Value {
    serde_json::json!({"v": 1, "quit": "q", "index": 0, "keys": keys})
}

/// A layout given with `DETACH` is listed while the session stays
/// detached; a `DETACH` without one (an older client's) lists none.
#[test]
fn a_detach_keeps_its_layout_for_the_list() {
    let (_dir, mut a) = core("layout-listed");
    let (laid_out, _) = a.spawn(detach(programs::echoer()));
    let (plain, _) = a.spawn(detach(programs::echoer()));
    let layout = tab_layout(&["one", "two"]);
    a.detach_with(laid_out, Some(layout.clone()));
    a.detach(plain);
    assert_eq!(layout_of(&mut a, laid_out), Some(layout));
    assert_eq!(layout_of(&mut a, plain), None);
}

/// The layout is in the holder's meta: a new core lists it too.
#[test]
fn a_layout_survives_a_core_restart() {
    let mut dir = TempDir::new("layout-restart");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut a = TestClient::hello(&dir.path, "a");
    let (session, pid) = a.spawn(detach(programs::echoer()));
    dir.track(parent(pid).unwrap());
    let layout = tab_layout(&["kept"]);
    a.detach_with(session, Some(layout.clone()));
    assert_eq!(layout_of(&mut a, session), Some(layout.clone()));

    kill_core_and_wait_for_another(&dir, &mut a);
    let mut b = TestClient::hello(&dir.path, "b");
    assert_eq!(layout_of(&mut b, session), Some(layout));
}

/// Attaching drops the layout, in this core and in the holder: a later
/// detach without one, and the next core, list none.
#[test]
fn an_attach_drops_the_layout() {
    let mut dir = TempDir::new("layout-attach");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut a = TestClient::hello(&dir.path, "a");
    let (session, pid) = a.spawn(detach(programs::echoer()));
    dir.track(parent(pid).unwrap());
    a.detach_with(session, Some(tab_layout(&["gone"])));
    let mut b = TestClient::hello(&dir.path, "b");
    b.attach(session, 80, 24).unwrap();
    assert_eq!(layout_of(&mut a, session), None, "listed while attached");
    b.detach(session);
    assert_eq!(layout_of(&mut a, session), None);

    kill_core_and_wait_for_another(&dir, &mut a);
    let mut c = TestClient::hello(&dir.path, "c");
    assert_eq!(layout_of(&mut c, session), None, "the holder kept it");
}

/// A layout over 64 KiB isn't kept, but the detach still applies.
#[test]
fn an_oversized_layout_is_dropped_and_the_detach_applies() {
    let (_dir, mut a) = core("layout-oversized");
    let (session, _) = a.spawn(programs::echoer());
    let big = serde_json::json!({"v": 1, "pad": "x".repeat(client::MAX_LAYOUT)});
    a.detach_with(session, Some(big));
    let listed = a.list();
    let info = listed.iter().find(|s| s.session == session).unwrap();
    assert_eq!(
        (info.attached, info.policy, info.layout.clone()),
        (false, client::Policy::Detach, None)
    );
}


/// The attached client's latest `SET_LAYOUT` is what a client that ended
/// without detaching leaves, and it survives a core restart.
#[test]
fn the_latest_set_layout_outlives_its_client_and_the_core() {
    let mut dir = TempDir::new("layout-live");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut a = TestClient::hello(&dir.path, "a");
    let (session, pid) = a.spawn(detach(programs::echoer()));
    dir.track(parent(pid).unwrap());
    a.set_layout(session, Some(tab_layout(&["first"])));
    a.set_layout(session, Some(tab_layout(&["second"])));
    // Killed: no DETACH. A `list` from A itself orders it after the sets.
    a.list();
    drop(a);
    let mut b = TestClient::hello(&dir.path, "b");
    assert!(
        eventually(TIMEOUT, || b.list().iter().any(|s| s.session == session && !s.attached)),
        "A's session never lost its client"
    );
    assert_eq!(layout_of(&mut b, session), Some(tab_layout(&["second"])));

    kill_core_and_wait_for_another(&dir, &mut b);
    let mut c = TestClient::hello(&dir.path, "c");
    assert_eq!(layout_of(&mut c, session), Some(tab_layout(&["second"])));
}

/// `SET_LAYOUT` is refused from a client that doesn't have the session
/// attached, and on a connection below protocol 3; neither changes it.
#[test]
fn set_layout_is_refused_from_others_and_below_protocol_3() {
    let (dir, mut a) = core("layout-refused");
    let (session, _) = a.spawn(detach(programs::echoer()));
    a.set_layout(session, Some(tab_layout(&["mine"])));
    let mut other = TestClient::hello(&dir.path, "other");
    other.set_layout(session, Some(tab_layout(&["theirs"])));
    match other.recv() {
        ToClient::Error(e) => {
            assert_eq!(e.session, Some(session));
            assert!(e.message.contains("isn't attached"), "{}", e.message);
        }
        reply => panic!("not refused: {reply:?}"),
    }
    let mut old = TestClient::hello_with(&dir.path, "old", |hello| hello.max = 2);
    old.set_layout(session, None);
    match old.recv() {
        ToClient::Error(e) => assert!(e.message.contains("protocol 3"), "{}", e.message),
        reply => panic!("not refused: {reply:?}"),
    }
    a.detach(session);
    // The DETACH without one clears it; before that, it was A's.
    assert_eq!(layout_of(&mut a, session), None);
    let mut b = TestClient::hello(&dir.path, "b");
    b.attach(session, 80, 24).unwrap();
    b.set_layout(session, Some(tab_layout(&["b"])));
    b.detach_with(session, Some(tab_layout(&["b", "detached"])));
    assert_eq!(layout_of(&mut b, session), Some(tab_layout(&["b", "detached"])));
}

#[test]
fn owner_and_policy_changes_survive_a_core_restart() {
    let mut dir = TempDir::new("set-meta-restart");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut a = TestClient::hello(&dir.path, "a");
    let (left, left_pid) = a.spawn(programs::echoer());
    let (taken, _) = a.spawn(detach(programs::echoer()));
    dir.track(parent(left_pid).unwrap());
    a.detach(left);
    a.detach(taken);
    let mut b = TestClient::hello(&dir.path, "b");
    b.attach(taken, 80, 24).unwrap();
    let (never, sentinel) = grace_sentinel(&dir);

    kill_core_and_wait_for_another(&dir, &mut a);
    assert!(b.closes());
    drop(never);
    // Past the grace period: `left` was `kill` at spawn, and only its
    // stored policy (now `detach`) keeps it running.
    core_logged(&dir, sentinel, Decision::OwnerGone);
    assert!(alive(left_pid), "the detached kill session ended after the restart");

    let mut a = TestClient::hello(&dir.path, "a");
    not_given_back(&mut a, left);
    not_given_back(&mut a, taken);
    let listed = a.list();
    let info = listed.iter().find(|s| s.session == left).unwrap();
    assert_eq!((info.attached, info.policy), (false, client::Policy::Detach));

    let mut b = TestClient::hello(&dir.path, "b");
    let (start, _) = b.reconnect_replay();
    assert_eq!(start.session, taken);
}

#[test]
fn an_attach_holds_when_the_core_is_killed_as_its_replay_starts() {
    let mut dir = TempDir::new("attach-kill");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut a = TestClient::hello(&dir.path, "a");
    let (session, pid) = a.spawn(detach(programs::echoer()));
    dir.track(parent(pid).unwrap());
    // A goes without detaching, so the session is still A's, in the holder
    // too: a core that forgot B's attach would give it back to A.
    drop(a);
    let mut b = TestClient::hello(&dir.path, "b");
    assert!(
        eventually(TIMEOUT, || {
            b.list().iter().any(|s| s.session == session && !s.attached)
        }),
        "A's session never lost its client"
    );

    // Killed on REPLAY_START, without reading any further.
    const REQ: brindle_remote_protocol::RequestId = 1 << 32;
    b.send(client::ToCore::Attach(client::Attach {
        req: REQ,
        session,
        cols: 80,
        rows: 24,
        page: None,
    }));
    loop {
        match b.recv() {
            ToClient::ReplayStart(start) if start.req == Some(REQ) => break,
            ToClient::Error(error) => panic!("attach refused: {}", error.message),
            _ => {}
        }
    }
    kill_core_and_wait_for_another(&dir, &mut b);

    let mut a = TestClient::hello(&dir.path, "a");
    not_given_back(&mut a, session);
    let mut b = TestClient::hello(&dir.path, "b");
    let (start, _) = b.reconnect_replay();
    assert_eq!((start.session, start.pid), (session, pid));
    // A still doesn't have it, now that B does.
    not_given_back(&mut a, session);
    say(&mut b, session, "mine");
}

#[test]
fn an_attaching_client_owns_the_session_and_its_policy_applies_when_it_goes() {
    let mut dir = TempDir::new("attach-owner");
    start_core(&dir.path, &[SUPERVISED]).unwrap();
    let mut a = TestClient::hello(&dir.path, "a");
    let (session, pid) = a.spawn(programs::echoer());
    dir.track(parent(pid).unwrap());
    // After a core restart the kill session waits for its owner; B takes it.
    kill_core_and_wait_for_another(&dir, &mut a);
    let mut b = TestClient::hello(&dir.path, "b");
    b.attach(session, 80, 24).unwrap();
    drop(b);
    assert!(
        eventually(Duration::from_secs(5), || !alive(pid)),
        "the kill session outlived the client that attached it"
    );
}

// terminal-server-remote 3.1–3.4

#[test]
fn a_connection_with_a_connected_clients_token_takes_its_sessions_over() {
    let (dir, mut first) = core("takeover");
    let (killed, killed_pid) = first.spawn(programs::echoer());
    let (kept, kept_pid) = first.spawn(detach(programs::echoer()));
    say(&mut first, killed, "first");
    say(&mut first, kept, "first");

    // The first connection stays open, as a link that died silently
    // leaves it, when the client connects again.
    let mut second = TestClient::hello(&dir.path, "token-takeover");
    let mut replayed: Vec<(SessionId, u32)> = (0..2)
        .map(|_| {
            let (start, _) = second.reconnect_replay();
            (start.session, start.pid)
        })
        .collect();
    replayed.sort_unstable();
    assert_eq!(replayed, [(killed, killed_pid), (kept, kept_pid)]);
    assert!(first.closes(), "the replaced connection stayed open");

    // No close policy applied: the kill session runs on, as the second's.
    // The take-over closed the first connection in the handler that logged
    // it, so nothing about it is pending.
    assert!(alive(killed_pid) && alive(kept_pid));
    say(&mut second, killed, "second");
    say(&mut second, kept, "second");
    let logs = dir.logs();
    assert!(logs.contains("which it replaces"), "{logs}");
}

/// A client whose `kill` sessions wait `secs` for it to come back.
fn lingering(dir: &TempDir, token: &str, secs: u32) -> TestClient {
    TestClient::hello_with(&dir.path, token, |hello| hello.linger_secs = secs)
}

#[test]
fn a_lingering_clients_kill_session_is_given_back_when_it_returns_in_time() {
    let mut dir = TempDir::new("linger-back");
    start_core(&dir.path, &[]).unwrap();
    // Long enough that a loaded machine reconnects within it.
    const LINGER: u32 = 10;
    let mut client = lingering(&dir, "back", LINGER);
    dir.track(client.core_pid());
    let (session, pid) = client.spawn(programs::echoer());
    say(&mut client, session, "before");
    drop(client);
    core_logged(&dir, session, Decision::Lingers(LINGER));
    assert!(alive(pid), "the kill session ended with its connection");

    let mut client = lingering(&dir, "back", LINGER);
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (session, pid));
    // Back in time, so the linger no longer counts. A sentinel that left
    // after it and never comes back is hung up once its own, later,
    // deadline has passed; the core checks every lingering session at
    // once, so by then the subject's old deadline has passed too.
    let mut sentinel = lingering(&dir, "never", LINGER);
    let (sentinel_session, _) = sentinel.spawn(programs::echoer());
    drop(sentinel);
    core_logged(&dir, sentinel_session, Decision::LingerOver);
    assert!(alive(pid), "hung up although its client came back");
    say(&mut client, session, "after");
}

/// A session lost with its holder while its client is away (a remote's link
/// is down, say) is told lost when the client returns, not exited, which
/// would close its tab (OpenSpec change `server-survives-oom`).
#[test]
fn a_session_lost_while_its_client_is_away_is_told_lost_when_it_returns() {
    let mut dir = TempDir::new("linger-lost");
    start_core(&dir.path, &[]).unwrap();
    // Long enough that a loaded machine reconnects within it.
    let mut client = lingering(&dir, "away-lost", 60);
    dir.track(client.core_pid());
    let (session, pid) = client.spawn(programs::echoer());
    say(&mut client, session, "before");
    let holder = parent(pid).expect("the session's holder");
    drop(client);
    core_logged(&dir, session, Decision::Lingers(60));

    kill(holder);
    let lost = format!("session {session}: lost with its holder");
    assert!(
        eventually(TIMEOUT, || core_messages(&dir).contains(&lost)),
        "the core never logged {lost:?}; its log:\n{}",
        core_messages(&dir).join("\n")
    );

    let mut client = lingering(&dir, "away-lost", 60);
    let exit = loop {
        if let ToClient::Exit(exit) = client.recv() {
            break exit;
        }
    };
    assert_eq!((exit.session, exit.code, exit.lost.as_deref()), (session, None, Some("its holder ended")));
    assert!(client.list().is_empty(), "the lost session is still listed");
}

#[test]
fn a_kill_session_ends_when_its_lingering_client_doesnt_return_and_at_once_without_a_linger() {
    let mut dir = TempDir::new("linger-gone");
    start_core(&dir.path, &[]).unwrap();
    let mut away = lingering(&dir, "away", 4);
    dir.track(away.core_pid());
    let mut plain = TestClient::hello(&dir.path, "plain");
    let (waits, waits_pid) = away.spawn(programs::echoer());
    let (ends, ends_pid) = plain.spawn(programs::echoer());
    say(&mut away, waits, "up");
    say(&mut plain, ends, "up");

    let departed = Instant::now();
    drop(away);
    drop(plain);
    assert!(
        eventually(Duration::from_secs(3), || !alive(ends_pid)),
        "a kill session without a linger outlived its client"
    );
    let waiting = core_logged(&dir, waits, Decision::Lingers(4));
    assert!(gone(waits_pid), "the lingering session never ended");
    // Never before its linger, which the core guarantees on any machine.
    assert!(
        departed.elapsed() >= Duration::from_secs(3),
        "hung up after {:?}",
        departed.elapsed()
    );
    let over = core_logged(&dir, waits, Decision::LingerOver);
    assert!(over > waiting, "the hang-up was logged before the linger began");
}

#[test]
fn the_session_list_tells_a_dropped_owner_from_an_explicit_detach() {
    let (dir, mut owner) = core("owned");
    let (dropped, _) = owner.spawn(detach(programs::echoer()));
    let (released, _) = owner.spawn(detach(programs::echoer()));
    let since_release = Instant::now();
    owner.detach(released);
    let mut observer = TestClient::hello(&dir.path, "observer");
    let listed = |observer: &mut TestClient, session: SessionId| {
        let sessions = observer.list();
        sessions.into_iter().find(|info| info.session == session).unwrap()
    };
    // A client has it: neither owned for a return nor detached.
    let info = listed(&mut observer, dropped);
    assert!(info.attached && !info.owned && info.detached_secs == 0, "{info:?}");

    let since_drop = Instant::now();
    drop(owner);
    assert!(
        eventually(TIMEOUT, || !listed(&mut observer, dropped).attached),
        "the session kept its client"
    );
    // The time counts up from the client's departure, and never past what
    // this test's own clock saw since.
    let info = until("a listing two seconds after the drop", TIMEOUT, || {
        let info = listed(&mut observer, dropped);
        (info.detached_secs >= 2).then_some(info)
    });
    assert!(!info.attached && info.owned, "{info:?}");
    assert!(info.detached_secs <= since_drop.elapsed().as_secs() + 1, "{info:?}");
    let info = listed(&mut observer, released);
    assert!(!info.attached && !info.owned, "{info:?}");
    // Released before the other was dropped, so detached for longer.
    assert!(info.detached_secs >= 2, "{info:?}");
    assert!(info.detached_secs <= since_release.elapsed().as_secs() + 1, "{info:?}");
}

/// How many times [`a_detach_counts_when_the_core_finds_its_client_gone_by_a_failed_write`]
/// tries its race.
const DETACH_RACE_ATTEMPTS: usize = 20;

/// `polish-remote-connections` 3.6: a client detaches a session and closes
/// while the core is writing its other session's output to it, as Brindle's
/// quit does. The core may find the client gone by a failed write before it
/// reads the `DETACH`, which must count all the same: the session loses its
/// owner. Which comes first is a race, so it is tried several times.
#[test]
fn a_detach_counts_when_the_core_finds_its_client_gone_by_a_failed_write() {
    let mut dir = TempDir::new("detach-write-fails");
    start_core(&dir.path, &[]).unwrap();
    let mut observer = TestClient::hello(&dir.path, "observer");
    dir.track(observer.core_pid());
    let mut kept_their_owner = Vec::new();
    for attempt in 0..DETACH_RACE_ATTEMPTS {
        let stream = connect(&core_endpoint(&dir.path)).unwrap();
        let mut reader = stream.try_clone().unwrap();
        let closer = stream.try_clone().unwrap();
        let mut owner =
            TestClient::over(stream).greet(&format!("token-detach-write-{attempt}"), |_| {});
        let (released, _) = owner.spawn(detach(programs::sleeps()));
        owner.spawn(programs::floods());
        // Another thread reads the flood, so the core keeps writing to this
        // connection and is about to write again when it closes. It says so
        // once the first 64 KiB of it have come.
        let (flowing, is_flowing) = std::sync::mpsc::channel();
        let draining = thread::spawn(move || {
            let mut buffer = [0u8; 64 * 1024];
            let mut read = 0usize;
            loop {
                match std::io::Read::read(&mut reader, &mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        let before = read;
                        read += count;
                        if before < buffer.len() && read >= buffer.len() {
                            let _ = flowing.send(());
                        }
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::WouldBlock
                                | std::io::ErrorKind::TimedOut
                                | std::io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => break,
                }
            }
        });
        is_flowing
            .recv_timeout(limit(TIMEOUT))
            .expect("the flood never reached the connection");
        owner.detach(released);
        close(&closer);
        drop(owner);
        drop(closer);
        draining.join().unwrap();

        // It loses its client through the DETACH, or else with the
        // connection; only the DETACH clears its owner.
        let mut info = None;
        assert!(
            eventually(TIMEOUT, || {
                let listed = observer.list();
                info = listed.into_iter().find(|info| info.session == released);
                info.as_ref().is_some_and(|info| !info.attached)
            }),
            "session {released} kept its client: {info:?}"
        );
        if info.is_some_and(|info| info.owned) {
            kept_their_owner.push(released);
        }
    }
    let logs = dir.logs();
    let clients: Vec<&str> = logs
        .lines()
        .filter(|line| line.contains(" left (") || line.contains("detached by"))
        .collect();
    assert!(
        kept_their_owner.is_empty(),
        "{} of {DETACH_RACE_ATTEMPTS} DETACHes were lost (sessions {kept_their_owner:?}):\n{}",
        kept_their_owner.len(),
        clients.join("\n")
    );
    observer.send(client::ToCore::Stop(client::Request { req: 901 }));
    assert!(matches!(observer.reply(901), ToClient::Ok(_)));
}

/// A client that negotiated protocol 2 or later and asked for process info.
#[cfg(unix)]
fn asking_for_processes(dir: &TempDir, token: &str) -> TestClient {
    let client = TestClient::hello_with(&dir.path, token, |hello| hello.process_info = true);
    assert!(client.welcome.as_ref().unwrap().protocol >= 2);
    client
}

/// An interactive shell, so with job control: what it runs becomes the
/// terminal's foreground process group. Its prompt is `ready> `.
#[cfg(unix)]
fn interactive_shell() -> client::Spawn {
    let mut spawn = client_spawn("/bin/sh", &["-i"]);
    spawn.env.insert("PS1".into(), "ready> ".into());
    spawn.cwd = Some("/".into());
    spawn
}

/// The first `PROCESS` for `session` that names the program `name`,
/// skipping earlier ones.
#[cfg(unix)]
fn told_of(client: &mut TestClient, session: SessionId, name: &str) -> client::Process {
    let deadline = Instant::now() + limit(TIMEOUT);
    loop {
        let process = client
            .process_within(session, deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|| panic!("never told that session {session} runs {name}"));
        if process.name.as_deref() == Some(name) {
            return process;
        }
    }
}

#[cfg(unix)]
#[test]
fn a_client_that_asks_is_told_of_the_foreground_program_when_it_changes() {
    let mut dir = TempDir::new("process");
    start_core(&dir.path, &[]).unwrap();
    let mut client = asking_for_processes(&dir, "asks");
    dir.track(client.core_pid());
    let (session, _) = client.spawn(interactive_shell());
    client.output_until(session, b"ready> ");
    // Once after the start: the shell, in its directory.
    let first = client
        .process_within(session, TIMEOUT)
        .expect("no PROCESS after the start");
    assert_ne!(first.name.as_deref(), Some("sleep"), "{first:?}");
    assert_eq!(first.cwd.as_deref(), Some("/"), "{first:?}");

    // A program started in the shell, which prints nothing: told at all,
    // the echo of the line having been its only activity.
    client.input(session, b"cd /tmp && sleep 1000\n");
    let sleep = told_of(&mut client, session, "sleep");
    assert_eq!(sleep.cwd.as_deref(), Some("/tmp"), "{sleep:?}");

    // An attach tells the client once, though nothing changed.
    client.detach(session);
    client.attach(session, 80, 24).unwrap();
    let again = client
        .process_within(session, Duration::from_secs(5))
        .expect("no PROCESS after the attach");
    assert_eq!(again, sleep);
}

#[cfg(unix)]
#[test]
fn an_idle_session_is_not_looked_at() {
    let mut dir = TempDir::new("process-idle");
    start_core(&dir.path, &[]).unwrap();
    let mut client = asking_for_processes(&dir, "asks");
    dir.track(client.core_pid());
    // Its foreground program changes once the file `go` exists, with no
    // output or input.
    let go = dir.path.join("go");
    let (session, pid) = client.spawn(client_shell(&format!(
        "printf 'ready.'; while [ ! -e '{}' ]; do sleep 0.1; done; exec sleep 1000",
        go.display()
    )));
    client.output_until(session, b"ready.");
    let first = client
        .process_within(session, TIMEOUT)
        .expect("no PROCESS after the start");
    assert_eq!(first.name.as_deref(), Some("sh"), "{first:?}");

    // A sentinel, whose changes are made by input, so the core looks at it.
    // Its first change is told at a look after the one that told `first`:
    // past that look the idle session's start no longer counts as recent
    // activity, so from then on only a core that looks at idle sessions
    // would look at it.
    let (sentinel, _) = client.spawn(interactive_shell());
    client.output_until(sentinel, b"ready> ");
    client.input(sentinel, b"sleep 1000\n");
    told_of(&mut client, sentinel, "sleep");

    fs::write(&go, "").unwrap();
    assert!(
        eventually(TIMEOUT, || program_of(pid).as_deref() == Some("sleep")),
        "the idle session's program never changed"
    );
    // The sentinel's next change is told at a look after the idle one's;
    // a `LIST` round trip then brings in everything the core sent before
    // its answer, so a report of the idle session would be here.
    client.input(sentinel, b"\x03");
    told_of(&mut client, sentinel, "sh");
    client.list();
    let late = client.process_within(session, Duration::ZERO);
    assert!(late.is_none(), "told of an idle session: {late:?}");

    // Input makes it look again.
    client.input(session, b"x");
    let woken = client
        .process_within(session, Duration::from_secs(5))
        .expect("input made the core look at nothing");
    assert_eq!(woken.name.as_deref(), Some("sleep"), "{woken:?}");
}

#[cfg(unix)]
#[test]
fn only_a_protocol_2_client_that_asks_is_told() {
    let mut dir = TempDir::new("process-p1");
    start_core(&dir.path, &[]).unwrap();
    // It asks, but speaks only protocol 1.
    let mut old = TestClient::hello_with(&dir.path, "old", |hello| {
        hello.max = 1;
        hello.process_info = true;
    });
    dir.track(old.core_pid());
    assert_eq!(old.welcome.as_ref().unwrap().protocol, 1);
    // It speaks protocol 2, but doesn't ask.
    let mut quiet = TestClient::hello(&dir.path, "quiet");
    for client in [&mut old, &mut quiet] {
        let (session, _) = client.spawn(client_shell("printf 'ready.'; read x; exec sleep 1000"));
        client.output_until(session, b"ready.");
        client.input(session, b"\n");
        let told = client.process_within(session, Duration::from_secs(3));
        assert!(told.is_none(), "{told:?}");
    }
}

/// `REPARENT` is for Windows: a Linux core refuses it, and goes on.
#[cfg(unix)]
#[test]
fn a_linux_core_refuses_reparent() {
    let (_dir, mut client) = core("reparent");
    let (session, _) = client.spawn(programs::echoer());
    client.send(client::ToCore::Reparent(client::Reparent {
        session,
        hwnd: 0x1234,
    }));
    match client.recv() {
        ToClient::Error(error) => {
            assert_eq!(error.session, Some(session));
            assert!(error.message.contains("REPARENT is for Windows"), "{}", error.message);
        }
        other => panic!("{other:?}"),
    }
    say(&mut client, session, "still");
}

/// The systemd unit a process runs in, from its cgroup path.
#[cfg(unix)]
fn unit_of(pid: u32) -> String {
    let cgroup = fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap_or_default();
    cgroup.trim().rsplit('/').next().unwrap_or_default().to_string()
}

/// Writes a stand-in `systemd-run` into `dir`: a script that writes down
/// each call's arguments, runs `answer` when it is given the property, and
/// then runs the program as the real one does. Gives its path and its
/// calls'. No systemd is reached.
#[cfg(target_os = "linux")]
fn stand_in(dir: &TempDir, answer: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let (fake, calls) = (dir.path.join("systemd-run"), dir.path.join("calls"));
    // A shell writes the script, so this process never has it open for
    // writing while another test forks, which would fail its exec.
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in *OOMPolicy*) {answer};; esac\n\
         while [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n",
        calls.display()
    );
    let written = std::process::Command::new("/bin/sh")
        .args(["-c", "printf %s \"$1\" > \"$0\" && chmod 755 \"$0\""])
        .arg(&fake)
        .arg(&script)
        .status()
        .unwrap();
    assert!(written.success());
    (fake, calls)
}

/// The calls a [`stand_in`] wrote down so far.
#[cfg(target_os = "linux")]
fn calls_in(calls: &std::path::Path) -> Vec<String> {
    fs::read_to_string(calls).unwrap_or_default().lines().map(str::to_string).collect()
}

/// Runs the hidden `scoped` role on a [`stand_in`]: the program must run
/// once, with its own arguments and exit status. Gives what the role wrote
/// to its standard error, and the calls.
#[cfg(target_os = "linux")]
fn scoped_with(tag: &str, answer: &str) -> (String, Vec<String>) {
    let dir = TempDir::new(tag);
    let (fake, calls) = stand_in(&dir, answer);
    let output = std::process::Command::new(BIN)
        .arg("scoped")
        .arg(&fake)
        .args(["brindle-hold-1", "/bin/sh", "-c", "echo \"ran $1\"; exit 7", "role", "a b"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(7), "the program's own end; {stderr}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ran a b\n", "the program ran once");
    (stderr, calls_in(&calls))
}

/// A program killed for want of memory must not take the holder with it, so
/// a role's scope asks for that (OpenSpec change `server-survives-oom`).
#[cfg(target_os = "linux")]
#[test]
fn a_role_starts_in_a_scope_that_outlives_an_oom_kill() {
    let (stderr, calls) = scoped_with("scoped-oom", ":");
    assert_eq!(stderr, "");
    let flags = "--user --scope --collect --quiet";
    let [asked, started] = calls.as_slice() else { panic!("{calls:?}") };
    assert_eq!(*asked, format!("{flags} --unit=brindle-hold-1-ask --property=OOMPolicy=continue -- true"));
    assert!(
        started.starts_with(&format!("{flags} --unit=brindle-hold-1 --property=OOMPolicy=continue -- /bin/sh -c ")),
        "{started}"
    );
}

/// A systemd before 253 refuses the property for a scope, and one short of
/// memory may not answer: the role still starts, in its scope, and one line
/// (a holder's goes to the core's log) says what the scope lacks. The late
/// answer would be a yes.
#[cfg(target_os = "linux")]
#[test]
fn a_role_keeps_its_scope_where_systemd_refuses_the_oom_policy_or_never_answers() {
    let answers = [
        ("echo 'Unknown assignment: OOMPolicy=continue' >&2; exit 1", "systemd refused OOMPolicy=continue"),
        ("exec sleep 20", "systemd didn't answer within 2 s"),
    ];
    for (answer, why) in answers {
        let (stderr, calls) = scoped_with("scoped-old", answer);
        let started = calls.last().expect("no call");
        assert!(
            started.starts_with("--user --scope --collect --quiet --unit=brindle-hold-1 -- /bin/sh -c "),
            "{started}"
        );
        assert_eq!(
            stderr,
            format!("brindle-remote: brindle-hold-1.scope doesn't outlive an out-of-memory kill in it: {why}\n")
        );
    }
}

/// The core starts its holders, and a holder a core, in scopes that outlive
/// an out-of-memory kill. The roles find a [`stand_in`] first on their
/// `PATH`, and a user manager's socket in a runtime directory of the
/// test's own; what the real one makes of it is
/// [`holders_and_restarted_cores_run_in_scopes_of_their_own`]'s.
#[cfg(target_os = "linux")]
#[test]
fn the_core_and_its_holders_ask_for_scopes_that_outlive_an_oom_kill() {
    let mut dir = TempDir::new("scopes-asked");
    let (fake, calls) = stand_in(&dir, ":");
    let runtime = dir.path.join("runtime");
    fs::create_dir_all(runtime.join("systemd")).unwrap();
    fs::write(runtime.join("systemd/private"), "").unwrap();
    let path = format!("{}:/usr/bin:/bin", fake.parent().unwrap().display());
    let env = [
        SUPERVISED,
        ("BRINDLE_NO_SCOPE", "0"),
        ("XDG_RUNTIME_DIR", runtime.to_str().unwrap()),
        ("PATH", &path),
    ];
    start_core(&dir.path, &env).unwrap();
    let mut client = TestClient::hello(&dir.path, "scopes-asked");
    let (_, pid) = client.spawn(client_spawn("cat", &[]));
    dir.track(parent(pid).unwrap());
    kill_core_and_wait_for_another(&dir, &mut client);
    dir.track(TestClient::hello(&dir.path, "scopes-asked").core_pid());

    let calls = calls_in(&calls);
    for role in ["hold", "serve"] {
        let started: Vec<_> = calls.iter().filter(|call| call.ends_with(&format!(" {role} --ready-fd 3"))).collect();
        let flags = format!("--user --scope --collect --quiet --unit=brindle-{role}-");
        assert!(
            !started.is_empty()
                && started.iter().all(|call| call.starts_with(&flags) && call.contains(" --property=OOMPolicy=continue -- ")),
            "{role}: {calls:#?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn holders_and_restarted_cores_run_in_scopes_of_their_own() {
    // Opt-in: it starts scopes in this user's own systemd manager, which a
    // developer's run shouldn't do unasked. CI's disposable runner sets it.
    if std::env::var("BRINDLE_SCOPE_TEST").as_deref() != Ok("1") {
        skip(
            Capability::Scopes,
            "set BRINDLE_SCOPE_TEST=1 to start scopes in this user's systemd manager",
        );
        return;
    }
    // `start_core` sets BRINDLE_NO_SCOPE=1 for the starter; "0" overrides it
    // for the roles the core and holder start.
    if let brindle_remote_protocol::scope::Decision::Plain(reason) =
        brindle_remote_protocol::scope::current()
    {
        skip(Capability::Scopes, reason);
        return;
    }
    let mut dir = TempDir::new("scopes");
    start_core(&dir.path, &[SUPERVISED, ("BRINDLE_NO_SCOPE", "0")]).unwrap();
    let mut client = TestClient::hello(&dir.path, "scopes");
    // 128 MiB, written once: more than the scope is allowed below.
    let (session, pid) = client.spawn(client_shell(
        "echo ready; read go; dd if=/dev/zero of=/dev/null bs=128M count=1 2>/dev/null; echo \"ended $?\"; exec cat",
    ));
    client.output_until(session, b"ready");
    let holder = parent(pid).unwrap();
    dir.track(holder);
    let unit = unit_of(holder);
    assert!(unit.starts_with("brindle-hold-") && unit.ends_with(".scope"), "holder in {unit}");
    assert_eq!(unit_of(pid), unit, "the holder's programs share its scope");
    assert_eq!(property_of(&unit, "OOMPolicy"), "continue", "{unit}");

    // One program killed for want of memory ends alone. The limit is the
    // holder's scope's own, so nothing outside it can be short of memory.
    let limited = systemctl(&["set-property", "--runtime", &unit, "MemoryMax=64M", "MemorySwapMax=0"]);
    assert!(limited.status.success(), "{limited:?}");
    assert_eq!(property_of(&unit, "MemoryMax"), (64 << 20).to_string());
    client.input(session, b"go\n");
    client.output_until(session, b"ended 137");
    say(&mut client, session, "still here");
    assert!(alive(holder), "the holder went with its program");
    assert_eq!(property_of(&unit, "ActiveState"), "active", "{unit}");

    kill_core_and_wait_for_another(&dir, &mut client);
    let client = TestClient::hello(&dir.path, "scopes");
    dir.track(client.core_pid());
    let unit = unit_of(client.core_pid());
    assert!(unit.starts_with("brindle-serve-") && unit.ends_with(".scope"), "core in {unit}");
    assert_eq!(property_of(&unit, "OOMPolicy"), "continue", "{unit}");
}

/// Runs `systemctl --user` with `args`, on units of the test's own.
#[cfg(unix)]
fn systemctl(args: &[&str]) -> std::process::Output {
    std::process::Command::new("systemctl").arg("--user").args(args).output().unwrap()
}

/// What this user's systemd manager says `property` of `unit` is.
#[cfg(unix)]
fn property_of(unit: &str, property: &str) -> String {
    let output = systemctl(&["show", "--value", "-p", property, unit]);
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

// Agent sessions kept for their conversation across core restarts
// (OpenSpec change `agents-session-recovery`, task 3.5), on both platforms.

mod agent_recovery {
    use brindle_remote_protocol::SessionId;
    use brindle_remote_protocol::client::ToClient;
    use brindle_transcript::AgentState;

    use super::support::fake_agent::{
        Gate, RESUME_AND_LOAD, RESUME_ONLY, continuable, initialized, methods,
    };
    use super::support::*;

    fn ready(log: &Transcript) -> bool {
        matches!(log.agent(), AgentState::Ready { .. })
    }

    fn exited(log: &Transcript) -> bool {
        matches!(log.agent(), AgentState::Exited { .. })
    }

    /// A core with a client of `token`, and a ready agent session that can
    /// be continued, whose agent exits with status 1 once the gate opens.
    fn ready_agent(tag: &str, token: &str) -> (TempDir, TestClient, SessionId, u32, Gate) {
        let mut dir = TempDir::new(tag);
        start_core(&dir.path, &[]).unwrap();
        let mut client = TestClient::hello(&dir.path, token);
        dir.track(client.core_pid());
        let (mut script, _) = continuable(&dir.path, tag, RESUME_AND_LOAD);
        let gate = script.gate();
        script.step("exit 1");
        let (id, pid) = client.spawn_agent(client_agent(&script.write()));
        dir.track(pid);
        client.transcript_until(id, "is ready", ready);
        // A round trip: the ready agent's checkpoint is in the holder's
        // connection.
        client.list();
        (dir, client, id, pid, gate)
    }

    /// Kills the client's core and starts another; gives its client with
    /// `token`.
    fn kill_and_restart_core(dir: &mut TempDir, client: &mut TestClient, token: &str) -> TestClient {
        kill(client.core_pid());
        assert!(client.closes());
        start_core(&dir.path, &[]).unwrap();
        let client = TestClient::hello(&dir.path, token);
        dir.track(client.core_pid());
        client
    }

    #[test]
    fn an_agent_adopted_after_a_core_kill_is_kept_at_its_exit_and_continued() {
        let token = "token-agent-recovery-adopted";
        let (mut dir, mut client, id, pid, gate) = ready_agent("agent-recovery-adopted", token);
        let mut client = kill_and_restart_core(&mut dir, &mut client, token);
        let (start, _) = client.reconnect_replay();
        assert_eq!((start.session, start.pid), (id, pid));
        let conversation = client.transcript(id).conversation().map(|conversation| conversation.id.clone());
        assert_eq!(conversation.as_deref(), Some("s1"), "the checkpoint kept the conversation");

        gate.open();
        client.transcript_until(id, "has the agent's exit", exited);
        let listed = client.list().into_iter().find(|info| info.session == id);
        assert_eq!(listed.map(|info| info.pid), Some(0), "kept, with no program");

        let (mut again, record) = initialized(&dir.path, "adopted-again", RESUME_ONLY);
        again.step("expect session/resume").step("respond {}");
        client.restart(id, &again.write()).unwrap();
        client.transcript_until(id, "is ready again", ready);
        if let Some(info) = client.list().into_iter().find(|info| info.session == id) {
            dir.track(info.pid);
        }
        assert_eq!(methods(&record), ["initialize", "session/resume"]);
    }

    #[test]
    fn an_ended_agent_session_ends_with_its_core() {
        let token = "token-agent-recovery-ended";
        let (mut dir, mut client, id, _, gate) = ready_agent("agent-recovery-ended", token);
        gate.open();
        client.transcript_until(id, "has the agent's exit", exited);
        assert!(client.list().iter().any(|info| info.session == id), "kept");

        let mut client = kill_and_restart_core(&mut dir, &mut client, token);
        assert!(!client.list().iter().any(|info| info.session == id), "not listed");
        // Nor given back: a replay would have come before the list.
        while let Recv::Message(message) = client.next(std::time::Duration::ZERO) {
            assert!(
                !matches!(&message, ToClient::ReplayStart(start) if start.session == id),
                "{message:?}"
            );
        }
    }
}

/// The Windows tests of what the Linux-only ones above cover with a Unix
/// shell: the same behaviour, over a pseudoconsole. A replay is compared
/// with the session's output as an attached client saw it, since the
/// console host writes its own stream for what a program prints.
#[cfg(windows)]
mod on_windows {
    use std::fs;
    use std::path::Path;

    use brindle_term_core::alacritty_terminal::term::TermMode;

    use super::*;

    /// How long a session that has printed everything stays quiet before
    /// its output counts as all there.
    const QUIET: Duration = Duration::from_secs(1);

    /// An interactive `cmd` whose prompt is `ready>`.
    fn interactive() -> client::Spawn {
        let mut request = client_spawn("cmd.exe", &["/d"]);
        request.env = inherited_env(&[("PROMPT", "ready$G")]);
        request
    }

    /// A PowerShell session running `script`.
    fn powershell(script: &str) -> client::Spawn {
        let mut request =
            client_spawn("powershell.exe", &["-NoProfile", "-Command", script]);
        request.env = inherited_env(&[]);
        request
    }

    /// A `detach` PowerShell session that prints each of `parts` as it is
    /// (the escape sequences too), waiting for a line of input before every
    /// one but the first, and then runs until it is ended.
    fn printer(dir: &TempDir, parts: &[&[u8]], scrollback: u32) -> client::Spawn {
        let mut script = String::new();
        for (n, part) in parts.iter().enumerate() {
            let path = dir.path.join(format!("part-{n}"));
            fs::write(&path, part).unwrap();
            if n > 0 {
                script.push_str("[void][Console]::ReadLine(); ");
            }
            script.push_str(&format!(
                "[Console]::Write([IO.File]::ReadAllText('{}')); ",
                path.display()
            ));
        }
        script.push_str("Start-Sleep -Seconds 1000");
        let mut request = powershell(&script);
        request.scrollback = scrollback;
        request.policy = client::Policy::Detach;
        request
    }

    /// The console's size as `size=COLSxROWS;`, asked of an [`interactive`]
    /// session.
    const SIZE: &[u8] = b"powershell -NoProfile -Command \"$s = $Host.UI.RawUI.WindowSize; \
                          Write-Host ('size=' + $s.Width + 'x' + $s.Height + ';')\"\r";

    /// Asks an [`interactive`] session for its size until it is 100x30: the
    /// console applies a resize a moment later.
    fn becomes_100x30(client: &mut TestClient, session: SessionId) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            client.input(session, SIZE);
            let output = client.output_until(session, b"ready>");
            if contains(&output, b"size=100x30;") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{}",
                String::from_utf8_lossy(&output)
            );
        }
    }

    #[test]
    fn a_session_gets_exactly_the_requests_environment() {
        let mut dir = TempDir::new("env");
        // Set on the core (and so its holder): the program must not see it.
        start_core(&dir.path, &[("FOO", "1")]).unwrap();
        let mut client = TestClient::hello(&dir.path, "t");
        dir.track(client.core_pid());

        // Wide enough for every variable to be one line.
        let mut request = client_spawn("cmd.exe", &["/d", "/c", "set& cd"]);
        request.cols = 200;
        request.env.insert("FOO".into(), "2".into());
        request.env.insert("HOME".into(), r"C:\nonexistent-home".into());
        let cwd = request.env["SystemRoot"].clone();
        request.cwd = Some(cwd.clone());
        let expected: Vec<String> = request
            .env
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let (session, _) = client.spawn(request);
        let (output, code) = client.output_and_exit(session);
        assert_eq!(code, Some(0));
        let mut lines = rows(&replayed(&output, 200, 24, 1000));
        lines.retain(|line| !line.is_empty());
        // As the disk spells it, which needn't be how the variable does.
        let shown = lines.pop().unwrap_or_default();
        assert!(shown.eq_ignore_ascii_case(&cwd), "{shown} isn't {cwd}");
        // `cmd` gives itself these three when it has none.
        let own = ["COMSPEC=", "PATHEXT=", "PROMPT="];
        lines.retain(|line| !own.iter().any(|name| line.starts_with(name)));
        lines.sort();
        assert_eq!(lines, expected);
    }

    #[test]
    fn input_resize_and_close() {
        let (dir, mut client) = core("io");
        let (session, _) = client.spawn(interactive());
        client.output_until(session, b"ready>");
        client.send(client::ToCore::Resize(client::Resize {
            session,
            cols: 100,
            rows: 30,
            cell_w: 8,
            cell_h: 16,
        }));
        becomes_100x30(&mut client, session);
        // The caret goes when `cmd` runs the line, so only the program's
        // own output matches.
        client.input(session, b"echo got^ hello\r");
        client.output_until(session, b"got hello");

        let (closed, pid) = client.spawn(programs::sleeps());
        client.send(client::ToCore::Close(client::SessionRef {
            session: closed,
        }));
        client.hung_up(closed);
        assert!(!alive(pid));

        // Another client can't use these sessions.
        let mut other = TestClient::hello(&dir.path, "other");
        other.input(session, b"x");
        match other.recv() {
            ToClient::Error(error) => {
                assert_eq!(error.session, Some(session));
                assert!(
                    error.message.contains("isn't attached"),
                    "{}",
                    error.message
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_stalled_client_doesnt_delay_another_clients_session() {
        let (dir, mut stalled) = core("stall");
        let core_pid = stalled.core_pid();
        let file = numbered_lines(&dir.path, 20_000);
        let flooding = dir.path.join("flooding");
        let stop = dir.path.join("stop");
        // It floods until `stop` exists, then says so and ends. What it says
        // isn't in its command line, which the console may show as a title.
        // It writes the whole file at once: a write for each line, as `type`
        // makes, costs a round trip to the console host every time, and on a
        // loaded machine the queues don't fill within `TIMEOUT` that way.
        let script = format!(
            "$said='flood'; $b=[IO.File]::ReadAllBytes('{}'); $o=[Console]::OpenStandardOutput(); \
             $o.Write($b,0,$b.Length); $null=New-Item '{}'; \
             while (-not (Test-Path '{}')) {{ $o.Write($b,0,$b.Length) }}; \
             $t=[Text.Encoding]::ASCII.GetBytes(\"`r`n$said stopped`r`n\"); $o.Write($t,0,$t.Length)",
            file.display(),
            flooding.display(),
            stop.display()
        );
        let (flood, flood_pid) = stalled.spawn(powershell(&script));
        // From here on it stops reading.
        let mut reader = TestClient::hello(&dir.path, "reader");
        let (echo, _) = reader.spawn(programs::echoer());

        // Once the flood has filled every queue on its way, its program
        // (PowerShell, in `Write`) is blocked, not the core: the core
        // holds no more of it, however long the flood goes on. The holder
        // stops reading it once the core pauses the session.
        assert!(eventually(TIMEOUT, || flooding.exists()), "the flood never started");
        let holder = parent(flood_pid).unwrap();
        assert!(stays_blocked(flood_pid, holder), "the flooding program never blocked");
        let held = working_set_kib(core_pid);
        assert!(held < 128 * 1024, "the core holds {held} KiB");

        // A core the stalled client blocked would never answer a round.
        for round in 0..5 {
            say(&mut reader, echo, &format!("ping{round}"));
        }
        let held = working_set_kib(core_pid);
        assert!(held < 128 * 1024, "the core holds {held} KiB");

        // Once the stalled client reads again, its session flows again: the
        // program, blocked in a write until now, finishes it, sees `stop`
        // and ends, and the client gets what it wrote last and then its
        // end, which the core sends only after every byte the holder read.
        // No amount within a time, which the pseudoconsole's rate would
        // decide (under 0.5 MB/s on a slow CI runner), and no count of the
        // holder's reads, which take in its own binary (for its build id)
        // and the core's checkpoints too.
        fs::write(&stop, "").unwrap();
        let (output, code) = stalled.output_and_exit(flood);
        assert_eq!(code, Some(0));
        let tail = String::from_utf8_lossy(&output[output.len().saturating_sub(4096)..]);
        assert!(tail.contains("flood stopped"), "{tail:?}");
    }

    /// The console host passes a colour query through to the terminal, and
    /// the program gets one answer: the client's, since the core's emulator
    /// answers nothing.
    #[test]
    fn a_colour_query_gets_only_the_clients_reply() {
        let (_dir, mut client) = core("query");
        // Reads, after two seconds, everything that came back to it.
        let script = "$e = [char]27; $b = [char]7; \
            [Console]::Write('ask' + $e + ']11;?' + $b); Start-Sleep -Seconds 2; $r = ''; \
            while ([Console]::KeyAvailable) { $r += [Console]::ReadKey($true).KeyChar }; \
            [Console]::Write('got=' + ($r -replace $e, 'ESC' -replace $b, 'BEL') + '.')";
        let (session, _) = client.spawn(powershell(script));
        client.output_until(session, b"\x1b]11;?");
        client.input(session, b"\x1b]11;rgb:1010/1414/1818\x07");
        let mut output = Vec::new();
        let answered = |output: &[u8]| {
            let text = String::from_utf8_lossy(output);
            text.split("got=").nth(1).is_some_and(|rest| rest.contains('.'))
        };
        while !answered(&output) {
            output.extend(client.output_until(session, b"."));
        }
        let text = String::from_utf8_lossy(&output);
        assert!(text.contains("got=ESC]11;rgb:1010/1414/1818BEL."), "{text:?}");
        assert_eq!(client.exit_code(session), Some(0));
    }

    /// Spawns a [`printer`] of `bytes`, reads everything it prints and
    /// detaches from it: the session, its program, and what the client saw.
    fn detached_printer(
        dir: &TempDir,
        client: &mut TestClient,
        bytes: &[u8],
        printed: &[u8],
    ) -> (SessionId, u32, Vec<u8>) {
        let (session, pid) = client.spawn(printer(dir, &[bytes], 1000));
        let seen = client.output_until_quiet(session, printed, QUIET);
        client.detach(session);
        (session, pid, seen)
    }

    #[test]
    fn attaching_to_a_full_screen_session_replays_its_screen() {
        let (dir, mut client) = core("attach-full");
        let fixture = full_screen_fixture(1);
        let (session, pid, seen) = detached_printer(&dir, &mut client, &fixture, b"Quit frame 1");
        let expected = snapshot(&replayed(&seen, 80, 24, 1000));

        let mut other = TestClient::hello(&dir.path, "other");
        let (start, screen) =
            other.attach_until(session, 1000, |screen| snapshot(screen) == expected);
        assert_eq!((start.session, start.pid), (session, pid));
        let mode = *screen.term().mode();
        assert!(mode.contains(TermMode::ALT_SCREEN | TermMode::MOUSE_DRAG | TermMode::SGR_MOUSE));
        assert!(!mode.contains(TermMode::SHOW_CURSOR));
        assert_eq!(screen.title().as_deref(), Some("htop-like"));
        let text = rows(&screen);
        assert!(text.iter().any(|row| row.contains("PID USER      CPU%")), "{text:?}");
        assert!(text.iter().any(|row| row.ends_with("Quit frame 1")), "{text:?}");
    }

    #[test]
    fn attaching_replays_the_scrollback() {
        let (dir, mut client) = core("attach-scroll");
        let lines: String = (1..=500).map(|n| format!("line {n}\r\n")).collect();
        let (session, _, seen) =
            detached_printer(&dir, &mut client, lines.as_bytes(), b"line 500");
        let expected = snapshot(&replayed(&seen, 80, 24, 1000));
        let (_, screen) = client.attach_until(session, 1000, |screen| snapshot(screen) == expected);
        let text: Vec<String> = rows(&screen)
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect();
        let want: Vec<String> = (1..=500).map(|n| format!("line {n}")).collect();
        assert_eq!(text, want);
    }

    #[test]
    fn attaching_replays_status_records_and_prompt_marks() {
        let (dir, mut client) = core("attach-marks");
        let fixture = marks_fixture();
        let (session, _, seen) = detached_printer(&dir, &mut client, &fixture, b"app=tests");
        let expected = snapshot(&replayed(&seen, 80, 24, 1000));
        let (_, screen) = client.attach_until(session, 1000, |screen| snapshot(screen) == expected);
        use brindle_term_core::status::State;
        assert_eq!(
            screen.records().get("").map(|record| record.state),
            Some(State::Working)
        );
        let marks = screen.marks();
        assert_eq!(marks.commands().len(), 4);
        assert_eq!(marks.prompt_lines().collect::<Vec<_>>(), [0, 2, 4, 6]);
    }

    #[test]
    fn an_attached_session_cant_be_taken_and_the_attach_size_applies() {
        let (dir, mut owner) = core("attach-refused");
        let (session, _) = owner.spawn(detach(interactive()));
        owner.output_until(session, b"ready>");
        let mut other = TestClient::hello(&dir.path, "other");
        let refusal = other.attach(session, 100, 30).unwrap_err();
        assert_eq!(refusal.session, Some(session));
        assert!(refusal.message.contains("attached"), "{}", refusal.message);
        assert!(
            other
                .attach(999, 80, 24)
                .unwrap_err()
                .message
                .contains("no session 999")
        );
        assert!(
            owner
                .attach(session, 80, 24)
                .unwrap_err()
                .message
                .contains("already attached")
        );

        owner.detach(session);
        // The DETACH may not have been read yet.
        let (start, _) = until("an attach after the DETACH", TIMEOUT, || {
            other.attach(session, 100, 30).ok()
        });
        assert_eq!(start.session, session);
        becomes_100x30(&mut other, session);
        // The first client no longer has it.
        owner.input(session, b"x");
        match owner.recv() {
            ToClient::Error(error) => assert!(error.message.contains("isn't attached")),
            message => panic!("{message:?}"),
        }
    }

    #[test]
    fn after_a_core_restart_a_full_screen_session_rebuilds_from_checkpoint_and_tail() {
        let mut dir = TempDir::new("rebuild-full");
        start_core(&dir.path, &[SUPERVISED]).unwrap();
        let mut client = TestClient::hello(&dir.path, "first");
        let first = full_screen_fixture(1);
        let second = full_screen_fixture(2);
        // The second frame comes after a line of input.
        let (session, pid) = client.spawn(printer(&dir, &[&first, &second], 1000));
        dir.track(parent(pid).unwrap());
        let mut seen = client.output_until_quiet(session, b"Quit frame 1", QUIET);
        // The checkpoint, of the first frame.
        client.detach(session);
        client.attach(session, 80, 24).unwrap();
        // The tail: the second frame.
        client.input(session, b"\r");
        seen.extend(client.output_until_quiet(session, b"Quit frame 2", QUIET));

        kill_core_and_wait_for_another(&dir, &mut client);
        let mut other = TestClient::hello(&dir.path, "other");
        let expected = snapshot(&replayed(&seen, 80, 24, 1000));
        let (start, screen) =
            other.attach_until(session, 1000, |screen| snapshot(screen) == expected);
        assert_eq!(start.pid, pid);
        assert!(rows(&screen).iter().any(|row| row.ends_with("Quit frame 2")));
        let logs = dir.logs();
        assert!(!logs.contains("truncated"), "{logs}");
    }

    #[test]
    fn a_detached_sessions_9_9_directory_is_replayed_on_attach_and_after_a_core_restart() {
        // How a replay reports the directory: as OSC 7, which Brindle reads.
        const REPORTED: &[u8] = b"\x1b]7;file:///C:/src\x1b\\";
        let mut dir = TempDir::new("replay-9-9");
        start_core(&dir.path, &[SUPERVISED]).unwrap();
        let mut client = TestClient::hello(&dir.path, "first");
        // Detaching checkpoints it: what the next core starts from.
        let (session, pid, _) = detached_printer(
            &dir,
            &mut client,
            b"\x1b]9;9;C:\\src\x1b\\in-src\r\n",
            b"in-src",
        );
        dir.track(parent(pid).unwrap());

        let (_, replay) = client.attach(session, 80, 24).unwrap();
        assert!(
            contains(&replay, REPORTED),
            "{:?}",
            String::from_utf8_lossy(&replay)
        );

        kill_core_and_wait_for_another(&dir, &mut client);
        let mut other = TestClient::hello(&dir.path, "other");
        let (start, replay) = other.attach(session, 80, 24).unwrap();
        assert_eq!(start.pid, pid);
        assert!(
            contains(&replay, REPORTED),
            "{:?}",
            String::from_utf8_lossy(&replay)
        );
    }

    #[test]
    fn a_session_with_more_output_than_a_tail_holds_rebuilds_exactly() {
        let mut dir = TempDir::new("rebuild-long");
        start_core(&dir.path, &[SUPERVISED]).unwrap();
        let mut client = TestClient::hello(&dir.path, "first");
        // More than the 1 MiB tail: only checkpoints keep it exact.
        let file = numbered_lines(&dir.path, 21_000);
        let script = format!("type {}& echo all-printed& set /p z=", file.display());
        let (session, pid) = client.spawn(detach(client_shell(&script)));
        dir.track(parent(pid).unwrap());
        let seen = client.output_until_quiet(session, b"all-printed", QUIET);
        assert!(seen.len() > 1024 * 1024 + 256 * 1024, "{} bytes", seen.len());

        kill_core_and_wait_for_another(&dir, &mut client);
        let mut other = TestClient::hello(&dir.path, "other");
        let expected = snapshot(&replayed(&seen, 80, 24, 1000));
        let (_, screen) = other.attach_until(session, 1000, |screen| snapshot(screen) == expected);
        assert!(rows(&screen).iter().any(|row| row == "all-printed"));
        let logs = dir.logs();
        assert!(!logs.contains("truncated"), "{logs}");
    }

    #[test]
    fn a_truncated_tail_still_gives_a_working_session() {
        let mut dir = TempDir::new("rebuild-truncated");
        start_core(&dir.path, &[]).unwrap();
        let mut client = TestClient::hello(&dir.path, "first");
        // Prints more than a tail holds for every line of input.
        let file = numbered_lines(&dir.path, 21_000);
        let script = format!(
            "for /l %i in (0,0,1) do @(set /p x=& type {}& echo END !x!)",
            file.display()
        );
        let (session, pid) = client.spawn(detach(client_shell(&script)));
        let holder = parent(pid).unwrap();
        dir.track(holder);
        kill(client.core_pid());
        assert!(client.closes());

        // A core that never checkpoints: the tail overflows.
        let mut test_core = TestCore::connect_to(&dir);
        test_core.hello(7);
        test_core.input(session, b"one\r");
        test_core.output_until(session, b"END one");
        drop(test_core);

        start_core(&dir.path, &[]).unwrap();
        let mut other = TestClient::hello(&dir.path, "other");
        dir.track(other.core_pid());
        let (start, screen) = other.attach_until(session, 1000, |screen| {
            rows(screen).iter().any(|row| row == "END one")
        });
        assert_eq!(start.pid, pid);
        assert!(rows(&screen).iter().any(|row| row.starts_with("#00")));
        assert!(dir.logs().contains("tail was truncated"), "{}", dir.logs());
        other.input(session, b"two\r");
        other.output_until(session, b"END two");
    }

    #[test]
    fn a_client_back_after_a_core_restart_gets_its_replay_then_live_output() {
        let mut dir = TempDir::new("reconnect-replay");
        start_core(&dir.path, &[SUPERVISED]).unwrap();
        let mut client = TestClient::hello(&dir.path, "back");
        let first = full_screen_fixture(1);
        let second = full_screen_fixture(2);
        // A kill session, attached all along.
        let mut spawn = printer(&dir, &[&first, &second], 1000);
        spawn.policy = client::Policy::Kill;
        let (session, pid) = client.spawn(spawn);
        dir.track(parent(pid).unwrap());
        let mut seen = client.output_until_quiet(session, b"Quit frame 1", QUIET);

        kill_core_and_wait_for_another(&dir, &mut client);
        let mut client = TestClient::hello(&dir.path, "back");
        let (start, replay) = client.reconnect_replay();
        assert_eq!((start.session, start.pid, start.req), (session, pid, None));
        let mut screen = replayed(&replay, 80, 24, 1000);
        assert_eq!(snapshot(&screen), snapshot(&replayed(&seen, 80, 24, 1000)));

        // Live output follows the replay.
        client.input(session, b"\r");
        let live = client.output_until_quiet(session, b"Quit frame 2", QUIET);
        screen.feed(&live);
        seen.extend(live);
        assert_eq!(snapshot(&screen), snapshot(&replayed(&seen, 80, 24, 1000)));
        assert!(rows(&screen).iter().any(|row| row.ends_with("Quit frame 2")));
        assert!(alive(pid));
    }

    /// A client's `REPARENT` reaches the session's holder, which makes the
    /// window the owner of the session's console window.
    #[test]
    fn reparent_reaches_the_sessions_holder() {
        // Only the packaged ConPTY can; a build without it uses Windows' own.
        if !Path::new(BIN).with_file_name("conpty.dll").exists() {
            skip(Capability::PackagedConpty, "no conpty.dll beside the helper");
            return;
        }
        let (dir, mut client) = core("reparent");
        let (session, _) = client.spawn(powershell(CONSOLE_WINDOW));
        let console_window = wait_for_console_window(|| client.output_until(session, b";"));
        assert_eq!(window_owner(console_window), 0);

        // Another client's session isn't this one's to reparent.
        let window = Window::new();
        let mut other = TestClient::hello(&dir.path, "other");
        other.send(client::ToCore::Reparent(client::Reparent {
            session,
            hwnd: window.id(),
        }));
        match other.recv() {
            ToClient::Error(error) => {
                assert_eq!(error.session, Some(session));
                assert!(error.message.contains("isn't attached"), "{}", error.message);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(window_owner(console_window), 0);

        client.send(client::ToCore::Reparent(client::Reparent {
            session,
            hwnd: window.id(),
        }));
        // The host applies it a moment later.
        let wanted = window.id();
        until(&format!("the console window's owner is {wanted:#x}"), TIMEOUT, || {
            Window::pump();
            (window_owner(console_window) == wanted).then_some(())
        });
        // It has no answer: the next message is the close's.
        client.send(client::ToCore::Close(client::SessionRef { session }));
        client.hung_up(session);
    }

    /// The names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A core removes the helper copies of other builds when it starts,
    /// except one that something still runs from.
    #[test]
    fn a_starting_core_prunes_the_helper_copies_of_other_builds() {
        let (dir, mut client) = core("prune");
        let build = client.welcome.as_ref().unwrap().core_build.clone();
        let core_pid = client.core_pid();
        client.send(client::ToCore::Stop(client::Request { req: 1 }));
        assert!(matches!(client.reply(1), ToClient::Ok(_)));
        assert!(gone(core_pid));

        // With `BRINDLE_SERVER_DIR` set, the copies are in its `bin`.
        let copies = dir.path.join("bin");
        let copy = |name: &str| copies.join(name).join("brindle-remote.exe");
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let cmd = Path::new(&system).join("System32").join("cmd.exe");
        for name in [build.as_str(), "stale", "running"] {
            fs::create_dir_all(copies.join(name)).unwrap();
            fs::copy(&cmd, copy(name)).unwrap();
        }
        // Waits for input that never comes.
        let mut running = std::process::Command::new(copy("running"))
            .arg("/k")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();

        start_core(&dir.path, &[]).unwrap();
        let pruned = names(&copies);
        running.kill().unwrap();
        running.wait().unwrap();
        let mut kept = [build.as_str(), "running"];
        kept.sort_unstable();
        assert_eq!(pruned, kept);
        assert!(copy(&build).is_file());
    }
}

/// A pid is used again, by another test's server among others. A directory's
/// drop leaves the process that holds one now alone, unless it is the one the
/// directory saw: by when it was created, not by its pid and name.
#[test]
fn a_directorys_drop_leaves_alone_a_server_that_only_holds_a_pid_it_saw() {
    let mut other = TempDir::new("drop-other");
    start_core(&other.path, &[]).unwrap();
    let client = TestClient::hello(&other.path, "a");
    let pid = client.core_pid();
    other.track(pid);
    let running = identify(pid).unwrap();

    // The pid as a process that has since gone wrote it: long before the one
    // that holds it now began.
    let seen = TempDir::new("drop-seen");
    seen.file(brindle_remote_protocol::server_dir::CORE_LOG, format!("1.000 core[{pid}]: listening\n").as_bytes());
    drop(seen);
    assert!(alive(pid), "a log's old pid");

    // The same for a pid a test tracked.
    kill_server(Process { created: running.created - 1, ..running });
    assert!(alive(pid), "a tracked pid of an earlier process");

    kill_server(running);
    assert!(eventually(TIMEOUT, || !alive(pid)), "the process it names is killed");
}
