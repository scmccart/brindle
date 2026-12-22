## ADDED Requirements

### Requirement: A directory on a remote is shown from its home
Wherever an agent zone or its palettes name a directory of their host (the breadcrumb, the conversations palette's title and reasons, the directory palette), a directory under that host's home directory SHALL start with `~`, whether it was typed, picked, set in the config or reported by the host. The directory palette's rows are the exception while a full path is typed ("The directory palette's rows").

#### Scenario: Typed with ~
- **WHEN** the home directory on `A8` is `/home/u`, and the user types `~/src/garden` in the palette for `A8 Claude` and presses enter
- **THEN** the zone's breadcrumb reads `A8:~/src/garden`

#### Scenario: Reported by the host
- **WHEN** the home directory on `A8` is `/home/u`, and a zone's conversation there is in `/home/u/src/garden`
- **THEN** the breadcrumb reads `A8:~/src/garden`

#### Scenario: Only a likeness
- **WHEN** the home directory on `A8` is `/home/u`, and a zone there is in `/home/user2/src`
- **THEN** the breadcrumb reads `A8:/home/user2/src`

### Requirement: The breadcrumb's tooltip has the full path
The tooltip of an agent zone's breadcrumb SHALL give the full path of the zone's directory once the host has said its home directory or the zone's conversation its own directory: the conversation's when the two differ.

#### Scenario: Under a remote's home
- **WHEN** the home directory on `A8` is `/home/u`, and a zone there was started in `~/src/garden`
- **THEN** the breadcrumb's tooltip reads `/home/u/src/garden`

### Requirement: A directory on a remote is kept as it was written
The home directory a host says SHALL only show and compare directories. A directory on a remote written with `~`, typed or picked, SHALL NOT be replaced with a full path: neither the host's answer, nor one made with the home directory it said, now or on an earlier connection.

#### Scenario: The profile sets another HOME
- **WHEN** the home directory `A8` says is `/home/u`, the profile `A8 Claude` sets `env.HOME = "/data/u"`, and the user types `~/src` in its palette and presses enter
- **THEN** the agent starts in `/data/u/src`, the breadcrumb reads `A8:~/src`, and its tooltip `/data/u/src`

#### Scenario: A home directory from an earlier connection
- **WHEN** `A8` said its home directory was `/home/old` on an earlier connection, `~/src/api` is recent there, and the user opens `A8 Claude` and presses enter on that row before `A8` answers
- **THEN** the agent is asked to start in `~/src/api`, and `~/src/api` is still what is recorded as recent

### Requirement: What starts from a zone on a remote starts in its directory as written
On a remote, an agent, a new conversation in its zone, a split of the zone, a tab that follows it, and an agent started to list its conversations SHALL each be asked to start in the zone's directory as it was written, and the session and the recent directories SHALL save it so. The environment the agent starts with SHALL say what `~` stands for.

#### Scenario: Started again
- **WHEN** the home directory `A8` says is `/home/u`, the agent of a zone there started in `~/src` under `HOME=/data/u` has exited, and the user starts a new conversation in the zone, splits it with Split Agent Right, or opens its conversations palette, which starts an agent to list them
- **THEN** each agent starts in `/data/u/src`

### Requirement: A listed conversation continues where it was listed
A conversation chosen from a list another zone's agent gave SHALL be continued in the directory that agent is in, by its full path, whether it opens in a new tab, a split, or a stopped zone.

#### Scenario: Listed in a directory written with ~
- **WHEN** a zone on `A8` was started in `~/src`, its conversation is in `/data/u/src`, and the user chooses another conversation from its conversations palette and New Tab
- **THEN** the new tab's agent is asked to continue that conversation in `/data/u/src`

### Requirement: A host that hasn't said its home directory
While a host's home directory isn't known (it isn't connected yet, or its terminal server is from before it said so), a directory SHALL be shown as it is known. Nothing SHALL wait for the home directory.

#### Scenario: An older terminal server
- **WHEN** `A8`'s terminal server doesn't say its home directory, and the user types `~/src/api` in the palette for `A8 Claude`, sees it marked `directory`, and presses enter
- **THEN** the agent starts in that directory, and the breadcrumb reads `A8:~/src/api`

#### Scenario: Learned while the palette is open
- **WHEN** `A8` isn't connected, `/home/u/src/api` is recent there, and the user opens `A8 Claude`
- **THEN** the palette opens at once listing `/home/u/src/api`, and once `A8` answers the same row reads `~/src/api`, still highlighted

### Requirement: A home directory learned while the palette is open
When a host says its home directory while its directory palette is open, the highlighted row SHALL stay listed and highlighted, and enter SHALL start in the directory it would have started in before. When the typed text matches that row only as it reads without `~`, the rows SHALL read as they did until the text changes.

#### Scenario: A full path typed
- **WHEN** `A8` hasn't answered, `/home/u/src/api` is recent there, the user types `/home/u` and presses down to highlight that row, `A8` then says its home directory is `/home/u`, and the user presses enter
- **THEN** the row still reads `/home/u/src/api`, and the agent starts there, not in `/home/u`

#### Scenario: A word only the full path has
- **WHEN** the same happens with `home` typed
- **THEN** the row still reads `/home/u/src/api`, and the agent starts there; had the user cleared the text instead, the row would read `~/src/api`

### Requirement: The highlighted row while a directory is typed
After each change of the directory palette's text to one that names a directory (`~`, `~/…`, or a full path in the host's style), that directory's own row SHALL be highlighted, whatever its host says of it or has yet to say. Once the user moves the highlight, it SHALL stay on their row while others arrive, until the text changes. Text that names no directory SHALL highlight the first row it matches.

#### Scenario: A recent directory below the typed one
- **WHEN** `~/src/api` is recent on this machine, and the user opens `Claude`, types `~/src`, and presses enter
- **THEN** the agent starts in `~/src`, not in `~/src/api`

#### Scenario: A full path typed under home
- **WHEN** the home directory on `A8` is `/home/u`, `~/src/api` is recent there, and the user types `/home/u/src` or `/home/u/src/` in the palette for `A8 Claude` and presses enter
- **THEN** the agent starts in `/home/u/src`, whether or not `A8` has answered yet

#### Scenario: A directory that isn't there
- **WHEN** `~/src/api` is recent on `A8`, and the user types `~/sr`, which `A8` says isn't a directory, and presses enter
- **THEN** the `~/sr` row says `not found` and is highlighted, nothing starts, and the palette stays open

#### Scenario: The highlight moved
- **WHEN** the user types `~/src`, presses down to highlight `~/src/api`, and `A8` then answers with its home directory and the folder `~/src2`
- **THEN** `~/src/api` is still highlighted, and once the user types `/` the `~/src/` row is

#### Scenario: A plain word
- **WHEN** `~/src/api` and `/srv/api` are recent in that order, and the user types `api`
- **THEN** `~/src/api` is highlighted

### Requirement: The home directory typed
The home directory typed in the directory palette as `~`, or in full on this machine, SHALL be the home row's choice, and SHALL NOT be recorded as recent.

#### Scenario: A tilde typed
- **WHEN** `~/src/api` is recent on this machine, and the user opens `Claude`, types `~`, and presses enter
- **THEN** the agent starts in the home directory, and `~/src/api` is still the most recent directory

### Requirement: Git state in a directory that isn't on a drive
On a Windows host an agent zone's directory on a network share or another device (`\\server\share\…`, `\\wsl.localhost\…`, `\\?\…`) SHALL be asked about as it is, so that the zone shows what its host answers, a refusal included.

#### Scenario: On a network share
- **WHEN** an agent zone on Windows runs in `\\server\share\proj`, which its terminal server doesn't read when asked
- **THEN** the zone shows `git error` with the server's reason, and once its agent has finished a turn the state the server read then

### Requirement: Git state in a directory that isn't a full path
A zone whose directory isn't a full path on its host (on Windows a Git Bash or WSL path such as `/c/src`, or one from a drive's own directory such as `C:src`) SHALL be asked about by its conversation's directory, which is where its agent runs, and not before the conversation says it.

