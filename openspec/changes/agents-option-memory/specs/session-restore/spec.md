## ADDED Requirements

### Requirement: The agent options file
Option values Brindle keeps for agents SHALL be kept in `agent-options.toml` in the state directory, beside `session.toml`, read by the instance when it starts and written only by the instance, within a few seconds of a change and when it quits, each write replacing the file in one step and keeping the parts of the file it doesn't know. `--no-restore` SHALL NOT skip it. With no state directory the values SHALL last for the run only.

#### Scenario: Kept across a relaunch
- **WHEN** profile `Claude` remembers its options, the user chooses the model `opus` in one of its zones, quits, and launches `brindle --no-restore`
- **THEN** a new tab of `Claude` is started with the starting value `model` `opus`

#### Scenario: A debug run beside the instance
- **WHEN** Brindle runs, and a test runs `brindle --dump-screen-after 3` whose `Claude` zone has the model changed to `opus`
- **THEN** `agent-options.toml` doesn't record `opus` for `Claude`

### Requirement: An agent options file that can't be used
An `agent-options.toml` that can't be read or isn't valid SHALL be ignored with a log line naming the file and the problem, and the next write SHALL replace it. One whose format version is newer than Brindle knows SHALL be neither read nor replaced. An entry that can't be read SHALL be left out, the rest of the file kept.

#### Scenario: Corrupt file
- **WHEN** `agent-options.toml` holds invalid data, and the user opens a remembering profile's tab
- **THEN** a log line names the file and the problem, the tab starts with the profile's values alone, and the next change the user chooses leaves a valid file

#### Scenario: Newer format
- **WHEN** `agent-options.toml` declares a format version newer than this Brindle reads
- **THEN** a log line says so, no remembered value is used, and the file is unchanged
