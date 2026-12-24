# Spec Delta

## ADDED Requirements

### Requirement: Sent files in the dump
In an agent zone's dump, a sent-files entry's `--- entry` line SHALL give its kind as `sent`, how many files it holds, `state=looking|looked`, and its caption when it has one, followed by one `--- sent` line for each file with its entry, index, name, path, and its size, `why=missing|not-a-file|unreadable|network|too-slow|hidden`, or `looking` while it is still to be looked at. `--wait-for` SHALL match these lines.

#### Scenario: A file and a missing one
- **WHEN** a conversation loaded again holds a call that sent `/p/a.png`, of 2048 bytes, and `/p/gone.png`, which is gone, and the dump is taken
- **THEN** the dump has `--- sent entry=N index=0 name="a.png" path="/p/a.png" bytes=2048` and `--- sent entry=N index=1 name="gone.png" path="/p/gone.png" why=missing`

### Requirement: Pressing a sent file's row
The pointer steps SHALL take a sent file's row as `@sent:ENTRY.INDEX`.

#### Scenario: A click on a row
- **WHEN** `BRINDLE_FOLDER_OPENER` records its argument, entry 4 holds the sent file `/p/a.png`, and Brindle runs with `--click @sent:4.0`
- **THEN** the program was run once, with `/p/a.png`

### Requirement: Brindle's own approval in the dump
In an agent zone's dump, the `--- entry` line of a tool call whose permission Brindle answered SHALL add `allowed-by=brindle`.

#### Scenario: Allowed by Brindle
- **WHEN** Brindle allowed a call of its own `send_files`, and the dump is taken
- **THEN** that call's `--- entry` line has `allowed-by=brindle`, and the dump has no pending permission
