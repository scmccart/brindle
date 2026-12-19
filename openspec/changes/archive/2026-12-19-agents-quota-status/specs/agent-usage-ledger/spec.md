# Spec Delta

## MODIFIED Requirements

### Requirement: An agent's limits are kept as it reported them
The ledger SHALL keep, per agent profile and agent, the last limit figures the agent reported (its quota's pools and windows, else each window's share, reset time and status, and any credit balance), with the time they were reported. An agent process that offers quota SHALL have its other limit reports kept with its conversation only, not in the ledger. The ledger SHALL NOT compute, estimate or correct them from its own counts.

#### Scenario: Claude's windows
- **WHEN** a Claude agent reports its five-hour window at 42% resetting at 15:00 UTC
- **THEN** the ledger keeps that window at 42% resetting at 15:00 UTC with the report's time, whatever its token counts

#### Scenario: The agent's quota
- **WHEN** a Codex agent of profile `Codex` offering quota answers `quota/status` with pool `codex`'s meter `primary` at 17 over `P30D` and pool `credits` exhausted
- **THEN** the ledger keeps, for profile `Codex` and that agent, both pools as sent, with the time of the answer

#### Scenario: Another report doesn't replace the quota
- **WHEN** a Claude agent offering quota has a snapshot in the ledger, then sends `_claude/rateLimit` in a `usage_update`
- **THEN** the ledger keeps the snapshot

## ADDED Requirements

### Requirement: The ledger keeps the agent's quota as it comes
The ledger SHALL keep an agent's quota snapshot whether or not its conversation had opened when it came, and the same snapshot read again with its new time once the kept one is 30 minutes old. The latest limit report of a profile's agent SHALL stand, whatever its source.

#### Scenario: The quota before the conversation
- **WHEN** a Codex agent offering quota answers the greeting's `quota/status` before it answers `session/new`
- **THEN** the ledger keeps the snapshot, with the time of the answer

#### Scenario: The same quota later
- **WHEN** the ledger holds a Codex agent's snapshot reported 30 minutes ago, and the agent answers `quota/status` with the same pools and meters
- **THEN** the ledger keeps the snapshot with the time of the new answer

#### Scenario: A later process without quota
- **WHEN** a profile's agent has a snapshot in the ledger, and a later agent process of that profile that doesn't offer quota sends `_claude/rateLimit`
- **THEN** the ledger keeps that report in place of the snapshot

### Requirement: A client asks a host for fresh limits
A client on protocol 4 SHALL be able to ask a host's server for fresh limits. The server SHALL ask each of its running agent processes that offers quota and wasn't asked in the last minute, and answer once each has answered, or after 4 seconds, with the limits the ledger then keeps. The server SHALL say in its welcome that it takes the request, and a client SHALL send it only to a server that said so.

#### Scenario: Fresh limits
- **WHEN** a host runs a Codex agent process offering quota, last asked 5 minutes ago, and a client asks for fresh limits
- **THEN** the server asks the agent, and its answer holds the agent's new snapshot

#### Scenario: Asked a moment ago
- **WHEN** the agent process was asked 20 seconds ago and a client asks for fresh limits
- **THEN** the server answers at once with the limits it keeps, without asking the agent

#### Scenario: An agent that doesn't answer
- **WHEN** an agent process doesn't answer `quota/status` within 4 seconds
- **THEN** the server answers with the limits it keeps, and keeps the agent's later answer when it comes

#### Scenario: An older server
- **WHEN** a client connects to a server whose welcome doesn't say it takes the request
- **THEN** the client asks it for no fresh limits, and reads the limits in its ledger's answer as before
