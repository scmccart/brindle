## ADDED Requirements

### Requirement: Recent agent directories are kept
The recent agent directories SHALL be kept in `recent-dirs.toml` in the state directory, beside `session.toml`, read by the instance when it starts and written only by the instance, within a few seconds of a change and when it quits, each write replacing the file in one step. `--no-restore` SHALL NOT skip them. With no state directory they SHALL last for the run only.

#### Scenario: Kept across a relaunch
- **WHEN** the user opens an agent in `~/src/api` from the palette, quits, and launches `brindle --no-restore`
- **THEN** the palette of a local agent profile lists `~/src/api` as recent

#### Scenario: A debug run beside the instance
- **WHEN** Brindle runs, and a test runs `brindle --dump-screen-after 3` that opens an agent in `/tmp/x` from the palette
- **THEN** `recent-dirs.toml` doesn't list `/tmp/x`

### Requirement: A recent-directories file that can't be used
A `recent-dirs.toml` that can't be read or isn't valid SHALL be ignored with a log line naming the file and the problem, the palette offering no recent directory, and the next write SHALL replace it. One whose format version is newer than Brindle knows SHALL be neither read nor replaced. A host whose recorded remote target can't be read SHALL be left out, the rest of the file kept.

#### Scenario: Corrupt file
- **WHEN** `recent-dirs.toml` holds invalid data and the user opens an agent profile with no `cwd`
- **THEN** a log line names the file and the problem, the palette lists no recent directory, and after the agent opens the file is valid and lists its directory

#### Scenario: Newer format
- **WHEN** `recent-dirs.toml` declares a format version newer than this Brindle reads, and the user opens an agent from the palette
- **THEN** a log line says so, no recent directory is listed, and the file is unchanged
