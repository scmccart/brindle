# Spec Delta

## ADDED Requirements

### Requirement: Step groups
An agent zone SHALL group each run of two or more consecutive steps of one turn into a step group: a summary line with the run's steps under it, indented after a border line. A step is a tool call's line, a thought, a relayed text's line or a permission request; any other entry, or the turn's end, SHALL end a run. A run of one step SHALL be drawn as that step alone once the run is over.

#### Scenario: Grouped while working
- **WHEN** during a working turn the agent reports `Read main.rs` as completed and `Run cargo test` as in progress
- **THEN** the conversation shows a summary line with both tool lines under it, indented

#### Scenario: One step
- **WHEN** a turn's only step is a thought, followed by the agent's message
- **THEN** the thought is drawn alone, with no summary line

#### Scenario: Text between steps
- **WHEN** the agent reads two files, writes `Found it.`, then edits a file and runs a command
- **THEN** the conversation shows a group of the two reads, `Found it.`, then a group of the edit and the command

### Requirement: A step group's summary line
While a step group's run is the newest thing in a working turn, its summary line SHALL be the working row (requirement "The working row"). Once over, it SHALL read `Took N steps`, with `, M failed` in the destructive colour when M of its tool calls failed, and SHALL have as its description the lines added and removed over its tool calls' file changes, when there are any. A pointer press on it SHALL open or close the group, adding no keyboard stop.

#### Scenario: Done
- **WHEN** a group of two tool calls is followed by the agent's message
- **THEN** its summary line reads `Took 2 steps`

#### Scenario: A failed step
- **WHEN** a group holds three tool calls, one of whose command exited with status 1, and the turn has ended
- **THEN** its summary line reads `Took 3 steps, 1 failed`, in the destructive colour

#### Scenario: File changes
- **WHEN** a finished group holds two tool calls changing `+12 −3` and `+4 −1` lines
- **THEN** its summary line's description reads `+16 −4`

### Requirement: When a step group is open
A step group SHALL be open while its run is the newest thing in a working turn and closed once anything follows it or the turn ends, unless the user has opened or closed it, which it SHALL keep. A group holding a pending permission request SHALL be open whatever the user chose.

#### Scenario: Closed by the reply
- **WHEN** a running group of two tool calls is followed by the agent's message `All tests pass.`
- **THEN** the tool lines are hidden, and `All tests pass.` follows the summary line

#### Scenario: Opened by the user
- **WHEN** the turn has ended with a closed group of two steps and the user presses its summary line
- **THEN** the two tool lines show under it, and stay shown when the next turn starts

#### Scenario: A pending request stays in view
- **WHEN** the user has closed a running group and the agent asks permission for a call in it
- **THEN** the group opens, showing the request and its buttons

### Requirement: Toggling every step group
The `toggle_agent_steps` action SHALL open every step group of the active agent zone when any of them is closed, and close them all otherwise, keeping a group holding a pending permission request open. The command palette SHALL list it while an agent zone is active, and not in a terminal zone.

#### Scenario: Open them all
- **WHEN** an agent zone has three closed step groups and the user runs Toggle Agent Steps
- **THEN** all three show their steps

#### Scenario: Not in a terminal zone
- **WHEN** a terminal zone is active and the user opens the command palette
- **THEN** it doesn't list Toggle Agent Steps

### Requirement: The working row in a step group
While a working turn's newest thing is a run of steps, the working row SHALL be that run's summary line, above its steps, with a spinner, and the conversation SHALL NOT also end with it. While a request in that run is pending, its summary line SHALL read `Waiting for approval`, not shimmering.

#### Scenario: Above the running step
- **WHEN** the agent reports tool call `Read main.rs` as in progress
- **THEN** the row `Working…` shows above the line of `Read main.rs`, both shimmering, and nothing follows that line

#### Scenario: While the reply streams
- **WHEN** the agent ran two tool calls and is streaming its message
- **THEN** the group's summary line reads `Took 2 steps`, and the conversation ends with the row `Working…`

#### Scenario: Waiting for approval
- **WHEN** the agent asks permission for a call of the running group
- **THEN** the group's summary line reads `Waiting for approval`, and it reads `Working…` again once the request is answered and the turn goes on

### Requirement: A tool call line's trailing parts
A tool call line's summary and its sign that it opens SHALL follow its title, and SHALL show only while the pointer is over the line or its call shows in the zone's sheet; a failed line's summary SHALL always show. The title SHALL be cut the same whether they show or not.

#### Scenario: Under the pointer
- **WHEN** a tool call holds a file change with 12 added and 3 removed lines, and the pointer rests on its line
- **THEN** its line shows `+12 −3` just after its title, and that it opens in a sheet

#### Scenario: Away from the pointer
- **WHEN** the pointer leaves that line, and no sheet shows its call
- **THEN** the line shows its icon and title alone, the title cut as before

#### Scenario: Its call in the sheet
- **WHEN** that call's sheet is open and the pointer is elsewhere
- **THEN** its line shows `+12 −3`

