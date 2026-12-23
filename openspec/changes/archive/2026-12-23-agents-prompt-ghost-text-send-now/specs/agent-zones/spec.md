# Spec Delta

## ADDED Requirements

### Requirement: Sending the queued message now
While a queued message waits for a running turn and the zone's server can, its row SHALL show a `Send now` button before the remove button, and the `agent_send_now` action SHALL do the same. Its tooltip SHALL say whether the message goes to the agent mid-turn or the turn is stopped first. Until the agent has the message the row SHALL read `Sending…`. The button SHALL NOT show while the agent starts or for a held message.

#### Scenario: Into the running turn
- **WHEN** Claude's turn runs, `Also update the changelog` is queued, and the user presses `Send now`
- **THEN** the row goes once Claude accepts it, the conversation shows the user message `Also update the changelog`, and the turn goes on

#### Scenario: An agent that can't take it
- **WHEN** an agent without steering works, `next` is queued, and the user presses `Send now`, whose tooltip reads `Stop the turn, then send`
- **THEN** the turn stops, and `next` is then sent as a user message without another press

#### Scenario: While the agent starts
- **WHEN** a message is queued while the agent starts
- **THEN** its row shows no `Send now`

### Requirement: What the person is told about a message sent now
A refusal to send the queued message now SHALL show on the notice line, saying why, a server that can't included; a link lost before the answer SHALL NOT be shown as a refusal. The row of a message held because the agent may have it SHALL say so, in place of `not sent` and a reason.

#### Scenario: A server that can't
- **WHEN** a message waits behind a turn on a terminal server that can't send it now, and the user runs `agent_send_now`
- **THEN** the row shows no `Send now`, the message keeps waiting, and the notice line says the server can't

#### Scenario: The link drops before the answer
- **WHEN** the user presses `Send now`, and the terminal server's link drops once it has the request
- **THEN** the notice line doesn't say the message wasn't sent, and after the reconnect the zone shows the message as the server has it

#### Scenario: A message the agent may have
- **WHEN** the agent exits before answering about `next`, which was given to its running turn
- **THEN** the row shows `next` and `the agent may have received it`, without `not sent`, with send-again and discard buttons

### Requirement: Tab fills the prompt with the prediction
Tab in the prompt input while the ghost text shows SHALL fill the input with the whole prediction, its line breaks kept and its control and bidirectional-reordering characters left out, the cursor at its end, and send nothing, as one edit. Enter while the ghost text shows SHALL send nothing. Shift-tab SHALL move focus as elsewhere. Clearing the input before a prompt is sent SHALL bring the ghost text back.

#### Scenario: Fill, then send
- **WHEN** the ghost text reads `Run the tests` and the user presses tab, types ` twice`, and presses enter
- **THEN** the agent receives the prompt `Run the tests twice`

#### Scenario: Enter alone
- **WHEN** the ghost text reads `Run the tests` and the user presses enter
- **THEN** nothing is sent, and the ghost text still shows

#### Scenario: Leaving by keyboard
- **WHEN** the ghost text shows and the user presses tab twice
- **THEN** the first fills the input, and the second moves focus to the zone's next keyboard stop

### Requirement: The predicted prompt as ghost text
While no turn runs, the agent is ready, nothing is queued, being sent, or held, and the agent has predicted a next prompt, the prompt input SHALL show the prediction in place of its placeholder, as faded text on one line ending in an ellipsis when it doesn't fit, followed by a `Tab` key hint, as long as it holds no text, no composition, and no attachment. With `[agent] prompt_suggestions` off, the usual placeholder SHALL show.

#### Scenario: After a turn
- **WHEN** a turn ends, the prompt input is empty, and the agent predicts `Run the tests`
- **THEN** the input shows `Run the tests` faded with a `Tab` hint, and no button shows above it

#### Scenario: Typing replaces it
- **WHEN** the input shows that prediction and the user types `d`
- **THEN** the input holds `d` alone, and the ghost text is gone

