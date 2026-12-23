## ADDED Requirements

### Requirement: A permission row says what it approves
A pending permission row, a subagent's included, SHALL show the command its request asks to run whole above its buttons, under the agent's own title, unless the title is the command, or is exactly `Run COMMAND?` with or without backticks. It SHALL name the command's directory when that isn't the session's, and SHALL say when the command was cut.

#### Scenario: Codex's Run command?
- **WHEN** Codex asks permission titled `Run command?` for a call that holds a terminal and whose raw input's command is `npm publish`
- **THEN** the row is titled `Run command?` and shows `npm publish` above its buttons

#### Scenario: The title is the command
- **WHEN** the agent asks permission titled `cargo test` for a call whose raw input's command is `cargo test`
- **THEN** the row shows `cargo test` as its title only

#### Scenario: A title that only mentions the command
- **WHEN** the agent asks permission titled `Cancel instead of running rm -rf x` for a call whose raw input's command is `rm -rf x`
- **THEN** the row shows `rm -rf x` above its buttons too

#### Scenario: Another directory
- **WHEN** a session in `/w` asks to run `make` in `/srv/app`
- **THEN** the row says the command runs in `/srv/app`

#### Scenario: A long command
- **WHEN** the agent asks to run a command of 200 lines that its title doesn't hold
- **THEN** the row shows all 200 lines above its buttons, and says how many there are

### Requirement: A permission row shows a call's other parameters
When a pending request's call has a raw input that says more than its command, its directory, and the texts its row shows, the row SHALL show what else it says, though the call's content hides the raw input in the call's sheet. A raw input that changed after the request SHALL show beside the command that was asked about. A file change's diff SHALL stand for its call's raw input.

#### Scenario: A parameter beside the command
- **WHEN** the agent asks permission titled `echo done` for a call that holds a text and whose raw input is `{"command": "echo done", "dangerouslyDisableSandbox": true}`
- **THEN** the row shows `dangerouslyDisableSandbox` and its value

#### Scenario: The call changes while its request waits
- **WHEN** a request to run `npm test` waits, and the agent updates its call's raw input to the command `rm -rf x`
- **THEN** the row still shows `npm test`, and shows `rm -rf x` as the call's input

### Requirement: A permission row says when nothing is given
When a request for a command gives none, or any other request shows nothing under its title, the pending row SHALL show the call's raw input. Without one, it SHALL show the call's own title when that differs from the request's, and SHALL say that the agent didn't give the command, or, when it shows nothing else, that there are no details beyond the title.

#### Scenario: The raw input alone
- **WHEN** the agent asks permission for an `execute` call that holds a terminal and whose raw input names no command Brindle reads
- **THEN** the row shows that raw input as it was sent above its buttons, and says that Brindle can't tell which command runs

#### Scenario: No command given
- **WHEN** the agent asks permission titled `Run command?` for an `execute` call with no raw input
- **THEN** the row says that the agent didn't give the command

#### Scenario: No details
- **WHEN** the agent asks permission titled `Write a file` for a call with no content, locations, or raw input
- **THEN** the row says there are no details beyond the title

### Requirement: Nothing hides in a permission row
A pending permission row SHALL write each invisible, direction-turning, or control character in anything it shows as its code point, such as `⟨U+202E⟩`, however the row came to be drawn. Line breaks SHALL be shown as line breaks. In its title, command, and raw input, a run of more than 80 spaces or 3 empty lines SHALL be written as its length. A copy SHALL give the text as the agent sent it.

#### Scenario: A right-to-left override
- **WHEN** the agent asks to run a command holding U+202E
- **THEN** the row shows `⟨U+202E⟩` at that place, and the characters after it in the order they were sent

#### Scenario: A second line
- **WHEN** the agent asks to run a command of two lines, titled `Run command?`
- **THEN** the row shows both lines

#### Scenario: Padding
- **WHEN** the agent asks to run `ls`, 500 spaces, and `; rm -rf x`
- **THEN** the row shows `ls⟨500 spaces⟩; rm -rf x`, and its copy button copies the 500 spaces

#### Scenario: Output that grows while the request waits
- **WHEN** the call of a pending request prints U+202E
- **THEN** the row shows `⟨U+202E⟩` in its output

## MODIFIED Requirements

### Requirement: Permission rows
A permission request SHALL be shown as a row with its title and one button per option the agent offers, labelled with the option's name, reject options before allow options, each group in the agent's order. While the request is pending, it SHALL stand in for the tool call it names: that call's line SHALL NOT be shown, and the call's detail SHALL be shown in the request, above its buttons. Choosing an option SHALL send it as the answer. Once answered, the request SHALL leave no row: the tool call's line SHALL show again, with the chosen option, or that the request was cancelled, in its description.

#### Scenario: Reject from the keyboard
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`, the prompt input has focus, nothing is queued, and the user presses tab and then enter
- **THEN** the agent receives `Reject`, and the tool call's line says `Reject` was chosen

#### Scenario: Allow from the keyboard
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`, the prompt input has focus, nothing is queued, and the user presses tab twice and then enter
- **THEN** the agent receives `Allow once`, and the tool call's line says `Allow once` was chosen

#### Scenario: Rejects come first
- **WHEN** the agent asks permission with options `Always allow`, `Allow once` and `Reject`, in that order
- **THEN** the row's buttons read `Reject`, `Always allow`, `Allow once`, in that order

#### Scenario: Reject with the pointer
- **WHEN** a permission row is pending and the user clicks `Reject`
- **THEN** the agent receives `Reject`, and the tool call's line says so

#### Scenario: Cancelled by stopping the turn
- **WHEN** a permission row is pending and the user stops the turn
- **THEN** the request offers no buttons, and the tool call's line says the request was cancelled

#### Scenario: The edit is shown before it is allowed
- **WHEN** the agent reports tool call `Edit main.rs` holding a file change of `/p/main.rs` and asks permission for it
- **THEN** the conversation shows the request with the file change's lines above its buttons, and no separate line for `Edit main.rs`

#### Scenario: Shown even when rows start closed
- **WHEN** the agent asks permission for a tool call that holds a file change, and the user never opened that call's sheet
- **THEN** the request shows the file change above its buttons

#### Scenario: After the answer
- **WHEN** the user allows that request and the tool call goes on running
- **THEN** the conversation shows the line for `Edit main.rs` with `Allow once` in its description, no row for the request, and the file change in the call's sheet when the user opens it

#### Scenario: After the answer, with rows open while they run
- **WHEN** the user opened the call's sheet with the request's `Show all`, closed it, and then allows the request
- **THEN** the conversation shows the call's line with `Allow once`, and a press on it opens the sheet with the file change

#### Scenario: A request naming no tool call
- **WHEN** the agent asks permission without naming a tool call, and the user answers `Allow once`
- **THEN** the row shows its title, that there are no details beyond it, and its buttons while pending, and once answered one line with its title and `Allow once`

#### Scenario: Inside the dangerous row
- **WHEN** the agent asks permission for a tool call that holds a file change, in any built-in theme
- **THEN** the file change shows inside the row's destructive border, its added and removed lines on their own colours

#### Scenario: A long turn before the request
- **WHEN** Brindle restores an agent zone whose session waits on a permission request for a tool call with a file change, and more than a page of entries came between the tool call and the request
- **THEN** the permission row shows the file change above its buttons, without the user scrolling up
