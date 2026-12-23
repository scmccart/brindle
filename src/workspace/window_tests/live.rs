//! Tabs whose terminals are real sessions on one `RealCore` (OpenSpec change
//! `e2e-move-down`, task 6.4): [`Live`] opens a `Workspace` test window whose
//! every terminal start (a launch's tab, a new tab, a split) is
//! `Terminal::spawn_with` on one connection of Brindle's own client to the
//! fixture's core (design D3 and D4), so what the window does to a zone, a
//! tab or itself (Close Zone, Close Tab, Close Window, typed input, the
//! layouts the recorder sends) reaches a real session through the
//! terminal's own backend, as in Brindle, and the test reads what the core
//! lists. Where Brindle would make a new connection through
//! `client::shared` once the last one ended, the test's starts keep the one
//! connection, which a test that loses it doesn't need. The window's local
//! server (design D8) is the core too, so an attach or the sessions
//! palette, which use the process's connection to this machine's server,
//! reach it; [`Live::helperless`] opens a window on Brindle's own starts
//! instead, its helper looked for in a directory of the test's.
//!
//! Its shell is `/bin/sh`, or on Windows PowerShell 7; two tests are
//! Windows's alone (`cfg(windows)`), which run the title tick's look at a
//! real session's program.

use std::sync::Arc;

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client::SessionInfo;

use super::*;
use crate::server::client::Connection;
use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
use crate::test_support::wait::eventually_past;
use crate::zone_view::TestStarts;

/// The one profile, `Shell`: `/bin/sh`, or on Windows a PowerShell 7 with
/// no profile of its own.
const LIVE: &str = if cfg!(windows) {
    "[[profiles]]\nname = \"Shell\"\ncommand = \"pwsh\"\nargs = [\"-NoLogo\", \"-NoProfile\"]\n"
} else {
    "[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n"
};

/// How long a test waits for a program's own work, before
/// [`wait::limit`](crate::test_support::wait::limit)'s scale: PowerShell
/// starting, echoing a typed line and running it, and the title that follows.
/// [`HEARD_LIMIT`] is for one message to arrive, and these are many. On
/// Windows, with 12 copies of one test beside the workspace's tests, the
/// longest of 600 waits for the prompt was 9.1 s, for the title `PING`
/// 11.3 s, and for `pwsh` after ping 31.2 s. A passing run waits no longer.
const PROGRAM_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// A window whose terminals are real sessions on one connection to a real
/// core of the test's own.
struct Live {
    w: Window,
    core: RealCore,
    connection: Arc<Connection>,
    /// Kept for the window's starts, which may hold the connection.
    starts: Starts,
    /// The core as the window's local server ([`RealCore::local_server`]),
    /// whose connection the process keeps until [`Live::stop`] cuts it.
    local: LocalServer,
    /// Close Window ran: the window is gone, and only the core is read.
    closed: bool,
}

impl Live {
    /// The window opened as a plain launch opens it, one tab of `Shell`
    /// ([`LIVE`]), its session starting; `None` when the test skips for
    /// want of the built helpers. `tag` names the test (short: it is part
    /// of the server's socket paths).
    fn new(tag: &str) -> Option<Self> {
        Self::launched(tag, Launch::Request(LaunchRequest::profile(0)))
    }

    /// The window opening `launch` under [`LIVE`], every terminal it
    /// starts a real session on the test's connection.
    fn launched(tag: &str, launch: Launch) -> Option<Self> {
        Self::launched_under(tag, LIVE, launch, None)
    }

