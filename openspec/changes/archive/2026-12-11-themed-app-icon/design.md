# Design

## Context

See proposal.md for why. What the code does today (main at f8a732d):

- **The icon is one SVG**, `assets/brindle.svg`: a rounded tile with a vertical gradient (`#1e1915` → `#0f0d0b`) and the brindle's outline, eyes and nose in a "coat" gradient (`#f2c27a`, `#d0843b`, `#9c5226`). Those five stop colours are the only colours in it. `scripts/render-icons.sh` renders it (rsvg-convert, resvg or ImageMagick) into the committed `assets/windows/brindle.ico` (16, 20, 24, 32, 40, 48, 64 and 256 px, each a PNG, the ICONDIR written by hand) and `brindle-256.png`; CI fails while the SVG is newer than the `.ico`.
- **Windows:** `build.rs` compiles `assets/windows/brindle.rc`, whose resource 1 is the `.ico`. GPUI 0.2.2 loads resource 1 once (`load_icon`, `LR_DEFAULTSIZE | LR_SHARED`) as the window class's `hIcon` and never sends `WM_SETICON`, so a per-window icon set by Brindle overrides it and `WM_SETICON` with no icon falls back to it. `desktop.rs`'s `start_menu::install` writes `Brindle.lnk` with `SetIconLocation(<exe resolved through symlinks>, 0)` and the AUMID `Brindle.Terminal` (`win::APP_ID`), which `win::set_app_id` also gives the process. The toast thread (`notify/toast.rs`) calls `win::register_app_id(icon_path())` at start, and `notify::icon_path` writes the embedded `brindle-256.png` to `%LOCALAPPDATA%\brindle` when it differs; `register_app_id(None)` leaves an existing `IconUri` as it is.
- **Linux:** `--install-desktop` writes `brindle.desktop` (`Icon=brindle`, `StartupWMClass=brindle`) and the embedded SVG to `<data>/icons/hicolor/scalable/apps/brindle.svg`, through `write_atomic`, then `refresh_caches` (the icon cache only where one exists). GPUI sets the Wayland `app_id` and X11 `WM_CLASS` to `brindle` and sets no `_NET_WM_ICON`; Brindle's D-Bus notifications name `app_icon` `brindle` and the `desktop-entry` hint. So every Linux surface takes the icon by name from the icon theme.
- **Wayland** has no core way to set a window's icon. `xdg-toplevel-icon-v1` (staging) needs the window's `xdg_toplevel`, which GPUI keeps private (raw-window-handle gives only the `wl_surface`, which `notify/activation.rs` uses), and the lockfile's `wayland-protocols` 0.31.2 predates it. GNOME implements none of it.
- **The chrome theme:** `Settings::set_ui_theme(theme)` sets the `brindle-ui` tokens and the `ChromeTheme` global; `apply_ui_theme` calls it with the config's global theme (startup, `apply_config` on a reload, a preview's end), and `Workspace::set_theme_preview` with a previewed one. `Theme::ui_tokens` is `tokens_over(chrome_background())`, the background mixed 35% towards black (or white for a light theme). brindle-dark's background is `#1b1a18` and accent `#e6a756`, close to the icon's own tile and coat.
- **State directory:** `session::state_dir` is `BRINDLE_STATE_DIR`, else `%LOCALAPPDATA%\brindle` (`$XDG_STATE_HOME/brindle` on Linux); an elevated Brindle's default is `state-elevated` inside it, made for Administrators and SYSTEM only (`win::protect_state_dir`), which the unelevated shell can't read. One Brindle per state directory holds its lock (`session_lock`); a debug run beside it holds none.
- **The lockfile** already builds `resvg` 0.45.1, `usvg` and `tiny-skia` 0.11.4 (with `png` 0.17, so `Pixmap::encode_png`) for GPUI on every platform. `CreateIconFromResourceEx` (which takes PNG bytes), `WM_SETICON`, `GetSystemMetricsForDpi` and `SHChangeNotify` are in `windows` features Brindle already enables.
- **Windows' taskbar:** a pinned app's button shows the pin's shortcut icon "whether that application is running or not" (`System.AppUserModel.RelaunchIconResource`, Microsoft Learn); an unpinned window's button and Alt-Tab show the window's icon. The shell caches icons by file and index.

## Goals / Non-Goals

**Goals:**
- One icon picture, recoloured from the theme the chrome uses, with the shipped icon for the default theme.
- Every surface Brindle can change follows: the window on Windows, the Start Menu shortcut and pins made from it, toasts, and the Linux launcher icon.
- Nothing is created that the user didn't install, and nothing of the user's is touched by tests.
- No new crate in `Cargo.lock`, no wire, state-file or config change.

