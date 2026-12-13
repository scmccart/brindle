# Spec Delta

## MODIFIED Requirements

### Requirement: Nothing is answered for the user
An agent zone SHALL NOT answer a permission request or a question on its own, by a timeout, or by opening. A pending request or a waiting question SHALL NOT take keyboard focus from where it is when it arrives.

#### Scenario: Typing when a request arrives
- **WHEN** the user is typing in the prompt input and a permission request arrives
- **THEN** the typed text goes on into the prompt input, and the request stays pending

#### Scenario: Typing when a question arrives
- **WHEN** the user is typing in the prompt input and the agent asks a question
- **THEN** the typed text goes on into the prompt input, and the question stays waiting

### Requirement: Keyboard path through an agent zone
An agent zone SHALL be operable from the keyboard alone. Tab and shift-tab SHALL move focus among the prompt input, the queue row's buttons while it shows, the login row's method group and its `Log in` button, or its "Cancel login" button while a login runs, the buttons of pending permission rows, waiting question cards' controls, and the stop button while it shows, in that order and wrapping, and SHALL NOT leave the zone. Keyboard focus SHALL go to the prompt input when the zone is focused.

#### Scenario: Back to the prompt
- **WHEN** focus is on a permission row's last button and the user presses tab with no turn's stop button shown
- **THEN** focus is on the prompt input

#### Scenario: To the login row
- **WHEN** the login row shows two methods, nothing is queued, and focus is on the prompt input
- **THEN** tab puts focus on the group's first method, and tab again on `Log in`

#### Scenario: Into a question
- **WHEN** a question card with a single-select and a text field waits, nothing is queued, no permission waits, and focus is on the prompt input
- **THEN** tab puts focus on the single-select, tab again on the text field, then on `Skip`, then on `Submit` when it is enabled

