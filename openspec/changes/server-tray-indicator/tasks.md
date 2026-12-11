# Tasks

Before starting, check that the user has settled design.md's open questions; the tasks follow its recommendations (shown with a window open too, no elevated indicator, on by default, the notification fallback, the destructive item ending background sessions only, no menu item for the key). A different answer changes decisions 2, 6, 7 or 9 and the tasks under them.

## 1. Shared contracts

- [x] 1.1 Declare the tray's seam, `src/tray/sys/{linux,windows,other}.rs`, with the same items on every platform (the icon's `show(View)`, `hide()` and its picks, the fallback notifier, `TrayLock::{acquire, probe}`, `start_detached`, `daemonize`, `prepare_copy`, `panel_theme`, `elevated`), `other` returning `Unsupported` for each; add its row to `docs/architecture/ports-and-adapters.md`'s table and `tests/architecture.rs`'s `SEAMS`; verify with `cargo test -p brindle --test architecture` and the clippy command from `CLAUDE.md` on Linux and Windows.
- [x] 1.2 Generalise `remote-protocol/src/win.rs`'s copy helpers (`ensure_helper_copy`, `place_copy`, the pruning's image removal) to take the image's file name, the helper's callers passing `brindle-remote.exe`; verify the existing copy and prune tests pass unchanged and a new unit test copies an image of another name.

## 2. Pure code

- [x] 2.1 Add `src/tray/model.rs` with `is_background`, `View::of`, `Shown` (private fields, never empty), `Item` labels and their 60-char cut, `End`, and the tooltip; add it to `PURE_MODULES` and `fcis`'s "Whole pure modules" table; verify with unit tests for attached, owned under and over 10 s and unowned sessions, counts and order, the 20-item bound with `more`, `End::StopServer` only with nothing attached, and the tooltip's singular, plural, missing-kind and waiting forms.
- [x] 2.2 Add `Observation`, `Phase`, `Step` and `ExitReason` and the tray's `step` (start grace, leave and retake, unreachable to `GONE_LIMIT`, turned off, replaced); verify with unit tests for each path, time passed in as `now`.
- [x] 2.3 Add `Pick`, `Effect`, `Launch` and `on_pick`; verify with unit tests for Open, More, a session whose id is gone, re-keyed or now attached (`Refresh`), and `ConfirmEnd` re-derived from a listing where a session became attached since the menu was built.
- [x] 2.4 Add the fallback's `notice_for(previous, next)` and the stand-in's `log_lines(&View)` and exit line; verify with unit tests for each transition and the exact lines decision 11 gives.
- [x] 2.5 Add `src/tray/start.rs` with `start_plan(setting, elevated, has_local)`, `copy_plan(existing build, own build)`, the set-aside copy names and `glyph(theme, waiting)`; verify with unit tests on every platform (no `Path` on Windows names, `fcis R7`).
- [x] 2.6 Add `ServerConfig { tray }` under `[server]` in `src/config.rs`, defaulting to `true`, and a commented example in `assets/default-config.toml`; document the key in README.md; verify with unit tests for the default, `false`, a wrong type naming `server.tray` on the config line, and an unknown key in the table.

## 3. Assets

- [x] 3.1 Draw `assets/tray/brindle-tray.svg` and `brindle-tray-attention.svg`, extend `scripts/render-icons.sh` to render the four Windows ICOs (light and dark, with and without the dot, 16 to 48 px) and commit them, add them to `assets/windows/brindle.rc` as icon resources 2–5, and extend CI's `.ico`-not-older-than-its-SVG check to them; verify on Windows that the built `brindle.exe` lists icon resources 1–5.
- [x] 3.2 Have `src/desktop.rs` install and remove `brindle-tray-symbolic.svg` and `brindle-tray-attention-symbolic.svg` under `<data>/icons/hicolor/symbolic/apps/`, printing each path; verify by extending `install_reinstall_uninstall` and `--prefix`'s test, and update README.md's install section.

## 4. The tray process

