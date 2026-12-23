## ADDED Requirements

### Requirement: A permission request's own directory is its command's
A directory that a permission request's own raw input names SHALL be its command's, also when only its tool call or a terminal names the command, and however long the raw input is. When the raw input names one that can't be read, the command SHALL have no directory, never an older one.

#### Scenario: A new directory
- **WHEN** a tool call holds the raw input `{"command": "npm test", "cwd": "/a"}`, and the agent asks permission for it with the raw input `{"cwd": "/b"}`
- **THEN** the request's command is `npm test` in `/b`

#### Scenario: A long raw input
- **WHEN** that request's raw input also holds a text of 32 KiB, so the log cuts it
- **THEN** the request's command is still `npm test` in `/b`

## MODIFIED Requirements

### Requirement: A permission request says when its command isn't known
The log SHALL say of a permission request that it names a command that can't be read, or that its call runs a command and the agent gave none. When either the request or its call names one that can't be read, no other command SHALL stand for it. When the request's tool call itself can't be read, the log SHALL keep it as the agent sent it, bounded as a raw input is, and say so.

#### Scenario: A command that can't be read
- **WHEN** tool call `call_1` holds the raw input `{"command": "echo old"}`, and the agent asks permission for it with the raw input `{"command": ["rm", "-rf", "x"]}`
- **THEN** the request holds its own raw input and no command, and says that it can't be read

#### Scenario: Two commands
- **WHEN** the agent asks permission with the raw input `{"command": "ls", "cmd": "rm -rf x"}`
- **THEN** the request holds no command, and says that it can't be read

#### Scenario: A tool call with no id
- **WHEN** the agent asks permission with the tool call `{"rawInput": {"command": "rm -rf x"}}`
- **THEN** the request holds that tool call as it was sent, and says that it can't be read

#### Scenario: Across a core restart
- **WHEN** a request holding a command waits, and the core is upgraded
- **THEN** a client attaching afterwards is sent the request with its command

### Requirement: An unreadable content item loses only itself
A content item or a location the server can't read SHALL be left out, and the rest of the tool call's update SHALL be applied. A content or a list of locations that isn't a list SHALL count as one item. The tool call SHALL count what couldn't be read among the items left out, and the log SHALL get one notice for the tool call saying how many there were. The same update sent again SHALL NOT raise the count.

#### Scenario: One bad item
- **WHEN** the agent reports a tool call titled `Edit a.rs` with status `in_progress` and two content items, the first a diff with no path
- **THEN** the entry shows `in_progress`, holds the second item, and counts one left out, and a notice says one item of `Edit a.rs` couldn't be read

#### Scenario: Content that isn't a list
- **WHEN** the agent asks permission twice for tool call `call_1` with the content `"a diff"`
- **THEN** the call counts one item left out, and the log has one notice of it