    /// As [`Live::launched`], under the config `toml`, with the app's
    /// secrets over `secrets` (the test stand-in) when given.
    fn launched_under(
        tag: &str,
        toml: &str,
        launch: Launch,
        secrets: Option<crate::secrets::store::Store>,
    ) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let connection = core.connect(&format!("live-{tag}-{}", std::process::id()), OFFER);
        let on = connection.clone();
        let starts = TestStarts::terminals(move |asked, config, cx| {
            let on = on.clone();
            let (profile, host, command, cwd) = (&asked.profile, &asked.host, asked.command.clone(), asked.cwd.clone());
            cx.new(|cx| Terminal::spawn_with(profile, host, command, cwd, config, move || Ok(on), cx))
        });
        // This machine's server, for what the window reaches through the
        // process's connection to it (an attach, the sessions palette).
        let local = core.local_server();
        let starts = starts.starts();
        let w = Window::launched_with(toml, launch, starts.clone(), local.clone(), secrets);
        Some(Self { w, core, connection, starts, local, closed: false })
    }

    /// A window whose starts are Brindle's own (`Starts::Server`: a tab's
    /// `Terminal::spawn`, its session on the process's connection to this
    /// machine's server), that server being the core, running already (the
    /// test's connection started it), with its helper looked for beside a
    /// Brindle in an empty directory of the test's, which it returns. The
    /// window opens `Shell`'s tab as a plain launch does.
    fn helperless(tag: &str) -> Option<(Self, PathBuf)> {
        let core = RealCore::new(tag)?;
        let connection = core.connect(&format!("live-{tag}-{}", std::process::id()), OFFER);
        let bin = core.work().join("bin");
        std::fs::create_dir_all(&bin).expect("the test's Brindle directory");
        let local = core.local_server_beside(&bin);
        let launch = Launch::Request(LaunchRequest::profile(0));
        let w = Window::launched_on(LIVE, launch, Starts::Server, local.clone());
        Some((Self { w, core, connection, starts: Starts::Server, local, closed: false }, bin))
    }

    /// The pids of the server's holders: by their command lines on Linux;
    /// on Windows, where its processes run one image, every process of the
    /// server (a session's program is never the core's child).
    fn holders(&self) -> Vec<u32> {
        #[cfg(unix)]
        {
            self.core.role_pids("hold")
        }
        #[cfg(windows)]
        {
            self.core.server_pids()
        }
    }

    /// Lets the window take what the client delivered until `done` holds,
    /// within `app_limit` (one of the client's own, unscaled) and then
    /// [`HEARD_LIMIT`], scaled; fails with the dump, while there is a
    /// window, and the server's logs when it doesn't.
    fn until_past(&mut self, what: &str, app_limit: std::time::Duration, done: impl FnMut(&mut Self) -> bool) {
        self.until_within(what, app_limit, HEARD_LIMIT, done);
    }

    /// As [`Live::until_past`], within [`PROGRAM_LIMIT`]: `done` holds once
    /// a program has done some work of its own.
    fn until_program(&mut self, what: &str, done: impl FnMut(&mut Self) -> bool) {
        self.until_within(what, std::time::Duration::ZERO, PROGRAM_LIMIT, done);
    }

    fn until_within(
        &mut self,
        what: &str,
        app_limit: std::time::Duration,
        limit: std::time::Duration,
        mut done: impl FnMut(&mut Self) -> bool,
    ) {
        let held = eventually_past(app_limit, limit, || {
            self.w.settle();
            done(self)
        });
        if !held {
            let dump = if self.closed { "(the window is closed)".to_string() } else { self.w.dump() };
            panic!("{what} never held; the dump:\n{dump}\n{}", self.core.logs());
        }
    }

    /// As [`Live::until_past`], within [`HEARD_LIMIT`] alone.
    fn until(&mut self, what: &str, done: impl FnMut(&mut Self) -> bool) {
        self.until_past(what, std::time::Duration::ZERO, done);
    }

    /// `terminal`'s visible text.
    fn screen(&mut self, terminal: &Entity<Terminal>) -> String {
        terminal.read_with(self.w.cx, |t, _| t.screen_text())
    }

    /// Waits until `terminal` shows `text`.
    fn until_shown(&mut self, terminal: &Entity<Terminal>, text: &str) {
        let terminal = terminal.clone();
        self.until_program(&format!("{text:?} shown"), |s| s.screen(&terminal).contains(text));
    }

    /// The id of `terminal`'s session on the core, once it runs.
    fn session(&mut self, terminal: &Entity<Terminal>) -> SessionId {
        let terminal = terminal.clone();
        let mut id = None;
        self.until("the session running", |s| {
            id = terminal.read_with(s.w.cx, |t, _| t.server_session()).map(|(id, _)| id);
            id.is_some()
        });
        id.expect("the session's id")
    }

    /// The sessions the core lists to the window's connection.
    fn listed(&self) -> Vec<SessionInfo> {
        self.connection.list().unwrap_or_else(|error| panic!("listing the sessions: {error:#}\n{}", self.core.logs()))
    }

    /// Session `id`, as the core lists it, if it does.
    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        self.listed().into_iter().find(|info| info.session == id)
    }

    /// Session `id`'s program's pid, as the core lists it.
    fn pid(&self, id: SessionId) -> u32 {
        self.info(id).unwrap_or_else(|| panic!("session {id} isn't listed: {:?}", self.listed())).pid
    }

    /// Close Window, which quits: the window records itself, its terminals
    /// leave their programs as their `Closing` says, and it is removed.
    fn close_window(&mut self) {
        self.w.action("close_window");
        self.closed = true;
    }

    /// The server's core and holder pids, with one tab's session `id`
    /// running: by their command lines on Linux; on Windows, where they
    /// run one image, the holder is the parent of the session's program
    /// and the core the other server process.
    fn core_and_holder(&self, id: SessionId) -> (Vec<u32>, Vec<u32>) {
        #[cfg(unix)]
        {
            let _ = id;
            (self.core.role_pids("serve"), self.core.role_pids("hold"))
        }
        #[cfg(windows)]
        {
            let holder = crate::server::client::real_core::process_parent(self.pid(id));
            let all = self.core.server_pids();
            let holders: Vec<u32> = all.iter().copied().filter(|&pid| Some(pid) == holder).collect();
            (all.into_iter().filter(|pid| !holders.contains(pid)).collect(), holders)
        }
    }

    /// One turn of the title tick (`Workspace::new`'s once-a-second look
    /// at the terminals' programs) on the test's clock, then the window
    /// until it has taken what the look found.
    #[cfg(windows)]
    fn tick(&mut self) {
        self.w.cx.executor().advance_clock(std::time::Duration::from_secs(1));
        self.w.settle();
    }

    /// Runs the title tick until tab 1's line (its title in quotes, and
    /// `(active)`: the one tab is active) is `"TITLE" (active)`.
    #[cfg(windows)]
    fn until_titled(&mut self, title: &str) {
        let want = format!("\"{title}\" (active)");
        let program = self.w.terminal().read_with(self.w.cx, |t, _| t.detection_root());
        // The processes under the tab's program, printed as they change
        // (shown only when the test fails): a look of this test's own, just
        // after the tick's.
        let mut seen = String::new();
        self.until_program(&format!("the tab titled {title:?}"), |s| {
            s.tick();
            if let Some(root) = program {
                let tree = crate::terminal::process::tree_under(root);
                if tree != seen {
                    eprintln!("waiting for {title:?}, under the tab's program:\n{tree}");
                    seen = tree;
                }
            }
            s.w.line("tab 1").as_deref() == Some(want.as_str())
        });
    }

    /// Closes the window, if Close Window hasn't, lets go of its terminals
    /// and the connection, cuts the process's connection to the window's
    /// local server, if one was made, so it never reconnects, and stops the
    /// core: the test fails when a process of the server is left.
    fn stop(self) {
        let Self { w: Window { ws, cx, .. }, mut core, connection, starts, local, closed } = self;
        if !closed {
            cx.update(|window, _| window.remove_window());
        }
        drop(ws);
        cx.run_until_parked();
        drop((starts, connection));
        if let Some(shared) = local.existing() {
            let limit = crate::test_support::wait::limit(HEARD_LIMIT);
            shared.flush(std::time::Instant::now() + limit);
            shared.sever();
        }
        core.stop();
    }
}

