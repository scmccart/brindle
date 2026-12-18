# Spec Delta

## MODIFIED Requirements

### Requirement: Remote target profile configuration
The config SHALL define remotes under `[remotes.<name>]`, each either an SSH host or a container with the keys of "A remote's keys", and a profile SHALL name one with `remote = "<name>"`. A profile's inline `remote = { … }` table, with the same keys, SHALL still be read as a remote of its own.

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
- **THEN** launching tabs with this profile connects to `A8` over SSH, as with a named remote of the same keys

#### Scenario: Several profiles on one remote
- **WHEN** the profiles `A8 shell` and `Claude on A8` both set `remote = "A8"`, and the user changes `[remotes.A8]`'s `port` to `2222`
- **THEN** new tabs of both profiles connect to `A8` on port 2222

### Requirement: Connecting at launch
At launch, Brindle SHALL connect in the background to the endpoint of every remote with `connect_at_launch = true`, named or inline, whether or not a profile names it, and keep those connections for as long as it runs. Connecting SHALL NOT delay the window or block input to other tabs. An endpoint it can't connect to SHALL be retried as "An eager endpoint that can't be reached" says.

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

### Requirement: A remote's name is not its endpoint
A remote's endpoint SHALL be its target (an SSH host with its user, port, identity file and SSH arguments; a container with its engine and user), never its name. Remotes or inline tables with the same target SHALL share one connection. Renaming a remote, or moving a profile's inline table to a named remote with the same target, SHALL change nothing for open tabs, restored zones, recent directories or remembered agent options.

#### Scenario: Two names for one host
- **WHEN** `[remotes.A8]` and `[remotes.A8-work]` both name SSH host `A8` with user `ubuntu`, and the user opens a tab of a profile on each
- **THEN** both tabs use one connection to `A8`

#### Scenario: Renamed remote
- **WHEN** a tab of profile `A8 shell` on remote `A8` was open at quit, and the user renames remote `A8` to `lab` before the next launch
- **THEN** the next launch restores the tab on `A8` in its recorded directory, with its session

#### Scenario: Moved from an inline table
- **WHEN** `Claude on A8` had `remote = { type = "ssh", host = "A8" }` with `/srv/app` as a recent agent directory there, and its remote is moved to `[remotes.A8]` with the same keys
- **THEN** the directory palette for `Claude on A8` still lists `/srv/app` as recent

### Requirement: A profile naming a remote that isn't defined
A profile whose `remote` names no `[remotes.<name>]` table SHALL load, and a launch of it SHALL open its tab showing that the remote isn't defined, naming it, with no program started, on this machine or anywhere else. Its zones restored with a session record SHALL still attach that session on its recorded endpoint.

#### Scenario: Launch refused
- **WHEN** profile `Lab` sets `remote = "lab"`, the config has no `[remotes.lab]`, and the user opens `Lab`
- **THEN** a tab opens saying remote `lab` isn't defined in the config, and no shell runs on this machine

#### Scenario: Restored session kept
- **WHEN** a zone of `Lab` recorded a session on `lab-host`, which is still detached there, and `[remotes.lab]` was deleted by hand before the launch
- **THEN** after the launch the zone shows that session from `lab-host`