- [x] 4.1 Add `Lister` to `src/remote/local.rs`: one connect-only connection offering `PROTOCOLS` with its own token and `client_version` `"<version> tray"`, `list`, `kill(id)` and `stop`, never starting a core; verify with unit tests against a stand-in core socket (as the listing's tests do) for a listing, a refused kill, the core's end, and no core.
- [x] 4.2 Add `src/tray/mod.rs`: `--tray --app PATH` and `--tray-launch`, dispatched by `src/main.rs` before the instance lock and GPUI; the lock, the daemon step, `tray.log` in the server directory, the poll thread with its one-slot mailbox and wake, the config file re-read on a new modification time, applying `step`, running `Effect`s, every exit path removing the icon and writing the exit line explicitly (`process R16`), and the `BRINDLE_TRAY_LOG` sink in place of the seam; verify with unit tests for the argument parsing and that a usage error exits 2, and add the tray process's row to `docs/architecture/process-architecture.md`'s table and an entry to `docs/code-map.md`.
- [x] 4.3 Build the Linux seam: the StatusNotifierItem and its dbusmenu with `zbus`, registration with the watcher and again on its owner's change, `Status` from the view, `Activate`, the host's activation token, the icon files written for `IconThemePath`, the fallback notifications through `org.freedesktop.Notifications` with their default action, the lock with `flock`, the start through the `scope` module and a double fork; verify with clippy on Linux and the e2e cases of group 6.
- [x] 4.4 Build the Windows seam: the hidden window, `Shell_NotifyIconW` (`NOTIFYICON_VERSION_4`, `NIM_ADD`/`MODIFY`/`DELETE`, `TaskbarCreated`), the menu with `TrackPopupMenu`, `NIN_SELECT`, the glyph from `SystemUsesLightTheme` and `WM_SETTINGCHANGE`, failure balloons, `AllowSetForegroundWindow` before a launch, `LockFileEx`, the launch step's `CreateProcessW` flags with the breakaway fallback logged once, and the stable copy with its renaming aside and removal of set-aside copies; verify with clippy for `x86_64-pc-windows-msvc` and the Windows cases of group 6.

## 5. Brindle starts the tray

- [x] 5.1 Ensure a tray from `src/workspace.rs` when a zone on `Host::Local` opens or attaches, and on a reload that turns `tray` on: `start_plan`, then the seam's probe, copy and detached start on the background executor, a failure logged once per process; verify with the `tray-one-process` and `tray-turned-off-live` cases, and that nothing in the path runs on the UI thread (review against `process R13`).
- [x] 5.2 Make the test harnesses hermetic for it: the generated e2e and perf configs set `tray = false`; `tests/common/server.rs`'s stop step waits for the case's `--tray` process and fails the case when one is left running or ran in a `brindle-tray-…` scope; verify with both harnesses' self-tests and an existing `local-server-*` case still passing.

## 6. End-to-end cases

- [x] 6.1 Add `tests/e2e/cases/tray.rs` under `scripts/with-xvfb` with `BRINDLE_TRAY_LOG`: `tray-quit-shows-sessions`, `tray-relaunch-hides`, `tray-agent-waiting` (the fake ACP agent blocked on a permission), `tray-brindle-killed`, `tray-last-session-ends` (no core afterwards), `tray-server-stopped`, `tray-core-restart` (no `hidden` line while the core restarts), `tray-off`, `tray-turned-off-live` and `tray-one-process`; verify each passes, with every wait through `Scale` and gated on files, not sleeps (`testing R9`).
- [x] 6.2 Add `windows-tray-quit-shows-sessions` and `windows-tray-process-tree` (`taskkill /T /F` on Brindle) to `tests/e2e/cases/win.rs`, the copy under the case's `BRINDLE_SERVER_DIR`, and add `windows-tray-` to `windows-e2e-archive`'s filters so the packaged zip's copy is exercised; verify both pass on a Windows 11 desktop (asking first) and in CI. (CI's elevated runners check the elevated path, no tray; the tray itself is checked unelevated, on brindle-windows: both pass)
- [ ] 6.3 Run `cargo test --workspace`, the clippy command from `CLAUDE.md`, both harness self-tests and the e2e suite under `scripts/with-xvfb`, and `openspec validate server-tray-indicator --strict`.

## 7. Manual checks

- [ ] 7.1 Add the checks below to `CLAUDE.md`'s manual list and hand them to the user with `scripts/run-throwaway.sh` and `run-throwaway.ps1` (whose private server gets a tray of its own, gone once the script stops the server):
  - Windows 11, light and dark taskbar: the glyph after a quit with local tabs, switching theme while it shows, the overflow and pinning it, the pin kept after an upgrade; a left click opening Brindle with the sessions; a right click's menu, a session's item attaching it, the destructive submenu (both forms) and dismissing it; Explorer restarted from Task Manager bringing the icon back; a failure balloon; WinGet upgrading Brindle while the icon shows.
  - KDE Plasma: the item, its tooltip, the attention look while an agent waits, its menu and each action, the item's colour in a light and a dark Plasma theme, with and without `--install-desktop`.
  - GNOME with the AppIndicator extension: the same; without it: the notification, its click opening Brindle, and its withdrawal on relaunch.
  - Brindle's window taking focus when opened from the icon, on Wayland and on Windows.
