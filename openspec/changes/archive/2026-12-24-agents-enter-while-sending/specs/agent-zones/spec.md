## ADDED Requirements

### Requirement: Enter while a prompt waits for its answer
Enter while an earlier prompt waits for the server's answer, its uploads included, SHALL be remembered: the text stays in the input as on its way, with no reason shown. Once the earlier prompt is accepted, the text and attachments the input held besides it at that enter SHALL be sent, or kept with the reason, as an enter then would. Anything added later SHALL stay for the next prompt. Another enter SHALL only say, once the earlier uploads are done, that a prompt is already queued.

#### Scenario: Queued behind the turn
- **WHEN** the user sends `one`, its turn starts, and they type `two` and press enter before the server accepts `one`
- **THEN** `two` stays in the input with no reason shown, and once `one` is accepted the input is empty and `two` is shown as queued

#### Scenario: Enter twice
- **WHEN** the user types `one` and presses enter twice before the server accepts it
- **THEN** the agent receives `one` once, and nothing is queued

#### Scenario: Typed after the enter
- **WHEN** `one` waits for its answer, and the user types `two`, presses enter, types ` three`, and presses enter again
- **THEN** the reason says a prompt is already queued, once `one` is accepted `two` is sent, and once `two` is accepted the input holds ` three`, which isn't sent

#### Scenario: Attached after the enter
- **WHEN** `one` waits for its answer, and the user attaches `a.rs`, types `two`, presses enter, and attaches `b.rs`
- **THEN** `two` goes with `a.rs` alone, and `b.rs` stays in the input's row

#### Scenario: The slot is taken
- **WHEN** a turn runs, `one` is sent to the queue, and the user types `two` and presses enter before `one` is accepted
- **THEN** once `one` is queued, `two` stays in the input, and the reason says a prompt is already queued

#### Scenario: Two prompts with uploads
- **WHEN** the image of `one` is uploading, and the user attaches a second image, types `two`, and presses enter
- **THEN** the second image is uploaded only after `one` is accepted, and each prompt goes with its own image

### Requirement: A command while a prompt waits for its answer
A Brindle command that is all the prompt input holds SHALL be carried out at once while an earlier prompt waits for its answer, whichever way enter is pressed. One entered behind the earlier prompt's text SHALL be remembered as any text is, and SHALL be carried out as a command once the earlier prompt is accepted, taking only its own text out of the input.

#### Scenario: Alone in the input
- **WHEN** the first prompt of `brindle agent Agent -p hi` waits for its answer, and the user types `/exit` and presses enter, with the command list open or closed
- **THEN** the close confirmation opens without waiting for the answer

#### Scenario: Behind the prompt's text
- **WHEN** the user sends `one`, and types `/exit` behind it and presses enter before the server accepts `one`
- **THEN** nothing happens until `one` is accepted, then `/exit` closes the zone, after the confirmation while the turn runs

### Requirement: When a remembered enter is forgotten
An enter remembered while an earlier prompt waits SHALL be forgotten, sending nothing and leaving the input as it is, when that prompt is refused or its send stops, when the link drops before its answer, and when the agent stops taking prompts. When the earlier prompt is held again for a login or an agent that isn't ready, the enter SHALL be forgotten too, and the reason SHALL say that a prompt is already queued.

#### Scenario: Refused
- **WHEN** the user sends `one`, types ` two`, and presses enter, and the server refuses `one`
- **THEN** the input holds `one two` with the refusal's reason, and the agent receives neither

#### Scenario: The link drops
- **WHEN** `two` is remembered behind `one`, the link drops before the answer, and the reconnect shows that `one` was taken
- **THEN** the input holds `two`, which isn't sent until the user presses enter

#### Scenario: Held again for a login
- **WHEN** `two` is remembered behind `one`, and the server refuses `one` because the agent asked for a login meanwhile
- **THEN** `one` is sent once after the login, and `two` stays in the input

### Requirement: Changing what a remembered enter covers
A remembered enter SHALL hold only while what was entered is still in the prompt input. An edit inside its text (deleting, typing in it, or typing over it) SHALL take the enter back, and so SHALL removing one of its attachments or markers; what is left SHALL stay until the next enter. Text typed or pasted before or after it, an attachment added since, and a change to the earlier prompt's text or attachments SHALL NOT take it back.

#### Scenario: Edited
- **WHEN** `two` is remembered behind `one`, and the user presses backspace before `one` is accepted
- **THEN** once `one` is accepted the input holds `tw`, which isn't sent until the user presses enter