/// Whether process `pid` runs (and isn't a zombie), from `/proc`.
#[cfg(target_os = "linux")]
fn running(pid: u32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.rsplit_once(") ").is_some_and(|(_, rest)| !rest.starts_with('Z'))
}

/// Whether process `pid` still exists, from the process list.
#[cfg(windows)]
fn running(pid: u32) -> bool {
    crate::server::client::real_core::process_exists(pid)
}

/// The parent of process `pid`, from `/proc`.
#[cfg(target_os = "linux")]
fn parent_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // `pid (comm) state ppid …`: the name may hold spaces and parentheses.
    stat[stat.rfind(')')? + 1..].split_whitespace().nth(1)?.parse().ok()
}

/// The parent of process `pid`, from a process snapshot.
#[cfg(windows)]
fn parent_of(pid: u32) -> Option<u32> {
    crate::server::client::real_core::process_parent(pid)
}

/// What a tab's shell is typed: `unix` for `/bin/sh`, `pwsh` for PowerShell.
fn typed(unix: &'static str, pwsh: &'static str) -> &'static str {
    if cfg!(windows) { pwsh } else { unix }
}

/// `local-server-close-zone`: Close Zone on the right zone of a
/// split tab ends that zone's program on the core (its session no longer
/// listed, its process gone) and leaves the tab one zone, with no zones
/// line, the left zone's output on its screen and its session running,
/// attached. Close Window then quits, which leaves that session detached,
/// its program still running. (Closing a zone is `Terminal::close`, a
/// `CLOSE`; quitting is `Terminal::quit_with`, a `DETACH`.)
#[test]
fn closing_a_zone_ends_its_program_and_quitting_leaves_the_other_detached() {
    let Some(mut s) = Live::new("close-zone") else { return };
    let left = s.w.terminal();
    s.w.send(typed("printf 'left-%s\\n' zone\r", "'left-{0}' -f 'zone'\r"));
    s.until_shown(&left, "left-zone");
    s.w.action("split_zone_right");
    let right = s.w.terminal();
    s.w.send(typed("printf 'zoned-%s\\n' 42; exec sleep 1000\r", "'zoned-{0}' -f 42; Start-Sleep 1000\r"));
    s.until_shown(&right, "zoned-42");
    let (left_id, right_id) = (s.session(&left), s.session(&right));
    let (left_pid, right_pid) = (s.pid(left_id), s.pid(right_id));
    assert!(running(right_pid), "the right zone's program {right_pid} doesn't run");

    s.w.action("close_zone");
    assert_eq!((s.w.tabs(), s.w.line("zones")), ((1, Some(0)), None), "after Close Zone");
    assert_eq!(s.w.terminal(), left, "the zone left isn't the left one");
    assert!(s.screen(&left).contains("left-zone"), "the left zone's screen: {:?}", s.screen(&left));
    s.until("the closed zone's session gone and its program ended", |s| {
        s.info(right_id).is_none() && !running(right_pid)
    });
    let kept = s.info(left_id);
    assert!(kept.as_ref().is_some_and(|info| info.attached && info.pid == left_pid), "the left zone's session: {kept:?}");

    s.close_window();
    s.until("the left zone's session detached", |s| {
        s.info(left_id).is_some_and(|info| !info.attached && info.pid == left_pid)
    });
    assert!(running(left_pid), "the detached session's program {left_pid} ended");
    s.stop();
}

