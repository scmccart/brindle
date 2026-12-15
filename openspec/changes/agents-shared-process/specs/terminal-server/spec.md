## ADDED Requirements

### Requirement: Sessions on a shared agent process in the management commands
The management commands SHALL list each agent session on a shared agent process as its own session with the process's pid, and SHALL NOT list the process itself. `kill` of one such session SHALL end that session only, and `status` SHALL count sessions, not agent processes. `stop` SHALL end every session and every agent process.

#### Scenario: Listing two sessions on one process
- **WHEN** two agent sessions share an agent process and the user runs `brindle-remote list`
- **THEN** two agent sessions are listed with the same pid, and nothing else is listed for the process

#### Scenario: Killing one
- **WHEN** two agent sessions share an agent process and the user runs `brindle-remote kill` with one session's id
- **THEN** that session is no longer listed, and the other keeps running with the same pid

### Requirement: A draining holder keeps serving its shared agent processes
A holder of an older build that is draining SHALL keep its shared agent processes running for the sessions on them, and SHALL take a new session only for a fork continued in one of those processes. It SHALL exit once its last session has ended.

#### Scenario: A fork on a draining holder
- **WHEN** the core is upgraded while an agent session runs on a holder of the old build, and the client forks that session's conversation and continues the fork
- **THEN** the fork's session runs in that holder's agent process, and the holder exits once both sessions have ended