**Non-Goals:** X11 `_NET_WM_ICON` and Wayland window icons; editing taskbar pins; the exe's embedded icon (Explorer); per-profile or per-window icons; a config key; macOS.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Theme::icon_colors` → `IconColors` | pure | `brindle`, `src/theme.rs` (it needs the private `chrome_background`) |
| `AppIcon::for_theme`, the SVG template, rasterizing, the `.ico` container, `launcher_plan`, the dump line's text | pure (whole module, joins `PURE_MODULES`) | `brindle`, `src/icon/model.rs` (new) |
| `AppIconState` (a GPUI global): the generation, rendering on the background executor, applying to windows, the launcher thread | shell | `brindle`, `src/icon/mod.rs` (new), created in `main.rs` before the first window (`ports R11`) |
| Setting a window's icon; reading and retargeting the shortcut; registering the toast icon; writing and refreshing the Linux icon | platform seam, same item names on both | `src/desktop.rs` (which owns desktop integration), `src/win.rs` for the Win32 calls |
| Calls on a change | shell | `Settings::set_ui_theme` / `apply_ui_theme` (`src/settings.rs`), `open_window` (`src/main.rs`), a window-bounds observer for scale changes (`src/workspace.rs`) |

No crate reference changes (`ports R1`): `brindle` gains `resvg` as a direct dependency; the shared crates' closed lists are untouched (`ports R3`). No new platform `cfg` outside `desktop.rs` and `win.rs` (`ports R4`, `R5`).

## Decisions

### 1. Colours from the chrome theme (`fcis R1`)

`Theme::icon_colors()` returns `IconColors { tile: [Color; 2], coat: [Color; 3] }`:

- `tile` = the theme's background, then the chrome background (the `background` token), so the tile reads as the window's chrome. For brindle-dark that is `#1b1a18` → `#121110`, against the shipped `#1e1915` → `#0f0d0b`.
- `coat[1]` = the accent; `coat[0]` = it mixed 45% towards white; `coat[2]` = 35% towards black. Each is then pushed with `legible_on` to 3:1 against both tile colours (WCAG's minimum for graphics, as `badge_color` does). A light theme's light end is pushed back towards the middle, so its gradient is flatter but legible.

The accent rather than the cursor or a palette colour, because the accent already marks Brindle in the chrome (active tab, rings, primary) and every built-in sets it. A unit test pins every built-in at 3:1, and the tokyo-night values. For a custom theme with a mid-grey background, `legible_on` may stop at black or white short of 3:1; that is the best it can do and isn't an error.

*Rejected:* the terminal theme's background alone for the tile (a lighter tile than the chrome; the chrome is what the user sees round the icon's window); a palette per built-in theme drawn by hand (custom themes would get nothing).

### 2. Two kinds, the default being the shipped icon (`types R1`)

```rust
pub enum AppIcon { Shipped, Themed(IconColors) }
```

`AppIcon::for_theme(theme)` is `Shipped` when `theme.icon_colors()` equals brindle-dark's, else `Themed`. `Shipped` renders nothing: the window takes the exe's class icon, and the files written are the embedded `.ico`, PNG and SVG bytes, so the default setup shows exactly the hand-tuned icon the exe, Explorer and the release archives carry. Comparing the derived colours, not the theme's name, makes a copy of brindle-dark under another name shipped too. (Open: user decision 1.)

### 3. The SVG is its own template

`model::svg(&AppIcon) -> Cow<str>` replaces the five `stop-color` values of the embedded `assets/brindle.svg` with the themed ones. No second SVG to keep in step: a unit test fails if any of the five colours is missing or appears twice, so an edit to the drawing that changes them must update the template's table. `render-icons.sh` and the CI freshness check are unchanged.

### 4. Rasterizing with resvg, the `.ico` by hand

`model::png(svg, px) -> Result<Vec<u8>, RenderError>` parses with `usvg::Tree::from_str` (default options: no font database is loaded and the SVG has no text or external references, so it reads nothing) and renders with `resvg` into a `tiny_skia::Pixmap`, encoded with `encode_png`. `RenderError` is a closed enum (`Svg`, `Size`, `Png`). `model::ico(&[(u32, Vec<u8>)]) -> Vec<u8>` writes the ICONDIR and entries exactly as `render-icons.sh` does (PNG entries, 0 for 256), about twenty lines, tested by parsing its own output. Sizes: the script's ladder, 16 to 256.

