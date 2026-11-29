## MODIFIED Requirements

### Requirement: Management commands
`brindle-remote` SHALL provide `list`, `kill <id>`, `kill --all`, `status` and `stop` for the server of the current server directory. `list` and `status` SHALL accept `--json`. When no server is running, `list` prints nothing and `status` says so, and both exit successfully. `kill` with an unknown id SHALL fail with an error naming the id. `list` SHALL show agent sessions as well as terminal sessions, telling them apart, with an agent conversation's title after its activity, and `kill` and `stop` SHALL end agent sessions as they end terminals.

#### Scenario: List
- **WHEN** a server has two sessions and the user runs `brindle-remote list`
- **THEN** one line per session shows its id, pid, attached or detached state, policy, age, title, command and working directory

#### Scenario: List an agent session
- **WHEN** a server has a terminal session and an agent session waiting on a permission request, and the user runs `brindle-remote list` and `brindle-remote list --json`
- **THEN** the agent session's line shows `agent: blocked` in the title's place, and its JSON entry has an `agent` object with activity `blocked`; the terminal session's line and entry are as before

#### Scenario: List a titled agent session
- **WHEN** an agent session's agent has titled its conversation `Hello.txt file creation` and finished its turn, and the user runs `brindle-remote list` and `brindle-remote list --json`
- **THEN** its line shows `agent: done · Hello.txt file creation` in the title's place, and its JSON entry's `agent` object has that `title`

#### Scenario: Kill one
- **WHEN** the user runs `brindle-remote kill <id>` for an attached session
- **THEN** that session's program is hung up and its client receives the session's exit

#### Scenario: Status
- **WHEN** the user runs `brindle-remote status --json`
- **THEN** it prints the core's version, protocol versions, pid, uptime and client count, and for each holder its pid, build, session count and whether it is draining

#### Scenario: Stop
- **WHEN** the user runs `brindle-remote stop`
- **THEN** every session is hung up, every client receives its sessions' exits, and the core and holders exit
