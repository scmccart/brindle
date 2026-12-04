## ADDED Requirements

### Requirement: Desktop directory for tests
When `BRINDLE_TEST_DESKTOP_DIR` is set and not empty, `--install-desktop` and `--uninstall-desktop` without `--prefix`, and a running Brindle's launcher icons, SHALL use that directory in place of the user's data directory on Linux and of the Start Menu Programs folder on Windows, and SHALL leave the toasts' registration alone. It injects no fault, so release builds honour it too.

#### Scenario: Isolated install on Linux
- **WHEN** a test runs `brindle --install-desktop` with `BRINDLE_TEST_DESKTOP_DIR=/tmp/case-1/desktop`
- **THEN** the entry and icon are written under `/tmp/case-1/desktop/applications/` and `/tmp/case-1/desktop/icons/`, and nothing under `~/.local/share` changes

#### Scenario: Isolated shortcut on Windows
- **WHEN** a test runs `brindle --install-desktop` with `BRINDLE_TEST_DESKTOP_DIR=C:\Temp\case-1\desktop`
- **THEN** `Brindle.lnk` is written in `C:\Temp\case-1\desktop`, the user's Start Menu is unchanged, and Brindle's notification registration is untouched

#### Scenario: Isolated run
- **WHEN** an end-to-end case runs Brindle with a theme of its own
- **THEN** the user's shortcut, installed icon and toast icon are unchanged

### Requirement: The dump shows the app icon
`--dump-screen-after` SHALL print one `--- icon` line before the `--- motion` line: `kind=shipped` or `kind=themed tile=#TOP,#BOTTOM coat=#TOP,#MIDDLE,#BOTTOM` for the window's icon, then `window=exe|themed|pending|none|failed` (`none` where windows take the desktop entry's icon), then `launcher=updated|unchanged|pending|skipped:not-installed|skipped:elevated|skipped:not-instance|failed` for the config theme's launcher icons.

#### Scenario: Themed window
- **WHEN** Brindle runs on Windows with a custom global theme whose accent is `#5f87d7` and `--dump-screen-after 3`
- **THEN** stdout has an `--- icon kind=themed` line whose coat's middle colour is `#5f87d7`, with `window=themed`

#### Scenario: Linux without an install
- **WHEN** Brindle runs on Linux with `BRINDLE_TEST_DESKTOP_DIR` naming an empty directory and `--dump-screen-after 3`
- **THEN** its `--- icon` line ends `window=none launcher=skipped:not-installed`

#### Scenario: Default theme
- **WHEN** Brindle runs with `theme = "brindle-dark"` and `--dump-screen-after 3`
- **THEN** its `--- icon` line starts `--- icon kind=shipped`
