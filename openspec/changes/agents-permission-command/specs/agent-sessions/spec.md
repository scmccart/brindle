## ADDED Requirements

### Requirement: A permission request keeps its command
When the agent gives the command a permission request asks to run in a structured field, the log SHALL keep it with the request: the request's own, else the one its tool call already holds. It SHALL keep the directory too when the agent gives one that isn't the session's. A command longer than 64 KiB SHALL be cut and marked as cut. A command SHALL NOT be read from prose.

#### Scenario: Codex's command
- **WHEN** Codex asks permission titled `Run command?` for a tool call whose raw input is `{"command": "npm publish", "cwd": "/w/pkg"}`, in a session in `/w`
- **THEN** the log's request is titled `Run command?` and holds the command `npm publish` and the directory `/w/pkg`

#### Scenario: The session's own directory
- **WHEN** the raw input's `cwd` is the session's directory
- **THEN** the request holds the command and no directory

#### Scenario: Only the tool call names the command
- **WHEN** the agent reports tool call `call_1` with the raw input `{"command": "npm publish"}`, then asks permission for `call_1` with only its id and the title `Run command?`
- **THEN** the request holds the command `npm publish`

#### Scenario: Prose only
- **WHEN** the agent asks permission titled `Run npm publish?` for a tool call with no raw input
- **THEN** the request holds no command

#### Scenario: Across a core restart
- **WHEN** a request holding a command waits, and the core is upgraded
- **THEN** a client attaching afterwards is sent the request with its command
