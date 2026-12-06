## MODIFIED Requirements

### Requirement: Opening an agent zone
Opening an agent profile (from a shortcut, the picker, the profile menu, `brindle agent`, or as the default profile) SHALL open a tab whose zone starts an agent session of that profile in the terminal server of the profile's endpoint, running its command and arguments with its environment, in the profile's `cwd`, else a directory the window asks for (for `brindle agent`, see `command-line`). The zone SHALL show that the agent is starting until it is ready, and SHALL never wait on the window.

#### Scenario: Agent tab opens
- **WHEN** profile `Agent` sets `type = "agent"` and runs the fake ACP agent, and the user presses its ctrl-alt-N shortcut
- **THEN** the directory palette opens, and once the user presses enter on its first row a new active tab shows an agent zone that says the agent is starting, then shows an empty conversation and a prompt input with keyboard focus

#### Scenario: From the profile menu
- **WHEN** an agent profile sets `cwd = "~"` and the user opens it from the profile menu
- **THEN** its agent session starts in the home directory, and no directory palette opens

#### Scenario: Remote agent
- **WHEN** an agent profile has `remote = { type = "ssh", host = "A8" }` and `cwd = "/srv/app"`, and the user opens it
- **THEN** the ACP agent runs on `A8` under its terminal server, in `/srv/app`, and the zone shows its conversation

#### Scenario: Agent environment
- **WHEN** an agent profile sets `env = { MODEL = "small" }`
- **THEN** the agent runs with `MODEL=small` and without the variables Brindle sets only for terminals, such as `TERM`

## ADDED Requirements

### Requirement: When an agent profile asks for its directory
An agent profile with no `cwd`, or an empty one, opened from a window that already has a tab (a shortcut, the new-tab palette, the profile menu, a new tab of the default profile) SHALL open the directory palette for the profile's host instead of a tab, and SHALL open the tab once a directory is chosen. Escape or a press outside SHALL close the palette and open nothing. The window's first tab, a restored zone and `brindle agent` SHALL NOT ask; the first tab starts in the home directory.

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

### Requirement: The directory palette's rows
The directory palette SHALL list, in order: the active zone's working directory when that zone runs on the profile's host, marked `active zone`; the recent agent directories of that host, most recent first, without the active zone's again, marked `recent`; and the home directory, `~`, marked `home directory`. A directory under this machine's home SHALL show with `~`. The first row that can be chosen SHALL be highlighted, and enter SHALL open the agent's tab in the highlighted row's directory.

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

### Requirement: Typing a directory
Text that starts as a path on the profile's host (`/` or `~`, and on this machine on Windows a drive letter such as `C:\`) SHALL list first that path, then the folders it completes to on that host (those in its parent whose names start with its last part, at most 50), following the text as it changes, as that host's terminal server answers. The typed path SHALL be choosable unless the server says it isn't a directory; each folder listed SHALL be choosable. Other text SHALL filter the rows.

#### Scenario: Folders on the host
- **WHEN** `/srv` on `A8` holds the folders `app`, `api` and `logs`, and the user types `/srv/ap` in the palette for `A8 Claude`
- **THEN** the palette lists `/srv/ap` first, then `/srv/api` and `/srv/app`, and `/srv/logs` isn't listed

#### Scenario: Not a directory
- **WHEN** the user types `/srv/nothing` and `A8` has no such directory
- **THEN** the `/srv/nothing` row says `not found` and can't be highlighted or chosen

#### Scenario: A directory typed whole
- **WHEN** the user types `/srv/app` and presses enter
- **THEN** a tab opens whose agent session on `A8` starts in `/srv/app`

#### Scenario: A drive on Windows
- **WHEN** on Windows `C:\src` holds the folders `brindle` and `bricks`, and the user types `C:\src\bri` in the palette for a local agent profile
- **THEN** the palette lists `C:\src\bri` first, then `C:\src\bricks` and `C:\src\brindle`

### Requirement: Completing a typed directory
Tab in the directory palette SHALL put the highlighted row's directory, ending in a separator, in the text, which then lists that directory's folders. On the typed path's own row it SHALL instead complete the text to the longest start the listed folders share, when that is longer. Keyboard focus SHALL stay in the palette.

#### Scenario: Into a folder
- **WHEN** the user has typed `/srv/ap`, presses down to highlight `/srv/app`, and presses tab
- **THEN** the text reads `/srv/app/`, and the palette lists the folders in `/srv/app`