#### Scenario: Deleted
- **WHEN** `two` is remembered behind `one`, the user corrects a letter of `one`, and then deletes `two`
- **THEN** `two` is never sent

#### Scenario: An attachment removed
- **WHEN** `two` is remembered with `secret.rs` attached, and the user presses the remove mark of `secret.rs` before `one` is accepted, during its uploads too
- **THEN** once `one` is accepted the input holds `two`, and the agent receives neither `two` nor `secret.rs`

### Requirement: Escape with a remembered enter
Escape in the prompt input, the stop button, and `agent_cancel` SHALL forget a remembered enter, its text staying in the input, and in the same press SHALL do what they do without one: stop the earlier prompt's uploads, else stop the running turn. Escape with a command list or a file list open SHALL only close the list.

#### Scenario: Nothing to stop
- **WHEN** `one` waits for its answer with no turn running, `two` is remembered, and the user presses escape
- **THEN** once `one` is accepted the input holds `two`, which isn't sent

#### Scenario: During uploads
- **WHEN** the image of `one` is uploading, `two` is remembered, and the user presses escape
- **THEN** the agent receives neither, and both texts and the image are in the input

#### Scenario: During the turn
- **WHEN** the turn of `one` runs before `one` is accepted, `two` is remembered, and the user presses escape
- **THEN** the turn is stopped, and `two` stays in the input, unsent

## MODIFIED Requirements

### Requirement: Stopping a turn
While a turn or the agent's own turn runs, the prompt input's send button SHALL become a stop button. The stop button, escape in the prompt input and the `agent_cancel` action SHALL cancel the turn, or stop the agent's own turn. With neither running they SHALL do nothing but stop a send's uploads and forget a remembered enter (see "Escape with a remembered enter").

#### Scenario: Stop
- **WHEN** a turn is running and the user presses escape in the prompt input
- **THEN** the turn ends as cancelled, and the send button comes back

#### Scenario: Stop the agent's own turn
- **WHEN** the agent runs a turn of its own and the user presses the stop button
- **THEN** the row reads `Stopping…` until the agent reports itself idle, then the send button comes back and the zone's status is `idle`

### Requirement: Sending attachments shows progress and can be stopped
While a prompt's attachments are being sent to the server, the prompt input SHALL show that it is sending and how much has been sent, and SHALL start no second send before the prompt is accepted. Escape, or the prompt input's stop button, SHALL stop the send: nothing reaches the agent, the server keeps nothing of it, and the text and the attachments stay in the prompt input.

#### Scenario: Progress
- **WHEN** the user sends a prompt with a 5 MiB image over a slow connection
- **THEN** the prompt input shows it is sending, with the amount sent growing, and then the user message appears

#### Scenario: Stopped
- **WHEN** the user presses escape while the image is half sent
- **THEN** the send stops, the agent receives nothing, and the text and the image are still in the prompt input

### Requirement: Closing an agent mid-turn asks first
Closing an agent zone, or a tab holding one, whose agent's status is `working` or `blocked`, or whose prompt waits for the server's answer, its uploads included, SHALL first ask in a dialog naming each such agent and what it is doing, with Close and Cancel buttons, Cancel focused. An agent logging in SHALL NOT count. Close SHALL close it; Cancel, escape and a press on the backdrop SHALL leave everything as it was. Otherwise closing SHALL end the agent at once. Quitting Brindle SHALL NOT ask.

#### Scenario: Close a working agent
- **WHEN** an agent zone's turn is running and the user presses ctrl-shift-x
- **THEN** a dialog asks whether to close the working agent, with Cancel focused, and the turn goes on

#### Scenario: Close while a prompt uploads
- **WHEN** a prompt's image is uploading and the user presses ctrl-shift-x
- **THEN** the same dialog asks, and the upload goes on

#### Scenario: Confirmed from the keyboard
- **WHEN** the dialog is open and the user presses tab and then enter
- **THEN** the zone closes, and its agent ends

#### Scenario: Cancelled
- **WHEN** the dialog is open and the user presses enter or escape
- **THEN** the dialog closes, the zone stays open with focus in its prompt input, and the turn goes on

#### Scenario: Close Tab with one busy agent
- **WHEN** a tab has two agent zones, one waiting on a permission request and one idle, and the user presses ctrl-shift-w
- **THEN** the dialog names the agent waiting for permission, and confirming closes the tab and ends both agents

#### Scenario: Idle agent
- **WHEN** an agent zone's last turn has ended and the user closes the zone
- **THEN** the zone closes at once, and its agent ends

