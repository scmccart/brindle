# Spec Delta

## ADDED Requirements

### Requirement: The server reads Copilot's limits from its own CLI
For an agent profile whose program is `copilot`, the server SHALL read the account's limits by starting that program on the profile's host as `copilot --headless --port 0` with the profile's environment, connecting to the port it announces, sending `connect` and then `account.getQuota`, and stopping it. It SHALL keep the answer as the quota of the profile's conversations there, read at most once a minute per profile, and not start the agent's ACP process.

#### Scenario: A read
- **WHEN** a client asks for fresh limits naming profile `Copilot`, whose program is `copilot`, and the CLI answers `account.getQuota` with `chat` at entitlement 200, 7 used, 96.5% remaining, resetting `2027-01-01`
- **THEN** the conversations of that profile hold a pool `Chat` with a monthly window 3.5% used, 7 of 200 requests, resetting on 2027-01-01, and the CLI is no longer running

#### Scenario: Asked again inside a minute
- **WHEN** the profile was read 20 seconds ago and a client asks again
- **THEN** the server answers with that read and starts nothing

### Requirement: Copilot's quota is read as pools
Each of Copilot's quota snapshots SHALL be a pool (`Premium requests`, `Chat`, `Completions`, or its key) with one monthly window: the share used as 100% less the share remaining, the requests used of the entitlement, and the reset date when given. An unlimited entitlement SHALL have a window with the requests used and no share; a kind with no quota SHALL be an unavailable pool with no window.

#### Scenario: Unlimited
- **WHEN** `completions` has `isUnlimitedEntitlement` true and 12 requests used
- **THEN** pool `Completions` holds a window of 12 requests used, unlimited, with no share

#### Scenario: No quota
- **WHEN** `premium_interactions` has entitlement 0, `hasQuota` false and `tokenBasedBilling` true
- **THEN** pool `Premium requests` is unavailable, says its billing is token-based, and has no window

### Requirement: The Copilot reader's token stays private
Each read SHALL use a new random connection token, given to the CLI in its environment and sent only in `connect`. The server SHALL connect only to the loopback address, and SHALL NOT log, show, keep or send the token anywhere else, removing it from any text of the CLI it passes on.

#### Scenario: A new token each read
- **WHEN** a profile is read twice, a minute apart
- **THEN** the two CLIs were given different tokens

#### Scenario: The token in an error
- **WHEN** the CLI writes its token in an error line on stderr and exits
- **THEN** the failure's reason holds the line without the token

### Requirement: A failed read of Copilot's limits says why
A read SHALL end as read, the program not found, no port announced, the token refused, an error answer with its message, too slow at the stage it reached, or an answer it can't read, and the last good read SHALL stay kept. A failure SHALL be answered with its reason and time.

#### Scenario: No port
- **WHEN** the CLI exits with 1 before announcing a port, writing `Error: not logged in` on stderr
- **THEN** the answer says the CLI didn't start its server, with `not logged in`, and the conversations keep their last read

#### Scenario: Refused
- **WHEN** the CLI answers `connect` with error `-32001`
- **THEN** the answer says the CLI refused the connection

### Requirement: Reading Copilot's limits is bounded
A read SHALL take at most 15 seconds from start to answer, read at most 64 KiB before the port is announced and 1 MiB per answer, and SHALL stop the CLI and every process it started when it ends, however it ends. Reads SHALL share the file searches' limit of four at once, and a read in flight when the core restarts or is upgraded SHALL be dropped and its CLI stopped.

#### Scenario: Too slow to start
- **WHEN** the CLI announces no port for 15 seconds
- **THEN** it and its children are stopped, and the answer says the read took too long while starting
