# Spec Delta

## MODIFIED Requirements

### Requirement: Remote target profile configuration
The config SHALL define remotes under `[remotes.<name>]`, each either an SSH host or a container with the keys of "A remote's keys", and a profile SHALL name one with `remote = "<name>"`. A profile's `remote` SHALL only be a name: an inline `remote = { … }` table SHALL NOT be read as a remote, and SHALL be handled as "A profile whose remote can't be used" says.

#### Scenario: SSH remote profile
- **WHEN** the config has `[remotes.A8]` with `type = "ssh"` and `host = "A8"`, and a profile sets `remote = "A8"`
- **THEN** launching tabs with this profile connects to the remote host `A8` over SSH

#### Scenario: Container remote profile
- **WHEN** the config has `[remotes.box]` with `type = "container"`, `engine = "docker"` and `container = "my-box"`, and a profile sets `remote = "box"`
- **THEN** launching tabs with this profile executes inside the `my-box` container via `docker exec`

#### Scenario: Eager SSH profile
- **WHEN** `[remotes.A8]` sets `type = "ssh"`, `host = "A8"` and `connect_at_launch = true`
- **THEN** the config loads, and Brindle connects to `A8` at launch

#### Scenario: An inline table
- **WHEN** a profile is configured with `remote = { type = "ssh", host = "A8" }`
- **THEN** launching tabs with this profile connects nowhere and runs nothing on this machine, and each tab says the inline remote table is no longer read

#### Scenario: Several profiles on one remote
- **WHEN** the profiles `A8 shell` and `Claude on A8` both set `remote = "A8"`, and the user changes `[remotes.A8]`'s `port` to `2222`
- **THEN** new tabs of both profiles connect to `A8` on port 2222

### Requirement: Connecting at launch
At launch, Brindle SHALL connect in the background to the endpoint of every `[remotes.<name>]` with `connect_at_launch = true`, whether or not a profile names it, and keep those connections for as long as it runs. Connecting SHALL NOT delay the window or block input to other tabs. An endpoint it can't connect to SHALL be retried as "An eager endpoint that can't be reached" says.

#### Scenario: Host reachable
- **WHEN** remote `A8` connects at launch and `A8` has a detached session running `htop`
- **THEN** shortly after the window opens, a tab shows that `htop`

#### Scenario: Host unreachable
- **WHEN** remote `A8` connects at launch and `A8` can't be reached
- **THEN** the window opens as quickly as without the remote, and "Attach Session…" shows `A8` as offline

#### Scenario: Container stopped
- **WHEN** a container remote connects at launch and its container is stopped
- **THEN** the container stays stopped, and "Attach Session…" shows it as offline

#### Scenario: Server refuses
- **WHEN** remote `A8` connects at launch, and `A8`'s terminal server refuses this Brindle until that server exits
- **THEN** "Attach Session…" shows `A8` as offline with the refusal meanwhile, and within a minute of the refusing server exiting Brindle is connected to `A8`, without a tab being opened there

#### Scenario: A remote no profile names
- **WHEN** `[remotes.builder]` sets `connect_at_launch = true` and no profile sets `remote = "builder"`
- **THEN** Brindle connects to `builder` at launch, and "Attach Session…" lists its detached sessions

### Requirement: One connection per host
Brindle SHALL keep at most one connection to each remote, identified by its name ("A remote's name is its endpoint") and shared by all of that remote's tabs and zones. Opening a tab or splitting a zone on a remote already connected SHALL NOT start another SSH or exec connection. A connection SHALL end once no terminal uses it, unless its remote connects at launch, and closed terminals SHALL keep it as "A closed terminal's connection" says.

#### Scenario: Splits share the connection
- **WHEN** an SSH tab on remote `A8` is split twice
- **THEN** Brindle runs one `ssh` process for `A8`, and the three zones' sessions are listed on `A8`'s server

#### Scenario: Last tab closed
- **WHEN** the only tab on remote `A8` is closed, and `A8` doesn't connect at launch
- **THEN** Brindle's `ssh` process for `A8` exits within a few seconds

#### Scenario: Closed while the host is unreachable
- **WHEN** the only tab on remote `A8`, whose program is running, is closed while `A8` can't be reached, `A8` doesn't connect at launch, and `A8` can be reached again two minutes later
- **THEN** the tab's program on `A8` ends, and Brindle's `ssh` process for `A8` exits within a few seconds after that

#### Scenario: Host gone for good
- **WHEN** the only tab on remote `A8`, whose program is running, is closed while `A8` can't be reached, `A8` doesn't connect at launch, and `A8` never comes back
- **THEN** Brindle stops trying to connect to `A8` about 5 minutes after the close, its log names the session it couldn't end, and "Attach Session…" no longer lists `A8`

#### Scenario: Restored tab closed before its host answers
- **WHEN** a restored tab on remote `A8` is connecting because `A8` can't be reached, `A8` doesn't connect at launch, and the user closes that tab
- **THEN** Brindle stops trying to connect to `A8` within a few seconds, and the session the tab was attaching stays detached on `A8`

### Requirement: A tab stays on its host
A tab's zones SHALL keep running on the target and connection the tab was opened on when its profile names another remote or its remote's keys change. Splitting one of its zones SHALL start the new session on that same target. New tabs of the profile SHALL use the remote it names, with that remote's current keys.

#### Scenario: Profile moved to another host
- **WHEN** a tab of profile `Remote` runs on remote `lab`, whose host is `old-host`, `[remotes.lab]`'s host is changed to `new-host`, and the user splits the tab's zone
- **THEN** the new zone runs on `old-host`, and a new tab of `Remote` runs on `new-host`

## ADDED Requirements