/// `local-server-close-command`: a tab launched with a command
/// (`brindle terminal -e`), its program running, ends with the window:
/// Close Window quits, its session closes rather than detaches, so the
/// program ends and the core lists no session.
#[test]
fn a_command_tabs_program_ends_when_its_window_closes() {
    let (program, args) = if cfg!(windows) {
        ("pwsh", vec!["-NoLogo", "-NoProfile", "-Command", "'commanded-{0}' -f 42; Start-Sleep 1000"])
    } else {
        ("/bin/sh", vec!["-c", "printf 'commanded-%s\\n' 42; exec sleep 1000"])
    };
    let launch = LaunchRequest {
        profile: 0,
        with: LaunchWith::Command(program.into(), args.into_iter().map(String::from).collect()),
        cwd: None,
    };
    let Some(mut s) = Live::launched("close-cmd", Launch::Request(launch)) else { return };
    let tab = s.w.terminal();
    s.until_shown(&tab, "commanded-42");
    let id = s.session(&tab);
    let pid = s.pid(id);
    assert!(running(pid), "the command {pid} doesn't run");

    s.close_window();
    s.until("no session listed and the command ended", |s| s.listed().is_empty() && !running(pid));
    s.stop();
}

/// `local-server-layout-live`: while Brindle runs, the recorder's
/// tick (`Workspace::send_layouts`, which `main.rs` calls once a second)
/// gives a split tab's sessions the tab's layout, so a Brindle killed with
/// no `DETACH` still leaves it: after one tick, the window's connection is
/// cut as a killed process's is (`Connection::sever`), and the core lists
/// both sessions detached, each with the same layout, a horizontal split
/// naming both sessions' keys.
#[test]
fn a_split_tabs_layout_reaches_its_sessions_while_brindle_runs() {
    let Some(mut s) = Live::new("layout-live") else { return };
    let left = s.w.terminal();
    s.w.action("split_zone_right");
    let right = s.w.terminal();
    let ids = [s.session(&left), s.session(&right)];
    let keys: Vec<String> = ids.iter().map(|&id| s.info(id).expect("listed").key).collect();
    assert!(keys.iter().all(|key| !key.is_empty()), "the sessions' keys: {keys:?}");

    let ws = s.w.ws.clone();
    s.w.cx.update(|_, cx| ws.read(cx).send_layouts(cx));
    let limit = crate::test_support::wait::limit(HEARD_LIMIT);
    assert!(s.connection.flush(std::time::Instant::now() + limit), "the layouts were never written");
    s.connection.sever();

    let probe = s.core.connect(&format!("layout-live-probe-{}", std::process::id()), OFFER);
    let mut listed = Vec::new();
    s.until("both sessions listed detached with a layout", |_| {
        listed = probe.list().unwrap_or_default();
        listed.len() == 2 && listed.iter().all(|info| !info.attached && info.layout.is_some())
    });
    let layouts: Vec<&serde_json::Value> = listed.iter().filter_map(|info| info.layout.as_ref()).collect();
    assert_eq!(layouts[0], layouts[1], "the sessions' layouts differ");
    let zones = &layouts[0]["zones"];
    assert_eq!(zones["split"], "horizontal", "not the split: {}", layouts[0]);
    let named = [&zones["first"]["key"], &zones["second"]["key"]].map(|key| key.as_str().unwrap_or_default().to_string());
    assert_eq!(named.to_vec(), keys, "the layout's keys, left then right: {}", layouts[0]);
    drop(probe);
    s.stop();
}

/// `local-server-reused-id`: a tab's session lost with its core
/// and its holder, so the next core starts its ids again and a new tab's
/// session, on the same connection, gets the lost one's id. Typed into and
/// closed, the lost tab reaches nothing: the new tab's program shows none
/// of that input and runs on, attached, the core's only session.
///
/// The core is killed first and then at once its holder (a holder starts a
/// core of its own 3 s after it lost its core), so no core adopts the
/// session and keeps its id; and the session is still the connection's
/// when the core goes, so the connection reconnects (Brindle's client
/// starts a core `START_AFTER` after) and the new tab's session is on it,
/// where only the key tells the two sessions apart.
#[test]
fn a_lost_tabs_input_and_close_never_reach_the_session_that_reused_its_id() {
    use crate::server::client::real_core::RECONNECT_LIMIT;

    let Some(mut s) = Live::new("reused-id") else { return };
    let lost = s.w.terminal();
    s.w.send(typed("printf 'first-%s\\n' up\r", "'first-{0}' -f 'up'\r"));
    s.until_shown(&lost, "first-up");
    let lost_id = s.session(&lost);
    let (cores, holders) = s.core_and_holder(lost_id);
    assert_eq!((cores.len(), holders.len()), (1, 1), "the core {cores:?} and the holder {holders:?}");
    s.core.kill(cores[0]);
    s.core.kill(holders[0]);
    s.until_past("the tab's session lost after the reconnect", RECONNECT_LIMIT, |s| {
        s.screen(&lost).contains("Session lost:")
    });

    s.w.action("new_tab");
    let new = s.w.terminal();
    s.w.send(typed("printf 'second-%s\\n' up\r", "'second-{0}' -f 'up'\r"));
    s.until_shown(&new, "second-up");
    let id = s.session(&new);
    assert_eq!(id, lost_id, "the new tab's session got another id than the lost one's, so the test proves nothing");
    let pid = s.pid(id);

    s.w.action("prev_tab");
    assert_eq!(s.w.terminal(), lost, "prev_tab didn't go to the lost tab");
    s.w.send("echo leaked\r");
    s.w.action("close_tab");
    assert_eq!((s.w.tabs(), s.w.terminal()), ((1, Some(0)), new.clone()), "after closing the lost tab");
    s.w.send(typed("printf 'alive-%s\\n' 2\r", "'alive-{0}' -f 2\r"));
    s.until_shown(&new, "alive-2");
    let screen = s.screen(&new);
    assert!(!screen.contains("leaked"), "the lost tab's input reached the new tab:\n{screen}");
    let listed = s.listed();
    assert!(
        matches!(listed.as_slice(), [info] if info.session == id && info.pid == pid && info.attached),
        "want only the new tab's session {id} (pid {pid}) attached: {listed:?}"
    );
    s.stop();
}

