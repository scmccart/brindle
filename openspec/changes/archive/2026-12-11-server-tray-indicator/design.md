# Design

## Context

See proposal.md for why. What the code does today (main at f8a732d):

- **Local tabs outlive Brindle.** A local terminal is a `detach` session (`terminal::Closing::Keeps` → `Policy::Detach`; only `brindle terminal -e` is `kill`). Quitting sends `DETACH` for each (unowned afterwards); a crash leaves them detached and owned. A restoring launch attaches detached sessions, except owned ones whose owner left under 5 minutes ago (`session-restore`). `brindle --attach ID` opens a tab on one, handing the request to a running Brindle when there is one (`src/instance.rs`).
- **The core exits when unused:** after `UNUSED_LIMIT` (5 s) with no sessions, clients, pending `HELLO`s, waiting spawns or holder start (`Seen::busy`, `core/policy.rs`'s `Lifecycle`). Any connected client keeps it running.
- **The session list already says everything the indicator needs:** `SessionInfo` has `attached`, `owned`, `detached_secs` (counted from adoption after a core restart, `core/manage.rs`), `title`, `command`, `cwd`, `key`, and for an agent `AgentInfo { activity: Idle|Working|Blocked|Done|Error, name, title }` on protocol 4. `remote::local::running_sessions_at` lists through a connect-only path (`try_connect_within`, `hello`) that never starts a core. `KILL` and `STOP` are protocol 1 messages.
- **The helper can't host a GUI piece.** `brindle-remote-agent`'s dependencies are a closed list (`ports R3`: no `zbus`), its static musl build is deployed to SSH hosts and containers, and the core is one thread on a readiness loop (`process R8`) that restarts on crashes and upgrades (`R2`, `R12`).
- **Brindle already builds what an icon needs:** `zbus` 5.12 on Linux (`async-io`; `zbus_macros`, and so `#[interface]`, is always a dependency), and the `windows` crate with `Win32_UI_Shell` (`Shell_NotifyIconW`), `Win32_UI_WindowsAndMessaging` (windows, menus, icons) and `Win32_System_Registry`. Nothing in the repo shows an icon outside a window today.
- **Windows locks a running image.** Server roles never run from the installed helper (per-build copies, `remote-protocol/src/win.rs`'s `ensure_helper_copy`), so "Upgrade with sessions running" (`desktop-integration`) holds; `scripts/install.ps1` and `get.ps1` rename a running exe aside. A release `brindle.exe` is about 25 MB.
- **Starting detached** is solved for roles: Linux double-forks under `systemd-run --user --scope` (`remote-protocol/src/scope.rs`, off with `BRINDLE_NO_SCOPE=1`); Windows goes through the helper's `launch` trampoline so no live process is a role's parent.
- **`main.rs`** handles `--install-desktop` and takes the instance lock (`session.lock`) before GPUI starts; the last window closing quits.

## Goals / Non-Goals

**Goals:**
- The background sessions of this machine's server are visible on the desktop, with an agent's wait for the user visible too, on Windows and on Linux desktops with or without a tray.
- Nothing in the terminal server changes: no wire message, no core state, no helper dependency.
- The indicator never keeps a server alive, never starts one, and never blocks Brindle's quit or UI thread.
- Every decision it makes is a pure function with unit tests, and its states are checked end to end through a stand-in.

**Non-Goals:** remote endpoints' servers (an SSH host's detached sessions); an elevated Brindle's server (open question 2); notifications from background agents while the icon shows; terminal program status records (OSC 7501) in the counts; a settings dialog toggle; macOS (the seam's third module refuses, so `port-to-macos` adds the menu-bar form); starting the indicator at login with no server.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `is_background`, `View::of`, the tooltip, menu rows, `on_pick`, the tray's `step` (start grace, leaving, unreachable bound, turned off), the fallback's `notice_for`, the stand-in's lines | pure (whole module, `PURE_MODULES`, `fcis`'s table) | `brindle`, `src/tray/model.rs` (new) |
| Whether Brindle starts a tray (`start_plan`), the Windows copy's plan and names, which glyph for a theme | pure | `src/tray/start.rs` (new) |
| `ServerConfig { tray }` | config boundary | `src/config.rs` |
| The tray process: arguments, lock, daemon step, the poll thread, applying `step`, running effects | shell | `src/tray/mod.rs` (new), dispatched from `src/main.rs` before the instance lock |
| The persistent listing connection (`Lister`: connect-only, `LIST`, `KILL`, `STOP`) | shell (client) | `src/remote/local.rs`, beside `running_sessions_at` |
| Ensuring a tray runs when a local zone opens or attaches, and on reload | shell (entity → background executor) | `src/workspace.rs` (in `Host::Local` arms, `types R8`) |
| The icon (`Shell_NotifyIconW`, the StatusNotifierItem and its dbusmenu), the fallback notification, the tray lock and its probe, the detached start, the Windows copy, the panel theme, `elevated()` | platform seam (one module set, same items) | `src/tray/sys/{linux,windows,other}.rs` (new; a row in `ports`'s table and `SEAMS`) |
| Generalising the Windows copy helpers to the image they copy | platform helper (shared) | `brindle-remote-protocol`, `remote-protocol/src/win.rs` |
| Glyphs | assets | `assets/tray/*.svg`, ICOs in `assets/windows/` and `brindle.rc` (`build.rs`); Linux SVGs installed by `src/desktop.rs` |

No crate reference or closed dependency list changes (`ports R1`, `R3`). The helper, the server roles and the protocols are untouched.

## Decisions

### 1. A tray process of its own, in the `brindle` binary (`process R1`, `R2`, `R8`, `ports R3`)

The icon belongs to `brindle --tray`, an internal mode of the app's binary that `main` dispatches before the instance lock and GPUI, as `--install-desktop` is. It is a plain client of the core with no sessions, one per server directory.

*Rejected:*
- **The core.** It would add `zbus` to the helper (`ports R3`) and to the static helper deployed to remote hosts; a message pump or D-Bus executor is a second loop beside the readiness loop (`process R8`); every core restart and upgrade would flicker the icon (`R2`, `R12`); a fault in icon code would take the process every session's client relies on (`R3`); and a core restarted by a holder may have no session bus.
- **Brindle staying resident without windows.** A GPUI process kept for an icon costs its GPU context and tens of megabytes; quit would stop meaning quit (`session-restore`'s "Quitting keeps the state"); a Brindle crash takes the icon, which is when it is most useful; and the resident `brindle.exe` would block a WinGet upgrade.
- **A `brindle-remote tray` role.** Windows could use the helper's copies, but Linux needs D-Bus in the helper; two hosts for one feature would split its model across crates.
- **A third executable.** A new `[[bin]]` changes both archives' exact file lists, the WinGet manifest and the installers for a process that the existing binary runs without touching GPUI.

### 2. What is in the background (`fcis R1`, `types R1`, `R3`)

`is_background(&SessionInfo) = !attached && (!owned || detached_secs >= SETTLE)`, `SETTLE` = 10 s (`RECONNECT_GRACE`). An explicit detach (every quit) counts at once; an owner that may be reconnecting (a core restart, a dropped link) doesn't flicker the icon; a crashed Brindle's sessions count after 10 s. Agents are sessions with `agent: Some(_)`; a waiting agent is `activity == Blocked`.

```rust
pub enum View { Hidden, Shown(Shown) }
pub struct Shown {             // private fields; built only by View::of, so never empty
    terminals: usize, agents: usize, waiting: usize,
    items: Vec<Item>,          // at most MAX_ITEMS (20), started order
    more: usize,
    end: End,
}
pub struct Item { id: SessionId, key: String, label: String } // label ≤ 60 chars
pub enum End { StopServer { sessions: usize }, EndBackground { sessions: Vec<(SessionId, String)> } }
```

`View::of(listing)` is `Hidden` when nothing is in the background, so a shown icon with no sessions can't be built (`types R11`). `End::StopServer` exists only when no session is attached, so the destructive item never stops a server holding a session a window shows. Items carry id and key (`types R3`). Labels: a terminal's title, else its command; an agent's conversation title, else its name, else `Agent`, then its activity (`waiting for you`, `working`, `done`, `idle`, `stopped`).

The tooltip is `Brindle: 2 terminals and 1 agent in the background`, with ` · 1 agent needs you` while one waits; singular forms and a missing kind are dropped (`1 terminal`, `3 agents`).

The icon shows whenever something is in the background, whether or not a Brindle window is open (open question 1).

### 3. Polling one connection, no wire change (`process R4`–`R6`, `R9`)

The tray holds one connection, offering the whole client range (`PROTOCOLS`, 1–4) as the management commands do, with its own token and `client_version` `"<version> tray"` (the existing free-text field). It sends `LIST` every 2 s (`POLL`) and nothing else until an action. It never sends `SPAWN`, `ATTACH` or `DETACH`, so it owns nothing and its connection's end ends nothing.

It doesn't hold an unused server: once a listing is empty it **leaves**: it releases the tray lock, lists once more, and exits if still empty; if a session appeared, it takes the lock again, or exits when another tray took it (`ExitReason::Replaced`). Brindle ensures a tray only after a local zone opens, so a session started during the leave either is in the second listing or finds the lock free and starts a new tray. A tray that has never seen a session gives the server 10 s (`START_GRACE`) before an empty listing counts, so a start racing the session's `SPAWNED` doesn't end it. The core then exits on its own `UNUSED_LIMIT`, at most `POLL` later than without a tray.

```rust
pub enum Observation { Listed(Vec<SessionInfo>), Unreachable, Config { tray: bool } }
pub enum Phase { Starting { since: Instant }, Running, Leaving }
pub enum Step { Show(View), Leave, Retake, Exit(ExitReason) }
pub enum ExitReason { NoSessions, ServerGone, TurnedOff, Stopped, Replaced }
```

What the poll thread sees reaches the icon's loop through a one-slot mailbox (the newest observation replaces an unread one) and a wake: a fixed bound (`process R9`).

*Rejected:*
- **A watch message** (a `HELLO` flag the core doesn't count as busy, and a pushed summary): instant and no polling, but a new client message and core state for an indicator; protocol 4 is unreleased, so it stays possible later without touching the tray's model.
- **A connection per poll:** every `HELLO` resets the core's idle clock (`Seen::busy` counts pending `HELLO`s), so a 2 s poll against a 5 s limit would keep an empty server alive, and the core would log a client every 2 s.

### 4. When it starts and ends (`process R11`, `R13`, `R16`, `R17`)

- **Started by Brindle** whenever a zone on `Host::Local` opens or attaches (terminal or agent), and on a reload that turns `tray` on, on the background executor (`R13`): `start_plan(setting, elevated, has_local)` decides; the seam probes `tray.lock` in the server directory (taking and at once releasing it) and starts a tray only when it was free. A failed start is logged once per Brindle process and tried again at the next local zone; no tab owns the indicator, so nothing else shows it (`railway R8`).
- **Single instance** (`R11`): the tray takes `tray.lock` without blocking for its life; a loser exits 0. A probe that holds the lock as a tray starts makes that tray lose, and the probe then finds it free and starts another, so a race leaves one.
- **Detached, as roles are:** Linux, through `systemd-run --user --scope` (`brindle-tray-….scope`, the `scope` module's rules and `BRINDLE_NO_SCOPE`), then a double fork and `setsid`; Windows, a launch step (`--tray-launch`) that `CreateProcessW`s the tray with `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB` (without breakaway when the job forbids it, logged once) and exits, so no live process is its parent. Its standard error goes to `tray.log` in the server directory.
- **Arguments:** `--tray --app PATH`, the Brindle that menu actions start: the path Brindle was started from (`remote::exe_paths`, so a WinGet link resolves). The environment is Brindle's, so `BRINDLE_CONFIG`, `BRINDLE_SERVER_DIR`, `BRINDLE_STATE_DIR` and `BRINDLE_TRAY_LOG` carry over.
- **Ends** (`ExitReason`): `NoSessions` (decision 3); `ServerGone` after 15 s (`GONE_LIMIT`) without reaching a core, connect-only, never starting one (`R17`); `TurnedOff` when the config file's `tray` is false (re-read when its modification time changes, each poll); `Stopped` after its own stop; `Replaced`. Every exit path removes the icon, withdraws a fallback notification and writes the stand-in's `exit` line explicitly before returning, never in a `Drop` (`R16`).
- **Where it can't show anything** (no session bus, or neither a StatusNotifierItem host nor a notification service), the tray stays, showing nothing and polling as usual, so Brindle's probes find it and don't start another; it shows its icon if a host appears (`NameOwnerChanged`).

*Rejected:* starting it only in the quit path (a crash or `taskkill /F` would leave no indicator, which is when one matters); probing with a connection to the tray (a second IPC for a lock's job); throttling Brindle's starts by time (the staying tray makes it unneeded).

### 5. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

No server state is added. What each event does to the tray:
- **A core restart** (crash, then the holder's restart): its connection ends; it keeps its view and reconnects every second, connect-only. Adopted sessions keep their ids and keys, so menu items stay valid; owned sessions awaiting their owner count from adoption, so the 10 s settle hides the reconnect.
- **An upgrade:** the same from the tray's side. The old tray keeps running its own build against the new core, which speaks its protocols (`R4`), until it exits as usual; the next tray Brindle starts is the new build. On Windows the old one runs from a copy set aside (decision 9).
- **A Brindle crash:** the tray runs on; the sessions become owned and detached, and show after 10 s.
- **A tray crash:** no session is affected (it owns none). Windows keeps a stale icon until the pointer passes over it, as for any process that dies with one. Brindle starts a new tray at its next local zone.
- **`brindle-remote stop` or `kill --all`:** an empty listing or `GONE_LIMIT` ends it.

### 6. The menu and its actions (`fcis R9`, `railway R6`, `R8`)

Rows, in order: a disabled header (the tooltip's text); `Open Brindle`; a separator; one row per `Item`; `N More…` (opens Brindle) when `more > 0`; a separator; the destructive submenu, `Stop Terminal Server` ▸ `End N Sessions and Stop` for `End::StopServer`, or `End N Background Sessions` ▸ `End N Sessions` for `End::EndBackground`. A submenu confirms because the tray has no dialog toolkit on Linux, and one form serves both platforms.

```rust
pub enum Pick { Open, Session { id: SessionId, key: String }, More, ConfirmEnd }
pub enum Effect { Launch(Launch), Kill(Vec<SessionId>), Stop, Refresh, Nothing }
pub enum Launch { Plain, Attach(SessionId) }
```

`on_pick(pick, latest)` decides against the newest listing: a session item whose id is gone or now has another key is `Refresh` (no tab opens); `ConfirmEnd` re-derives `End` from that listing, so it never ends a session that became attached; `Stop` only when `End::StopServer` still holds. The shell runs `Launch` as `PATH` or `PATH --attach ID` (on Windows after `AllowSetForegroundWindow`, since the shell gave the tray the foreground with the click; on Linux passing the host's activation token, when it provided one, as `XDG_ACTIVATION_TOKEN`), and `Kill`/`Stop` as `KILL`/`STOP` on its connection. A failure is a notification naming the action and its cause (`Couldn't open Brindle: PATH: …`, `Couldn't end session 4: …`), sent through the fallback's sender on Linux and a balloon (`NIF_INFO`) on Windows; it is the only unit the failure belongs to.

### 7. The platform forms (`ports R4`, `R7`, `R8`)

- **Windows:** a hidden top-level window (not message-only: `TaskbarCreated` and `WM_SETTINGCHANGE` are broadcast, and a message-only window gets no broadcasts), `NOTIFYICON_VERSION_4` with an `hWnd` and `uID` (no `NIF_GUID`, which Windows binds to one executable path). `NIM_ADD` when shown, `NIM_MODIFY` on changes, `NIM_DELETE` when hidden and on exit; `TaskbarCreated` re-adds it after Explorer restarts. A left click (`NIN_SELECT`) is `Pick::Open`; a right click (`WM_CONTEXTMENU`) shows the menu with `TrackPopupMenu`. The poll thread wakes the window's loop with `PostMessageW(WM_APP)`.
- **Linux:** a StatusNotifierItem served with `zbus` (`org.kde.StatusNotifierItem` at `/StatusNotifierItem`, a `com.canonical.dbusmenu` menu at `/MenuBar`), registered with `org.kde.StatusNotifierWatcher` and again when the watcher's owner changes. `Status` is `Passive` while hidden, `Active` while shown, `NeedsAttention` while an agent waits; `Activate` is `Pick::Open`. The loop is `async-io`'s executor; the poll thread wakes it through a channel.
- **The fallback** (no watcher, or `IsStatusNotifierHostRegistered` false): `notice_for(previous, next)` sends a notification on `Hidden → Shown` and when `waiting` rises, its default action opening Brindle, and closes it on `Shown → Hidden` or exit.
- **Other platforms:** `sys::other` refuses with `Unsupported`, and the tray exits at once; `start_plan` never starts one there.

The seam takes and returns `View`, `Pick` and `std` types; `HWND`, `HICON` and `zbus` types stay inside (`ports R8`). Expected platform failures (no bus, `Shell_NotifyIconW` refused) are values the shell logs and retries (`ports R9`, `railway R12`).

### 8. Icons and theme

Glyphs are drawn once as SVGs (`assets/tray/brindle-tray.svg` and `-attention.svg`, the attention one with a dot), monochrome so a panel can colour them.
- **Windows:** four ICOs (light and dark glyph, each with and without the dot; 16, 20, 24, 32, 40 and 48 px for 100–300% scaling), rendered by `scripts/render-icons.sh`, committed, and compiled into `brindle.exe` as icon resources 2–5 beside Brindle's icon (resource 1). The glyph follows the taskbar, not Brindle's `theme`: `SystemUsesLightTheme` under `HKCU\…\Themes\Personalize`, read again on `WM_SETTINGCHANGE` with `ImmersiveColorSet`. `glyph(theme, waiting)` is pure.
- **Linux:** `IconName` `brindle-tray-symbolic` and `AttentionIconName` `brindle-tray-attention-symbolic`, SVGs that follow both recolouring conventions (the `-symbolic` name for GNOME, Plasma's `ColorScheme-Text` class). `--install-desktop` installs them under `hicolor/symbolic/apps/`; the tray also writes them under `tray-icons/` in the server directory and names that as `IconThemePath`, so an uninstalled binary shows them too.
- The CI check that the `.ico` is no older than its SVG covers the tray's ICOs.
- **Beside `themed-app-icon`** (proposed in parallel, which colours Brindle's own icon from the global theme): the tray's glyph deliberately follows the panel, not Brindle's `theme`, since it sits among the panel's other icons. Both changes edit `brindle.rc` and `desktop.rs`'s install list; whichever lands second takes the next free resource numbers and adds its files to the other's list.

### 9. The Windows copy and elevation

On Windows the tray runs from `<tray dir>\brindle.exe`, where `<tray dir>` is `%LOCALAPPDATA%\brindle\tray`, or `tray` in `BRINDLE_SERVER_DIR` when it is set. Before a start, `copy_plan(existing build, own build)` says `Use` or `Replace`; `Replace` renames a running copy aside (`brindle.exe.old-<pid>-<n>`, which Windows allows) and copies Brindle's own image through a temporary name and a rename, with `remote-protocol/src/win.rs`'s copy helpers generalised to the image they copy. Set-aside copies are removed when no process runs them. A path that stays the same keeps Windows' record of whether the user chose to show the icon; per-build copies would lose it at each update.

An elevated Brindle starts no tray (`start_plan` with `elevated`): an elevated icon window needs `ChangeWindowMessageFilterEx` for Explorer's messages, and its copy would need the elevated directories' hardening (`terminal-server`'s "Elevated server files are out of an unelevated process's reach"). Open question 2.

### 10. The config key (`process R15`, `railway R10`)

`[server]` with `tray: bool`, default `true`, under `deny_unknown_fields`; a wrong type falls back to defaults and names `server.tray` on the config line. Brindle reads it on reload (a turn to `true` ensures a tray when local zones are open); the tray re-reads the file itself and exits on `false`. An older Brindle reading a config with `[server]` rejects the unknown key and runs on defaults, as for every key added since the rules' adoption. No state file changes.

### 11. The stand-in and the e2e cases (`ports R10`, `testing R2`, `R4`, `R12`)

`BRINDLE_TRAY_LOG=<file>` replaces the seam's icon and notifications, as `BRINDLE_NOTIFY_LOG` does: each change of view appends `shown terminals=N agents=M attention=K tooltip="…"` and one `menu …` line per row (`menu open "Open Brindle"`, `menu session id=4 "htop"`, `menu more 3`, `menu end stop sessions=2 "Stop Terminal Server"`), or `hidden`, and the exit appends `exit no-sessions|server-gone|turned-off|stopped|replaced`. The lines come from the model (`log_lines`), so they are unit-tested. Picks stay manual (`testing R2`, `R16`).

The generated test configs (`tests/e2e/brindle.rs`, the perf suite's) set `tray = false`, so only the tray cases start one, each with its case's server directory (`R4`). `common::server`'s stop step also waits for a `--tray` process of the case to exit, and fails the case when one is left or ran in a scope (as for `serve` and `hold`).

## Tests

- **Unit** (`src/tray/model.rs`, `start.rs`): `is_background` over attached, owned under and over 10 s, unowned; `View::of` counts, ordering, the 20-item bound, labels and their 60-char cut, `End` with and without attached sessions; the tooltip's singular, plural and missing kinds; each `step` path (start grace, leave and retake, unreachable to 15 s, turned off, replaced); `on_pick` against a listing where the id is gone, re-keyed, or now attached; `notice_for`'s transitions; `start_plan`; `copy_plan` and the set-aside names; `glyph`; `log_lines`; `ServerConfig`'s parsing.
- **e2e, Linux** (`tests/e2e/cases/tray.rs`, `scripts/with-xvfb`, `BRINDLE_TRAY_LOG`): `tray-quit-shows-sessions` (two local tabs, quit: `shown terminals=2`), `tray-relaunch-hides`, `tray-agent-waiting` (the fake agent blocked on a permission, quit: `attention=1`), `tray-brindle-killed` (SIGKILL: shown after the settle), `tray-last-session-ends` (exit `no-sessions`, then no core), `tray-server-stopped` (`brindle-remote stop`: exit within `GONE_LIMIT`), `tray-core-restart` (the core killed: no `hidden` line, no flicker), `tray-off` (no process, no file), `tray-turned-off-live`, `tray-one-process` (five tabs, one tray).
- **e2e, Windows** (`cases/win.rs`): `windows-tray-quit-shows-sessions`, `windows-tray-process-tree` (`taskkill /T /F`: still shown), and the copy under the case's `BRINDLE_SERVER_DIR`. Run elevated, as CI's runners are (they can't start an unelevated Brindle), each checks instead that a run with the tray on and a local tab left behind starts no tray and writes no stand-in lines (`Skip::Elevated`).
- **Manual** (tasks 7): the real icons, menus and presses.

## Open questions (the user's)

Settled during implementation with each recommendation (the user had authorised autonomous work): 1 yes, 2 no indicator, 3 on by default, 4 the notification, 5 background sessions only (the server stopped only when every listed session is in the background), 6 no menu item.

1. **Show the icon while a Brindle window is open?** Recommended: yes, whenever anything is in the background; a tab detached on purpose is as invisible as one left by a quit. The alternative, only while no Brindle runs, needs the tray to know that, which nothing tells it today.
2. **An elevated Brindle's server.** Recommended: no indicator in this change (decision 9); a follow-up adds it, marked Administrator, if wanted.
3. **On by default?** Recommended: yes, as asked for; `tray = false` turns it off.
4. **The fallback on GNOME without the extension.** Recommended: the notification (decision 7). The alternative is nothing at all there.
5. **What the destructive item ends.** Recommended: the background sessions only, and the whole server only when nothing is attached (decision 2's `End`). The alternative is always `brindle-remote stop`, ending tabs open in a window too.
6. **A menu item that turns the icon off** (writing `tray = false`). Recommended: not in this change; the key is in README.md.

## Risks / Trade-offs

- [Windows 11 puts a new icon in the overflow] → it still shows there; the user pins it once, and the stable copy path keeps that choice across updates.
- [A 25 MB copy of `brindle.exe` on Windows, once per release] → made off the UI thread, only when no tray runs; a smaller third binary was rejected (decision 1).
- [Polling: one `LIST` every 2 s while sessions exist] → one connection, one small frame; nothing while the server is unused, since the tray has exited.
- [The tray is a client: `brindle-remote status` counts it] → its `client_version` says `tray`.
- [StatusNotifierItem hosts differ (Plasma, GNOME's extension, waybar, XFCE)] → manual checks on Plasma and GNOME; the fallback covers a missing host.
- [A crashed tray leaves a stale Windows icon until hovered] → Windows' own behaviour; the next local zone starts a tray.
- [Owned sessions after a crash may not reattach on a plain launch for 5 minutes (`session-restore`)] → their menu items attach them by id; the icon stays until they are attached or end.
- [An older Brindle rejects the `[server]` table] → defaults and the config line, as for every new key.

## Migration Plan

Nothing to migrate: no wire, state-file or server change. Rolling back removes the key's handling, so a config holding `[server]` would then be an unknown key (decision 10).
