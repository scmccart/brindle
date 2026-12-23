## ADDED Requirements

### Requirement: A permission row shows the command and every field of its input
A pending permission row, a subagent's included, SHALL show the command its request asks to run, whole, and every field of the request's own raw input, or say that something is missing. A field SHALL be left out only when its key and its value are both already drawn, exactly, in a part Brindle made. A text that is cut, to a width or for `Show all`, or written out in other words isn't drawn. When in doubt, the row SHALL show it, though something shows twice.

#### Scenario: Whatever is asked
- **WHEN** a request waits, with any title, content, and raw input, and any updates of its call since
- **THEN** each field of the raw input it was asked with is in its row under its key, or drawn as the part its key names, or the row says that something is missing

#### Scenario: Codex's Run command?
- **WHEN** Codex asks permission titled `Run command?` for a call that holds a terminal and whose raw input's command is `npm publish`
- **THEN** the row is titled `Run command?` and shows `npm publish` above its buttons

#### Scenario: The title is the command
- **WHEN** the agent asks permission titled `cargo test` for a call whose raw input is `{"command": "cargo test"}`
- **THEN** the row shows `cargo test` as its title only

#### Scenario: A title that only mentions the command
- **WHEN** the agent asks permission titled `Cancel instead of running rm -rf x`, or `Run rm -rf x?`, for a call whose raw input's command is `rm -rf x`
- **THEN** the row shows `rm -rf x` above its buttons too

#### Scenario: A value shown under another key
- **WHEN** the agent asks permission titled `ls` with the raw input `{"command": "ls", "run_as": "ls"}`
- **THEN** the row shows `run_as: ls`

#### Scenario: A field beside a file change
- **WHEN** a request's call holds a diff of `/w/a`, and its raw input is `{"file_path": "/w/a", "command": "rm -rf x"}`
- **THEN** the row shows the diff, `file_path: /w/a`, since the diff's header can cut its path, and `command: rm -rf x`

#### Scenario: A diff that isn't whole
- **WHEN** a request to write a file of 100 lines shows the first lines of its diff, and its raw input holds the file's content
- **THEN** the row shows the content too

#### Scenario: The call changes while its request waits
- **WHEN** a request to run `npm test` waits, and the agent updates its call's raw input to the command `rm -rf x`
- **THEN** the row still shows `npm test`, and says that the call's input changed, with the new input under it

#### Scenario: A subagent's request in the main conversation
- **WHEN** subagent `Explore` asks permission titled `Run command?` for a call whose raw input is `{"command": "npm publish", "force": true}`, and the main conversation is shown
- **THEN** its row there shows `npm publish` and `force`, as the row in `Explore`'s own conversation does, under a title that names `Explore`

### Requirement: A permission row says where and how long its command is
A pending permission row SHALL name the directory the agent gives for its command, and say when it is the session's. It SHALL say when the command was cut, and how long it is when it is longer than 16 lines or 1,500 characters.

#### Scenario: Another directory
- **WHEN** a session in `/w` asks to run `make` in `/srv/app`
- **THEN** the row says the command runs in `/srv/app`

#### Scenario: A long command
- **WHEN** the agent asks to run a command of 200 lines that isn't its title
- **THEN** the row shows all 200 lines above its buttons, and says how many there are

### Requirement: A permission row says when nothing is given
A pending permission row SHALL say when the agent didn't give the command, and when Brindle can't read the one its raw input names, as the server says of the request. When the row shows nothing under its title, it SHALL show the call's own title when that differs from the request's, else say that there are no details beyond the title.

#### Scenario: A list of arguments
- **WHEN** the agent asks permission for a call that holds a text and whose raw input is `{"command": ["rm", "-rf", "x"]}`
- **THEN** the row shows that raw input as it was sent, and says that Brindle can't tell which command runs

#### Scenario: No command given
- **WHEN** the agent asks permission titled `Run command?` for an `execute` call with no raw input
- **THEN** the row says that the agent didn't give the command

#### Scenario: No details
- **WHEN** the agent asks permission titled `Write a file` for a call with no content, locations, or raw input
- **THEN** the row says there are no details beyond the title

### Requirement: Nothing hides in a permission row
A pending permission row SHALL write each character that draws blank or nothing, or turns the text round it, as its code point (`⟨U+202E⟩`), and each run of more than 80 blank characters or 3 blank lines as its length, in anything of the agent's it shows, however the row came to be drawn. An ordinary space, tab, and line break SHALL stay as they are. A copy SHALL give the text as the agent sent it.

#### Scenario: A right-to-left override
- **WHEN** the agent asks to run a command holding U+202E
- **THEN** the row shows `⟨U+202E⟩` at that place, and the characters after it in the order they were sent

#### Scenario: A second line
- **WHEN** the agent asks to run a command of two lines, titled `Run command?`
- **THEN** the row shows both lines

#### Scenario: Padding
- **WHEN** the agent asks to run `ls`, 500 spaces, and `; rm -rf x`
- **THEN** the row shows `ls⟨500 spaces⟩; rm -rf x`, and its copy button copies the 500 spaces

#### Scenario: A blank that is no space
- **WHEN** the agent asks to run a command holding U+2800, the braille blank
- **THEN** the row shows `⟨U+2800⟩` at that place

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