#### Scenario: A failed command
- **WHEN** a tool call's command output ends with exit status 1, the call completes, and the pointer is elsewhere
- **THEN** its line shows `exit 1`, in the destructive colour

### Requirement: A sheet opens at its start
A tool call's, a relayed text's or a compaction's sheet SHALL open scrolled to its start, however it was opened, and showing another call's sheet in its place SHALL start that one at its start too. While there is more below the view, the sheet SHALL show its scroll button. Output that arrives SHALL NOT move the view until the user has scrolled the sheet to its end.

#### Scenario: A long file change
- **WHEN** a tool call holds a file change of 400 lines and the user presses its line
- **THEN** the sheet shows the change's header and first lines, and the scroll button

#### Scenario: Stepping keeps the start
- **WHEN** a sheet scrolled to its end shows the third call, and the user runs Previous Tool Call
- **THEN** the sheet shows the second call from its start

#### Scenario: Opened while running
- **WHEN** the user opens a running `execute` call's sheet and its command prints more lines than the sheet holds
- **THEN** the sheet still shows the output's first lines, and its scroll button

## MODIFIED Requirements

### Requirement: The working row
While an agent zone's turn is working, its conversation SHALL show a muted status row that isn't an entry and isn't copied: `Working…`, and `Stopping…` while a cancel is under way. It SHALL end the conversation, unless it is a step group's summary line (requirement "The working row in a step group"). The row SHALL NOT end the conversation while the turn waits on a permission, and SHALL go when the turn ends or fails. Its text SHALL shimmer while it shows.

#### Scenario: Before the first chunk
- **WHEN** the user sends `hi` and the agent hasn't answered yet
- **THEN** the conversation ends with the row `Working…`

#### Scenario: A tool call in progress
- **WHEN** the agent reports tool call `Read main.rs` as in progress
- **THEN** the row still reads `Working…`, as the summary line above `Read main.rs`, and the line of `Read main.rs` shimmers

#### Scenario: Waiting on a permission
- **WHEN** the agent asks permission during the turn
- **THEN** the conversation ends with the permission row and no working row, and the working row comes back once the request is answered and the turn goes on

#### Scenario: Stopping
- **WHEN** the user stops a working turn and the agent hasn't answered the cancel yet
- **THEN** the row reads `Stopping…`

#### Scenario: Gone at the end
- **WHEN** the agent ends the turn
- **THEN** the conversation has no working row, and no summary line reads `Working…`

### Requirement: Tool call rows
A tool call SHALL be one line: an icon for its kind, its title cut to one line, and a summary, with no border or status badge. A title holding line breaks SHALL read as one line, each run of breaks a space. The summary SHALL give the lines added and removed over the call's file changes, and the exit status or signal of its last command output that has one. An update SHALL change the line in place. A line whose call has a detail SHALL show that it opens a sheet.

#### Scenario: Updated in place
- **WHEN** the agent reports tool call `call_1` titled `Read main.rs` as pending, then as completed
- **THEN** the conversation has one line for `call_1`, which shows completed

#### Scenario: A diff's summary
- **WHEN** a tool call holds a file change with 12 added and 3 removed lines, and the pointer rests on its line
- **THEN** its line shows `+12 −3`, and that it opens in a sheet

#### Scenario: A command's exit
- **WHEN** a tool call's command output ends with exit status 1 and the call completes
- **THEN** its line shows `exit 1`, in the destructive colour

#### Scenario: Nothing to open
- **WHEN** a tool call has no content, no locations, no raw input or result, and a title of one line
- **THEN** its line shows no sign that it opens, even under the pointer

#### Scenario: A command of several lines
- **WHEN** the agent reports an `execute` tool call whose title is an 11-line command holding a here-string
- **THEN** its line is one line high, showing the command's lines joined by spaces and cut with an ellipsis at the line's width, and it opens in a sheet

### Requirement: Command output in the conversation
Command output SHALL be shown as a block in the terminal's font family, labelled with its command line when there is one, with its exit status or signal once known, in its tool call's sheet. While the sheet shows it and its content is at its end, new output SHALL stay in view as it arrives.

#### Scenario: Output as it arrives
- **WHEN** a running `execute` call's sheet is open, the user has scrolled it to its end, and its command prints more lines than the sheet holds
- **THEN** the latest line stays in view

#### Scenario: A failed command
- **WHEN** a command's output ends with exit status 2 and the user opens its tool call's sheet
- **THEN** its block shows the exit status 2

### Requirement: A tool call's sheet
A tool call's sheet SHALL be the zone's sheet, titled with the call's title, described by its summary or kind, holding the call's whole detail with nothing cut. Escape, its close button or a press outside it SHALL close it, focus going back where it was.

#### Scenario: A long file change
- **WHEN** a tool call holds a file change of 400 lines and the user presses its line
- **THEN** a sheet titled with the call's title shows the change from its first line, all 400 lines reachable by scrolling, and the conversation is unchanged

#### Scenario: Closed with escape
- **WHEN** a tool call's sheet is open and the user presses escape
- **THEN** the sheet closes, and keyboard focus is back where it was before it opened
