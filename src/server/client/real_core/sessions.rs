//! A terminal session's tab, through Brindle's client, against a real core
//! (OpenSpec change `e2e-move-down`, task 3.7): the environment a session
//! gets whatever the core's, a session whose holder is killed, and a
//! holder's fault on one input. Each was an e2e case (`local-server-env`,
//! `local-server-holder-lost`, `local-server-session-error`); the tab's
//! side of each is the sink here, whose lines `terminal::server` tests.

use std::collections::BTreeMap;

use brindle_remote_protocol::client::Policy;

use super::Heard;
use super::{OFFER, RealCore};
use crate::server::client::SpawnRequest;
use crate::test_support::wait::until;

/// A request to run `command` with `args` in a session that `kill`s its
/// program when closed, with exactly the environment `env`.
fn request(command: &str, args: &[&str], env: BTreeMap<String, String>) -> SpawnRequest {
    SpawnRequest {
        command: Some(command.into()),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: None,
        env,
        cols: 80,
        rows: 24,
        cell_w: 8,
        cell_h: 16,
        scrollback: 0,
        policy: Policy::Kill,
        profile: Some("Shell".into()),
        cwd_required: false,
    }
}

/// This process's environment, as a tab's request carries it (read, never
/// set), with `name` set to `value` over it.
fn own_env_with(name: &str, value: &str) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = std::env::vars().collect();
    env.retain(|key, _| !key.eq_ignore_ascii_case(name));
    env.insert(name.into(), value.into());
    env
}

/// The parent of the process `pid`, from `/proc`.
#[cfg(unix)]
fn parent(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // `pid (comm) state ppid …`: the name may hold spaces and parentheses.
    stat[stat.rfind(')')? + 1..].split_whitespace().nth(1)?.parse().ok()
}

/// The parent of the process `pid`, from a process snapshot.
#[cfg(windows)]
fn parent(pid: u32) -> Option<u32> {
    crate::server::client::sys::parent_of(pid).ok().flatten()
}

/// The variables of the process `pid`, from `/proc`.
#[cfg(unix)]
fn environment_of(pid: u32) -> Vec<String> {
    let bytes = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_else(|error| panic!("reading {pid}'s environment: {error}"));
    bytes.split(|&b| b == 0).filter(|var| !var.is_empty()).map(|var| String::from_utf8_lossy(var).into_owned()).collect()
}

/// `local-server-env` (Linux and Windows): a core started with `FOO=1`, as
/// by a first Brindle, runs a later tab's program with the `FOO=2` its
/// request carries (a second Brindle's own environment), never its own.
/// That Brindle puts its environment in the request is
/// `terminal::tests::a_local_request_carries_this_processs_environment`.
#[test]
fn a_session_gets_its_requests_environment_not_the_cores() {
    let Some(mut real) = RealCore::new("env") else { return };
    real.set_role_env("FOO", "1");
    let connection = real.connect("real-env", OFFER);
    #[cfg(unix)]
    let (command, args) = ("/bin/sh", ["-c", "echo foo-$FOO-x"]);
    #[cfg(windows)]
    let (command, args) = ("cmd.exe", ["/d", "/c", "echo foo-%FOO%-x"]);
    let mut terminal = real.spawn_terminal(&connection, request(command, &args, own_env_with("FOO", "2")));
    terminal.until_output("foo-2-x");
    assert_eq!(terminal.until_exited(), Some(0), "{:?}", terminal.said);
    assert!(!String::from_utf8_lossy(&terminal.output).contains("foo-1-x"), "{:?}", terminal.output);
    // The core itself has `FOO=1`, which its holders inherit.
    #[cfg(unix)]
    {
        let cores = real.role_pids("serve");
        let [core] = cores.as_slice() else { panic!("cores: {cores:?}") };
        assert!(environment_of(*core).iter().any(|var| var == "FOO=1"), "the core has no FOO=1");
    }
    real.stop();
}

