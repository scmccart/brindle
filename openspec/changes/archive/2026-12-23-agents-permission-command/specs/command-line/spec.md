## MODIFIED Requirements

### Requirement: Permission details in the dump
A pending permission request's `--- entry` line SHALL say, after its outcome, how many parts its row shows above the buttons (`detail=N`), then only what the row shows: the command (`command="…"`, with ` cut=yes` when it was cut), that it can't be read or isn't there (`command=unread|none`), that there are no details (`details=none`), the command's directory when it isn't the session's (`cwd="…"`), and that it has other parameters (`parameters=yes`). An answered request's line has none.

#### Scenario: A pending permission's detail
- **WHEN** the fake ACP agent asks permission for a tool call that holds one file change, and the dump is taken
- **THEN** the permission's `--- entry` line has `detail=` with a count above zero after `outcome=pending`, and the tool call's line has `open=permission`

#### Scenario: A command
- **WHEN** the agent asks permission titled `Run command?` for a call whose raw input's command is `npm publish`, and the dump is taken
- **THEN** the permission's `--- entry` line has `command="npm publish"` and ends with `"Run command?"`

#### Scenario: A subagent's request in the main conversation
- **WHEN** subagent `Explore` asks permission titled `Run command?` for a call whose raw input's command is `npm publish`, and the dump is taken with the main conversation shown
- **THEN** the request's `--- ask` line has `command="npm publish"` after its options, in the same words as a `--- entry` line's

#### Scenario: A permission with nothing to show
- **WHEN** the fake ACP agent asks permission `Write a file` for a tool call with no content, and the dump is taken
- **THEN** the permission's `--- entry` line ends with `outcome=pending detail=1 details=none "Write a file"`, and the tool call's line has `open=none items=0`