#### Scenario: The shared start
- **WHEN** `~/src` holds only the folders `brindle` and `brindle-site`, the user types `~/src/b` and presses tab with the typed row highlighted
- **THEN** the text reads `~/src/brindle`

### Requirement: Recent agent directories
Opening an agent zone with a new session in a known directory (a tab, a split, a conversation opened into a new zone, New conversation) SHALL record that directory as its host's most recent, removing an equal one. At most 20 directories SHALL be kept per host, and 16 hosts. Every agent profile on a host SHALL share its list, and no other host's SHALL be offered. A restored or attached zone, and an agent started in the home directory by default, SHALL record nothing.

#### Scenario: Offered next time
- **WHEN** the user opens `Claude` in `~/src/api` from the palette, closes the tab, and opens `Codex`, another local agent profile with no `cwd`, from a tab whose zone is in `~`
- **THEN** the palette lists `~  active zone`, then `~/src/api  recent`

#### Scenario: From the command line too
- **WHEN** the user runs `brindle agent Claude -d ~/src/web` and later opens `Claude` from the profile menu
- **THEN** the palette lists `~/src/web` as recent

#### Scenario: No repeats
- **WHEN** `~/src/api` and then `~/src/web` were recorded, and the user opens an agent in `~/src/api` again
- **THEN** the recent rows are `~/src/api`, then `~/src/web`, each once

#### Scenario: Hosts apart
- **WHEN** `/srv/app` was recorded on `A8` and the user opens a local agent profile
- **THEN** `/srv/app` isn't listed

### Requirement: A recent directory that is gone
A recent directory that the host's terminal server says isn't a directory SHALL be listed muted, marked `not found`, and SHALL NOT be highlighted or chosen; it SHALL stay recorded until it falls past the bound or is forgotten. `picker_kill` (ctrl-shift-delete) on a recent row SHALL forget that directory for the host.

#### Scenario: Removed since
- **WHEN** `~/src/old` is recent and has been removed, and the user opens the palette
- **THEN** its row reads `~/src/old  not found`, muted, and down skips it

#### Scenario: Forgotten
- **WHEN** the user highlights the recent row `~/src/web` and presses ctrl-shift-delete
- **THEN** the row disappears, and the next palette for that host doesn't list `~/src/web`

### Requirement: A host that can't check directories
When the profile's host can't be reached, or its terminal server doesn't take directory lookups, the palette SHALL open at once and list the active zone's, the recent and the home rows, choosable and unchecked. A typed path SHALL be listed alone, choosable, saying that it couldn't be checked and why. The palette SHALL NOT wait for the host before it opens.

#### Scenario: Offline host
- **WHEN** `A8` can't be reached and the user opens `A8 Claude`, with `/srv/app` recent there
- **THEN** the palette opens at once listing `/srv/app` and `~`, and typing `/srv/x` lists only `/srv/x`, saying it couldn't be checked because `A8` can't be reached

### Requirement: A chosen directory that is gone when the agent starts
An agent started in a directory chosen in the directory palette that is no longer a directory on its host when it starts SHALL NOT be started anywhere else: its zone SHALL say that it can't start there, naming the directory and the host.

#### Scenario: Removed after the choice
- **WHEN** the user chooses `/srv/app` for `A8 Claude`, and `/srv/app` is removed on `A8` before the agent starts
- **THEN** the zone says the agent can't start because `/srv/app` isn't a directory on `A8`, and no agent runs

### Requirement: An agent zone shows its directory
An agent zone SHALL show the directory its agent works in, from its first frame and in every phase. The prompt input's bottom row SHALL show it muted, at the row's end and before the Context trigger. The home directory SHALL be written `~`. A path longer than 40 characters SHALL keep only its last two components after `…/`. A remote host SHALL be named first. The full path SHALL be the label's tooltip.

#### Scenario: A local directory
- **WHEN** the user opens a Claude zone in `/home/u/src/api`
- **THEN** the prompt input's bottom row ends with `~/src/api` before the Context trigger, and its tooltip reads `/home/u/src/api`

#### Scenario: A remote, long directory
- **WHEN** the user opens `A8 Claude` in `/srv/projects/customer-portal/services/billing-api`
- **THEN** the label reads `A8:…/services/billing-api`

#### Scenario: Shown while starting
- **WHEN** the agent is still starting
- **THEN** the label already shows the directory
