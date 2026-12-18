# Spec Delta

## ADDED Requirements

### Requirement: An agent profile's ask_cwd
An agent profile's `ask_cwd` SHALL decide whether it asks in place of "When an agent profile asks for its directory": `true` SHALL ask even when the profile sets a `cwd`, and `false` SHALL never ask, the zone starting in its default directory. The window's first tab, a restored zone and `brindle agent` SHALL NOT ask whatever `ask_cwd` says.

#### Scenario: Asks with a directory set
- **WHEN** the agent profile `Claude` sets `cwd = "~/notes"` and `ask_cwd = true`, and the user opens it from the new-tab palette
- **THEN** the directory palette opens with `~/notes  profile directory` first and highlighted, and enter opens a tab whose agent session starts in `~/notes`

#### Scenario: The first tab doesn't ask
- **WHEN** the default profile is `Claude` with `ask_cwd = true` and `cwd = "~/notes"`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session in `~/notes`, and no directory palette

### Requirement: The profile's directory in the directory palette
When a profile that sets a `cwd` asks for its directory, the palette SHALL list that directory, marked `profile directory`, before every row "The order of the directory palette's rows" names, highlighted, and SHALL NOT list it again among them.

#### Scenario: Before the active zone
- **WHEN** the active zone's local shell is in `~/src/api`, and the user opens the local terminal profile `Project`, with `ask_cwd = true` and `cwd = "~/src"`
- **THEN** the palette lists `~/src  profile directory`, highlighted, then `~/src/api  active zone`, then the recent rows and `~  home directory`