/// `local-server-holder-lost` (Linux and Windows): the holder of a running
/// session is killed, and the client tells its tab the session was lost,
/// not that it exited, with what it had shown kept and nothing written over
/// it. The tab's line is
/// `terminal::server::tests::a_lost_session_says_why_on_screen`; that the
/// tab stays is `Terminal::mark_lost` sending no `Exited`.
#[test]
fn a_session_whose_holder_is_killed_is_lost_to_its_tab() {
    let Some(mut real) = RealCore::new("hlost") else { return };
    let connection = real.connect("real-hlost", OFFER);
    #[cfg(unix)]
    let (command, args) = ("/bin/sh", ["-c", "echo before-$((1 + 1)); while read line; do :; done"]);
    #[cfg(windows)]
    let (command, args) = ("cmd.exe", ["/d", "/c", "echo before-2 & pause >nul"]);
    let mut terminal = real.spawn_terminal(&connection, request(command, &args, own_env_with("BRINDLE_RC", "1")));
    terminal.until_output("before-2");
    // Its output can come before the session's start thread has its pid.
    let pid = until("the session's pid", super::HEARD_LIMIT, || terminal.session.pid());
    let holder = parent(pid).unwrap_or_else(|| panic!("the session {pid} has no parent"));
    #[cfg(unix)]
    assert!(real.role_pids("hold").contains(&holder), "the session {pid}'s parent {holder} isn't a holder");
    // Where the process list names no role, the parent is one of the
    // server's (its image is under the copies directory), and no core
    // starts a session's program: the holder does.
    #[cfg(windows)]
    assert!(
        crate::server::client::sys::server_processes(real.endpoint()).unwrap().iter().any(|(server, _)| *server == holder),
        "the session {pid}'s parent {holder} isn't one of the server's"
    );
    let shown = terminal.output.clone();

    real.kill(holder);
    let reason = terminal.until_heard("the session lost", |heard| match heard {
        Heard::Lost(reason) => Some(reason.clone()),
        Heard::Note(_) | Heard::Replay(_) | Heard::Exited(_) | Heard::Failed(_) | Heard::Broken(_) => None,
    });
    assert!(reason.starts_with("the terminal server lost it"), "{reason}");
    assert!(!terminal.said.iter().any(|heard| matches!(heard, Heard::Exited(_))), "{:?}", terminal.said);
    // The screen stays: no replay or output came after the loss.
    assert_eq!(terminal.output, shown);
    assert!(!terminal.said.iter().any(|heard| matches!(heard, Heard::Replay(_))), "{:?}", terminal.said);
    // The core no longer lists it, and answers on the same connection.
    let listed = connection.list().unwrap();
    assert!(listed.iter().all(|info| info.pid != pid), "{listed:?}");
    real.stop();
}

/// Restores the server directory's mode when the test ends, however it
/// ends, so the guard can stop the server and remove it.
#[cfg(unix)]
struct Unreadable<'a>(&'a std::path::Path);

#[cfg(unix)]
impl<'a> Unreadable<'a> {
    fn make(dir: &'a std::path::Path) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert!(std::fs::read_dir(dir).is_err(), "{} is still readable (running as root?)", dir.display());
        Self(dir)
    }
}

#[cfg(unix)]
impl Drop for Unreadable<'_> {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(self.0, std::fs::Permissions::from_mode(0o700)).ok();
    }
}

