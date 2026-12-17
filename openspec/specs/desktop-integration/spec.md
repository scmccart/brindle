# desktop-integration Specification

## Purpose
Register Brindle with the desktop so it appears in launchers and taskbars with its own name and icon, and remove that registration cleanly. Covers what gets installed and where, for the binary's self-install and for the source install scripts.

## Requirements

### Requirement: Install desktop entry and icon
On Linux, `brindle --install-desktop` SHALL write a desktop entry named `brindle.desktop` to `<data>/applications/`. It SHALL also write Brindle's scalable icon to `<data>/icons/hicolor/scalable/apps/brindle.svg`. Both files come from data built into the binary, so no source checkout is needed. Missing directories SHALL be created, and existing files SHALL be replaced. Each path written SHALL be printed.

#### Scenario: Install after cargo install
- **WHEN** a user who installed with `cargo install` runs `brindle --install-desktop`
- **THEN** `~/.local/share/applications/brindle.desktop` and `~/.local/share/icons/hicolor/scalable/apps/brindle.svg` exist, and Brindle appears in the desktop's application launcher with its icon

#### Scenario: Reinstall
- **WHEN** `--install-desktop` runs a second time
- **THEN** both files are overwritten with current content, and the command succeeds

### Requirement: Install location
On Linux, by default, `<data>` SHALL be the user's XDG data directory: `$XDG_DATA_HOME`, or `~/.local/share` when that is unset. With `--prefix <DIR>`, `<data>` SHALL be `<DIR>/share`.

#### Scenario: Custom XDG data home
- **WHEN** `XDG_DATA_HOME=/tmp/xdg brindle --install-desktop` runs
- **THEN** the files are written under `/tmp/xdg/applications/` and `/tmp/xdg/icons/hicolor/scalable/apps/`

#### Scenario: System-wide prefix
- **WHEN** `brindle --install-desktop --prefix /usr/local` runs with write access
- **THEN** the files are written under `/usr/local/share/applications/` and `/usr/local/share/icons/hicolor/scalable/apps/`

### Requirement: Desktop entry contents
On Linux, the entry SHALL be a valid freedesktop Desktop Entry of `Type=Application` with:
- `Name=Brindle`;
- `Icon=brindle`;
- `Terminal=false`;
- `Categories=System;TerminalEmulator;`;
- `StartupWMClass=brindle`, which matches the window's Wayland app_id and X11 `WM_CLASS`;
- `Exec` set to the absolute path of the binary that ran the command, quoted as the Desktop Entry specification requires.

#### Scenario: Exec follows the installed binary
- **WHEN** `/home/u/.cargo/bin/brindle --install-desktop` runs
- **THEN** the entry's `Exec` runs `/home/u/.cargo/bin/brindle`, so launching works even when `~/.cargo/bin` is not on the desktop session's `PATH`

#### Scenario: Path needing quotes
- **WHEN** the binary's path contains a space
- **THEN** `Exec` quotes the path so that it launches the binary, and `desktop-file-validate` accepts the entry

#### Scenario: Taskbar icon
- **WHEN** Brindle is launched after installing
- **THEN** its windows are matched to the entry, and the taskbar or dock shows Brindle's icon

### Requirement: Icon cache refresh
On Linux, after installing or uninstalling, Brindle SHALL refresh caches without ever making icon lookup worse:
- The hicolor icon cache SHALL be rebuilt only if that hicolor directory already has a cache file.
- The applications directory's cache SHALL be updated when the tool for it is available.
- A missing tool or a failed refresh SHALL produce a warning and SHALL NOT fail the command.

#### Scenario: No existing icon cache
- **WHEN** `~/.local/share/icons/hicolor/` has no icon cache and `--install-desktop` runs
- **THEN** no icon cache is created there

#### Scenario: Missing tools
- **WHEN** neither cache tool is installed
- **THEN** the install still succeeds, with at most a warning

### Requirement: Uninstall desktop entry and icon
On Linux, `brindle --uninstall-desktop` SHALL remove the two files that `--install-desktop` writes for the same `<data>` directory, and only those. It SHALL succeed when they are already absent, and it SHALL NOT remove directories, the binary, or user configuration.

