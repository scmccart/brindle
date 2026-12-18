# Spec Delta

## ADDED Requirements

### Requirement: A remote's default directory
A remote under `[remotes.<name>]` SHALL take an optional `cwd`, the directory its zones start in when nothing else names one, read on the remote host and `~` when absent. A `cwd` that is neither absolute nor `~`-led SHALL be named on the config line and `~` used. It SHALL come after a requested directory, the active zone's directory and the profile's `cwd`, and SHALL NOT be part of the endpoint.

#### Scenario: The remote's directory
- **WHEN** `[remotes.A8]` sets `cwd = "/srv/app"`, the terminal profile `A8 shell` names `A8` and sets no `cwd`, and the user opens it from a tab whose zone is local
- **THEN** the new shell on `A8` starts in `/srv/app`

#### Scenario: The profile's directory wins
- **WHEN** `[remotes.A8]` sets `cwd = "/srv/app"` and the profile `A8 logs` naming it sets `cwd = "/var/log"`
- **THEN** a new tab of `A8 logs` starts in `/var/log`

#### Scenario: Following the active zone wins
- **WHEN** `[remotes.A8]` sets `cwd = "/srv/app"`, the active zone is a shell on `A8` in `/srv/web`, and the user opens `A8 shell`, which sets no `cwd`
- **THEN** the new shell starts in `/srv/web`

#### Scenario: A relative directory
- **WHEN** `[remotes.A8]` sets `cwd = "src"`
- **THEN** the config line says remote `A8`'s `cwd` must start with `/` or `~` and `~` is used, and its new zones start in the home directory

#### Scenario: Not part of the endpoint
- **WHEN** a tab of `A8 shell` on remote `A8` is open, and the user changes `[remotes.A8]`'s `cwd` and opens another tab of `A8 shell`
- **THEN** both tabs share one connection to `A8`, and the new one starts in the new `cwd`

### Requirement: A remote program with no directory starts in the home directory
A remote zone that no requested directory, active zone, profile `cwd` or remote `cwd` gives a directory SHALL start in the user's home directory on its host, whether it is a new tab, a split onto that host, or a restored zone with no recorded directory.

#### Scenario: No directory
- **WHEN** the terminal profile `A8 shell` and its remote set no `cwd`, the active zone is local, and the user opens `A8 shell` and runs `pwd`
- **THEN** it prints the user's home directory on `A8`, not `/`

#### Scenario: A split onto the host
- **WHEN** the user splits a local zone with the profile `A8 shell`, which sets no `cwd`
- **THEN** the new zone's shell on `A8` starts in the home directory

#### Scenario: Restored with no directory
- **WHEN** a zone of `A8 shell` was recorded with no directory and no session, and Brindle launches
- **THEN** its new shell on `A8` starts in the home directory
