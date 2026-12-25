//! Fed tabs whose sinks a real core's sessions feed (OpenSpec change
//! `e2e-move-down`, task 5.5): [`Served`] starts each tab's session on one
//! connection of Brindle's own client to the `RealCore` fixture (design
//! D3), its output going to the tab's terminal through the sink
//! [`Window::add_fed_tab`] returns, wrapped in a [`Watched`] sink. A test
//! kills the core and sees what the client's reconnect and the new core's
//! replay bring the tab, or makes the tab's emulator fail on one output.
//!
//! A fed terminal has no session of its own, so what the tab would type
//! goes to the program through the test's [`Session`] handle, and the
//! session keeps the size its request gave it (80 by 24).

use std::sync::{Arc, Mutex};

use brindle_remote_protocol::client::Policy;

use super::*;
use crate::server::SessionSink;
use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RECONNECT_LIMIT, RealCore};
use crate::server::client::{Connection, Session, SpawnRequest};
use crate::test_support::wait::eventually_past;

/// What a [`Watched`] sink's session told it, beside what its terminal
/// took.
#[derive(Debug, Default)]
struct Told {
    /// The links to the core that went down.
    links_down: usize,
    /// The replays that ended.
    replays: usize,
    /// Why the connection let the session go, once it has.
    broken: Option<String>,
}

/// What a test reads of a [`Watched`] sink.
type Shared = Arc<Mutex<Told>>;

/// A fed tab's sink, as a session's connection drives it, that notes what
/// it was told. When the link to the core goes down it writes a full reset
/// and [`STALE`] to its terminal, so what the tab shows after the reconnect
/// is what the new core's replay brought, not what the terminal kept. It
/// panics on output holding `fails_on`, as the emulator failing on it
/// would (what the debug build's `BRINDLE_TEST_SINK_PANIC` does in the
/// app).
struct Watched {
    sink: Sink,
    told: Shared,
    fails_on: Option<&'static str>,
}

/// What a [`Watched`] tab shows from a link's loss until the replay.
const STALE: &str = "stale-screen";

impl Watched {
    fn told(&self) -> std::sync::MutexGuard<'_, Told> {
        self.told.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl SessionSink for Watched {
    fn output(&mut self, bytes: &[u8]) {
        if let Some(marker) = self.fails_on
            && bytes.windows(marker.len()).any(|window| window == marker.as_bytes())
        {
            panic!("{marker}: the emulator failed on its output");
        }
        self.sink.output(bytes);
    }
    fn note(&mut self, text: &str) {
        self.sink.note(text);
    }
    fn endpoint_note(&mut self, text: &str) {
        self.sink.endpoint_note(text);
    }
    fn replay(&mut self, active: bool) {
        self.sink.replay(active);
        if !active {
            self.told().replays += 1;
        }
    }
    fn exited(&mut self, code: Option<i32>) {
        self.sink.exited(code);
    }
    fn lost(&mut self, reason: &str) {
        self.sink.lost(reason);
    }
    fn failed(&mut self, error: &anyhow::Error) {
        self.sink.failed(error);
    }
    fn foreground(&mut self) {
        self.sink.foreground();
    }
    fn replay_size(&mut self, cols: u16, rows: u16) {
        self.sink.replay_size(cols, rows);
    }
    fn broken(&mut self, reason: &str) {
        self.told().broken = Some(reason.to_string());
        self.sink.broken(reason);
    }
    fn link_down(&mut self) {
        self.told().links_down += 1;
        self.sink.link_down();
        self.sink.output(format!("\x1bc{STALE}").as_bytes());
    }
}

/// A served tab: its session, its terminal, and what its sink was told.
struct Tab {
    session: Session,
    terminal: Entity<Terminal>,
    told: Shared,
}

impl Tab {
    /// The session's id on the core, once it runs.
    fn id(&self) -> brindle_remote_protocol::SessionId {
        until("the session's id", || self.session.id_and_key().map(|(id, _)| id))
    }

    /// The program's pid, once the session has it.
    fn pid(&self) -> u32 {
        until("the session's pid", || self.session.pid())
    }