#### Scenario: Uninstall
- **WHEN** the user runs `brindle --uninstall-desktop` after installing
- **THEN** both files are gone, Brindle no longer appears in the launcher, and `~/.config/brindle/` is untouched

#### Scenario: Nothing to remove
- **WHEN** `--uninstall-desktop` runs and the files don't exist
- **THEN** the command exits with status 0

### Requirement: Install from source
On Linux, `scripts/install.sh` SHALL build the release binary as the invoking user. It SHALL then copy the binary to `$PREFIX/bin/brindle`, with `$PREFIX` defaulting to `~/.local`, and run that installed copy with `--install-desktop --prefix "$PREFIX"`. When `$PREFIX` is not writable, only the copy and register steps SHALL run under `sudo`. If `$PREFIX/bin` is not on `PATH`, the script SHALL warn.

#### Scenario: Default install
- **WHEN** a user runs `scripts/install.sh` from a checkout
- **THEN** `~/.local/bin/brindle` exists, the desktop entry's `Exec` points to it, and the build output is owned by the user

#### Scenario: System-wide install
- **WHEN** a user runs `PREFIX=/usr/local scripts/install.sh`
- **THEN** cargo runs without `sudo`, and the binary, entry and icon are installed under `/usr/local`

### Requirement: Uninstall from source
On Linux, `scripts/uninstall.sh` SHALL remove the desktop entry and icon for `$PREFIX`, then `$PREFIX/bin/brindle` and the helper beside it (`brindle-remote` or `brindle-remote-linux-x86_64`). It SHALL work even when the binary is already gone, and it SHALL leave user configuration in place.

#### Scenario: Uninstall after script install
- **WHEN** a user runs `scripts/uninstall.sh` after `scripts/install.sh`
- **THEN** the binary, entry and icon are removed, and `~/.config/brindle/` remains

#### Scenario: Uninstall after a one-command install
- **WHEN** a user runs `scripts/uninstall.sh` after a release's `install.sh`
- **THEN** `brindle`, `brindle-remote-linux-x86_64`, the entry and the icon are removed

### Requirement: Icon in the Windows executable
The Windows `brindle.exe` SHALL contain Brindle's shipped icon as icon resource 1, in sizes from 16 to 256 pixels, along with version information that matches the crate version. Explorer SHALL show this icon whatever the theme. The taskbar and Alt-Tab SHALL show it for a window whose icon is the shipped one (see "The window icon follows the global theme").

#### Scenario: Taskbar icon on Windows
- **WHEN** `brindle.exe` is launched on Windows with the default theme
- **THEN** the taskbar button and Alt-Tab show Brindle's icon, not a generic one

#### Scenario: Explorer shows icon and version
- **WHEN** the user views `brindle.exe` in Explorer and opens its properties
- **THEN** the file shows Brindle's icon, and the Details tab shows the product name Brindle and the crate version

#### Scenario: Explorer ignores the theme
- **WHEN** the config sets `theme = "tokyo-night"` and the user views `brindle.exe` in Explorer
- **THEN** the file shows the shipped icon

### Requirement: Windows release archive
Brindle SHALL be distributed on Windows as a zip, `brindle-<version>-x86_64-pc-windows-msvc.zip`, holding `brindle.exe`, `brindle-remote.exe`, the Linux remote helper, `uninstall.ps1`, and the licence texts of Brindle and of the ConPTY host. `brindle-remote.exe` SHALL carry the ConPTY host it ships, so the zip's files run from any directory with nothing else beside them.

#### Scenario: Run from the zip
- **WHEN** the user unpacks the zip into any directory and starts `brindle.exe`
- **THEN** a window opens, and its tabs run in the terminal server through the ConPTY host Brindle ships

#### Scenario: Helper missing from the directory
- **WHEN** the user copies only `brindle.exe` out of the zip into another directory and starts it
- **THEN** a window opens, and its tab shows an error saying the terminal server helper was not found

### Requirement: WinGet package
Brindle SHALL provide a WinGet manifest that installs the release zip's `brindle.exe` as a portable command named `brindle`. A WinGet install SHALL put `brindle` on the user's `PATH` and list Brindle in Installed apps.

