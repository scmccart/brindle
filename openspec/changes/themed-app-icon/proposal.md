# Proposal

## Why

The user asked: "Can we have the brindle icon change with the global theme in the app and shortcuts?" Brindle's chrome already follows the global theme everywhere (`ui-theme-tokens`), but its icon is one fixed picture: the brindle-dark palette's amber coat on a near-black tile (`assets/brindle.svg`), built into `brindle.exe` as resource 1, written as the hicolor `brindle.svg` on Linux, and shown on Windows toasts as a committed `brindle-256.png`. With tokyo-night or brindle-light as the global theme, the window's taskbar button and its shortcuts still show the amber-on-black icon.

## What Changes

- **The icon's colours come from the global theme.** Its tile from the theme's background and the chrome's, its coat from the accent, every coat colour kept at 3:1 against the tile. The picture itself is unchanged: `assets/brindle.svg` is the template, and its five gradient colours are swapped. When the theme's icon colours are brindle-dark's, the shipped icon is used as it is. A tab's profile theme never changes the icon, as it never changes the chrome.
- **Windows, live:** each Brindle window gets the theme's icon (`WM_SETICON`, big and small, rendered at the window's scale), so its taskbar button and Alt-Tab follow a theme change, a config reload and a theme previewed in the settings dialog at once. The default theme puts the exe's own icon back.
- **Windows, shortcuts:** `--install-desktop` points the Start Menu shortcut's icon at a generated `brindle.ico` in Brindle's state directory, written for the config's theme, and the running Brindle rewrites that file when the config's theme changes. A taskbar pin made from that shortcut follows it too, once the shell refreshes its icon cache. The toasts' icon (`IconUri`) becomes a generated `brindle-256.png` beside it.
- **Linux, launchers:** `--install-desktop` writes the hicolor `brindle.svg` in the config theme's colours, and the running Brindle rewrites it when the config's theme changes, wherever Brindle's entry is installed in the user's own data directory. The dock, the overview and D-Bus notifications (whose `app_icon` is `brindle`) follow as the desktop rescans its icon theme. There is no live window icon on Linux: Wayland windows take their icon from the desktop entry, and GPUI exposes no toplevel to set one on.
- **Static where it must be:** the exe's embedded icon (Explorer, the class icon), a `--prefix` install's icon, the shortcuts of an elevated Brindle, and anything that fails to render or write all keep the static icon. Taskbar pins made before this change point at the exe and stay static.
- **A test stand-in**, `BRINDLE_TEST_DESKTOP_DIR`, replaces the Start Menu folder and the XDG data directory for desktop integration, so the e2e and perf harnesses (and the throwaway scripts) never touch the user's shortcut or icons.
- **The dump** gains an `--- icon` line: the icon's kind and colours, what the window got, and what happened to the launchers.

Not in this change: an X11 `_NET_WM_ICON` (open question in design.md); editing the user's taskbar pins; a per-profile icon; a config key to turn it off (open question); macOS.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `ui-theme-tokens`: a new requirement for the icon's colours, derived from the global theme only.
- `desktop-integration`: "Install desktop entry and icon" and "Start Menu shortcut on Windows" write the themed icon; "Icon in the Windows executable" keeps the exe's icon static but lets the window's follow the theme; new requirements for the live window icon, launchers following a theme change, and the fallbacks.
- `command-line`: the `BRINDLE_TEST_DESKTOP_DIR` stand-in, and the dump's `--- icon` line.

## Impact

- **`brindle`**: a new pure module `src/icon.rs` (the template, rasterizing, the `.ico` container, the launcher plan); `Theme::icon_colors` in `src/theme.rs`; a GPUI global that renders off the UI thread and applies the result, called from `Settings::set_ui_theme`/`apply_ui_theme` and when a window opens; the seam items in `src/desktop.rs` and `src/win.rs`; `src/notify/mod.rs`'s toast icon path; the dump in `src/workspace.rs`.
- **Dependencies:** `resvg` 0.45 becomes a direct dependency of `brindle`. It, `usvg` and `tiny-skia` (with its PNG encoder) are already built for GPUI on every platform, so `Cargo.lock` gains only that name in `brindle`'s list; no version moves and no `windows` feature is added.
- **No wire, state-file or config change.** The generated icons are a cache Brindle rewrites; nothing reads them but the shell.
- **Tests:** unit tests for the colours (every built-in), the template, the `.ico` bytes and the launcher plan; e2e cases on Linux and Windows; manual checks for the taskbar, pins, toasts and docks.
- **Docs:** `docs/code-map.md` (`desktop.rs`, `theme.rs`, the new module), `README.md`, `CLAUDE.md`'s dump description, harness variables and manual checks.
