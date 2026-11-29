## MODIFIED Requirements

### Requirement: Tool call rows
A tool call SHALL be shown as a row whose line holds an icon for its kind, its title cut to one line, a summary of its content, and its status (pending, in progress, completed or failed). A title holding line breaks SHALL read as one line, each run of breaks shown as a space, and the row SHALL be one line high whatever the title. The summary SHALL give the lines added and removed over the call's file changes, and the exit status or signal of its last command output that has one. An update to the call SHALL change that row in place. A row whose tool call has a detail SHALL show that it can be opened, and whether it is open.

#### Scenario: Updated in place
- **WHEN** the agent reports tool call `call_1` titled `Read main.rs` as pending, then as completed
- **THEN** the conversation has one line for `call_1`, which shows completed

#### Scenario: A diff's summary
- **WHEN** a tool call holds a file change with 12 added and 3 removed lines
- **THEN** its row's line shows `+12 −3`, and that the row can be opened

#### Scenario: A command's exit
- **WHEN** a tool call's command output ends with exit status 1
- **THEN** its row's line shows `exit 1`

#### Scenario: Nothing to open
- **WHEN** a tool call has no content, no locations, no raw input or result, and a title of one line
- **THEN** its row is one line with no sign that it opens

#### Scenario: A command of several lines
- **WHEN** the agent reports an `execute` tool call whose title is an 11-line command holding a here-string
- **THEN** its row is one line high, showing the command's lines joined by spaces and cut with an ellipsis at the row's width, and the row can be opened

### Requirement: Permission rows
A permission request SHALL be shown as a row with its title and one button per option the agent offers, labelled with the option's name, reject options before allow options, each group in the agent's order. While the request is pending, the detail of the tool call it names SHALL be shown with it, above its buttons, whatever the settings, and SHALL NOT be shown a second time in that tool call's own row. Choosing an option SHALL send it as the answer. Once answered, the row SHALL show the chosen option, or that the request was cancelled, and offer no buttons and no detail, and the tool call's own row SHALL again be open or closed as the settings and the user leave it.

#### Scenario: Reject from the keyboard
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`, the prompt input has focus, nothing is queued, and the user presses tab and then enter
- **THEN** the agent receives `Reject`, and the row says `Reject` was chosen

#### Scenario: Allow from the keyboard
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`, the prompt input has focus, nothing is queued, and the user presses tab twice and then enter
- **THEN** the agent receives `Allow once`, and the row says `Allow once` was chosen

#### Scenario: Rejects come first
- **WHEN** the agent asks permission with options `Always allow`, `Allow once` and `Reject`, in that order
- **THEN** the row's buttons read `Reject`, `Always allow`, `Allow once`, in that order

#### Scenario: Reject with the pointer
- **WHEN** a permission row is pending and the user clicks `Reject`
- **THEN** the agent receives `Reject`, and the row says so

#### Scenario: Cancelled by stopping the turn
- **WHEN** a permission row is pending and the user stops the turn
- **THEN** the row says the request was cancelled and offers no buttons

#### Scenario: The edit is shown before it is allowed
- **WHEN** the agent asks permission for a tool call that holds a file change of `/p/main.rs`
- **THEN** the permission row shows that file change's lines above its buttons, and the tool call's own row shows its line alone

#### Scenario: Shown even when rows start closed
- **WHEN** the config sets no `tool_details` and the agent asks permission for a tool call that holds a file change
- **THEN** the permission row shows the file change above its buttons

#### Scenario: After the answer
- **WHEN** the user allows that request and the tool call goes on running, with the default settings
- **THEN** the permission row shows the chosen option alone, and the tool call's own row shows its line alone, with the file change shown when the user opens it

#### Scenario: After the answer, with rows open while they run
- **WHEN** the config sets `tool_details = "open"`, and the user allows that request and the tool call goes on running
- **THEN** the permission row shows the chosen option alone, and the file change shows in the tool call's own row again

#### Scenario: A request naming no tool call
- **WHEN** the agent asks permission without naming a tool call
- **THEN** the row shows its title and buttons alone

#### Scenario: Inside the dangerous row
- **WHEN** the agent asks permission for a tool call that holds a file change, in any built-in theme
- **THEN** the file change shows inside the row's destructive border, its added and removed lines on their own colours

#### Scenario: A long turn before the request
- **WHEN** Brindle restores an agent zone whose session waits on a permission request for a tool call with a file change, and more than a page of entries came between the tool call and the request
- **THEN** the permission row shows the file change above its buttons, without the user scrolling up