#### Scenario: A Git Bash path
- **WHEN** a profile on Windows sets `cwd = "/c/src"`, and its agent's conversation is in the home directory `C:\Users\u`
- **THEN** the zone's git state is that of `C:\Users\u`

### Requirement: Git state in a directory written with ~
An agent zone started in a directory written with `~` SHALL show its git state as a zone started with the full path does, whatever the build of its terminal server that reads git state. Brindle SHALL ask the host about the directory the zone's conversation says it is in, and while it has none about the zone's directory under the home directory the host says on this connection. It SHALL NOT ask about one it can't yet name in full.

#### Scenario: The agent has another HOME
- **WHEN** the home directory `A8` says is `/home/u`, and a zone started in `~/src` there has a conversation in `/data/u/src`
- **THEN** the zone's git state is that of `/data/u/src`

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
The directory palette SHALL list the rows "The order of the directory palette's rows" names. A directory under the home directory of the profile's host SHALL show with `~`, on this machine and on a remote alike, folders listed under a typed path included; but while the typed text is a full path, every row SHALL show its full path. As it opens, the first row that can be chosen SHALL be highlighted, and enter SHALL open the agent's tab in the highlighted row's directory.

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

#### Scenario: A full path typed
- **WHEN** the home directory is `/home/u`, `~/src/api` is listed as recent, and the user types `/home/u/s`, under which `/home/u/src` is a folder
- **THEN** the palette lists `/home/u/s`, `/home/u/src`, and `/home/u/src/api  recent`; and with `~/s` typed instead, `~/s`, `~/src`, and `~/src/api  recent`

