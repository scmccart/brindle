## ADDED Requirements

### Requirement: Enter while a prompt waits for its answer
Enter while an earlier prompt waits for the server's answer, its uploads included, SHALL be remembered: the text stays in the input as on its way, with no reason shown. Once the earlier prompt is accepted, the text and attachments the input held besides it at that enter SHALL be sent, or run as a command, or kept with the reason, as an enter then would. Anything typed, pasted, or attached later SHALL stay for the next prompt. More enters SHALL change nothing.

#### Scenario: Queued behind the turn
- **WHEN** the user sends `one`, its turn starts, and they type `two` and press enter before the server accepts `one`
- **THEN** `two` stays in the input with no reason shown, and once `one` is accepted the input is empty and `two` is shown as queued

#### Scenario: Enter twice
- **WHEN** the user types `one` and presses enter twice before the server accepts it
- **THEN** the agent receives `one` once, and nothing is queued

#### Scenario: Typed after the enter
- **WHEN** `one` waits for its answer, and the user types `two`, presses enter, types ` three`, and presses enter again
- **THEN** once `one` is accepted `two` is sent, and once `two` is accepted the input holds ` three`, which isn't sent

#### Scenario: Attached after the enter
- **WHEN** `one` waits for its answer, and the user attaches `a.rs`, types `two`, presses enter, and attaches `b.rs`
- **THEN** `two` goes with `a.rs` alone, and `b.rs` stays in the input's row

#### Scenario: The slot is taken
- **WHEN** a turn runs, `one` is sent to the queue, and the user types `two` and presses enter before `one` is accepted
- **THEN** once `one` is queued, `two` stays in the input, and the reason says a prompt is already queued

#### Scenario: Two prompts with uploads
- **WHEN** the image of `one` is uploading, and the user attaches a second image, types `two`, and presses enter
- **THEN** the second image is uploaded only after `one` is accepted, and each prompt goes with its own image

#### Scenario: A command
- **WHEN** `one` waits for its answer, and the user types `/exit` and presses enter
- **THEN** the zone stays open until `one` is accepted, then closes as `/exit` closes it

### Requirement: When a remembered enter is forgotten
An enter remembered while an earlier prompt waits SHALL be forgotten, sending nothing and leaving the input as it is, when that prompt is refused or its send stops, when the link drops before its answer, when the agent stops taking prompts, and when the user empties the input of all but the earlier prompt. When the earlier prompt is held again for a login or an agent that isn't ready, the enter SHALL be forgotten too, and the reason SHALL say that a prompt is already queued.

#### Scenario: Refused
- **WHEN** the user sends `one`, types ` two`, and presses enter, and the server refuses `one`
- **THEN** the input holds `one two` with the refusal's reason, and the agent receives neither

#### Scenario: The link drops
- **WHEN** `two` is remembered behind `one`, the link drops before the answer, and the reconnect shows that `one` was taken
- **THEN** the input holds `two`, which isn't sent until the user presses enter

#### Scenario: Emptied
- **WHEN** `two` is remembered behind `one`, and the user deletes `two` before `one` is accepted
- **THEN** once `one` is accepted the input is empty, and `two` is never sent

#### Scenario: Held again for a login
- **WHEN** `two` is remembered behind `one`, and the server refuses `one` because the agent asked for a login meanwhile
- **THEN** `one` is sent once after the login, and `two` stays in the input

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

### Requirement: Closing an agent zone with /exit
`/exit` SHALL close its agent zone as Close Zone does: at once when the agent is neither working nor waiting for permission, else after the close confirmation, and closing SHALL end the agent session in the terminal server. It SHALL be carried out whenever the prompt input takes text, during a turn too, and after an earlier prompt's answer while one waits. Closing the tab's last zone SHALL close the tab, and the window's last tab SHALL close the window.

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
