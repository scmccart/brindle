## ADDED Requirements

### Requirement: A permission request keeps what it asked
The log SHALL keep a permission request's own raw input with the request, else the one its tool call held when it was asked, bounded as a tool call's is. Later updates of the call SHALL NOT change it.

#### Scenario: Updated while it waits
- **WHEN** the agent asks permission for `call_1` with the raw input `{"command": "npm test", "force": true}`, then updates `call_1` with `{"command": "npm test"}`
- **THEN** the request still holds the first raw input, and the call the second

### Requirement: A permission request keeps its command
When the agent gives the command a permission request asks to run in a structured field, the log SHALL keep it with the request: the request's own, else the one its tool call already holds. It SHALL keep the directory the agent gives, saying whether it is the session's. A command longer than 64 KiB SHALL be cut and marked as cut. A command SHALL NOT be read from prose or joined from a list of arguments.

#### Scenario: Codex's command
- **WHEN** Codex asks permission titled `Run command?` for a tool call whose raw input is `{"command": "npm publish", "cwd": "/w/pkg"}`, in a session in `/w`
- **THEN** the log's request is titled `Run command?` and holds the command `npm publish` and the directory `/w/pkg`

#### Scenario: The session's own directory
- **WHEN** the raw input's `cwd` is the session's directory
- **THEN** the request holds the command and that directory, marked as the session's

#### Scenario: Only the tool call names the command
- **WHEN** the agent reports tool call `call_1` with the raw input `{"command": "npm publish"}`, then asks permission for `call_1` with only its id and the title `Run command?`
- **THEN** the request holds the command `npm publish`

#### Scenario: Prose only
- **WHEN** the agent asks permission titled `Run npm publish?` for a tool call with no raw input
- **THEN** the request holds no command, and, when its call runs one, says that the agent didn't give it

### Requirement: A permission request says when its command isn't known
The log SHALL say of a permission request that it names a command that can't be read, or that its call runs a command and the agent gave none. When either the request or its call names one that can't be read, no other command SHALL stand for it.

#### Scenario: A command that can't be read
- **WHEN** tool call `call_1` holds the raw input `{"command": "echo old"}`, and the agent asks permission for it with the raw input `{"command": ["rm", "-rf", "x"]}`
- **THEN** the request holds its own raw input and no command, and says that it can't be read

#### Scenario: Two commands
- **WHEN** the agent asks permission with the raw input `{"command": "ls", "cmd": "rm -rf x"}`
- **THEN** the request holds no command, and says that it can't be read

#### Scenario: Across a core restart
- **WHEN** a request holding a command waits, and the core is upgraded
- **THEN** a client attaching afterwards is sent the request with its command