#### Scenario: A draft
- **WHEN** the prompt input holds `draft` and the agent predicts `Run the tests`
- **THEN** the input still shows `draft` and no prediction

#### Scenario: While a turn runs
- **WHEN** the session holds a prediction and a turn is working
- **THEN** no prediction shows

## MODIFIED Requirements

### Requirement: A queue of one prompt
A prompt sent during a turn, or while the agent starts, SHALL wait in the session's queue slot, shown in a row above the prompt input as queued, with a remove button. Unless sent now, it SHALL be sent when the turn ends normally (stop reason `end_turn`), or once the starting agent is ready. While a turn runs or the agent starts and the slot holds a prompt, enter SHALL keep the input's text, with the reason beside it. Nothing from the slot SHALL ever go into the prompt input.

#### Scenario: Queued during a turn
- **WHEN** a turn is running and the user types `next` and presses enter
- **THEN** the input is empty, `next` is shown as queued above it, and when the turn ends normally the conversation shows the user message `next` and the row is gone

#### Scenario: Queued while the agent starts
- **WHEN** the agent hasn't answered `session/new` and the user types `next` and presses enter
- **THEN** the input is empty, `next` is shown as queued above it, and once the agent is ready the conversation shows the user message `next` and the row is gone

#### Scenario: Remove the queued prompt
- **WHEN** `next` is queued and the user runs `agent_unqueue`, or presses the row's remove button
- **THEN** the row is gone, and `next` is never sent

#### Scenario: A third prompt
- **WHEN** a turn is running, `next` is queued, and the user types `third` and presses enter
- **THEN** `third` stays in the input, the reason says a prompt is already queued, and `next` stays queued

### Requirement: No prompt input in a subagent's conversation
While a zone shows a subagent's conversation, the prompt input SHALL be hidden, the predicted prompt with it, and focus SHALL go to the conversation. A permission request in the shown subagent's conversation SHALL be answered there as in the main conversation.

#### Scenario: Hidden
- **WHEN** the zone shows subagent `Explore`'s conversation
- **THEN** no prompt input shows, the git row is the dock's last row when it shows and the breadcrumb's row otherwise, and the conversation has focus

#### Scenario: No predicted prompt
- **WHEN** the agent predicted the prompt `Run the tests` and the zone shows subagent `Explore`'s conversation
- **THEN** no prediction shows, and it shows again once the main conversation is shown

#### Scenario: A subagent's request
- **WHEN** subagent `Explore`'s conversation is shown and holds a pending permission request
- **THEN** the request's options show in its place in the conversation, and choosing one answers it

### Requirement: The directory is the breadcrumb's current item
While the zone shows its main conversation, the directory SHALL be the breadcrumb's current page: in the foreground colour, not a link, with no separator after it. The breadcrumb's row SHALL be present in every phase, directly above the git row when that shows, else directly above the prompt input when it shows, and below the plans, the alert and the login row when they show, and SHALL NOT scroll with the conversation.

#### Scenario: The only item
- **WHEN** an agent zone shows its main conversation
- **THEN** the breadcrumb holds one item, the directory, drawn as the current page, with no separator and nothing to press

#### Scenario: Below a suggestion
- **WHEN** the agent predicts a prompt, in a directory that isn't in a git repository
- **THEN** the breadcrumb's row is directly above the prompt input, which shows the prediction

#### Scenario: Above the git row
- **WHEN** the agent predicts a prompt and the zone's directory is in a repository on `main`
- **THEN** the dock's rows read, from the top, the breadcrumb's row, the git row and the prompt input

#### Scenario: A long conversation
- **WHEN** the conversation is scrolled up by several pages
- **THEN** the breadcrumb and the git row are still above the prompt input, in the same place

### Requirement: Indenting list items in the prompt input
Tab on a list item of the prompt input SHALL nest it under the item above it at its level, indenting it to the column where that item's text starts; with a selection, each list item it touches SHALL nest. Tab on a list's first item SHALL change nothing. Shift-tab on a nested item SHALL outdent it to its parent's indentation. Tab on a line that isn't a list item (with no ghost text showing), and shift-tab on an item that isn't nested, SHALL move focus as they do elsewhere.