### Requirement: Tool call details
An open tool call row SHALL show its detail below its line: the whole title, when it has more than one line, in the code font and labelled `command` for an `execute` call and `title` otherwise; then the tool call's content items in the agent's order; then its locations as paths with their lines. Raw input and raw result SHALL be shown, as text, only when the tool call has no content items. A text item SHALL be rendered as agent messages are, except in a review row. Where content was left out, the detail SHALL say how much.

#### Scenario: Raw input as the fallback
- **WHEN** a tool call has no content and a raw input holding a patch as text
- **THEN** its open row shows that text

#### Scenario: Raw input hidden beside content
- **WHEN** a tool call has a file change and a raw input
- **THEN** its open row shows the file change and not the raw input

#### Scenario: A cut diff says so
- **WHEN** a file change kept its first lines and counts 400 more
- **THEN** its detail ends with a line saying 400 more lines aren't shown

#### Scenario: The whole command
- **WHEN** the user opens the row of an `execute` tool call whose title is an 11-line command and whose content is a command output with no command line
- **THEN** the detail shows the 11 lines as the agent sent them, labelled `command`, above the output

### Requirement: Tool call rows open while they run
A tool call row that has a detail SHALL start closed, and SHALL stay closed while its tool call runs and once it finishes, unless the `[agent]` settings say otherwise: `tool_details = "open"` SHALL open it while its tool call is running, and `tool_details_when_done = "open"` once it has finished. A tool call is running while its status is pending or in progress and its turn is running; it has finished once it is completed or failed, or its turn has ended. A row the user opened or closed by hand SHALL NOT be changed by this. That rows start closed is the user's decision (`agents-zone-review-fixes`).

#### Scenario: Closed while it runs
- **WHEN** the agent reports a tool call with a file change as in progress, and later as completed, with the default settings
- **THEN** its row shows its line alone while in progress and once completed

#### Scenario: Open, then closed
- **WHEN** the config sets `tool_details = "open"`, and the agent reports a tool call with a file change as in progress, and later as completed
- **THEN** its row is open while in progress and closed once completed

#### Scenario: A call that arrives finished
- **WHEN** the agent reports a tool call with a file change that is already completed
- **THEN** its row is closed

#### Scenario: The turn ends first
- **WHEN** the config sets `tool_details = "open"`, and a tool call is still in progress when its turn is stopped
- **THEN** its row closes

#### Scenario: Opened by hand stays open
- **WHEN** the user opens a running tool call's row, and the tool call then completes
- **THEN** the row is still open

#### Scenario: A restored conversation
- **WHEN** Brindle is launched and restores an agent zone whose earlier turns hold finished tool calls
- **THEN** those rows are closed

#### Scenario: Earlier messages fetched
- **WHEN** the user scrolls an agent zone up and earlier entries holding finished tool calls with file changes are fetched
- **THEN** those rows are closed, and no notification appears

## ADDED Requirements

### Requirement: Review rows
A `think` tool call whose raw result or raw input is a JSON object holding a `review` object with a `status` string SHALL be shown as a review row: a shield icon, and on its line the review's status in words followed by its risk level when it has one. The raw result's review SHALL win over the raw input's. Its text items SHALL show in its detail as plain text with their line breaks, labelled `review`. Any other `think` tool call SHALL stay an ordinary tool row.

#### Scenario: An approved review
- **WHEN** the agent reports a `think` tool call `Guardian Review` whose raw input's review is in progress, then completes it with a raw result whose review is `approved` with risk level `low`
- **THEN** its row shows the shield icon and `approved · risk low` on its line, and `done`

#### Scenario: In review
- **WHEN** the agent reports that `think` tool call in progress, its raw input's review `inProgress` with no risk level
- **THEN** its line shows `in review`

#### Scenario: Aborted
- **WHEN** a cancel aborts that review: the agent fails the tool call with no raw input and a raw result whose review is `aborted`
- **THEN** its row keeps the shield icon, shows `aborted` on its line, and `failed`

#### Scenario: The report keeps its lines
- **WHEN** the user opens that review's row, its text item reading `Status: Approved`, `Action: exec …` and `Risk: low` on lines of their own
- **THEN** the detail shows those lines one under another, labelled `review`

#### Scenario: Not a review
- **WHEN** the agent reports a `think` tool call whose raw input has no `review`
- **THEN** its row shows the thinking icon and no review words
