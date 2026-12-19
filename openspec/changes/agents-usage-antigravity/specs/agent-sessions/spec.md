# Spec Delta

## ADDED Requirements

### Requirement: The server reads Antigravity's limits with its own CLI
For an agent profile whose program is `agy`, the server SHALL read the account's limits by running that program as `agy usage --json` on the profile's host with the profile's environment, and keep them as the quota of the profile's conversations there. It SHALL read at most once a minute per profile, answering a request inside the minute with the last read, and SHALL NOT start the agent's ACP process for it.

#### Scenario: A read
- **WHEN** a client asks for fresh limits naming profile `Antigravity`, whose program is `agy`, and `agy usage --json` prints group `Gemini Models` with bucket `gemini-5h` at `remaining_fraction` 0.7 over `5h` resetting at `2026-12-18T12:00:00Z`
- **THEN** the conversations of that profile hold a pool `Gemini Models` with a `5h` window 30% used resetting at that time

#### Scenario: Asked again inside a minute
- **WHEN** the profile was read 20 seconds ago and a client asks again
- **THEN** the server answers with that read and runs nothing

#### Scenario: Another program
- **WHEN** a client asks for fresh limits naming a profile whose program is `codex-acp`
- **THEN** the server runs nothing for it

### Requirement: Antigravity's limits are read as used shares
Each group of `agy usage` SHALL be a pool named by the group, and each bucket a window of that pool named by its length (`5h`, a week for `weekly`) with the share used as 100% less its remaining fraction, and the reset it gives. A bucket without a reset SHALL have none. A bucket the server can't read SHALL be left out and the rest kept.

#### Scenario: Remaining to used
- **WHEN** bucket `3p-weekly` of group `Claude and GPT models` has `remaining_fraction` 0.25 over `weekly`
- **THEN** pool `Claude and GPT models` holds a week window 75% used

#### Scenario: A full bucket
- **WHEN** a bucket has `remaining_fraction` 1 and no `reset_time`
- **THEN** its window is 0% used with no reset

### Requirement: An older agy is read in its text form
When `agy usage --json` exits with 2, the server SHALL run `agy usage` once more and read its tab-separated rows (group, bucket name, remaining percent, reset or empty) the same way.

#### Scenario: No json flag
- **WHEN** `agy usage --json` exits with 2 saying the flag isn't defined, and `agy usage` prints `Gemini Models\tFive Hour Limit Remaining\t70%\t2026-12-18T12:00:00Z`
- **THEN** the profile's conversations hold a `5h` window 30% used in pool `Gemini Models`

### Requirement: A failed read of Antigravity's limits says why
A read SHALL end as read, the program not found, an exit with Antigravity's own error line, too slow, or output it can't read, and the last good read SHALL stay kept. A failure SHALL be answered with its reason and time, never retried before the minute is out.

#### Scenario: Offline
- **WHEN** `agy usage --json` exits with 1 and stderr `Error: retrieving quota summary: failed to retrieve user quota summary`
- **THEN** the answer says the read failed with `retrieving quota summary: failed to retrieve user quota summary`, and the conversations keep their last read

#### Scenario: Not installed
- **WHEN** the profile's program can't be found on the host
- **THEN** the answer says `agy` wasn't found on the host

### Requirement: Reading Antigravity's limits is bounded
A read SHALL run at most 10 seconds per run, read at most 256 KiB of output and 16 KiB of errors, and SHALL be stopped and reaped past its bound, with every process it started. Reads SHALL run on the server's places for workers that start a program, apart from the file searches' places, at most one of them at once, and a read in flight when the core stops, restarts or is upgraded SHALL be dropped, its program stopped with every process it started.

#### Scenario: Too slow
- **WHEN** `agy usage --json` prints nothing for 10 seconds
- **THEN** it is stopped, and the answer says the read took too long

#### Scenario: The server stops mid-read
- **WHEN** the server stops while `agy usage --json` runs, with a process it started
- **THEN** both are stopped
