## MODIFIED Requirements

### Requirement: Running a command
Running a command SHALL close the palette, return keyboard focus to the tab, and act exactly as the command's keybinding would in that tab.

#### Scenario: Same as the shortcut
- **WHEN** the user runs "Close Zone" from the palette in a split tab
- **THEN** the active zone closes, as with its shortcut, and focus moves to the zone left

### Requirement: Commands listed for the active tab
The palette SHALL list the commands that apply to the zone that had focus when it opened, and to its tab, each with a readable name, in a stable order. Commands that don't apply there, commands that only work inside a palette, and the "none" action SHALL NOT be listed. `Rename Tab` SHALL be listed for every tab. The only splits listed SHALL be the two that ask which profile.

#### Scenario: Shell tab
- **WHEN** a shell tab is active and the user opens the palette
- **THEN** commands such as "Reload Config", "Clear Scrollback", "Rename Tab" and "Split Right With Profile…" are listed, and no command whose name starts with `tmux:` is listed

#### Scenario: Both kinds of split
- **WHEN** the config has a terminal profile and an agent profile, and the user opens the palette in a shell
- **THEN** it lists "Split Right With Profile…" and "Split Down With Profile…", and no "Split Terminal" or "Split Agent" command

#### Scenario: No agent profile
- **WHEN** the config has no agent profile and the user opens the palette
- **THEN** it lists "Split Right With Profile…" and "Split Down With Profile…"

#### Scenario: A mixed tab
- **WHEN** a tab holds a shell and an agent zone, and the palette is opened from the agent zone
- **THEN** it lists the agent zone's commands and not "Clear Scrollback"