/// `local-server-palette-highlight`: the sessions palette keeps its
/// highlight by identity. Four sessions are left detached on the window's
/// own server (its `LocalServer`, design D8), each titled and showing its
/// marker (`mk1` … `mk4`), listed newest first. Down and the kill
/// (ctrl-shift-delete) end the second row's session, `mk3`, on the core,
/// and its row goes, the highlight passing to the row that was third,
/// `mk2`; enter then attaches that session, `mk2`, as a new tab showing its
/// marker and no other's, the others staying detached.
#[test]
fn the_sessions_palette_keeps_its_highlight_through_a_kill_and_attaches_that_session() {
    let Some(mut s) = Live::new("pal-hl") else { return };
    let probe = s.core.connect(&format!("pal-hl-probe-{}", std::process::id()), OFFER);
    let mut detached = Vec::new();
    for n in 1..=4u32 {
        let marker = format!("mk{n}-{}", n + 1);
        let (program, args) = marked(&format!("mk{n}"), &marker);
        let mut session = s.core.spawn_terminal(&probe, detaching(program, args));
        session.until_output(&marker);
        // Its id comes with the core's answer, which its output can pass.
        let id = crate::test_support::wait::until("the session's id", HEARD_LIMIT, || {
            session.session.id_and_key().map(|(id, _)| id)
        });
        session.session.detach_with(None);
        detached.push((id, session));
    }
    let ids: Vec<SessionId> = detached.iter().map(|(id, _)| *id).collect();
    s.until_program("the four sessions listed detached and titled", |s| {
        ids.iter().all(|&id| s.info(id).is_some_and(|info| !info.attached && info.title.starts_with("mk")))
    });
    let labels = |rows: &[String]| -> Vec<String> {
        rows.iter().map(|row| row.split("  ").next().unwrap_or_default().to_string()).collect()
    };

    s.w.action("attach_session");
    let mut palette = None;
    s.until("the sessions palette open with the four sessions", |s| {
        palette = s.w.block("palette");
        palette.as_ref().is_some_and(|(_, rows)| rows.len() == 4)
    });
    let (header, rows) = palette.expect("the palette");
    assert_eq!(labels(&rows), ["mk4", "mk3", "mk2", "mk1"], "newest first: {header} {rows:?}");

    s.w.keys("down");
    s.w.keys("ctrl-shift-delete");
    let mut palette = None;
    s.until("mk3's session ended and its row gone", |s| {
        palette = s.w.block("palette");
        s.info(ids[2]).is_none() && palette.as_ref().is_some_and(|(_, rows)| rows.len() == 3)
    });
    let (header, rows) = palette.expect("the palette");
    assert_eq!(labels(&rows), ["mk4", "mk2", "mk1"], "after the kill: {header} {rows:?}");
    assert!(header.ends_with(" highlighted=1"), "the highlight isn't on the row that was third, mk2: {header} {rows:?}");
    for (n, id) in [(1, ids[0]), (2, ids[1]), (4, ids[3])] {
        assert!(s.info(id).is_some(), "mk{n}'s session went with the kill: {:?}", s.listed());
    }

    s.w.keys("enter");
    assert_eq!(s.w.block("palette"), None, "the palette is still open");
    s.until("mk2's session attached", |s| s.info(ids[1]).is_some_and(|info| info.attached));
    let tab = s.w.terminal();
    s.until_shown(&tab, "mk2-3");
    let screen = s.screen(&tab);
    for other in ["mk1-2", "mk4-5"] {
        assert!(!screen.contains(other), "the attached tab shows {other}:\n{screen}");
    }
    for id in [ids[0], ids[3]] {
        assert!(s.info(id).is_some_and(|info| !info.attached), "session {id} was attached: {:?}", s.listed());
    }
    assert_eq!(s.w.tabs(), (2, Some(1)), "the attached session's tab, after the launch's, active");
    drop((detached, probe));
    s.stop();
}