    /// What its sink was told so far.
    fn told(&self) -> std::sync::MutexGuard<'_, Told> {
        self.told.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Polls `probe` within [`HEARD_LIMIT`], scaled.
fn until<T>(what: &str, probe: impl FnMut() -> Option<T>) -> T {
    crate::test_support::wait::until(what, HEARD_LIMIT, probe)
}

/// A program for a tab: Linux's `sh -c SCRIPT`, Windows' `pwsh -Command
/// SCRIPT`.
fn program(sh: &str, pwsh: &str) -> (String, Vec<String>) {
    if cfg!(windows) {
        ("pwsh".into(), ["-NoLogo", "-NoProfile", "-Command", pwsh].map(String::from).to_vec())
    } else {
        ("/bin/sh".into(), vec!["-c".into(), sh.into()])
    }
}

/// A window whose fed tabs' sessions run on a real core.
struct Served {
    w: Window,
    core: RealCore,
    connection: Arc<Connection>,
}

impl Served {
    /// The window under the config `toml`, and a connection to a real core
    /// of the test's own; `None` when the test skips for want of the built
    /// helpers.
    fn new(tag: &str, toml: &str) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let connection = core.connect(&format!("served-{tag}-{}", std::process::id()), OFFER);
        Some(Self { w: Window::new(toml), core, connection })
    }

    /// Adds a fed tab, active and focused, whose session on the core runs
    /// `program`, its output reaching the tab through a [`Watched`] sink
    /// that fails on `fails_on`.
    fn tab(&mut self, (command, args): (String, Vec<String>), fails_on: Option<&'static str>) -> Tab {
        let sink = self.w.add_fed_tab();
        let terminal = self.w.terminal();
        let told = Shared::default();
        let watched = Watched { sink, told: told.clone(), fails_on };
        let request = SpawnRequest {
            command: Some(command),
            args,
            cwd: None,
            env: std::env::vars().collect(),
            cols: 80,
            rows: 24,
            cell_w: 8,
            cell_h: 16,
            scrollback: 0,
            policy: Policy::Kill,
            profile: Some("Shell".into()),
            cwd_required: false,
        };
        let connection = self.connection.clone();
        let session = Session::start_with(move || Ok(connection), request, Box::new(watched));
        Tab { session, terminal, told }
    }

    /// `terminal`'s visible text.
    fn screen(&mut self, terminal: &Entity<Terminal>) -> String {
        terminal.read_with(self.w.cx, |t, _| t.screen_text())
    }

    /// Lets the window take what the client delivered until `done` holds,
    /// within `app_limit` (one of the client's own, unscaled) and then
    /// [`HEARD_LIMIT`], scaled; fails with the dump and the server's logs
    /// when it doesn't.
    fn until_past(&mut self, what: &str, app_limit: std::time::Duration, mut done: impl FnMut(&mut Self) -> bool) {
        let held = eventually_past(app_limit, HEARD_LIMIT, || {
            self.w.settle();
            done(self)
        });
        if !held {
            let dump = self.w.dump();
            panic!("{what} never held; the dump:\n{dump}\n{}", self.core.logs());
        }
    }

    /// As [`Served::until_past`], within [`HEARD_LIMIT`] alone.
    fn until(&mut self, what: &str, done: impl FnMut(&mut Self) -> bool) {
        self.until_past(what, std::time::Duration::ZERO, done);
    }

    /// Waits until `terminal` shows `text`.
    fn until_shown(&mut self, terminal: &Entity<Terminal>, text: &str) {
        self.until(&format!("{text:?} shown"), |s| s.screen(terminal).contains(text));
    }

    /// The pid of the core listening now, from its `WELCOME` to a dial of
    /// its own.
    fn core_pid(&self) -> u32 {
        static PROBES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = PROBES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.core.dial(&format!("probe-{}-{n}", std::process::id()), OFFER).welcome.pid
    }

    /// The sessions the core lists to the client's connection.
    fn listed(&self) -> Vec<brindle_remote_protocol::client::SessionInfo> {
        self.connection.list().unwrap_or_else(|error| panic!("listing the sessions: {error:#}\n{}", self.core.logs()))
    }

    /// Kills the core, then waits until the client is back on a new one
    /// and `tab`'s replay has ended, past the link's loss.
    fn restart_core(&mut self, tab: &Tab) {
        let old = self.core_pid();
        self.core.kill(old);
        // A holder starts a core `CORE_GRACE` (3 s) after it lost its own,
        // the client `START_AFTER` (5 s) after; the client gives up its
        // sessions `RECONNECT_LIMIT` after.
        self.until_past("the reconnect's replay", RECONNECT_LIMIT, |_| {
            let told = tab.told();
            told.links_down == 1 && told.replays == 1
        });
        assert_ne!(self.core_pid(), old, "the same core answers");
    }

    /// Closes the window and lets go of the tabs' sessions and the
    /// connection, as a quit does, and gives the core, still running.
    fn quit(self, tabs: Vec<Tab>) -> RealCore {
        let Self { w: Window { ws, cx, .. }, core, connection } = self;
        cx.update(|window, _| window.remove_window());
        drop(ws);
        cx.run_until_parked();
        drop((tabs, connection));
        core
    }

