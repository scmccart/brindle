# Spec Delta

## MODIFIED Requirements

### Requirement: When an agent profile asks for its directory
An agent profile with no `cwd`, or an empty one, opened from a window that already has a tab (a shortcut, the new-tab palette, the profile menu, a new tab of the default profile) SHALL open the directory palette for the profile's host instead of a tab, and SHALL open the tab once a directory is chosen. Escape or a press outside SHALL close the palette and open nothing. The window's first tab, a restored zone and `brindle agent` SHALL NOT ask; the first tab starts in its default directory.

#### Scenario: A shortcut asks
- **WHEN** the agent profile `Claude` sets no `cwd` and the user presses its ctrl-alt-N shortcut
- **THEN** the directory palette opens, its title naming `Claude`, and the window has as many tabs as before

#### Scenario: Escape opens nothing
- **WHEN** the directory palette is open for `Claude` and the user presses escape
- **THEN** the palette closes, no tab opens, no agent is started, and keyboard focus is back on the tab that had it

#### Scenario: A profile with a directory
- **WHEN** the agent profile `Claude` sets `cwd = "~/notes"` and the user opens it from the new-tab palette
- **THEN** no directory palette opens, and its agent session starts in `~/notes`

#### Scenario: The window's first tab
- **WHEN** the default profile is an agent profile with no `cwd`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session in the home directory, and no directory palette

#### Scenario: The first tab on a remote with a default directory
- **WHEN** the default profile is the agent profile `A8 Claude` with no `cwd`, on remote `A8` with `cwd = "/srv/app"`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session on `A8` in `/srv/app`, and no directory palette

### Requirement: The directory palette's rows
The directory palette SHALL list the rows "The order of the directory palette's rows" names. A directory under this machine's home SHALL show with `~`. The first row that can be chosen SHALL be highlighted, and enter SHALL open the agent's tab in the highlighted row's directory.

#### Scenario: Where the shell is
- **WHEN** the active zone's local shell is in `~/src/api`, `~/src/web` and `~/notes` are recent in that order, and the user opens the local agent profile `Claude`, which has no `cwd`
- **THEN** the palette lists `~/src/api  active zone`, `~/src/web  recent`, `~/notes  recent`, `~  home directory`, the first highlighted, and enter opens a tab whose agent session starts in `~/src/api`

#### Scenario: Another host
- **WHEN** the active zone is a local shell in `~/src/api` and the user opens the SSH agent profile `A8 Claude`, which has no `cwd`, with `/srv/app` recent on `A8`
- **THEN** the palette lists `/srv/app  recent` and `~  home directory`, and `~/src/api` isn't listed

#### Scenario: The home directory
- **WHEN** the user highlights the `~` row and presses enter
- **THEN** a tab opens whose agent session starts in the home directory on the profile's host

#### Scenario: Filtering
- **WHEN** the palette lists `~/src/api`, `~/src/web` and `~`, and the user types `web`
- **THEN** only `~/src/web` is listed, highlighted

## ADDED Requirements

### Requirement: The order of the directory palette's rows
The directory palette's rows SHALL be, in order: the active zone's working directory when that zone runs on the profile's host, marked `active zone`; the profile's remote's `cwd` when it is set and isn't `~`, marked `remote directory`; the recent agent directories of that host, most recent first, without a directory already listed, marked `recent`; and the home directory, `~`, marked `home directory`.

#### Scenario: A remote's default directory
- **WHEN** the active zone is local, the agent profile `A8 Claude` has no `cwd`, its remote `A8` sets `cwd = "/srv/app"`, and `/srv/web` and `/srv/app` are recent on `A8`
- **THEN** the palette lists `/srv/app  remote directory`, `/srv/web  recent`, `~  home directory`, the first highlighted

#### Scenario: Below the active zone
- **WHEN** the active zone is a shell on `A8` in `/srv/web`, and the user opens `A8 Claude`, whose remote sets `cwd = "/srv/app"`
- **THEN** the palette lists `/srv/web  active zone` first, highlighted, then `/srv/app  remote directory`