`resvg` is named as a direct dependency at the lockfile's version with `default-features = false` (GPUI's features apply anyway), so `Cargo.lock` gains only that name in `brindle`'s list (`ports R3` doesn't cover the app; the CLAUDE.md lockfile rule holds: nothing moves). These are pure computations, compiled and tested on every platform (`fcis R7`), though only Windows rasterizes at run time.

*Rejected:* `image`'s ICO encoder (another direct dependency for twenty lines); shipping pre-rendered icons per built-in theme (custom themes get nothing, and the binary grows by each).

### 5. When things change (`process R13`, `fcis R9`)

`AppIconState` holds the current `AppIcon` for windows, the rendered PNG ladder (Windows) and a generation number. `Settings::set_ui_theme` calls `AppIconState::window_theme(theme, cx)`, so a preview changes the window's icon; `apply_ui_theme` also calls `AppIconState::config_theme(theme, cx)`, so only the committed theme reaches the launchers (spec: "Preview only"). An unchanged `AppIcon` does nothing. Otherwise:

- **Windows' window icon:** the ladder is rendered on the background executor (a few milliseconds); when it returns and its generation is still the latest (a pure latest-wins tracker in the model decides), the UI thread updates each open window. A stale result is dropped, so scrolling through themes in the dialog shows only the last.
- **Launchers:** a thread of its own (`icon-launchers`, since it uses COM on Windows) gathers the facts, renders, plans and applies (decision 7). One runs at a time; a request made meanwhile replaces the one waiting.

Nothing here reads a file or the clock on the UI thread or in `render`.

### 6. The window icon on Windows

`desktop::set_window_icon(window, &WindowIcon)` (Linux: does nothing and reports `None`). For `Themed`, `win.rs` reads the window's small and big icon metrics at its DPI (`GetSystemMetricsForDpi(SM_CXSMICON | SM_CXICON)`), takes the ladder's PNGs the pure `model::window_sizes` picks for them (the nearest size at or above each), makes `HICON`s with `CreateIconFromResourceEx` and sends `WM_SETICON` (`ICON_SMALL`, `ICON_BIG`), destroying the icons it replaced; for `Shipped` it sends both with no icon, which puts the class icon back. A new window gets the current icon in `open_window`; the workspace's window-bounds observer re-applies when its scale factor changes (a move to another monitor). A window's icons are freed when it gets new ones, and a closed window's at the next change or at exit; a quit has nothing to do (`process R16`).

What a window shows is `WindowIconState { Exe, Themed, Pending, None, Failed }`, one enum, which the dump prints (`window=`). A failure (`CreateIconFromResourceEx` refusing) leaves the class icon, is logged, and shows as `failed`.

*Rejected:* replacing the class icon (`SetClassLongPtr(GCLP_HICON)`): it is GPUI's class, shared by every window, and GPUI owns it.

### 7. Launchers: a pure plan over gathered facts (`fcis R1`, `R9`; `ports R7`)

```rust
pub enum Installed { Nothing, Entry, Shortcut(ShortcutIcon) }
pub enum ShortcutIcon { Generated, Elsewhere }   // points at our .ico, or at the exe or anything else
pub struct LauncherFacts { instance: bool, elevated: bool, stand_in: bool, installed: Installed, current: bool }  // current: the files already hold these bytes
pub enum LauncherPlan { Skip(Skip), Unchanged, Write { files: Vec<LauncherFile>, retarget: bool, toast: bool } }
pub enum Skip { NotInstance, Elevated, NotInstalled }
```

`launcher_plan(&AppIcon, &LauncherFacts) -> LauncherPlan`, with every combination unit-tested. The seam gathers (`desktop::launcher_facts`) and applies (`desktop::apply_launcher_plan`), translating failures into `LauncherIcons::Failed(why)` (`railway R12`):