/// The program a detached session runs: titled `title`, printing `marker`
/// (`NAME-N`, its number made by the shell, so it shows only as output),
/// then waiting.
fn marked(title: &str, marker: &str) -> (&'static str, Vec<String>) {
    let (name, number) = marker.rsplit_once('-').expect("a marker NAME-N");
    if cfg!(windows) {
        let script = format!("[Console]::Title = '{title}'; '{name}-{{0}}' -f {number}; Start-Sleep 1000");
        ("pwsh", ["-NoLogo", "-NoProfile", "-Command"].into_iter().map(String::from).chain([script]).collect())
    } else {
        let script = format!("printf '\\033]0;{title}\\007{name}-%s\\n' {number}; exec sleep 1000");
        ("/bin/sh", vec!["-c".into(), script])
    }
}

/// A request to run `program` with `args` in a session that keeps running
/// when its client goes, as a profile's does.
fn detaching(program: &str, args: Vec<String>) -> crate::server::client::SpawnRequest {
    crate::server::client::SpawnRequest {
        command: Some(program.into()),
        args,
        cwd: None,
        env: std::env::vars().collect(),
        cols: 80,
        rows: 24,
        cell_w: 8,
        cell_h: 16,
        scrollback: 1000,
        policy: brindle_remote_protocol::client::Policy::Detach,
        profile: Some("Shell".into()),
        cwd_required: false,
    }
}

/// `local-server-palette-unlisted`: with `BRINDLE_SERVER_HELPER` naming a
/// missing file, this machine's server can't be listed: the sessions
/// palette opens with this machine's row saying it could not list its
/// sessions, and why (the lookup's error), and no row saying nothing is
/// detached. The window's local server is one whose lookup reads that
/// variable (design D8), so the listing fails on this machine's branch,
/// not a remote endpoint's; no core is started.
#[test]
fn the_sessions_palette_says_why_this_machines_sessions_could_not_be_listed() {
    use crate::server::ServerHelper;
    use crate::server::client::Endpoint;

    let dir = crate::test_support::TempDir::new("unlisted");
    let missing = dir.join("no-helper").join("brindle-remote");
    let helper = ServerHelper::beside(&dir.join("bin"), Some(missing.clone().into_os_string()));
    let local = LocalServer::serving(&Endpoint::at(PathBuf::new(), dir.join("server")), helper);
    let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
    let mut w = Window::launched_on(LIVE, launch, TestStarts::fed().starts(), local);

    w.action("attach_session");
    let (header, rows) = w.block("palette").expect("the sessions palette opened");
    let why = format!("BRINDLE_SERVER_HELPER does not name a file: {}", missing.display());
    assert!(
        rows.iter().any(|row| row.starts_with("this machine  could not list sessions: ") && row.contains(&why)),
        "no row says this machine's sessions could not be listed, and why ({why}): {header} {rows:?}"
    );
    assert!(!rows.iter().any(|row| row.starts_with("No detached sessions")), "a row says nothing is detached: {rows:?}");
}

/// `local-server-no-helper`: with no helper beside Brindle, the launch's
/// tab shows the missing-helper error naming `BRINDLE_SERVER_HELPER`; once
/// the helper is put there, a new tab (Brindle's own start, through the
/// same local server, design D8) finds it, so the lookup isn't kept from
/// the failed start, and runs in the server: its typed command runs, the
/// core lists its session attached, and its program's parent is one of
/// the server's holders.
#[test]
fn a_tab_opened_once_the_helper_is_beside_brindle_runs_in_the_server() {
    let Some((mut s, bin)) = Live::helperless("no-helper") else { return };
    let first = s.w.terminal();
    s.until_shown(&first, "terminal server helper not found");
    let screen = s.screen(&first);
    assert!(screen.contains("BRINDLE_SERVER_HELPER"), "the error names no variable:\n{screen}");

    let installed = bin.join(format!("brindle-remote{}", std::env::consts::EXE_SUFFIX));
    std::fs::hard_link(s.core.helper(), &installed)
        .or_else(|_| std::fs::copy(s.core.helper(), &installed).map(drop))
        .expect("putting the helper beside Brindle");
    s.w.action("new_tab");
    let tab = s.w.terminal();
    assert_ne!(tab, first, "no new tab");
    s.w.send(typed("printf 'in-%s\\n' server\r", "'in-{0}' -f 'server'\r"));
    s.until_shown(&tab, "in-server");
    let id = s.session(&tab);
    let info = s.info(id).unwrap_or_else(|| panic!("the new tab's session isn't listed: {:?}", s.listed()));
    assert!(info.attached, "the new tab's session isn't attached: {info:?}");
    let (parent, holders) = (parent_of(info.pid), s.holders());
    assert!(
        parent.is_some_and(|pid| holders.contains(&pid)),
        "the program {}'s parent {parent:?} isn't one of the holders {holders:?}",
        info.pid
    );

    s.w.action("prev_tab");
    assert_eq!((s.w.tabs(), s.w.terminal()), ((2, Some(0)), first.clone()), "the failed tab isn't kept, first");
    let screen = s.screen(&first);
    assert!(screen.contains("terminal server helper not found"), "the failed tab's screen:\n{screen}");
    s.stop();
}

