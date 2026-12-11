## ADDED Requirements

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
