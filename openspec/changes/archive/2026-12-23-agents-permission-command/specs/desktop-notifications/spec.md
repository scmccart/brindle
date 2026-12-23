## ADDED Requirements

### Requirement: A permission notification names the command
When a permission request asks to run a command that isn't its title, its notification's first line SHALL go on with ` — ` and the command, each line break written as `↵`, cut to 200 characters ending `…`, then its directory when that isn't the session's (` (in /srv/app)`). Hidden characters SHALL be written as in the row.

#### Scenario: A command the title doesn't hold
- **WHEN** the agent asks permission titled `Run command?` for an `execute` tool call whose raw input's command is `npm publish`, with options `Allow once` and `Reject`
- **THEN** the notification's body is `Command: Run command? — npm publish` then `Reject · Allow once`

#### Scenario: A subagent's command
- **WHEN** subagent `Explore` asks permission titled `Run command?` for an `execute` tool call whose raw input's command is `npm publish`
- **THEN** the notification's first line names `Explore` and ends ` — npm publish`

### Requirement: A permission notification says when it names less than the row
When a request's row shows other parameters beside its command, its notification's first line SHALL end ` (with other parameters)`. When the row says that Brindle can't tell which command runs, the line SHALL end ` (Brindle can't tell which command)`.

#### Scenario: Other parameters
- **WHEN** the agent asks permission titled `cargo test` for an `execute` tool call whose raw input is `{"command": "cargo test", "sandbox": "off"}`
- **THEN** the notification's first line is `Command: cargo test (with other parameters)`

## MODIFIED Requirements

### Requirement: Agent permission notification text
A permission notification's body SHALL be two lines. The first SHALL be the request's title, after its tool kind's word and a colon when the request names a tool call whose kind is known and isn't `other` (`Command: cargo test`), then the command when "A permission notification names the command" says so. The second SHALL be the request's options in its row's order, joined by ` · `, ending ` · +N more` when N more of the zone's requests wait. Every platform's notifier SHALL show both lines.

#### Scenario: A command
- **WHEN** the agent asks permission titled `cargo test` for an `execute` tool call, with options `Allow once` and `Reject`
- **THEN** the notification's body is `Command: cargo test` then `Reject · Allow once`

#### Scenario: No tool call
- **WHEN** the agent asks permission titled `Use the network?` naming no tool call, with options `Allow` and `Deny`
- **THEN** the notification's body is `Use the network?` then `Deny · Allow`

#### Scenario: More requests waiting
- **WHEN** the agent of a working zone asks two permissions at once, the later with options `Allow once` and `Reject`
- **THEN** one notification is raised, its first line naming the later request and its second line `Reject · Allow once · +1 more`

#### Scenario: A Windows toast
- **WHEN** a permission notification is shown on Windows
- **THEN** the toast shows the title, and the body's two lines as its two text lines

#### Scenario: The test log
- **WHEN** `BRINDLE_NOTIFY_LOG` is set and a permission notification is sent
- **THEN** its log line holds the title, and the body with its line break written as a space
