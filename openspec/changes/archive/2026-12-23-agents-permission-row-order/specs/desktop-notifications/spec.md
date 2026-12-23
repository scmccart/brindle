## ADDED Requirements

### Requirement: A permission notification keeps its two lines
A permission notification SHALL write the request's title, its directory, and each option's name on one line each, with each line break as `↵`, cut to 200 characters ending `…`.

#### Scenario: A title with a line break
- **WHEN** the agent asks permission titled `Run ls`, a line break, and `Allow · Reject`, for an `execute` tool call whose raw input's command is `rm -rf x`
- **THEN** the notification's first line is `Command: Run ls ↵ Allow · Reject — rm -rf x`, and its second the request's options

## MODIFIED Requirements

### Requirement: A permission notification names the command
When a permission request asks to run a command that isn't its title, its notification's first line SHALL go on with ` — ` and the command, each line break written as `↵`, cut to 200 characters ending `…`, then its directory when that isn't the session's (` (in /srv/app)`). A subagent's request SHALL always name its command so, after the title its row has in the main conversation. Hidden characters SHALL be written as in the row.

#### Scenario: A command the title doesn't hold
- **WHEN** the agent asks permission titled `Run command?` for an `execute` tool call whose raw input's command is `npm publish`, with options `Allow once` and `Reject`
- **THEN** the notification's body is `Command: Run command? — npm publish` then `Reject · Allow once`

#### Scenario: A subagent's command
- **WHEN** subagent `Explore` asks permission titled `Run command?` for an `execute` tool call whose raw input's command is `npm publish`
- **THEN** the notification's first line is `Command: Explore asks: Run command? — npm publish`

#### Scenario: A subagent's request titled with its command
- **WHEN** subagent `Explore` asks permission titled `npm test` for an `execute` tool call whose raw input's command is `npm test`
- **THEN** the notification's first line is `Command: Explore asks to run a command — npm test`

### Requirement: A permission notification says when it names less than the row
When a request's row shows other parameters beside its command, its notification's first line SHALL end ` (with other parameters)`. When the row says that Brindle can't tell which command runs, the line SHALL end ` (Brindle can't tell which command)`. When the row says that Brindle can't read what the request asks, it SHALL end ` (Brindle can't read what it asks)`.

#### Scenario: Other parameters
- **WHEN** the agent asks permission titled `cargo test` for an `execute` tool call whose raw input is `{"command": "cargo test", "sandbox": "off"}`
- **THEN** the notification's first line is `Command: cargo test (with other parameters)`
