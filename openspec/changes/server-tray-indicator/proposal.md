# Proposal

## Why

Quitting Brindle leaves every local tab running, detached, in the terminal server (`session-restore`, `terminal-server`), and a crash leaves them the same way. Nothing on the desktop then says so: the sessions, and any agent still working or waiting on a permission, are invisible until the next launch or a `brindle-remote list` in some other terminal. The user asked for a visual indication, "perhaps a tray icon", while a `brindle-remote` server runs in the background.

## What Changes

- **An indicator of this machine's background sessions.** While the local terminal server has sessions no client is attached to, an icon shows in the notification area on Windows and as a StatusNotifierItem on Linux. It names how many terminals and agents are in the background, and looks different while an agent waits for a permission.
- **Its menu:** Open Brindle (a launch, which reattaches the detached sessions), one item per background session (opening Brindle attached to it, as `--attach` does), and a destructive item that ends the background sessions, or stops the server when every session is in the background, behind a confirming submenu.
- **A small process of its own** owns the icon: the `brindle` binary started in an internal tray mode that never starts GPUI, one per server directory, a plain client of the core. Brindle starts it when a local session starts; it hides while nothing is in the background and exits once the server has no sessions or has been gone for 15 s. The helper and the server roles are unchanged: no GUI or D-Bus dependency enters `brindle-remote`, and no wire message changes.
- **A fallback on Linux** where no StatusNotifierItem host runs (GNOME without the AppIndicator extension): a desktop notification when sessions go to the background, and again when an agent there starts waiting, whose click opens Brindle.
- **Theme-aware icons:** a monochrome glyph that follows the Windows taskbar's light or dark theme, and a symbolic icon on Linux that the panel recolours, installed by `--install-desktop` and otherwise offered to the panel from a directory the indicator writes.
- **A config key,** `tray` in a new `[server]` table, on by default, that turns the indicator off. A reload applies it.
- **Windows keeps upgrading in place:** the tray runs from a copy of `brindle.exe` at a stable path, replaced by renaming the running one aside, so a WinGet upgrade with sessions running still succeeds and Windows remembers whether the user pinned the icon.
- **A stand-in for tests,** `BRINDLE_TRAY_LOG`, as `BRINDLE_NOTIFY_LOG` is for notifications, so the e2e suite checks the indicator's states on both platforms.

Not in this change: an icon for an elevated Brindle's server; remote endpoints' detached sessions; a settings dialog toggle or a menu item that writes the key; notifications from a background agent while the icon shows (the icon's attention state carries it); macOS.

## Capabilities

### New Capabilities

- `background-indicator`: the icon or notification that shows this machine's terminal server's background sessions, what it counts, its menu and its actions, which process shows it and when it starts and exits, its icons and the test stand-in.

### Modified Capabilities

- `configuration`: a new requirement for the `[server]` table's `tray` key.
- `desktop-integration`: a new requirement for the indicator's icons: installed and removed with the desktop entry on Linux, and carried in `brindle.exe` on Windows.

## Impact

- **`brindle`** (`src/`): a new `src/tray/` (a GPUI-free model, the tray process's shell, and one seam module set for the icon, the fallback notification, the lock, the detached start and the Windows copy); `src/main.rs` dispatching the internal tray mode before the instance lock and GPUI; Brindle ensuring a tray runs when a local session starts; `config.rs`'s `[server]` table; `desktop.rs` installing the symbolic icons; `build.rs` and `assets/` for the glyphs. No new crate: `zbus` (Linux) and the `windows` crate's `Win32_UI_Shell` and `Win32_UI_WindowsAndMessaging` features are already built.
- **`brindle-remote-protocol`:** the Windows copy helpers generalised to name the image they copy. No message, version or fixture changes.
- **`brindle-remote-agent`, `brindle-term-core`, `brindle-transcript`, `brindle-ui`:** unchanged.
- **Docs:** `docs/architecture/ports-and-adapters.md`'s seam table and `tests/architecture.rs`'s `SEAMS` gain the tray's seam; `process-architecture.md` gains the tray process's row; `functional-core-imperative-shell.md` and `PURE_MODULES` gain the model; `docs/code-map.md` an entry; README.md the key and the icon.
- **Tests:** unit tests for the model; e2e cases on Linux and Windows through `BRINDLE_TRAY_LOG`, with the generated test config turning the tray off for every other case; manual checks for the real icons, menus and pointer presses on each desktop.
