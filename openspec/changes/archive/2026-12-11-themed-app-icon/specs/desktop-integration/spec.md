## MODIFIED Requirements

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

## ADDED Requirements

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