/// `windows-title-child` (Windows): under the console's default title, the
/// program's path, the title tick names the tab after the newest process
/// under its program: `PING`, as `PING.EXE` is named on disk, while ping
/// runs, then `pwsh` once it has exited. Ping runs until the test ends it,
/// after the tab is named for it, so a slow look can't miss it. It is ended
/// by its pid: a typed Ctrl+C left it running on CI's elevated runner. Elevated PowerShell (as on CI)
/// sets a title of its own, so the default is set first. (The case's rename
/// half, a manual title kept over a later OSC 2 one and cleared back to it,
/// is `fed.rs`'s `a_renamed_tab_keeps_its_title_until_cleared`.)
#[cfg(windows)]
#[test]
fn a_tab_under_the_consoles_default_title_is_named_after_its_newest_program() {
    let Some(mut s) = Live::new("title-child") else { return };
    let tab = s.w.terminal();
    s.until_shown(&tab, "PS ");
    s.w.send("[Console]::Title = (Get-Process -Id $PID).Path; ping -t 127.0.0.1\r");
    s.until_titled("PING");
    let root = tab.read_with(s.w.cx, |t, _| t.detection_root()).expect("the tab's program");
    let tree = crate::terminal::process::tree_under(root);
    let ping = tree.lines().find(|line| line.contains("PING.EXE")).and_then(|line| line.split(' ').next()?.parse().ok());
    s.core.kill(ping.unwrap_or_else(|| panic!("no PING.EXE under {root}:\n{tree}")));
    s.until_titled("pwsh");
    s.stop();
}

/// `windows-elevation-badge` (Windows): once the title tick has looked at
/// a tab's program (the tab named `pwsh` under the console's default
/// title), the tab shows the privileged badge, labelled `Administrator`,
/// when the program runs elevated, and none when it doesn't. This
/// process's token decides which, since the core, its holders, and so the
/// program run with it: an elevated runner (CI's) checks the badge, an
/// unelevated one its absence.
#[cfg(windows)]
#[test]
fn a_tab_whose_program_runs_elevated_shows_the_privileged_badge() {
    let elevated = brindle_remote_protocol::win::is_elevated().expect("reading this process's token");
    let Some(mut s) = Live::new("badge") else { return };
    let tab = s.w.terminal();
    s.until_shown(&tab, "PS ");
    s.w.send("[Console]::Title = (Get-Process -Id $PID).Path\r");
    s.until_titled("pwsh");
    let dump = s.w.dump();
    let badges: Vec<&str> = dump.lines().filter_map(|line| line.strip_prefix("--- badge tab=")).collect();
    let want: &[&str] = if elevated { &["1 kind=privileged label=\"Administrator\" draw=icon"] } else { &[] };
    assert_eq!(badges, want, "the tabs' badges, elevated {elevated}:\n{dump}");
    s.stop();
}

// ---- secrets at a start (OpenSpec change `env-secrets`, task 5.2) ----

/// Profiles whose program prints the variable a secret fills, then waits:
/// `Mapped` maps `SECRET_VAR` to the secret `tok`; `Plain` maps none.
#[cfg(unix)]
const SECRETS: &str = "default_profile = \"Mapped\"\n\n\
    [[profiles]]\nname = \"Plain\"\ncommand = \"/bin/sh\"\nargs = [\"-c\", \"echo plain-started; exec sleep 1000\"]\n\n\
    [[profiles]]\nname = \"Mapped\"\ncommand = \"/bin/sh\"\nargs = [\"-c\", \"echo got:${SECRET_VAR}:end; exec sleep 1000\"]\n\
    secrets = { SECRET_VAR = \"tok\" }\n";

/// A restored window of one tab of each profile in `tabs`, under
/// [`SECRETS`], secrets over the stand-in `fixture`.
#[cfg(unix)]
fn restored_with_secrets(tag: &str, tabs: &[&str], fixture: crate::secrets::store::stand_in::Fixture) -> Option<Live> {
    let tab = |profile: &&str| format!("[[windows.tabs]]\nkind = \"local\"\nprofile = \"{profile}\"\n");
    let text = format!("version = 1\n\n[[windows]]\nactive = 0\n\n{}", tabs.iter().map(tab).collect::<Vec<_>>().join("\n"));
    let window = session::State::parse(&text).expect("the state").windows.remove(0);
    let store = crate::secrets::store::Store::stand_in(fixture);
    Live::launched_under(tag, SECRETS, Launch::Restore(window), Some(store))
}

#[cfg(unix)]
fn secrets_fixture(prompts: Vec<crate::secrets::store::stand_in::Outcome>) -> crate::secrets::store::stand_in::Fixture {
    crate::secrets::store::stand_in::Fixture {
        unavailable: None,
        locked: true,
        prompts,
        secrets: [("tok".to_string(), "v1".to_string())].into_iter().collect(),
        ..Default::default()
    }
}

#[cfg(unix)]
impl Live {
    /// Every tab's terminal, in tab order.
    fn terminals(&mut self) -> Vec<Entity<Terminal>> {
        self.w.ws.read_with(self.w.cx, |ws, cx| ws.tabs.iter().filter_map(|tab| tab.active_terminal(cx)).collect())
    }

