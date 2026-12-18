# Spec Delta

## ADDED Requirements

### Requirement: The server keeps the agent's quota
When an agent that offers `quota` in `initialize` sends `quota/status_update`, or answers `quota/status`, the server SHALL keep the snapshot as its agent process's quota, replacing the last one whole, with the time it was received, and send the conversation of every session the process serves with it. Each pool and meter SHALL keep every key the agent sent, `_meta` and keys ACP doesn't define included.

#### Scenario: Claude pushes its quota
- **WHEN** a fake ACP agent offering `quota` sends `quota/status_update` with pool `plan` holding meter `five_hour` at `usedPercent` 10.6 over `PT5H` resetting at `2026-12-18T07:10:00Z`
- **THEN** the client receives the conversation holding that pool and meter, with the time the server received it

#### Scenario: A shared agent process
- **WHEN** one agent process serves two sessions and sends `quota/status_update`
- **THEN** the clients of both sessions receive their conversation holding the same snapshot

#### Scenario: A newer snapshot
- **WHEN** the agent then sends `quota/status_update` holding only pool `codex`
- **THEN** the conversation holds only pool `codex`

#### Scenario: A key ACP doesn't define
- **WHEN** a meter carries `"_meta": {"x": 1}` and `"tier": "pro"`
- **THEN** the conversation's meter holds both as sent

### Requirement: An unreadable quota changes nothing else
A quota snapshot the server can't read SHALL leave the kept one as it is, and a pool or meter in it the server can't read SHALL be left out while the rest are kept. A failed or unanswered `quota/status` SHALL keep the last snapshot. The session SHALL go on unchanged.

#### Scenario: Not an object
- **WHEN** the conversation holds a snapshot and the agent sends `quota/status_update` with params `"busy"`
- **THEN** the conversation keeps its snapshot, and the session takes its next prompt

#### Scenario: One bad meter
- **WHEN** a pool holds meter `five_hour` with `usedPercent` `"high"` and meter `seven_day` at 40
- **THEN** the conversation's pool holds `seven_day` alone, and counts one meter left out

#### Scenario: An error answer
- **WHEN** the agent answers `quota/status` with an error
- **THEN** the conversation keeps its snapshot

### Requirement: The server asks the agent for its quota
The server SHALL send `quota/status` to an agent process that offers `quota` once its `initialize` is answered, after a turn of one of its sessions ends with no quota update received since the turn began, and when a client asks for fresh limits. It SHALL have at most one in flight per process, ask after a turn at most once a minute, a turn end inside that minute asking when it is out, and SHALL NOT ask an agent that doesn't offer `quota`.

#### Scenario: Codex never pushes
- **WHEN** an agent offering `quota` answers a prompt without sending `quota/status_update` during the turn
- **THEN** the server sends `quota/status` and keeps the answer as the conversation's snapshot

#### Scenario: Claude pushed during the turn
- **WHEN** an agent offering `quota` sends `quota/status_update` during a turn and the turn ends
- **THEN** the server sends no `quota/status` for that turn

#### Scenario: Two turns in a minute
- **WHEN** the server asked after a turn that ended 20 seconds ago, and another turn ends with no update
- **THEN** the server asks once more 40 seconds later, not at once

#### Scenario: No quota offered
- **WHEN** an agent that doesn't offer `quota` answers a prompt
- **THEN** the server sends it no `quota/status`

### Requirement: The server reads limits only from running agents
The server SHALL NOT start an agent process to read its quota, and SHALL NOT send an agent a prompt or a slash command to learn its limits.

#### Scenario: No agent running
- **WHEN** a client asks a host with no running agent process for fresh limits
- **THEN** no agent process is started, and the answer holds the limits the host last kept

### Requirement: A conversation keeps the agent's quota
The conversation's quota SHALL survive a core restart and an upgrade, the agent's exit, and a new agent process that continues the conversation, until a new snapshot replaces it. A new session of a process that has a snapshot SHALL hold it from its start.

#### Scenario: Core killed after a snapshot
- **WHEN** the conversation holds a snapshot, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with that snapshot

#### Scenario: A second session joins
- **WHEN** an agent process holds a snapshot and a second session of it starts
- **THEN** the second session's conversation holds the snapshot before the agent sends another

### Requirement: What the server keeps of a quota is bounded
A snapshot SHALL keep at most 16 pools of at most 16 meters, each text at most 256 bytes, and at most 16 KiB encoded; what would pass a bound SHALL be left out and counted with the conversation as keys left out.

#### Scenario: Too many pools
- **WHEN** the agent sends a snapshot of 20 pools
- **THEN** the conversation holds the first 16 and counts 4 left out