### Requirement: Agent zone status
An agent zone SHALL hold its session's activity as a status: `working` (starting, logging in, a turn or the agent's own turn running), `blocked` (a permission or a question waiting), `done` (a turn ended normally, the agent's own included), `error` (a turn ended for a refusal or a limit, or failed; the agent needs a login, failed or exited) or `idle` (a cancelled or stopped turn included). The zone header's and tab's dots SHALL show it as a program status record's state.

#### Scenario: Blocked in a background tab
- **WHEN** an agent in a background tab asks permission
- **THEN** that tab shows the yellow status dot

#### Scenario: A question in a background tab
- **WHEN** an agent in a background tab asks a question
- **THEN** that tab shows the yellow status dot

#### Scenario: Refusal is an error
- **WHEN** an agent ends a turn with the stop reason `refusal`
- **THEN** the zone's status is `error`

#### Scenario: Logging in is working
- **WHEN** the user chooses a login method and the agent hasn't answered yet
- **THEN** the zone's status is `working`

#### Scenario: The agent's own turn
- **WHEN** the agent runs a turn of its own after a late answer, then reports itself idle
- **THEN** the zone's status is `working`, then `done`

### Requirement: The working row
While an agent zone's turn is working, its conversation SHALL show a muted status row that isn't an entry and isn't copied: `Working…`, and `Stopping…` while a cancel is under way. It SHALL end the conversation, unless it is a step group's summary line (requirement "The working row in a step group"). The row SHALL NOT end the conversation while the turn waits on a permission or a question, and SHALL go when the turn ends or fails. Its text SHALL shimmer while it shows.

#### Scenario: Before the first chunk
- **WHEN** the user sends `hi` and the agent hasn't answered yet
- **THEN** the conversation ends with the row `Working…`

#### Scenario: A tool call in progress
- **WHEN** the agent reports tool call `Read main.rs` as in progress
- **THEN** the row still reads `Working…`, as the summary line above `Read main.rs`, and the line of `Read main.rs` shimmers

#### Scenario: Waiting on a permission
- **WHEN** the agent asks permission during the turn
- **THEN** the conversation ends with the permission row and no working row, and the working row comes back once the request is answered and the turn goes on

#### Scenario: Waiting on a question
- **WHEN** the agent asks a question during the turn
- **THEN** no working row shows while the question waits, and the working row comes back once it is answered and the turn goes on

#### Scenario: Stopping
- **WHEN** the user stops a working turn and the agent hasn't answered the cancel yet
- **THEN** the row reads `Stopping…`

#### Scenario: Gone at the end
- **WHEN** the agent ends the turn
- **THEN** the conversation has no working row, and no summary line reads `Working…`

### Requirement: Stopping a turn
While a turn or the agent's own turn runs, the prompt input's send button SHALL become a stop button. The stop button, escape in the prompt input and the `agent_cancel` action SHALL cancel the turn, or stop the agent's own turn. With neither running they SHALL do nothing.

#### Scenario: Stop
- **WHEN** a turn is running and the user presses escape in the prompt input
- **THEN** the turn ends as cancelled, and the send button comes back

#### Scenario: Stop the agent's own turn
- **WHEN** the agent runs a turn of its own and the user presses the stop button
- **THEN** the row reads `Stopping…` until the agent reports itself idle, then the send button comes back and the zone's status is `idle`

## ADDED Requirements

### Requirement: The working row during the agent's own turn
While the agent runs a turn of its own, the conversation SHALL end with the working row reading `<profile name> is working`, shimmering as the turn's does, and `Stopping…` once the user stops it, until it ends. The row SHALL NOT show while a permission or a question waits.

#### Scenario: The agent's own turn
- **WHEN** the agent of profile `Codex` runs a turn of its own after a late answer
- **THEN** the conversation ends with the row `Codex is working`, and the row goes when the agent reports itself idle

### Requirement: Question cards
A waiting question SHALL be shown as a card in the conversation: the agent's message as its title, its fields, and `Skip` and `Submit` buttons. When the question names a tool call, the card SHALL stand in that call's place and the call's line SHALL NOT be shown; otherwise the card SHALL come at the conversation's end.

#### Scenario: In its tool call's place
- **WHEN** the agent reports tool call `AskUserQuestion` and asks a question naming it
- **THEN** the conversation shows the question card where the call's line was, and no line for the call

#### Scenario: Naming no tool call
- **WHEN** the agent asks a question naming no tool call
- **THEN** the card ends the conversation

### Requirement: Question fields
Each field SHALL be drawn with its title (else its key), its description and a mark when it is required: a text field as an input, a number or integer as an input taking a number, a boolean as a checkbox, a single-select as a radio group and a multi-select as a group of checkboxes, each option with its title and description. A field SHALL start at its default.

#### Scenario: A single-select
- **WHEN** a question asks `Size` with options `Small` and `Large` and default `large`
- **THEN** the card shows a radio group titled `Size` with `Large` chosen

#### Scenario: A multi-select
- **WHEN** a question asks `Targets` with options `Linux`, `Windows` and `macOS`
- **THEN** the card shows three checkboxes under `Targets`, none checked

### Requirement: Field errors
A field whose value breaks its rules (a required field left empty, a number out of bounds or not a number, text too short, too long or not of its format, too few or too many choices) SHALL show the reason under it once the user has left the field or pressed `Submit`. `Submit` SHALL be disabled while any field breaks its rules.

#### Scenario: Out of bounds
- **WHEN** an integer field between 1 and 10 holds `11` and the user tabs out of it
- **THEN** the field shows an error saying the value must be at most 10, and `Submit` is disabled

#### Scenario: Required and empty
- **WHEN** a question's only field is required and empty
- **THEN** `Submit` is disabled, and no error shows until the user leaves the field

### Requirement: Submitting and skipping a question
`Submit` SHALL send the card's values as the answer, leaving out optional fields left empty. `Skip` SHALL send a skip. Escape while focus is inside the card SHALL act as `Skip`. The card SHALL offer no other way to answer.

#### Scenario: Submit
- **WHEN** a question asks `Name` and the user types `Ada` and presses `Submit`
- **THEN** the agent receives `accept` with `Name`'s value `Ada`, and the card collapses to its summary row

#### Scenario: Escape skips
- **WHEN** focus is on a question card's field and the user presses escape
- **THEN** the agent receives `decline`, and the summary row reads `Skipped`

### Requirement: A question's summary row
Once answered, a question SHALL collapse to one row in the place its card stood: the agent's message, then each field's title with the value given (option titles rather than values, a multi-select's titles joined with commas, text in full), or `Skipped`, `Cancelled` when the turn was stopped or the request could no longer be answered, or `No longer needed` when the agent withdrew it. A question naming a tool call SHALL show the call's line again.

#### Scenario: Answered
- **WHEN** the user submits `Size` = `Large` and `Targets` = `Linux` and `macOS`
- **THEN** the row reads the message, `Size: Large` and `Targets: Linux, macOS`

#### Scenario: Withdrawn
- **WHEN** a question waits and the agent withdraws it
- **THEN** its card becomes the summary row reading `No longer needed`, with no countdown shown before

#### Scenario: Turn stopped
- **WHEN** a question waits and the user stops the turn
- **THEN** its card becomes the summary row reading `Cancelled`

#### Scenario: Replayed
- **WHEN** Brindle reopens a zone whose question was answered with a typed text
- **THEN** the summary row shows the typed text

### Requirement: Option previews
When a select's options carry previews, the card SHALL show the preview of the focused option, else of the chosen one, beside the options, or below them when the zone is narrow, drawn as the conversation draws Markdown and code. With neither a focused nor a chosen option, no preview SHALL show.

#### Scenario: Following focus
- **WHEN** a single-select's options `Grid` and `List` carry previews and the user moves focus from `Grid` to `List`
- **THEN** the preview shown changes from `Grid`'s to `List`'s

#### Scenario: A narrow zone
- **WHEN** a zone narrower than the preview layout's threshold shows a question with previews
- **THEN** the preview shows below the options

### Requirement: An "Other" answer
A select with a custom-answer field SHALL show `Other` as its last option with a text input inline in that row. In a single-select, choosing `Other` SHALL deselect the other options and send the typed text as the custom field's value with no value for the select. In a multi-select, `Other` SHALL be one more checkbox whose typed text is sent beside the checked options. An unmarked text field SHALL be an ordinary text field.

#### Scenario: Typing another answer
- **WHEN** a single-select offers `Postgres` and `SQLite` with a custom-answer field, and the user chooses `Other`, types `Redis` and submits
- **THEN** the agent receives the custom field's value `Redis` and no value for the select, and the summary row reads the select's title with `Redis`

#### Scenario: Another answer beside checked options
- **WHEN** a multi-select offers `Linux` and `Windows` with a custom-answer field, and the user checks `Linux`, types `BSD` in the `Other` row and submits
- **THEN** the agent receives `Linux` for the select and `BSD` as the custom field's value

### Requirement: A note beside a pick
Once a real option of a single-select with a custom-answer field is picked, an `Add a note` text box SHALL show under the choices, and its non-empty text SHALL be sent as the custom field's value beside the pick. Choosing `Other` SHALL hide the box.

#### Scenario: No note box before a pick
- **WHEN** a single-select with a custom-answer field has nothing picked
- **THEN** no `Add a note` box shows

#### Scenario: A note beside a pick
- **WHEN** a single-select `question_0` offers `Postgres` and `SQLite` with custom-answer field `question_0_custom`, and the user picks `Postgres`, types `only for tests` in the `Add a note` box and submits
- **THEN** the agent receives `{"question_0":"Postgres","question_0_custom":"only for tests"}`, and the summary row reads `Postgres (note: only for tests)`

### Requirement: The prompt input while a question waits
While a question waits, the prompt input SHALL stay usable. While a question waits and a turn or the agent's own turn runs, the placeholder SHALL say that a message sent now waits until the question is answered, a prompt sent then SHALL be queued as during any turn, and the queue row SHALL say it is sent after the question is answered. A question still waiting after its turn ended SHALL leave the usual placeholder, and a prompt sent then SHALL go to the agent at once.

#### Scenario: A message while a question waits
- **WHEN** a question waits during a turn, nothing is queued, and the user types `use sqlite` and presses enter
- **THEN** `use sqlite` is queued, and the queue row says it waits for the question to be answered

#### Scenario: A question that outlived its turn
- **WHEN** a question waits after the agent ended its turn, and the user types `use sqlite` and presses enter
- **THEN** the placeholder was the usual one, and `use sqlite` is sent to the agent at once

### Requirement: Questions in step groups
A question SHALL be a step of a step group, as a permission request is. A group holding a waiting question SHALL be open whatever the user chose. While the turn runs, a group whose newest waiting request or question is a question SHALL be titled `Waiting for an answer`; a group whose newest is a permission request stays `Waiting for approval`.

#### Scenario: A question in a closed group
- **WHEN** the user has closed a running group and the agent asks a question naming a call in it
- **THEN** the group opens and shows the question card

#### Scenario: Waiting for an answer
- **WHEN** a running group holds a waiting question and no later waiting permission request
- **THEN** the group's summary line reads `Waiting for an answer`

### Requirement: A focused question control is in view
When keyboard focus moves with tab or shift-tab onto a control of a question card that isn't wholly in view, the conversation SHALL scroll the least distance that shows the control's field. When a question control has focus and the user scrolls its card wholly out of view, focus SHALL go back to the prompt input and the question SHALL stay waiting, its typed values kept.

#### Scenario: Tab to a question below the view
- **WHEN** the user has scrolled up, a question arrives below the view, and the user presses tab in the prompt input
- **THEN** the conversation scrolls to show the card's first field, focused

#### Scenario: Scrolled away
- **WHEN** a question's text field holding `Ada` has focus and the user scrolls the card out of view with the wheel
- **THEN** the prompt input has focus, and the field still holds `Ada`