    /// The stand-in's prompts so far.
    fn prompts(&mut self) -> usize {
        self.w.cx.update(|_, cx| {
            let secrets = crate::secrets::Secrets::global(cx).expect("secrets installed");
            secrets.read(cx).store().as_stand_in().expect("the stand-in").prompts_shown()
        })
    }
}

/// `secrets`' "Restore with the store locked": a restore of five tabs,
/// three mapping a secret, while the store is locked: the two plain tabs
/// start at once, and the three mapped ones wait, each saying so in its
/// zone, with no prompt. The window shows one warning with Unlock; Unlock
/// Secrets is in the palette. Choosing it prompts once, clears the warning,
/// and starts the three with the value.
#[cfg(unix)]
#[test]
fn a_locked_restore_holds_mapped_tabs_until_the_one_unlock_starts_them() {
    use crate::secrets::store::stand_in::Outcome;
    let tabs = ["Mapped", "Plain", "Mapped", "Plain", "Mapped"];
    let Some(mut s) = restored_with_secrets("sec-restore", &tabs, secrets_fixture(vec![Outcome::Accept])) else { return };
    let terminals = s.terminals();
    assert_eq!(terminals.len(), 5);
    for (profile, terminal) in tabs.iter().zip(&terminals) {
        if *profile == "Plain" {
            s.until_shown(terminal, "plain-started");
        }
    }
    let waits = |s: &mut Live, terminal: &Entity<Terminal>| {
        s.w.cx.update(|_, cx| terminal.read(cx).waiting(cx).and_then(|waiting| waiting.secrets().cloned()))
    };
    for (profile, terminal) in tabs.iter().zip(&terminals) {
        let waiting = waits(&mut s, terminal);
        assert_eq!(waiting.is_some(), *profile == "Mapped", "{profile}'s tab waits only if it maps a secret");
        if let Some(waiting) = waiting {
            assert_eq!(waiting.reason, crate::secrets::plan::WaitReason::Locked);
            let session = terminal.read_with(s.w.cx, |t, _| t.server_session());
            assert_eq!(session, None, "a waiting zone's program isn't started");
        }
    }
    assert_eq!(s.prompts(), 0, "a restore never prompts");
    let warning = s.w.line("secrets").expect("the window warning");
    assert!(warning.starts_with("warning=\"Secrets are locked") && warning.ends_with("unlock=true"), "{warning}");
    s.w.action("open_command_palette");
    let (_, rows) = s.w.block("palette").expect("the palette is open");
    assert!(rows.iter().any(|row| row.starts_with("Unlock Secrets")), "the palette's rows: {rows:?}");
    s.w.send("unlock secrets");
    s.w.action("picker_confirm");
    assert_eq!(s.w.line("secrets"), None, "the warning went");
    assert_eq!(s.prompts(), 1);
    for (profile, terminal) in tabs.iter().zip(&terminals) {
        if *profile == "Mapped" {
            s.until_shown(terminal, "got:v1:end");
            assert_eq!(waits(&mut s, terminal), None, "started: no longer waiting");
        }
    }
    assert_eq!(s.prompts(), 1, "one unlock for the three");
    s.w.action("new_tab");
    let next = s.w.terminal();
    s.until_shown(&next, "got:v1:end");
    assert_eq!(s.prompts(), 1, "the next start reads the open store");
    s.stop();
}

/// `secrets-editors-and-global-switch`' "Tab opened while locked" and
/// "Closed while waiting": two tabs opened while secrets are locked start
/// no program (the core lists no new session) and prompt nothing; one is
/// closed while it waits; the unlock starts the other with its value, and
/// the closed tab's program never starts.
#[cfg(unix)]
#[test]
fn a_tab_opened_while_locked_starts_no_program_and_a_closed_one_never_does() {
    use crate::secrets::store::stand_in::Outcome;
    let Some(mut s) = restored_with_secrets("sec-newtab", &["Plain"], secrets_fixture(vec![Outcome::Accept])) else { return };
    let plain = s.terminals().remove(0);
    s.until_shown(&plain, "plain-started");
    let before = s.listed().len();
    s.w.action("new_tab");
    let kept = s.w.terminal();
    s.w.action("new_tab");
    let closed = s.w.terminal();
    for terminal in [&kept, &closed] {
        assert!(s.w.cx.update(|_, cx| terminal.read(cx).waiting(cx)).is_some(), "the new tab waits");
        assert_eq!(terminal.read_with(s.w.cx, |t, _| t.server_session()), None, "no session before the unlock");
    }
    assert_eq!((s.listed().len(), s.prompts()), (before, 0), "no program started, nothing prompted");
    s.w.action("close_tab");
    s.w.action("unlock_secrets");
    assert_eq!(s.prompts(), 1);
    s.until_shown(&kept, "got:v1:end");
    assert_eq!(s.listed().len(), before + 1, "only the open tab's program started");
    assert_eq!(closed.read_with(s.w.cx, |t, _| t.server_session()), None, "the closed tab's never did");
    s.stop();
}