### Requirement: A remote's keys
An SSH remote SHALL take `host` (a hostname or SSH config alias) and optional `user`, `port`, `identity_file` and `ssh_args`. A container remote SHALL take `container` (a name or ID), optional `user`, and `engine` (`docker` or `podman`, `docker` by default). Both kinds SHALL take an optional `connect_at_launch` (default `false`), defined by "Connecting at launch".

#### Scenario: Every SSH key
- **WHEN** `[remotes.A8]` sets `type = "ssh"`, `host = "A8"`, `user = "ubuntu"`, `port = 2222`, `identity_file = "~/.ssh/a8"` and `ssh_args = ["-o", "ServerAliveInterval=30"]`
- **THEN** the config loads, and a tab of a profile naming `A8` connects as `ubuntu` on port 2222 with that key and option

#### Scenario: An unknown key
- **WHEN** `[remotes.A8]` sets `hots = "A8"`
- **THEN** the config is reported invalid, naming the unknown key `hots`

### Requirement: An eager endpoint that can't be reached
An eager endpoint that can't be reached, or whose terminal server refuses this Brindle, SHALL count as offline and be retried with growing pauses, at most 60 s apart. Brindle SHALL NOT start or create a container to connect to it.

#### Scenario: Retried
- **WHEN** remote `A8` connects at launch, `A8` can't be reached for five minutes, and then can
- **THEN** "Attach Session…" shows `A8` as offline meanwhile, and within a minute of `A8` being reachable Brindle is connected to it

### Requirement: A remote's name is its endpoint
A remote's endpoint SHALL be its name: restored tabs and zones, recent directories, remembered agent options and connections SHALL be recorded and keyed by it. Changing a remote's keys under the same name SHALL keep its identity. Two names for one host SHALL be two endpoints. A renamed remote SHALL be a new endpoint, and nothing recorded under the old name SHALL carry over. A remote recorded by an earlier build as its target SHALL be read as unrecorded.

#### Scenario: Two names for one host
- **WHEN** `[remotes.A8]` and `[remotes.A8-work]` both name SSH host `A8` with user `ubuntu`, and the user opens a tab of a profile on each
- **THEN** Brindle has two connections to `A8`, one for each remote

#### Scenario: Keys changed under one name
- **WHEN** a tab of profile `A8 shell` on remote `A8` was open at quit in `/srv/app` with its session detached, and before the next launch the user changes `[remotes.A8]`'s `host` from `A8` to `a8.lan`, another name for the same machine
- **THEN** the next launch connects to `a8.lan` and attaches the tab's recorded session there

#### Scenario: Renamed remote
- **WHEN** a tab of profile `A8 shell` on remote `A8` was open at quit with a session, and the user renames remote `A8` to `lab` before the next launch
- **THEN** the next launch opens the tab saying remote `A8` isn't defined in the config, starts nothing, and the session stays detached on the host

#### Scenario: Recent directories stay with the old name
- **WHEN** `/srv/app` is a recent agent directory on remote `A8`, and the user renames `A8` to `lab`
- **THEN** the directory palette of `Claude on A8`, which now names `lab`, doesn't list `/srv/app`

#### Scenario: Recorded by an earlier build
- **WHEN** a build before this change recorded `/srv/app` as a recent agent directory under `Claude on A8`'s inline remote table, and the user replaces the table by hand with `[remotes.A8]` of the same keys and `remote = "A8"`
- **THEN** the directory palette for `Claude on A8` doesn't list `/srv/app`, and the recent directories file loads without an error

### Requirement: A closed terminal's connection
A terminal whose program is running, closed while its remote can't be reached, SHALL keep using the connection until its program has been told to end, for at most 5 minutes after the close. A terminal closed before its session started or was attached SHALL NOT keep using it. A launch waiting for an endpoint's first listing (see "Launch reattaches detached terminals" in `session-restore`) SHALL NOT keep a connection that no terminal uses.

#### Scenario: Closed before its session started
- **WHEN** the only tab on remote `A8` is closed while its new session is still starting, and `A8` doesn't connect at launch
- **THEN** Brindle's `ssh` process for `A8` exits within a few seconds, without waiting for the session

### Requirement: A profile whose remote can't be used
A profile whose `remote` names no `[remotes.<name>]` table, or is an inline `{ … }` table, SHALL load, and a launch of it SHALL open its tab showing why it can't run (the remote isn't defined, naming it; or the inline remote table is no longer read and belongs under `[remotes.<name>]`), with no program started, on this machine or anywhere else. Its zones restored with a session record SHALL attach it on their recorded remote while that remote is defined.

#### Scenario: Launch refused
- **WHEN** profile `Lab` sets `remote = "lab"`, the config has no `[remotes.lab]`, and the user opens `Lab`
- **THEN** a tab opens saying remote `lab` isn't defined in the config, and no shell runs on this machine

#### Scenario: Inline table refused
- **WHEN** profile `Work` sets `remote = { type = "ssh", host = "A8" }` and the user opens `Work`
- **THEN** a tab opens saying `Work`'s inline remote table is no longer read and to move it under `[remotes.<name>]`, no shell runs on this machine, and nothing connects to `A8`

#### Scenario: Restored session kept
- **WHEN** a zone of `Lab` recorded a session on remote `lab`, which is still detached there, and before the launch `Lab` was changed by hand to name the undefined `gone`
- **THEN** after the launch the zone shows that session from `lab`

#### Scenario: Recorded remote gone
- **WHEN** a zone of `Lab` recorded a session on remote `lab`, and `[remotes.lab]` was deleted by hand before the launch
- **THEN** after the launch the zone says remote `lab` isn't defined in the config, nothing is started or attached, and the session stays detached on its host