#### Scenario: Under a remote's home
- **WHEN** the home directory on `A8` is `/home/u`, `/home/u/src/api` is recent there, `A8` is connected, and the user opens `A8 Claude`, which has no `cwd`
- **THEN** the palette lists `~/src/api  recent`, then `~  home directory`

#### Scenario: One directory recorded two ways
- **WHEN** the home directory on `A8` is `/home/u`, and both `~/src/api` and `/home/u/src/api` were recorded as recent there
- **THEN** once `A8` has said its home directory, the palette lists `~/src/api  recent` once

### Requirement: Typing a directory
Text that starts as a path on the profile's host (`/` or `~`, and on this machine on Windows a drive letter such as `C:\`) SHALL list first that path, then the folders it completes to on that host (those in its parent whose names start with its last part, at most 50), following the text as it changes, as that host's terminal server answers. The typed path SHALL be choosable unless the server says it isn't a directory; each folder listed SHALL be choosable. Other text SHALL filter the rows.

#### Scenario: Folders on the host
- **WHEN** `/srv` on `A8` holds the folders `app`, `api` and `logs`, and the user types `/srv/ap` in the palette for `A8 Claude`
- **THEN** the palette lists `/srv/ap` first, then `/srv/api` and `/srv/app`, and `/srv/logs` isn't listed

#### Scenario: Not a directory
- **WHEN** the user types `/srv/nothing` and `A8` has no such directory
- **THEN** the `/srv/nothing` row says `not found` and can't be chosen

#### Scenario: A directory typed whole
- **WHEN** the user types `/srv/app` and presses enter
- **THEN** a tab opens whose agent session on `A8` starts in `/srv/app`

#### Scenario: A drive on Windows
- **WHEN** on Windows `C:\src` holds the folders `brindle` and `bricks`, and the user types `C:\src\bri` in the palette for a local agent profile
- **THEN** the palette lists `C:\src\bri` first, then `C:\src\bricks` and `C:\src\brindle`

### Requirement: The order of the directory palette's rows
The directory palette's rows SHALL be, in order: the active zone's working directory when that zone runs on the profile's host, marked `active zone`; the profile's remote's `cwd` when it is set and isn't the home directory, marked `remote directory`; the recent agent directories of that host, most recent first, without a directory already listed or the home directory, marked `recent`; and the home directory, `~`, marked `home directory`.

#### Scenario: A remote's default directory
- **WHEN** the active zone is local, the agent profile `A8 Claude` has no `cwd`, its remote `A8` sets `cwd = "/srv/app"`, and `/srv/web` and `/srv/app` are recent on `A8`
- **THEN** the palette lists `/srv/app  remote directory`, `/srv/web  recent`, `~  home directory`, the first highlighted

#### Scenario: Below the active zone
- **WHEN** the active zone is a shell on `A8` in `/srv/web`, and the user opens `A8 Claude`, whose remote sets `cwd = "/srv/app"`
- **THEN** the palette lists `/srv/web  active zone` first, highlighted, then `/srv/app  remote directory`

#### Scenario: The home directory is recent
- **WHEN** the home directory on `A8` is `/home/u`, `/home/u` and `/srv/web` are recent there, and the user opens `A8 Claude`, which has no `cwd`
- **THEN** the palette lists `/srv/web  recent` and `~  home directory`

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