#### Scenario: Quit never asks
- **WHEN** an agent's turn is running and the user presses ctrl-shift-q
- **THEN** Brindle quits without asking, and the agent session is listed as detached

#### Scenario: Logging in doesn't ask
- **WHEN** an agent zone's agent is logging in and the user closes the zone
- **THEN** the zone closes at once, and its agent ends

### Requirement: Closing an agent zone with /exit
`/exit` SHALL close its agent zone as Close Zone does: at once, or after the close confirmation where Close Zone asks (see "Closing an agent mid-turn asks first"), and closing SHALL end the agent session in the terminal server. It SHALL be carried out whenever the prompt input takes text, during a turn too. Closing the tab's last zone SHALL close the tab, and the window's last tab SHALL close the window.

#### Scenario: An idle agent
- **WHEN** an agent zone's turn has ended and the user sends `/exit`
- **THEN** the zone closes at once and no session is listed for it, and its agent process ends as "A shared process stays warm after its last session" says: within about a minute when no other zone uses it

#### Scenario: A working agent asks first
- **WHEN** an agent zone's turn is running and the user sends `/exit`
- **THEN** the close confirmation names the working agent with Cancel focused, the prompt input is empty, and the turn goes on

#### Scenario: Cancelled
- **WHEN** that confirmation is open and the user presses escape
- **THEN** the zone stays open with focus in its empty prompt input, and the turn goes on

#### Scenario: Confirmed
- **WHEN** that confirmation is open and the user presses tab and then enter
- **THEN** the zone closes, and its agent session ends

#### Scenario: One of two zones
- **WHEN** a tab has a terminal zone and an agent zone, and the user sends `/exit` in the idle agent zone
- **THEN** the agent zone closes, the terminal zone fills the tab and has focus, and the tab stays

#### Scenario: The tab's only zone
- **WHEN** the window has two tabs, the first an idle agent zone alone, and the user sends `/exit` in it
- **THEN** that tab closes, and the other tab is active

#### Scenario: The window's only tab
- **WHEN** an idle agent zone is the only zone of a window's only tab and the user sends `/exit`
- **THEN** the window closes, and when it was Brindle's last window Brindle quits, its agent session ended rather than kept for the next launch

### Requirement: /clear asks first while the agent works
While the agent is working or waiting for permission, or a prompt waits for the server's answer, its uploads included, `/clear` SHALL ask for confirmation, naming the agent, with Cancel focused, before anything is sent. Confirming SHALL stop the turn, or the uploads of a prompt the server doesn't have yet, whose attachments stay in the input, and then clear; cancelling SHALL leave the turn or the prompt going and focus in the empty prompt input.

#### Scenario: A working agent
- **WHEN** an agent zone's turn is running and the user sends `/clear`
- **THEN** a confirmation asks to clear the conversation with Cancel focused, the prompt input is empty, and the turn goes on

#### Scenario: Cancelled
- **WHEN** that confirmation is open and the user presses escape
- **THEN** the conversation and its turn are unchanged

#### Scenario: Confirmed
- **WHEN** that confirmation is open and the user presses tab and then enter
- **THEN** the turn ends cancelled, and the zone then shows the new conversation

#### Scenario: Confirmed during uploads
- **WHEN** the user replaces the text of a prompt whose image is uploading with `/clear`, and confirms
- **THEN** the upload stops, the image stays in the input's row, and that prompt never reaches the new conversation

### Requirement: Removing attachments
With the cursor at the very start of the prompt input's text and nothing selected, backspace SHALL remove the last attachment. The `agent_clear_attachments` action SHALL remove them all, and a pointer press on an item's remove mark SHALL remove that item. None SHALL remove an attachment while it is being sent. The command palette SHALL list Clear Attachments only while the active agent zone has attachments.

#### Scenario: Backspace at the start
- **WHEN** the prompt input holds two attachments and the text `hi` with the cursor before the `h`, and the user presses backspace
- **THEN** one attachment remains, and the text is still `hi`

#### Scenario: Backspace in the text
- **WHEN** the cursor is after the `h` and the user presses backspace
- **THEN** the `h` is removed, and both attachments remain

#### Scenario: Clear
- **WHEN** the user runs Clear Attachments with two attachments
- **THEN** the prompt input has none, and its text is unchanged

#### Scenario: Clear while one is sent
- **WHEN** a prompt's image is being sent, the user attached `late.rs` since, and they run Clear Attachments
- **THEN** `late.rs` goes, and the image stays
