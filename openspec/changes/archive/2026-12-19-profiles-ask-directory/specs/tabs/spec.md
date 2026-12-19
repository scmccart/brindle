# Spec Delta

## ADDED Requirements

### Requirement: A terminal profile that asks for its directory
A terminal profile with `ask_cwd = true` opened from a window that already has a tab (a shortcut, the new-tab palette, the profile menu, a new tab of the default profile) SHALL open the directory palette for the profile's host, with the rows and keys an agent profile's palette has, and SHALL open the tab once a directory is chosen. Escape or a press outside SHALL open nothing. The window's first tab, a restored or reattached zone and `brindle terminal` SHALL NOT ask.

#### Scenario: Chosen
- **WHEN** the terminal profile `Project` on remote `A8` sets `ask_cwd = true`, and the user opens it, types `/srv/app` and presses enter
- **THEN** a tab opens whose shell on `A8` starts in `/srv/app`

#### Scenario: Escape opens nothing
- **WHEN** the directory palette is open for `Project` and the user presses escape
- **THEN** the palette closes, no tab opens, and keyboard focus is back on the tab that had it

#### Scenario: Restored
- **WHEN** a tab of `Project` was open in `/srv/app` at quit, and Brindle launches
- **THEN** the tab is restored with its session and no directory palette opens

### Requirement: A chosen directory that is gone when a terminal starts
A terminal started in a directory chosen in the directory palette that is no longer a directory on its host when it starts SHALL NOT be started anywhere else: its tab SHALL say that it can't start there, naming the directory and the host (a remote by its name, this machine as "this machine"), and no program SHALL run.

#### Scenario: Removed after the choice
- **WHEN** the user chooses `/srv/app` for `Project` on `A8`, and `/srv/app` is removed on `A8` before the shell starts
- **THEN** the tab says the shell can't start because `/srv/app` isn't a directory on `A8`, and no shell runs

#### Scenario: The profile's directory chosen and gone
- **WHEN** the terminal profile `Project` on `A8` sets `cwd = "/srv/old"` and `ask_cwd = true`, the user accepts the highlighted `/srv/old  profile directory` row, and `/srv/old` isn't a directory on `A8`
- **THEN** the tab says the shell can't start because `/srv/old` isn't a directory on `A8`, and no shell runs; a profile directory that is gone falls back to the home directory only when nothing was chosen

#### Scenario: The home row
- **WHEN** the user chooses the `~` row for `Project` on `A8`
- **THEN** the shell starts in the home directory on `A8`

### Requirement: Directories chosen for terminals are recent
Opening a terminal zone in a directory chosen in the directory palette, other than the home directory, SHALL record that directory as its host's most recent, in the same list the agent profiles of that host offer.

#### Scenario: Offered to an agent
- **WHEN** the user opens `Project` in `~/src/web` from the palette, and later opens the local agent profile `Claude`, which has no `cwd`, from a tab whose zone is in `~`
- **THEN** the palette lists `~/src/web  recent`