#### Scenario: Install with WinGet
- **WHEN** the user installs Brindle with WinGet
- **THEN** a new console can run `brindle --version`, and Brindle is listed in Installed apps

### Requirement: Windows taskbar identity
On Windows, Brindle's windows, its Start Menu shortcuts and its toasts SHALL share one application identity. A window opened from a shortcut SHALL group with that shortcut's pinned taskbar button instead of adding a second button.

#### Scenario: Pinned shortcut
- **WHEN** the user pins Brindle to the taskbar from the Start Menu and then starts it from the pin
- **THEN** its window appears under the pinned button, with no second Brindle button

### Requirement: Windows upgrade and uninstall
Upgrading Brindle with WinGet SHALL replace the installed version in place, leaving one entry in Installed apps, also while local sessions are running. Uninstalling with WinGet SHALL remove `brindle.exe`, `brindle-remote.exe` and the `brindle` command. It SHALL leave the user's `%APPDATA%\brindle` configuration and `%LOCALAPPDATA%\brindle` state in place.

#### Scenario: Upgrade
- **WHEN** WinGet upgrades an installed Brindle 0.1.0 to 0.2.0
- **THEN** only 0.2.0 is listed in Installed apps, and `brindle --version` prints 0.2.0

#### Scenario: Upgrade with sessions running
- **WHEN** Brindle has quit with local sessions left running detached, and WinGet upgrades it
- **THEN** the upgrade succeeds, and the next launch reattaches those sessions through the new version's server

#### Scenario: Uninstall keeps config
- **WHEN** the user uninstalls Brindle with WinGet
- **THEN** the `brindle` command is gone, and `%APPDATA%\brindle\config.toml` remains

### Requirement: Start Menu shortcut on Windows
On Windows, `brindle --install-desktop` SHALL create a per-user Start Menu shortcut `Brindle.lnk` in the user's Start Menu Programs folder, and `brindle --uninstall-desktop` SHALL remove it. Both SHALL exit without opening a window. The shortcut SHALL target the absolute path of the executable that ran the command, and SHALL carry Brindle's application identity and the icon "The shortcut's icon" names. This replaces the desktop entry and icon files that these options install on Linux.

#### Scenario: Shortcut after cargo install
- **WHEN** a user who ran `cargo install` runs `brindle --install-desktop` on Windows
- **THEN** Brindle appears in the Start Menu with its icon, and the shortcut launches `%USERPROFILE%\.cargo\bin\brindle.exe`

#### Scenario: Shortcut after a WinGet install
- **WHEN** a user who installed Brindle with WinGet runs `brindle --install-desktop`, and WinGet later upgrades Brindle
- **THEN** the Start Menu shortcut still launches Brindle, now the upgraded version

#### Scenario: Remove the shortcut
- **WHEN** the user runs `brindle --uninstall-desktop` on Windows, whether or not the shortcut exists
- **THEN** no Brindle shortcut remains in the user's Start Menu, and the command exits with status 0

### Requirement: No prefix on Windows
On Windows, `--prefix` SHALL be rejected with a message pointing to WinGet, and an exit status of 2.

#### Scenario: Prefix on Windows
- **WHEN** the user runs `brindle --install-desktop --prefix C:\Tools` on Windows
- **THEN** a message pointing to WinGet is printed, nothing is installed, and the exit status is 2

### Requirement: One-command install on Linux
A release's `install.sh`, piped to `sh` or `bash`, SHALL install that release on Linux x86-64 as the invoking user: download the Linux archive, check it against the release's `SHA256SUMS`, install `brindle` and `brindle-remote-linux-x86_64` in `$PREFIX/bin` (default `~/.local`), and run `brindle --install-desktop --prefix "$PREFIX"`. It SHALL use `sudo` only to write an unwritable `$PREFIX`, and SHALL warn when `$PREFIX/bin` isn't on `PATH`.

