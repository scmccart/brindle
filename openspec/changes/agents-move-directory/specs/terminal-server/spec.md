# Spec Delta

## ADDED Requirements

### Requirement: The core says it moves agent sessions
When a client connects with client protocol 4, a core that moves agent sessions SHALL say so in its answer, and a client SHALL ask only such a core to move one. A client that moves sessions SHALL say so in its greeting. To such a client only, such a core's agent session records SHALL each say how its agent would be moved: a fork, a resume or load in a new agent process, or a new session.

#### Scenario: A core that moves sessions
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release
- **THEN** the core's answer says it moves agent sessions, and a ready Claude session's record says it would be moved by a fork

#### Scenario: A core that doesn't
- **WHEN** a client connects to a core whose answer doesn't say it moves agent sessions
- **THEN** the client asks that core to move no session, and its sessions work as before

#### Scenario: A client that doesn't move sessions
- **WHEN** a protocol 4 client whose greeting doesn't say it moves sessions attaches a ready Claude session on a core of this release
- **THEN** the session's record it receives doesn't say how the session would be moved

### Requirement: A client can move an agent session
The client that has an agent session attached SHALL be able to ask the core to move it to a directory, naming the way the session's record says. The core SHALL refuse, saying why and changing nothing, a directory that isn't one on its host, the session's own directory, a way that isn't the record's, and a session whose agent isn't ready and idle. Otherwise it SHALL answer that the move is under way, and the session's log SHALL record the move once the agent is ready there.

#### Scenario: Under way, then recorded
- **WHEN** the attached client asks to move a ready Codex session from `/srv/a` to `/srv/b` by a fork
- **THEN** the core answers that the move is under way, sends the agent `session/fork` with the directory `/srv/b`, and once the fork's new agent process in `/srv/b` is ready, the log records the move to `/srv/b` and the session's record names the fork and `/srv/b`

#### Scenario: Not a directory
- **WHEN** a client asks to move a session to `/srv/none`, which isn't a directory on the core's host
- **THEN** the core answers with an error saying `/srv/none` isn't a directory here, and sends the agent nothing

#### Scenario: Another client
- **WHEN** a client that doesn't have the session attached asks to move it
- **THEN** the core refuses it, and the session is unchanged

### Requirement: A move across a core restart
A move whose agent process is starting or continuing the session in the new directory SHALL go on after a core restart or upgrade, as a continue does. A move still waiting for the agent's answer to the fork SHALL be dropped at a core restart, the session staying in its old directory.

#### Scenario: Restarted while the moved agent starts
- **WHEN** a move's new agent process in `/srv/b` has started and the core is killed and started again before the agent is ready
- **THEN** the new core continues the session in `/srv/b`, and the log records the move once the agent is ready

#### Scenario: Restarted while the agent forks
- **WHEN** the core is killed after sending `session/fork` for a move and before the agent answered
- **THEN** the session's agent is restored in its old directory, and its log records no move
