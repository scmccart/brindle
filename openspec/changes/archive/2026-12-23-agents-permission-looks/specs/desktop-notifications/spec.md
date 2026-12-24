## MODIFIED Requirements

### Requirement: A permission notification keeps its two lines
A permission notification SHALL write the request's title, its directory, and each option's name on one line each, with each line break as `↵`, cut to 200 characters ending `…`. It SHALL NOT carry the row's `From the request:` line, since its first line already names the command.

#### Scenario: A title with a line break
- **WHEN** the agent asks permission titled `Run ls`, a line break, and `Allow · Reject`, for an `execute` tool call whose raw input's command is `rm -rf x`
- **THEN** the notification's first line is `Command: Run ls ↵ Allow · Reject — rm -rf x`, and its second the request's options

#### Scenario: Codex's long option
- **WHEN** the agent asks permission with the option `Yes, and don't ask again for commands that start with …` of 198 characters
- **THEN** the notification's second line holds the option's whole text
