## ADDED Requirements

### Requirement: A start whose directory is required
A client SHALL be able to start an agent session whose working directory is required. When that directory, with `~` as the session's home, isn't a directory on the server's host, the server SHALL refuse the start with an error naming the directory, and start nothing. A start that doesn't require its directory SHALL keep the home directory as its fallback.

#### Scenario: Required and gone
- **WHEN** a client starts an agent session in `/srv/gone`, required, and the host has no such directory
- **THEN** the server replies with an error saying `/srv/gone` isn't a directory, no agent runs, and no session is listed

#### Scenario: Required and there
- **WHEN** a client starts an agent session in `~/src`, required, with `HOME=/home/u`, and `/home/u/src` is a directory
- **THEN** the agent receives `session/new` with `cwd` `/home/u/src`

#### Scenario: Not required
- **WHEN** a client starts an agent session in `/srv/gone` without requiring it, and the host has no such directory
- **THEN** the agent receives `session/new` with the home directory, as before