- **Only the instance** (the Brindle holding its state directory's lock) refreshes, so a debug run beside it records nothing, as for the session.
- **Only where installed:** Linux needs `<data>/applications/brindle.desktop` in the user's data directory (a `--prefix` install is someone else's and keeps the shipped icon); Windows needs `Brindle.lnk` with Brindle's AUMID. Nothing is ever created.
- **Linux files:** `<data>/icons/hicolor/scalable/apps/brindle.svg` (the template's text; Linux needs no rasterizing), through `write_atomic`, then `refresh_caches` and a touch of `<data>/icons/hicolor`, so icon-theme watchers rescan.
- **Windows files:** `<state>\icons\brindle.ico` and `brindle-256.png` through `win::write_replacing`, written only when the bytes on disk differ. `retarget` when the shortcut's icon is `Elsewhere` (an older install), then `SHChangeNotify(SHCNE_UPDATEITEM)` for the shortcut and the `.ico`. `toast` sets the registration's `IconUri` to the PNG.
- **An elevated Brindle skips** (spec): its state directory is closed to the unelevated shell, and writing into the user's own folders from an elevated process would follow links the user's processes can plant. Its toast thread registers the display name, and the static `IconUri` only where none is set.

The outcome is `LauncherIcons { Pending, Updated, Unchanged, Skipped(Skip), Failed(String) }` for the dump (`launcher=`). Failures are logged with the path; they aren't the user's to act on, so they don't go on the window's notice line (the icon isn't a tab, session or endpoint, `railway R6`).

### 8. A stable file, not one per theme

The shortcut points at `<state>\icons\brindle.ico`, rewritten in place, not at a file named for its colours. Windows copies a shortcut when it pins it, keeping its icon location; with one stable path, a pin made from the Start Menu after this change follows every later theme, and nothing it points at is ever deleted. The cost is the shell's icon cache: `SHChangeNotify` asks for a refresh, but a pinned button may keep the old picture until Explorer reloads it (Risks).

*Rejected:* content-named files (`brindle-<hash>.ico`): the Start Menu would refresh at once, but every pin would freeze on the colours it was made with, and pruning old files would blank pins.

### 9. `--install-desktop` writes the themed icon

`main` loads the config before `desktop::run` (it doesn't today) and passes `AppIcon::for_theme(config.theme(None))`. Linux without `--prefix` writes the themed SVG; with `--prefix`, the shipped one. Windows computes the state directory as `main` does (`session::state_dir` with `win::elevated()`), writes the `.ico` and PNG unelevated and points the shortcut at the `.ico`; elevated, unknown elevation or a failed write, the exe as today, with a warning (spec: "The shipped icon is the fallback"). `--uninstall-desktop` also removes the two generated files. A bad config falls back to defaults as a launch does, so the install gets the shipped icon and says nothing more.

### 10. A stand-in for tests (`testing R4`, `R12`; `ports R10`; `process R20`)

`BRINDLE_TEST_DESKTOP_DIR`, read in `main` and passed down as a value (`fcis R3`), replaces the user's data directory (Linux, without `--prefix`) and the Start Menu Programs folder (Windows), and turns off the toast registration's `IconUri` writes. It injects no fault, so release builds honour it and the archive jobs can use it. `tests/common/server.rs`'s `isolate` sets it to `<case>/desktop` for every e2e and perf run, and `scripts/run-throwaway.sh` and `.ps1` to their private directory, so no automated or throwaway run touches the user's shortcut, icon or registration.

### 11. The dump

`--- icon kind=shipped|themed[ tile=#T,#B coat=#T,#M,#B] window=… launcher=…` before `--- motion` (spec), formatted by a pure `describe_icon` beside `describe_motion` with a unit test per form. The colours are the window's icon's (a preview's included); `launcher=` is the config theme's refresh.

## Platform limits

| Surface | Linux | Windows |
| --- | --- | --- |
| Window, taskbar button (unpinned), Alt-Tab | Desktop entry's icon by app id; no live window icon (Wayland: no protocol GPUI exposes; X11: open question 2) | Live (`WM_SETICON`), including previews |
| Pinned taskbar button | GNOME/KDE favourites use the entry's icon: follows the hicolor file after a rescan | The pin's own icon location: follows `brindle.ico` if pinned from a themed shortcut, after an icon-cache refresh; pins to the exe stay shipped |
| Launcher / Start Menu | Follows after the desktop rescans its icon theme | Follows after `SHChangeNotify`; tiles may lag |
| Notifications | Follow (icon by name) | Follow for toasts sent after the change, as far as Windows rereads `IconUri` (manual check) |
| Explorer, the file itself | n/a | Shipped (resource 1), always |
| `--prefix` / elevated | Shipped | Elevated: shortcut and toasts untouched; its windows themed |

## Testing

- **Unit (`testing R1`):** `theme.rs` — every built-in's `icon_colors` at 3:1, distinct, tokyo-night's values, brindle-dark's equal to the shipped kind. `icon/model.rs` — the template table (each colour once), a themed SVG rendering at every ladder size with the tile's top colour at the top-centre pixel, `ico` parsed back (count, sizes, offsets, 256 as 0), `launcher_plan` for every fact combination, `window_sizes` at each common DPI, the latest-wins tracker, `describe_icon` for each form. `desktop.rs` — install with themed and shipped bytes, `--prefix` writing the shipped SVG, the stand-in replacing the data directory, uninstall removing the generated files.
- **e2e (`testing R13`), Linux (`cases/icon.rs`):** `app-icon-install` (the e2e theme's background and accent in the installed SVG; `--prefix` gives the shipped bytes), `app-icon-follows-config` (an installed entry rewritten when the case edits the config's theme; `launcher=updated`), `app-icon-not-installed` (`launcher=skipped:not-installed`, the directory left empty), `app-icon-preview` (a previewed theme's colours in the dump, the file unchanged), `app-icon-shipped` (`kind=shipped window=none`). Expected colours come from the `e2e` theme, whose accent has 3:1 on its background so it is the coat's middle colour unchanged (`testing R6`).
- **e2e, Windows (`cases/win.rs`):** `windows-app-icon`, launched unelevated as the elevation case does (`winproc::start_unelevated`): `--install-desktop` gives a shortcut whose icon is `<state>\icons\brindle.ico` with eight images; a run with the e2e theme has `window=themed` and a probe's `WM_GETICON` returns an icon other than the class's; with brindle-dark `window=exe` and none. `windows-app-icon-elevated` on the elevated runner: the shortcut's icon is the exe's and `launcher=skipped:elevated`.
- **Manual:** listed in tasks.md.

## The user's decisions

Settled while implementing (2026-12-11) on each recommendation, so the specs and tasks stand as written: brindle-dark keeps the shipped icon, Linux sets no `_NET_WM_ICON`, there is no config key, and Brindle doesn't edit taskbar pins.

Two adaptations to gpui 0.3.0 came with them. The lockfile now has `resvg`/`usvg` 0.49.0 and `tiny-skia` 0.12.0 (not 0.45.1 and 0.11.4), so the dependency is `resvg = "0.49"`, still only `"resvg"` added to `brindle`'s list. And `src/settings.rs` sits in a lower band than the new `icon` module (`ports R15`), so `Settings::set_ui_theme` doesn't call `window_theme`: `main` observes the `UiTheme` global, which `set_ui_theme` sets for the config theme and a preview alike, and calls `window_theme` with the chrome theme; `apply_ui_theme`'s callers in `main` call `config_theme`.

The options as they were put:

1. **brindle-dark keeps the shipped icon** (recommended), or every theme goes through the derivation. Deriving brindle-dark too is more uniform, but its icon would differ slightly from the exe's and the archives' unless the committed SVG is re-tuned to the derivation's output and re-rendered. Choosing it changes decision 2 and the "Default theme" scenarios.
2. **No X11 `_NET_WM_ICON`** (recommended). GNOME and KDE match the window to the entry by `WM_CLASS` and show the entry's icon anyway; it would add `x11rb` as a runtime dependency and a second X connection, for lighter window managers only. Choosing it adds a Linux arm to decision 6 and a case under Xvfb that reads the property.
3. **No config key to turn it off** (recommended for now). A new key makes every older Brindle reject the config (`process R15`: unknown keys fail loudly), and the default theme already gives the shipped icon. If wanted: a top-level `icon = "theme" | "shipped"`, default `"theme"`.
4. **Brindle doesn't edit taskbar pins** (recommended). Pins made before this change point at the exe and stay shipped until the user pins again; the release notes say so. The alternative is to retarget the copy in `User Pinned\TaskBar` carrying Brindle's AUMID, which edits a folder Windows owns.

## Risks / Trade-offs

- [The shell's icon cache keeps an old picture for a pin or a Start Menu tile] → `SHChangeNotify` on the shortcut and the file; the manual checks record how long it lasts; the window's own icon is live regardless.
- [Explorer holds `brindle.ico` open while Brindle replaces it, so the rename fails] → logged, `launcher=failed`, and tried again at the next start or theme change; no retry loop.
- [A window moved between monitors keeps the size chosen before the move if the scale observer misses it] → Windows scales the icon it has: soft, not wrong.
- [The window shows the exe's icon for a moment at launch, until the first render returns] → a few milliseconds of resvg on the background executor; rendering before the window opens would block the UI thread (`process R13`).
- [Two unelevated instances with different `BRINDLE_STATE_DIR`s point the shortcut at their own files] → last writer wins; both are the user's own choice of configs.
- [A light theme's icon is light on a light taskbar] → that is the theme's look; the coat keeps 3:1 on its own tile, and the manual checks cover light and dark taskbars.

## Migration Plan

Nothing to migrate: no config, state file or wire message changes. An install from before this change has its shortcut retargeted at the next start (spec: "Shortcut from before this change") and its hicolor SVG rewritten; pins made from the old shortcut stay shipped (decision 4). An older Brindle run later puts the shipped icon back on `--install-desktop`, and leaves `<state>\icons` alone. Rolling back leaves the generated files in the state directory, unused.