#### Scenario: Install the latest release
- **WHEN** a user runs `curl -fsSL https://github.com/scmccart/brindle/releases/latest/download/install.sh | sh`
- **THEN** `~/.local/bin/brindle --version` prints that release's version, the helper is beside it, and the launcher entry runs it

#### Scenario: Pick a version
- **WHEN** a user pipes the script to `env BRINDLE_VERSION=0.4.0 sh`
- **THEN** release 0.4.0 is installed, whichever release the script came from

#### Scenario: Re-run to update
- **WHEN** a user runs a newer release's script over an install while Brindle is running
- **THEN** the files are replaced, and the running Brindle keeps its old build until it quits

### Requirement: One-command install on Windows
A release's `install.ps1`, run with `irm … | iex` in PowerShell 5.1 or 7, SHALL install that release for the current user: download the Windows zip, check it against `SHA256SUMS`, install its executables and Linux helper in `%LOCALAPPDATA%\Programs\brindle`, add that directory to the user `PATH`, and run `brindle --install-desktop`. It SHALL replace a running install's files as `scripts/install.ps1` does, and SHALL NOT need elevation.

#### Scenario: Install the latest release
- **WHEN** a user runs `irm https://github.com/scmccart/brindle/releases/latest/download/install.ps1 | iex`
- **THEN** `brindle --version` in a new terminal prints that release's version, and the Start Menu has a Brindle shortcut

#### Scenario: Update while sessions run
- **WHEN** Brindle is running with local sessions, and the user runs a newer release's script
- **THEN** the install succeeds, and the next launch reattaches those sessions through the new version's server

### Requirement: One-command install failures
Either script SHALL stop before installing anything, saying why, when the platform or architecture is unsupported, a download fails, or a checksum doesn't match. A failure SHALL leave an existing install unchanged. Run through `iex`, the Windows script SHALL report a failure as an error without closing the user's PowerShell. A script cut off mid-download SHALL run nothing.

#### Scenario: Checksum mismatch
- **WHEN** the downloaded archive doesn't match its `SHA256SUMS` line
- **THEN** the script prints that the checksum failed, exits non-zero (or throws, under `iex`), and installs nothing

#### Scenario: Unsupported machine
- **WHEN** `install.sh` runs on an `aarch64` machine or on macOS
- **THEN** it says that only Linux x86-64 has a release archive, and installs nothing

#### Scenario: Truncated download
- **WHEN** the connection drops while `sh` is reading the script
- **THEN** no command of the script runs

### Requirement: One-command uninstall
Each script SHALL take an uninstall option (`--uninstall` through `sh -s -- --uninstall`, `$env:BRINDLE_UNINSTALL = 1` or `-Uninstall` on Windows) that removes what it installed, as `scripts/uninstall.sh` and `scripts/uninstall.ps1` do, and keeps the user's config and state.

#### Scenario: Uninstall on Linux
- **WHEN** a user runs `curl -fsSL …/install.sh | sh -s -- --uninstall`
- **THEN** `brindle`, the helper, the launcher entry and the icon are removed, and `~/.config/brindle/` remains

#### Scenario: Uninstall on Windows
- **WHEN** a user runs `$env:BRINDLE_UNINSTALL = 1; irm …/install.ps1 | iex`
- **THEN** the executables, the helper, the shortcut and the `PATH` entry are removed, and `%APPDATA%\brindle\config.toml` remains

### Requirement: The installed icon follows the config's theme on Linux
On Linux, the scalable icon `brindle --install-desktop` writes SHALL be the icon in the config's global theme's colours (see `ui-theme-tokens`) when it installs into the user's own data directory, and the shipped icon with `--prefix`, whose install may serve other users.

#### Scenario: Themed install
- **WHEN** the config sets `theme = "tokyo-night"` and the user runs `brindle --install-desktop`
- **THEN** the installed `brindle.svg` is the icon in `tokyo-night`'s colours

#### Scenario: Install with a prefix
- **WHEN** the config sets `theme = "tokyo-night"` and `brindle --install-desktop --prefix /usr/local` runs
- **THEN** the installed `brindle.svg` is the shipped icon