    /// Quits ([`Served::quit`]) and stops the core: the test fails when a
    /// process of the server is left.
    fn stop(self, tabs: Vec<Tab>) {
        self.quit(tabs).stop();
    }
}

/// `local-server-core-restart` (Linux and Windows): with the core killed
/// while a tab runs a full-screen program, the client reconnects to a new
/// core and the tab gets its screen back from the replay, on the alternate
/// screen; the program keeps its pid, the session listed attached again,
/// and answers a key. (The core's side, a full-screen session rebuilt
/// after a restart, is `remote-agent/tests/core.rs`'s
/// `after_a_core_restart_a_full_screen_session_rebuilds_from_checkpoint_and_tail`.)
#[test]
fn a_full_screen_program_comes_back_after_a_core_restart_and_answers_a_key() {
    let Some(mut s) = Served::new("restart", SHELL) else { return };
    let draw = program(
        r#"printf '\033[?1049h\033[H'; i=1; while [ $i -le 20 ]; do printf 'line-%02d\n' $i; i=$((i+1)); done; read key; printf 'key=%s\n' "$key"; read never"#,
        r#"$e = [char]27; [Console]::Write("$e[?1049h$e[H"); 1..20 | ForEach-Object { 'line-{0:D2}' -f $_ }; $key = [Console]::ReadLine(); 'key=' + $key; [Console]::ReadLine()"#,
    );
    let tab = s.tab(draw, None);
    let terminal = tab.terminal.clone();
    s.until_shown(&terminal, "line-20");
    let pid = tab.pid();

    s.restart_core(&tab);
    s.until_shown(&terminal, "line-20");
    let screen = s.screen(&terminal);
    assert!(screen.contains("line-01") && !screen.contains(STALE), "the replayed screen:\n{screen}");
    let mode = s.w.line("screen").unwrap_or_default();
    assert!(mode.contains("ALT_SCREEN"), "not on the alternate screen after the replay: {mode}");
    let id = tab.id();
    let listed = s.listed();
    assert!(listed.iter().any(|info| info.session == id && info.pid == pid && info.attached), "{listed:?}");

    tab.session.input(b"G\r");
    s.until_shown(&terminal, "key=G");
    let mode = s.w.line("screen").unwrap_or_default();
    assert!(mode.contains("ALT_SCREEN"), "not on the alternate screen after the key: {mode}");
    s.stop(vec![tab]);
}

/// Notifications for every tab, so the window's focus doesn't matter.
const ALWAYS: &str = "[notifications]\nwhen = \"always\"\n";

/// `local-server-replay-quiet` (Linux and Windows): a bell, an OSC 9, and
/// an OSC 7501 `blocked` record notify once each, live, and not again when
/// the core restarts and the tab gets its replay, which brings the status
/// record back. The program prints `replayed-2` on a line typed after the
/// replay: that output follows the replay on the same connection, so once
/// it shows, the window has taken the whole replay. A restarted core's
/// replay is a rendered screen, which carries the status record but no bell
/// or OSC 9, so the record is what the terminal's replay quieting holds
/// back here; its bell and notification arms are
/// `terminal::tests::a_replay_raises_no_attention_but_keeps_its_state`'s.
#[test]
fn a_replay_after_a_core_restart_notifies_nothing_and_brings_the_status_back() {
    let Some(mut s) = Served::new("quiet", &format!("{SHELL}\n{ALWAYS}")) else { return };
    s.w.activate();
    let attention = program(
        r#"printf '\a\033]9;Ping\a\033]7501;state=blocked:kind=permission:app=e2e:msg=T2s/\033\\'; read go; echo replayed-$((1+1)); read never"#,
        r#"[Console]::Write("`a`e]9;Ping`a`e]7501;state=blocked:kind=permission:app=e2e:msg=T2s/`a"); $null = [Console]::ReadLine(); 'replayed-' + (1+1); [Console]::ReadLine()"#,
    );
    let tab = s.tab(attention, None);
    let mut live = Vec::new();
    s.until("the live notifications", |s| {
        live.extend(s.w.notices.take());
        ["bell\t", "osc9\t", "osc7501\t"].iter().all(|kind| live.iter().any(|line| line.starts_with(kind)))
    });
    for kind in ["bell\t", "osc9\t", "osc7501\t"] {
        assert_eq!(live.iter().filter(|line| line.starts_with(kind)).count(), 1, "{kind}: {live:?}");
    }
    let record = "state=blocked kind=permission app=\"e2e\" msg=\"Ok?\"";
    assert_eq!(s.w.line("status").as_deref(), Some(record), "live");

    s.restart_core(&tab);
    tab.session.input(b"go\r");
    let terminal = tab.terminal.clone();
    s.until_shown(&terminal, "replayed-2");
    assert!(!s.screen(&terminal).contains(STALE), "the replay didn't redraw the tab");
    assert_eq!(s.w.notices.take(), Vec::<String>::new(), "the replay notified");
    assert_eq!(s.w.line("status").as_deref(), Some(record), "after the replay");
    s.stop(vec![tab]);
}

/// Two tabs whose holder is killed (what an out-of-memory kill of its scope
/// does, OpenSpec change `server-survives-oom`): both stay open, the one
/// in the background too, each on its last screen with the line saying the
/// session was lost and why. An agent zone's side is
/// `agent::view::tests::real_core::continues::an_agent_whose_holder_is_killed_is_continued_on_the_same_session`.
#[cfg(unix)]
#[test]
fn tabs_whose_holder_is_killed_stay_open_and_say_their_sessions_were_lost() {
    let Some(mut s) = Served::new("hlost-tabs", SHELL) else { return };
    let waiting = |word: &str| program(&format!("echo {word}-ready; read never"), "");
    let behind = s.tab(waiting("behind"), None);
    let shown = s.tab(waiting("shown"), None);
    let tabs = [(behind.terminal.clone(), "behind-ready"), (shown.terminal.clone(), "shown-ready")];
    for (terminal, ready) in &tabs {
        s.until_shown(terminal, ready);
    }
    let holders = s.core.role_pids("hold");
    let [holder] = holders.as_slice() else { panic!("holders: {holders:?}") };

    s.core.kill(*holder);
    for (terminal, ready) in &tabs {
        s.until_shown(terminal, "Session lost: the terminal server lost it: its holder ended");
        assert!(s.screen(terminal).contains(ready), "the last screen went");
    }
    assert_eq!(s.w.tabs(), (3, Some(2)), "both tabs open");
    assert!(s.listed().is_empty(), "the core still lists them");
    s.stop(vec![behind, shown]);
}

/// What the failing tab's program prints, in one write, and its sink
/// panics on.
const SINK_PANIC: &str = "brindle-test-sink-panic";

/// `local-server-sink-panic` (Linux and Windows): Brindle's emulator
/// failing on one tab's output lets go of that tab's session: the tab
/// stays open saying Brindle can't show the session and that it can be
/// attached again, and the core lists the session detached, its program
/// running. The other tab, whose session is on the same connection, keeps
/// showing its program's output and taking input, attached. After a quit
/// (the window, the sessions' handles, and the connection let go), a new
/// connection still finds it listed, detached. (The client's side, the
/// broken session detached and the other still fed, is
/// `server::client::connection::tests::a_sink_that_panics_is_told_broken_and_its_session_detached`.)
#[test]
fn an_emulator_failing_on_one_tab_lets_its_session_go_and_the_other_runs_on() {
    let Some(mut s) = Served::new("panic", SHELL) else { return };
    let echoing = program(
        "echo left-ready; while read line; do echo got-$line; done",
        "'left-ready'; while ($true) { 'got-' + [Console]::ReadLine() }",
    );
    let left = s.tab(echoing, None);
    let failing = program(
        "echo right-ready; read go; printf '%s-%s\\n' brindle-test sink-panic; read never",
        "'right-ready'; $null = [Console]::ReadLine(); [Console]::Write(('{0}-{1}' -f 'brindle-test','sink-panic')); [Console]::ReadLine()",
    );
    let right = s.tab(failing, Some(SINK_PANIC));
    let (left_terminal, right_terminal) = (left.terminal.clone(), right.terminal.clone());
    s.until_shown(&left_terminal, "left-ready");
    s.until_shown(&right_terminal, "right-ready");
    let (right_id, right_pid) = (right.id(), right.pid());

    right.session.input(b"go\r");
    s.until_shown(&right_terminal, "Brindle can't show this session any more");
    let screen = s.screen(&right_terminal);
    assert!(screen.contains("attach it again"), "the broken line:\n{screen}");
    assert!(right.told().broken.as_deref().is_some_and(|reason| reason.contains(SINK_PANIC)), "{:?}", right.told());
    assert_eq!(s.w.tabs(), (3, Some(2)), "both tabs open");
    s.until("the core lists the broken session detached", |s| {
        let listed = s.listed();
        listed.iter().any(|info| info.session == right_id && info.pid == right_pid && !info.attached)
            && listed.iter().any(|info| info.session != right_id && info.attached)
    });

    left.session.input(b"fine\r");
    s.until_shown(&left_terminal, "got-fine");

    let mut core = s.quit(vec![left, right]);
    let after = core.connect(&format!("after-{}", std::process::id()), OFFER);
    let listed = after.list().unwrap_or_else(|error| panic!("listing after the quit: {error:#}"));
    assert!(
        listed.iter().any(|info| info.session == right_id && info.pid == right_pid && !info.attached),
        "the let-go session after the quit: {listed:?}"
    );
    drop(after);
    core.stop();
}