/// `local-server-no-core-back` (Linux only, as the case was): a session's
/// core and holder killed while the server directory can't be read, so no
/// core comes back. The tab is told the session was lost once the
/// client's `RECONNECT_LIMIT` has passed, on a clock of the test's that
/// reads 3 s later each time the reconnect loop asks, and the reason names
/// the error the last attempt met, the system's own. (The words are
/// `connection::tests::the_last_error_is_named`; the tab's line,
/// `terminal::server::tests::a_lost_session_says_why_on_screen`.)
#[cfg(unix)]
#[test]
fn a_session_with_no_core_back_is_lost_naming_the_last_error() {
    let Some(mut real) = RealCore::new("nocore") else { return };
    let token = "real-nocore";
    let connected = real.dial(token, OFFER);
    let start = std::time::Instant::now();
    let mut reads = 0;
    let clock = move || {
        reads += 1;
        start + std::time::Duration::from_secs(3 * reads)
    };
    let connection = crate::server::client::Connection::start_clocked(real.endpoint().clone(), token, connected, clock).unwrap();
    let script = "echo before-$((1 + 1)); while read line; do :; done";
    let mut terminal = real.spawn_terminal(&connection, request("/bin/sh", &["-c", script], own_env_with("BRINDLE_RC", "1")));
    terminal.until_output("before-2");
    let pid = until("the session's pid", super::HEARD_LIMIT, || terminal.session.pid());
    let holder = parent(pid).unwrap_or_else(|| panic!("the session {pid} has no parent"));
    let cores = real.role_pids("serve");
    let [core] = cores.as_slice() else { panic!("cores: {cores:?}") };

    let unreadable = Unreadable::make(real.dir());
    // The core first, so none is left to tell the tab its holder ended.
    real.kill(*core);
    real.kill(holder);
    let reason = terminal.until_heard("the session lost", |heard| match heard {
        Heard::Lost(reason) => Some(reason.clone()),
        Heard::Note(_) | Heard::Replay(_) | Heard::Exited(_) | Heard::Failed(_) | Heard::Broken(_) => None,
    });
    assert!(reason.contains("no terminal server came back within 15 s: "), "{reason}");
    assert!(reason.contains("Permission denied"), "the system's error isn't named: {reason}");
    drop(unreadable);
    real.stop();
}

/// The fault switch the holder fails on an input with, and its marker.
#[cfg(unix)]
const HOLDER_PANIC: &str = "BRINDLE_TEST_HOLDER_PANIC";
#[cfg(unix)]
const HOLDER_FAULT: &str = "brindle-test-holder-panic";

/// `local-server-session-error` (Linux only, as the case was): a holder
/// failing on one input (its fault switch) is said in the session's tab
/// once, as a note, and the session keeps taking input: a line typed after
/// it runs. The holder's side is `remote-agent/tests/holder.rs`'s
/// `a_holder_fault_on_input_reports_an_error_and_both_sessions_keep_running`.
#[cfg(unix)]
#[test]
fn a_holders_fault_on_an_input_is_noted_once_and_the_session_runs_on() {
    let Some(mut real) = RealCore::new("serr") else { return };
    if real.skip_without_switch(HOLDER_PANIC) {
        return;
    }
    real.set_role_env(HOLDER_PANIC, HOLDER_FAULT);
    let connection = real.connect("real-serr", OFFER);
    let script = r#"echo ready; while read line; do echo "got $line"; done"#;
    let mut terminal = real.spawn_terminal(&connection, request("/bin/sh", &["-c", script], own_env_with("BRINDLE_RC", "1")));
    terminal.until_output("ready");

    terminal.session.input(HOLDER_FAULT.as_bytes());
    let note = "the terminal server: the holder failed handling INPUT";
    terminal.until_heard("the holder's fault noted", |heard| match heard {
        Heard::Note(text) if text.contains(note) => Some(()),
        Heard::Note(_) | Heard::Replay(_) | Heard::Exited(_) | Heard::Lost(_) | Heard::Failed(_) | Heard::Broken(_) => None,
    });
    // Ctrl-U clears whatever of the line the tty has.
    terminal.session.input(b"\x15ok\r");
    terminal.until_output("got ok");
    let noted = terminal.heard().iter().filter(|heard| matches!(heard, Heard::Note(text) if text.contains(note))).count();
    assert_eq!(noted, 1, "{:?}", terminal.said);
    let ended = |heard: &Heard| matches!(heard, Heard::Exited(_) | Heard::Lost(_) | Heard::Failed(_) | Heard::Broken(_));
    assert!(!terminal.said.iter().any(ended), "{:?}", terminal.said);
    real.stop();
}