### Requirement: The shortcut's icon
On Windows, the Start Menu shortcut's icon SHALL be a `brindle.ico` that `--install-desktop` writes to the state directory's `icons` folder for the config's global theme, from 16 to 256 pixels. It SHALL be the executable's icon when that file can't be written or the command runs elevated. `--uninstall-desktop` SHALL remove the icon files Brindle generated.

#### Scenario: Themed shortcut
- **WHEN** the config sets `theme = "tokyo-night"` and an unelevated user runs `brindle --install-desktop`
- **THEN** the shortcut's icon is `%LOCALAPPDATA%\brindle\icons\brindle.ico`, and that file holds the icon in `tokyo-night`'s colours from 16 to 256 pixels

#### Scenario: Elevated install
- **WHEN** `brindle --install-desktop` runs from an elevated PowerShell
- **THEN** the shortcut's icon is the executable's, and no icon file is written

#### Scenario: Uninstall removes the generated icons
- **WHEN** the user runs `brindle --uninstall-desktop` after a themed install
- **THEN** `%LOCALAPPDATA%\brindle\icons\brindle.ico` and `brindle-256.png` are gone, and the command exits with status 0

### Requirement: The window icon follows the global theme
On Windows, each Brindle window SHALL show the app icon (see `ui-theme-tokens`) as its own icon, at the window's scale, from when it opens, and SHALL show the new icon within a second of each change: a config reload, a theme previewed in the settings dialog, and the preview's end. With the shipped icon, the window SHALL show the executable's. On Linux Brindle SHALL set no window icon; windows take the desktop entry's.

#### Scenario: Theme changed while running
- **WHEN** the user changes the config's `theme` to `tokyo-night` and saves while an unpinned Brindle runs
- **THEN** its taskbar button and Alt-Tab show the `tokyo-night` icon without a restart

#### Scenario: Preview and cancel
- **WHEN** the user previews `brindle-light` in the settings dialog, then cancels
- **THEN** the window shows the `brindle-light` icon during the preview, and the config theme's icon after it

#### Scenario: Second window
- **WHEN** a second Brindle window opens while the global theme is `tokyo-night`
- **THEN** it shows the `tokyo-night` icon too

#### Scenario: Back to the default theme
- **WHEN** the config's `theme` changes from `tokyo-night` to `brindle-dark`
- **THEN** the window shows the executable's icon again

### Requirement: Launcher icons follow the config's theme on Linux
On Linux, the Brindle that holds its state directory's lock SHALL rewrite `brindle.svg` in the user's data directory (`<data>` without `--prefix`) to the config's global theme's icon at startup and when a reload changes it, but only when Brindle's desktop entry is installed there. It SHALL refresh caches as an install does. A previewed theme SHALL NOT be written, and no entry or icon SHALL be created where none is installed.

#### Scenario: Config theme changed
- **WHEN** Brindle's entry is installed in `~/.local/share` and the user changes the config's `theme` to `tokyo-night`
- **THEN** `~/.local/share/icons/hicolor/scalable/apps/brindle.svg` becomes the `tokyo-night` icon, and launchers, the dock and Brindle's notifications show it once the desktop rescans its icon theme

#### Scenario: Not installed
- **WHEN** Brindle runs and the user's data directory holds no `applications/brindle.desktop`
- **THEN** nothing is written under that data directory

#### Scenario: System-wide install
- **WHEN** Brindle was installed with `--prefix /usr/local` only, and the config's `theme` changes
- **THEN** nothing is written, and launchers keep the shipped icon

#### Scenario: Preview only
- **WHEN** the user previews `brindle-light` in the settings dialog and cancels
- **THEN** the installed `brindle.svg` is unchanged

### Requirement: Shortcut and toast icons follow the config's theme on Windows
On Windows, the unelevated Brindle that holds its state directory's lock SHALL write the config's global theme's icon to `brindle.ico` and `brindle-256.png` in its state directory's `icons` folder, at startup and when a reload changes it. It SHALL point an existing Start Menu `Brindle.lnk` carrying Brindle's identity at that `brindle.ico`, ask the shell to refresh it, and make the PNG the toasts' icon. A previewed theme SHALL NOT be written, and no shortcut SHALL be created.

