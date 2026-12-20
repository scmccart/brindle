## ADDED Requirements

### Requirement: The settings tab
The window SHALL hold at most one settings tab (see `settings-dialog`). Its face SHALL read "Settings", drawn in the global theme's terminal colours as the live theme preview shows them (see `settings-dialog`), with no status dot, progress bar, bell mark or context badge. It SHALL hold no zones: split and zone actions SHALL do nothing while it is active. It SHALL switch, move and close like any tab. Its menu SHALL offer Move Tab Left, Move Tab Right and Close Tab, with Rename Tab disabled.

#### Scenario: Face
- **WHEN** the settings tab is open and the profile `Work` uses the theme `gruvbox-dark` while the global theme is `tokyo-night`
- **THEN** the settings tab's face reads "Settings" in `tokyo-night`'s colours

#### Scenario: Face follows the preview
- **WHEN** the settings tab is open and the user previews `tokyo-night` in the theme list
- **THEN** the settings tab's face is drawn in `tokyo-night`'s colours, and in the global theme's again when the preview ends

#### Scenario: Move it
- **WHEN** the settings tab is active and the user presses ctrl-shift-pageup
- **THEN** the settings tab moves one place left

#### Scenario: Split does nothing
- **WHEN** the settings tab is active and the user runs a split action
- **THEN** no zone opens and the settings tab is unchanged

#### Scenario: Rename does nothing
- **WHEN** the settings tab is active and the user runs Rename Tab, or opens its menu
- **THEN** no prompt opens, and the menu shows Rename Tab disabled

### Requirement: A new tab from the settings tab
A new tab opened while the settings tab is active SHALL start in its profile's directory, or the home directory when it sets none, since the settings tab has no terminal to take a directory from.

#### Scenario: New tab's directory
- **WHEN** the default profile sets no directory, the settings tab is active, and the user presses ctrl-shift-t
- **THEN** the new tab's shell starts in the home directory

### Requirement: The settings tab and the last tab
The settings tab SHALL count as a tab for closing the window: closing every terminal and agent tab SHALL leave the window open on the settings tab, and closing the settings tab when it is the only tab SHALL close the window, which quits Brindle.

#### Scenario: Only settings left
- **WHEN** the window has one terminal tab and the settings tab, and the terminal's shell exits
- **THEN** the window stays open with the settings tab active
