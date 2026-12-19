# Spec Delta

## MODIFIED Requirements

### Requirement: When an agent profile asks for its directory
An agent profile that asks for its directory (see "An agent profile's ask_cwd"), opened from a window that already has a tab (a shortcut, the new-tab palette, the profile menu, a new tab of the default profile), SHALL open the directory palette for the profile's host instead of a tab, and SHALL open the tab once a directory is chosen. Escape or a press outside SHALL close the palette and open nothing.

#### Scenario: A shortcut asks
- **WHEN** the agent profile `Claude` sets no `cwd` and the user presses its ctrl-alt-N shortcut
- **THEN** the directory palette opens, its title naming `Claude`, and the window has as many tabs as before

#### Scenario: Escape opens nothing
- **WHEN** the directory palette is open for `Claude` and the user presses escape
- **THEN** the palette closes, no tab opens, no agent is started, and keyboard focus is back on the tab that had it

#### Scenario: A profile with a directory
- **WHEN** the agent profile `Claude` sets `cwd = "~/notes"` and no `ask_cwd`, and the user opens it from the new-tab palette
- **THEN** no directory palette opens, and its agent session starts in `~/notes`

#### Scenario: The window's first tab
- **WHEN** the default profile is an agent profile with no `cwd`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session in the home directory, and no directory palette

#### Scenario: The first tab on a remote with a default directory
- **WHEN** the default profile is the agent profile `A8 Claude` with no `cwd`, on remote `A8` with `cwd = "/srv/app"`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session on `A8` in `/srv/app`, and no directory palette

### Requirement: A chosen directory that is gone when the agent starts
An agent started in a directory chosen in the directory palette that is no longer a directory on its host when it starts SHALL NOT be started anywhere else: its zone SHALL say that it can't start there, naming the directory and the host, a remote by its name in the config (never its SSH target) and this machine as "this machine", as a terminal's refusal does.

#### Scenario: Removed after the choice
- **WHEN** the user chooses `/srv/app` for `A8 Claude`, and `/srv/app` is removed on `A8` before the agent starts
- **THEN** the zone says the agent can't start because `/srv/app` isn't a directory on `A8`, and no agent runs

#### Scenario: The remote's name, not its SSH target
- **WHEN** the agent profile `A8 Claude` runs on the remote `a8`, whose target is `dev@A8:2222`, and an alert names its host
- **THEN** the alert says `a8`, and not `dev@A8:2222`

## ADDED Requirements

### Requirement: An agent profile's ask_cwd
An agent profile SHALL ask for its directory when its `ask_cwd` is `true`, even when it sets a `cwd`, or when `ask_cwd` is absent and it sets no `cwd` or an empty one. With `ask_cwd = false` it SHALL NOT ask, and its zone SHALL start in its default directory. The window's first tab, a restored zone and `brindle agent` SHALL NOT ask whatever `ask_cwd` says; the first tab starts in its default directory.

#### Scenario: Asks with a directory set
- **WHEN** the agent profile `Claude` sets `cwd = "~/notes"` and `ask_cwd = true`, and the user opens it from the new-tab palette
- **THEN** the directory palette opens with `~/notes  profile directory` first and highlighted, and enter opens a tab whose agent session starts in `~/notes`

#### Scenario: Never asks
- **WHEN** the agent profile `Claude` sets no `cwd` and `ask_cwd = false`, and the user opens it from the new-tab palette of a tab whose zone is a local shell in `~/src/api`
- **THEN** no directory palette opens, and its agent session starts in `~/src/api`

#### Scenario: The first tab doesn't ask
- **WHEN** the default profile is `Claude` with `ask_cwd = true` and `cwd = "~/notes"`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session in `~/notes`, and no directory palette

### Requirement: The profile's directory in the directory palette
When a profile that sets a `cwd` asks for its directory, the palette SHALL list that directory, marked `profile directory`, before every row "The order of the directory palette's rows" names, highlighted, and SHALL NOT list it again among them.

#### Scenario: Before the active zone
- **WHEN** the active zone's local shell is in `~/src/api`, and the user opens the local terminal profile `Project`, with `ask_cwd = true` and `cwd = "~/src"`
- **THEN** the palette lists `~/src  profile directory`, highlighted, then `~/src/api  active zone`, then the recent rows and `~  home directory`