#### Scenario: Config theme changed
- **WHEN** the Start Menu shortcut exists and the user changes the config's `theme` to `tokyo-night`
- **THEN** the shortcut's icon is the `tokyo-night` icon, and Brindle's notification registration names the `tokyo-night` PNG as its icon

#### Scenario: Shortcut from before this change
- **WHEN** the Start Menu shortcut's icon is the executable's, from an earlier `--install-desktop`, and Brindle starts
- **THEN** the shortcut's icon becomes the generated `brindle.ico`

#### Scenario: No shortcut
- **WHEN** the user has no Brindle shortcut in the Start Menu and Brindle starts
- **THEN** no shortcut is created

### Requirement: An elevated Brindle leaves the launcher icons alone
On Windows, an elevated Brindle SHALL NOT write the generated icon files, change the Start Menu shortcut or set the toasts' icon where one is set, since its state directory is closed to the unelevated shell. Its windows SHALL still show the app icon.

#### Scenario: Elevated and unelevated at once
- **WHEN** an elevated Brindle and an unelevated one run with different global themes in their configs
- **THEN** each window shows its own theme's icon, and the shortcut and toasts show the unelevated one's

### Requirement: Pins keep the icon they were made with
Brindle SHALL NOT edit the user's taskbar pins. A pin keeps the icon location of the shortcut it was made from: one made from a shortcut pointing at the generated `brindle.ico` SHALL follow that file, once the shell refreshes its icon cache; one pointing at the executable SHALL keep the shipped icon.

#### Scenario: Pinned before this change
- **WHEN** the user pinned Brindle while its shortcut used the executable's icon, then changes the theme
- **THEN** the pinned button keeps the shipped icon, and pinning again from the Start Menu gives one that follows the theme

### Requirement: The shipped icon is the fallback
When the themed icon can't be rendered or written, Brindle SHALL keep the shipped icon where it has nothing newer: the executable's for a window, the executable's for a new shortcut, and the files already written for the launchers. The failure SHALL be logged with the path or step that failed, and SHALL NOT stop Brindle or the install.

#### Scenario: Unwritable icons folder
- **WHEN** the state directory's `icons` folder can't be written and the user runs `brindle --install-desktop` on Windows
- **THEN** the shortcut is created with the executable's icon, a warning names the folder, and the exit status is 0

### Requirement: The indicator's icons are installed with the desktop entry
On Linux, `brindle --install-desktop` SHALL also write the indicator's symbolic icons, `brindle-tray-symbolic.svg` and `brindle-tray-attention-symbolic.svg`, to `<data>/icons/hicolor/symbolic/apps/`, from data built into the binary, printing each path; `--uninstall-desktop` SHALL remove them. On Windows, `brindle.exe` SHALL carry the indicator's light, dark and attention glyphs as icon resources beside Brindle's icon.

#### Scenario: Install
- **WHEN** a user runs `brindle --install-desktop` on Linux
- **THEN** `~/.local/share/icons/hicolor/symbolic/apps/brindle-tray-symbolic.svg` and `brindle-tray-attention-symbolic.svg` exist, and both paths are printed

#### Scenario: Uninstall
- **WHEN** the user then runs `brindle --uninstall-desktop`
- **THEN** neither symbolic icon remains, and the command exits with status 0

#### Scenario: Windows executable
- **WHEN** `brindle.exe` is inspected for icon resources
- **THEN** Brindle's icon is resource 1, and the indicator's glyphs are further icon resources in the same file

### Requirement: Installs include their uninstall script
Every script install SHALL leave the platform's uninstall script in the install: `uninstall.ps1` beside `brindle.exe` on Windows, and `uninstall.sh` in `$PREFIX/share/brindle/` on Linux. This applies to `scripts/install.ps1`, `scripts/install.sh` and a release's one-command installers. The installer SHALL print the command that runs it.

#### Scenario: One-command install on Windows
- **WHEN** a user installs a release with `install.ps1`
- **THEN** `%LOCALAPPDATA%\Programs\brindle\uninstall.ps1` exists, and the output names the command that runs it

