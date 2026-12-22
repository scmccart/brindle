## ADDED Requirements

### Requirement: A directory on a remote is shown from its home
Wherever an agent zone or its palettes name a directory of their host (the breadcrumb, the conversations palette's title and reasons, the directory palette), a directory under that host's home directory SHALL start with `~`, whether it was typed, picked, set in the config or reported by the host. The breadcrumb's tooltip SHALL give the full path once the host has said its home directory.

#### Scenario: Typed with ~
- **WHEN** the home directory on `A8` is `/home/u`, and the user types `~/src/garden` in the palette for `A8 Claude` and presses enter
- **THEN** the zone's breadcrumb reads `A8:~/src/garden`, and its tooltip `/home/u/src/garden`

#### Scenario: Reported by the host
- **WHEN** the home directory on `A8` is `/home/u`, and a zone's conversation there is in `/home/u/src/garden`
- **THEN** the breadcrumb reads `A8:~/src/garden`

#### Scenario: Only a likeness
- **WHEN** the home directory on `A8` is `/home/u`, and a zone there is in `/home/user2/src`
- **THEN** the breadcrumb reads `A8:/home/user2/src`

### Requirement: A host that hasn't said its home directory
While a host's home directory isn't known (it isn't connected yet, or its terminal server is from before it said so), a directory SHALL be shown as it is known, and one written with `~` SHALL keep it: choosing a typed `~` path SHALL NOT replace it with the path the host answered. Nothing SHALL wait for the home directory.

#### Scenario: An older terminal server
- **WHEN** `A8`'s terminal server doesn't say its home directory, and the user types `~/src/api` in the palette for `A8 Claude`, sees it marked `directory`, and presses enter
- **THEN** the agent starts in that directory, and the breadcrumb reads `A8:~/src/api`

#### Scenario: Learned while the palette is open
- **WHEN** `A8` isn't connected, `/home/u/src/api` is recent there, and the user opens `A8 Claude`
- **THEN** the palette opens at once listing `/home/u/src/api`, and once `A8` answers the same row reads `~/src/api`, still highlighted

### Requirement: Git state in a directory written with ~
An agent zone started in a directory written with `~` (picked, typed, a profile's or a remote's `cwd`, or a remote's home directory by default) SHALL show its git state as a zone started with the full path does, whatever the build of its terminal server that reads git state. Brindle SHALL NOT ask a host about a directory it can't yet name in full; it SHALL ask once it can.

#### Scenario: Picked from the list
- **WHEN** `~/src/garden` on `A8` is a repository on branch `main`, and the user types `~/src/Pl`, picks the listed folder `~/src/garden` for `A8 Claude`, and the conversation starts
- **THEN** the zone shows branch `main`, and never `git error`

#### Scenario: A profile's cwd
- **WHEN** the profile `A8 Claude` sets `cwd = "~/src/garden"` and the user opens it
- **THEN** the zone shows the repository's branch once the conversation starts

#### Scenario: After the agent works
- **WHEN** that zone's agent commits a change
- **THEN** the zone's git state is read again and shown, without the user focusing the zone

## MODIFIED Requirements

### Requirement: The directory palette's rows
The directory palette SHALL list the rows "The order of the directory palette's rows" names. A directory under the home directory of the profile's host SHALL show with `~`, on this machine and on a remote alike. The first row that can be chosen SHALL be highlighted, and enter SHALL open the agent's tab in the highlighted row's directory.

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

#### Scenario: Under a remote's home
- **WHEN** the home directory on `A8` is `/home/u`, `/home/u/src/api` is recent there, `A8` is connected, and the user opens `A8 Claude`, which has no `cwd`
- **THEN** the palette lists `~/src/api  recent`, then `~  home directory`

#### Scenario: One directory recorded two ways
- **WHEN** the home directory on `A8` is `/home/u`, and both `~/src/api` and `/home/u/src/api` were recorded as recent there
- **THEN** once `A8` has said its home directory, the palette lists `~/src/api  recent` once

### Requirement: Completing a typed directory
Tab in the directory palette SHALL put the highlighted row's directory, ending in a separator, in the text, which then lists that directory's folders. On the typed path's own row it SHALL instead complete the text to the longest start the listed folders share, when that is longer. A directory under the host's home directory SHALL be put in the text starting with `~`, and text that starts with `~` SHALL keep it. Keyboard focus SHALL stay in the palette.

#### Scenario: Into a folder
- **WHEN** the user has typed `/srv/ap`, presses down to highlight `/srv/app`, and presses tab
- **THEN** the text reads `/srv/app/`, and the palette lists the folders in `/srv/app`

#### Scenario: The shared start
- **WHEN** `~/src` holds only the folders `brindle` and `brindle-site`, the user types `~/src/b` and presses tab with the typed row highlighted
- **THEN** the text reads `~/src/brindle`

#### Scenario: Under the home directory
- **WHEN** the home directory is `/home/u`, and the user highlights the recent row `~/src` and presses tab
- **THEN** the text reads `~/src/`, and the palette lists the folders in `/home/u/src`

#### Scenario: On Windows
- **WHEN** on Windows the home directory is `C:\Users\u`, and the user highlights the recent row `~/src` and presses tab
- **THEN** the text reads `~\src\`, and the palette lists the folders in `C:\Users\u\src`
