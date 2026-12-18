# Spec Delta

## MODIFIED Requirements

### Requirement: New zone profile and working directory
A zone created by splitting SHALL run the profile the split chose (see "Which profile a split runs"). When it runs on the host of the zone that was split, it SHALL start in that zone's working directory, whatever its own profile's directory, unless its profile sets `ask_cwd = true` (see "A split of a profile that asks"); otherwise in its profile's directory, else its remote's `cwd`, else the home directory on its host, or for an agent one asked for (see `agent-zones`).

#### Scenario: Split inherits working directory
- **WHEN** the active zone's shell is in `~/src/brindle` and the user splits it with a terminal to the right
- **THEN** the new zone's shell starts in `~/src/brindle` using the split zone's profile

#### Scenario: Split in a profile with a configured directory
- **WHEN** a zone's profile sets `cwd = "/var/log"`, the zone has changed to `/tmp`, and the user splits it with a terminal below
- **THEN** the new zone starts in `/tmp`

#### Scenario: Agent split in the same directory
- **WHEN** an agent zone's session was started in `~/src/brindle` and the user splits it with an agent below
- **THEN** the new agent zone's session starts in `~/src/brindle`, and no directory palette opens

#### Scenario: An agent where the shell is
- **WHEN** a local shell is in `~/src/brindle`, the local agent profile `Claude` sets `cwd = "~/notes"`, and the user splits the shell with an agent
- **THEN** the agent's session starts in `~/src/brindle`

#### Scenario: A shell where the agent is
- **WHEN** an agent zone's session was started in `~/src/brindle` and the user splits it with a terminal
- **THEN** the new shell starts in `~/src/brindle`

#### Scenario: Profile changed kind
- **WHEN** a shell zone's profile `Work` is changed to `type = "agent"` and saved, the default profile is the terminal profile `Shell`, and the user splits the zone with a terminal
- **THEN** the new zone is a shell of `Shell`, in the split zone's directory, and the old zone keeps running its shell

#### Scenario: An agent split onto another host asks
- **WHEN** a local shell is in `~/src/brindle`, and the user splits it with the SSH agent profile `A8 Claude`, which sets no `cwd`
- **THEN** the directory palette for `A8` opens, the zone isn't split yet, and choosing `/srv/app` splits it with an agent zone on `A8` in `/srv/app`

#### Scenario: Escape leaves the zone whole
- **WHEN** a split opened the directory palette and the user presses escape
- **THEN** the zone isn't split, and keyboard focus is back in it


#### Scenario: A remote split of a local zone with a default directory
- **WHEN** a local shell is in `/home/u/src`, and the user splits it with the terminal profile `A8 shell`, which sets no `cwd`, on remote `A8` with `cwd = "/srv/app"`
- **THEN** the new zone runs on `A8` in `/srv/app`, and `/home/u/src` isn't sent

## ADDED Requirements

### Requirement: A split of a profile that asks
A split whose new zone runs a profile with `ask_cwd = true` SHALL open the directory palette before splitting, with the split zone's directory, when it runs on the new zone's host, as its `active zone` row; escape SHALL leave the zone whole. A split of a profile with `ask_cwd = false` SHALL NOT ask, and a zone it can't give a directory SHALL start in its default directory.

#### Scenario: Split asks
- **WHEN** a local shell of `Project`, which sets `ask_cwd = true`, is in `~/src/api`, and the user runs Split Terminal Right
- **THEN** the directory palette opens with `~/src/api  active zone` highlighted, the zone isn't split yet, and enter splits it with a shell in `~/src/api`

#### Scenario: An agent split onto another host that never asks
- **WHEN** a local shell is in `~/src/brindle`, and the user splits it with the SSH agent profile `A8 Claude`, which sets no `cwd` and `ask_cwd = false`
- **THEN** no directory palette opens, and the new agent zone on `A8` starts in its default directory