#### Scenario: Nesting a bullet
- **WHEN** the input holds `- a\n- b` with the cursor in `b` and the user presses tab
- **THEN** the input holds `- a\n  - b`, and focus stays in the input

#### Scenario: Outdenting
- **WHEN** the input holds `- a\n  - b` with the cursor in `b` and the user presses shift-tab
- **THEN** the input holds `- a\n- b`

#### Scenario: Shift-tab leaves from the top level
- **WHEN** the input holds `- a` with the cursor in it and the user presses shift-tab
- **THEN** focus moves to the zone's previous keyboard stop, and the text is unchanged

#### Scenario: Tab leaves from a line that isn't an item
- **WHEN** the input holds `fix the build` and the user presses tab
- **THEN** focus moves to the zone's next keyboard stop

### Requirement: When /clear is available
`/clear` SHALL be listed and carried out only while the prompt input takes text, the zone's terminal server can clear a conversation, no clear is under way, and no message is with the running turn's agent waiting for its answer. Otherwise a typed `/clear` SHALL be refused with the reason beside the prompt input, the text kept, and SHALL NOT be sent to the agent.

#### Scenario: A server that can't clear
- **WHEN** the zone's terminal server is a build that can't clear a conversation, and the user types `/clear` and presses enter
- **THEN** the agent receives nothing, the text stays, and the prompt input says the server can't clear a conversation

#### Scenario: Twice
- **WHEN** the user sends `/clear` and sends it again before the new conversation is ready
- **THEN** the second is refused with the reason that a clear is under way

#### Scenario: A message with the agent
- **WHEN** `next` was given to the running turn, the agent hasn't answered about it, and the user types `/clear` and presses enter
- **THEN** the text stays, the prompt input says the queued message is with the agent, and the conversation goes on

### Requirement: A failure record's actions are keyboard stops
The action buttons of a failure record SHALL be on the zone's keyboard path, after the buttons of pending permission rows and before the stop button, in the agent's order.

#### Scenario: To a failure's actions
- **WHEN** the newest failure record offers `Retry`, no turn runs, nothing is queued, no permission waits, no predicted prompt shows, and focus is on the prompt input
- **THEN** tab puts focus on `Retry`

### Requirement: A failure record's actions
While no turn runs and the agent is ready, the conversation's newest failure record SHALL show a button per action it offers, in the agent's order: `Retry` asks the server to send the failed turn's prompt again, not a message given to that turn while it ran, and `New conversation` does what the zone's New conversation button does. A login action, an older record and any record while a turn runs SHALL show no button. A refused retry SHALL show its reason on the notice line.

#### Scenario: Retry
- **WHEN** a turn failed with a record offering `retry` and the user presses `Retry`
- **THEN** the conversation shows the failed turn's prompt again as a new user message, and the turn works

#### Scenario: Retry after a message given to the turn
- **WHEN** the turn of `implement the parser` took `also update the changelog` while it ran, then failed with a record offering `retry`, and the user presses `Retry`
- **THEN** the agent receives `implement the parser` again, and not the changelog message

#### Scenario: An older record
- **WHEN** two failure records offering `retry` are in the conversation
- **THEN** only the newer shows `Retry`

#### Scenario: Login isn't offered
- **WHEN** a record offers `login` and `retry`
- **THEN** its alert shows `Retry` alone

## REMOVED Requirements

### Requirement: The predicted prompt in the prompt input
**Reason**: The prediction is ghost text in the input, not a button above it; see "The predicted prompt as ghost text".
**Migration**: Tab, then enter, sends what a press on the button sent.

### Requirement: The predicted prompt's button is a keyboard stop
**Reason**: The button is gone; the prediction is ghost text in the prompt input.
**Migration**: Tab fills the prompt input with the prediction, and enter then sends it.