#### Scenario: Source install on Linux
- **WHEN** a user runs `PREFIX=/opt/b scripts/install.sh`
- **THEN** `/opt/b/share/brindle/uninstall.sh` exists

#### Scenario: A release without the script
- **WHEN** a user installs, with `BRINDLE_VERSION`, a release whose archive has no uninstall script
- **THEN** the install succeeds without one and prints no uninstall-script command

### Requirement: An installed uninstall script removes its own install
An installed uninstall script run with no prefix given SHALL uninstall the prefix it is installed in, and SHALL remove itself. An explicit prefix (`-Prefix`, `PREFIX`) SHALL win. It SHALL need no checkout, network access or other file of the repository, and SHALL keep the user's config and state.

#### Scenario: Custom prefix on Windows
- **WHEN** Brindle was installed with `-Prefix D:\Tools\brindle` and the user runs `D:\Tools\brindle\uninstall.ps1` with no arguments
- **THEN** the files in `D:\Tools\brindle`, including `uninstall.ps1`, are removed with the directory and its `PATH` entry, and the default prefix is untouched

#### Scenario: Custom prefix on Linux
- **WHEN** the user runs `/opt/b/share/brindle/uninstall.sh` with `PREFIX` unset
- **THEN** the binary, helper, launcher entry, icons and the script are removed from `/opt/b`, and `~/.local` is untouched

#### Scenario: WinGet's copy
- **WHEN** a user runs, with no arguments, the `uninstall.ps1` that WinGet unpacked, in its default directory or one chosen with `--location`
- **THEN** nothing is stopped or removed, from that directory or the default prefix, and the script says to run `winget uninstall scmccart.brindle` or pass `-Prefix`

#### Scenario: An unpacked zip's copy
- **WHEN** a user unpacks the Windows zip and runs its `uninstall.ps1` with no arguments
- **THEN** nothing is stopped or removed

#### Scenario: One-command uninstall
- **WHEN** a user runs a release's installer with its uninstall option
- **THEN** the installed uninstall script is removed with the rest

### Requirement: Uninstall stops the terminal server and the tray
An uninstall script, and a one-command installer's uninstall option, SHALL stop the user's terminal server as `brindle-remote stop` does before it removes any file, and SHALL NOT finish while the indicator's process for that server still runs. With no server running it SHALL go on without saying so as an error.

#### Scenario: Server with no sessions attached or left
- **WHEN** no session is running and the user uninstalls
- **THEN** the uninstall completes without asking anything

#### Scenario: Tray showing
- **WHEN** Brindle has quit leaving a session, the indicator shows, and the user uninstalls and confirms
- **THEN** when the script exits, no core, holder or indicator process of that server is running

### Requirement: Uninstall asks before ending sessions
When the terminal server has sessions, an uninstall SHALL say how many it will end and go on only after the user confirms, or when `-Force` or `--force` was given. Declined, or with no terminal to ask on and no force option, it SHALL stop nothing, remove nothing and exit non-zero (or throw). `-KeepServer` or `--keep-server` SHALL uninstall and leave the server, its sessions and the indicator running.

#### Scenario: Declined
- **WHEN** two sessions are running and the user answers no
- **THEN** both sessions keep running and every installed file is still there

#### Scenario: Piped installer
- **WHEN** a session is running and the user runs `curl -fsSL …/install.sh | sh -s -- --uninstall` in a terminal
- **THEN** the question is asked on the terminal, not read from the script's stdin

#### Scenario: Unattended
- **WHEN** a session is running and the uninstall runs with no terminal and no force option
- **THEN** nothing is stopped or removed, and the message names the force option

#### Scenario: Keep the server
- **WHEN** a session is running and the user uninstalls with `--keep-server`
- **THEN** the files are removed and the session keeps running

### Requirement: Uninstall refuses while Brindle is running
An uninstall SHALL stop and remove nothing while a Brindle from the prefix being uninstalled is running, and SHALL say to quit Brindle first. The force option SHALL NOT override this.

#### Scenario: Window open
- **WHEN** a Brindle window from the prefix is open and the user uninstalls
- **THEN** the message says to quit Brindle, and its sessions and files are untouched
