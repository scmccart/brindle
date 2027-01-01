# agent-zones Specification

## Purpose
Show an ACP agent's session in a zone of its own: its conversation, a prompt to talk to it, rows to answer its permission requests and follow its tool calls, its state and failures, with the lifetime terminal zones have.

## Requirements

### Requirement: Opening an agent zone
Opening an agent profile (from a shortcut, the picker, the profile menu, `brindle agent`, or as the default profile) SHALL open a tab whose zone starts an agent session of that profile in the terminal server of the profile's endpoint, running its command and arguments with its environment, in the profile's `cwd`, else a directory the window asks for (for `brindle agent`, see `command-line`). The zone SHALL show that the agent is starting until it is ready, and SHALL never wait on the window.

#### Scenario: Agent tab opens
- **WHEN** profile `Agent` sets `type = "agent"` and runs the fake ACP agent, and the user presses its ctrl-alt-N shortcut
- **THEN** the directory palette opens, and once the user presses enter on its first row a new active tab shows an agent zone that says the agent is starting, then shows an empty conversation and a prompt input with keyboard focus

#### Scenario: From the profile menu
- **WHEN** an agent profile sets `cwd = "~"` and the user opens it from the profile menu
- **THEN** its agent session starts in the home directory, and no directory palette opens

#### Scenario: Remote agent
- **WHEN** `[remotes.A8]` sets `type = "ssh"` and `host = "A8"`, an agent profile sets `remote = "A8"` and `cwd = "/srv/app"`, and the user opens it
- **THEN** the ACP agent runs on `A8` under its terminal server, in `/srv/app`, and the zone shows its conversation

#### Scenario: Agent environment
- **WHEN** an agent profile sets `env = { MODEL = "small" }`
- **THEN** the agent runs with `MODEL=small` and without the variables Brindle sets only for terminals, such as `TERM`

### Requirement: A launch's first prompt
A tab opened by `brindle agent … -p PROMPT` SHALL hand PROMPT to the terminal server as the zone's first prompt once its session is set up, whether or not the agent is ready, and SHALL send it only once; the server queues it until the agent is ready (see `agent-sessions`' "Prompts while the agent starts"), and the queue row SHALL show it as queued meanwhile. When the session is never set up (the agent session can't start, is lost, or Brindle can't show it), PROMPT SHALL be left in the prompt input as a draft, unsent. When the agent needs a login before it is ready and offers a method Brindle can run, PROMPT SHALL stay queued and SHALL be sent once the agent is ready after a login in that zone. When it offers no method Brindle can run, PROMPT SHALL be left in the prompt input as a draft, unsent, with no queue row, whether the login demand came before or after PROMPT was handed to the server; one the server had queued SHALL be taken out of its queue. When the agent fails or exits before it is ready, the queue row SHALL show PROMPT as not sent. A prompt not yet handed to the server when Brindle quits SHALL be dropped; one the server has queued SHALL be sent when the agent is ready, whether or not Brindle is attached, and restoring or attaching the session SHALL NOT send it again. PROMPT left in a prompt input that already holds text SHALL go before that text, on a line of its own.

#### Scenario: Refused with text already typed
- **WHEN** the server refuses the first prompt `launch it` after the user typed `three`
- **THEN** the prompt input holds `launch it` and `three` on two lines, the cursor where it was in `three`, with the reason beside it

#### Scenario: Sent when ready
- **WHEN** the user runs `brindle agent Agent -p hi` and the agent takes a second to become ready
- **THEN** the queue row shows `hi` as queued while the agent starts, then the conversation shows the user message `hi` once the agent is ready, the row is gone, and the agent receives it once

#### Scenario: Ready before the session is set up
- **WHEN** the user runs `brindle agent Agent -p hi`, and the agent is ready before Brindle has finished setting up the session
- **THEN** once the session is set up the conversation shows the user message `hi`, no reason is shown beside the input, and the agent receives `hi` once

#### Scenario: Not sent again after a restore
- **WHEN** a tab opened with `-p hi` sent its prompt, and the user quits and relaunches
- **THEN** the restored conversation shows `hi` once, and the agent receives no second prompt

#### Scenario: Ready live right after a replay
- **WHEN** a tab opened with `-p hi` reconnects while its agent is starting, and the agent becomes ready live just after the reconnect's replay, before the zone has shown the replay
- **THEN** the agent receives `hi` once, and the input is empty

#### Scenario: Quit while the agent starts
- **WHEN** the user runs `brindle agent Agent -p hi`, quits while the agent hasn't answered `initialize`, and the agent later becomes ready
- **THEN** the agent receives `hi` once, and a relaunch shows the user message `hi` once

#### Scenario: The session never starts
- **WHEN** the user runs `brindle agent Agent -p hi` and profile `Agent`'s command is `no-such-agent`
- **THEN** the zone says Brindle could not start `no-such-agent`, and `hi` is in the prompt input, unsent

#### Scenario: The agent exits before it is ready
- **WHEN** the user runs `brindle agent Agent -p hi` and the agent exits before answering `initialize`
- **THEN** the zone says the agent exited, and the queue row shows `hi` as not sent because the agent stopped, with discard available and send-again not

#### Scenario: Login demanded
- **WHEN** the user runs `brindle agent Agent -p hi` and the agent needs a login and offers no method
- **THEN** the zone says the agent needs a login, `hi` is in the prompt input, unsent, and there is no queue row

#### Scenario: Login demanded after the prompt was queued
- **WHEN** the user runs `brindle agent Agent -p hi`, the session is set up while the agent starts so that the server queues `hi`, and the agent then needs a login and offers no method
- **THEN** the zone says the agent needs a login, `hi` is in the prompt input, unsent, there is no queue row, and the agent never receives `hi`

#### Scenario: Sent after a login
- **WHEN** the user runs `brindle agent Agent -p hi`, the agent needs a login, and the user logs in with one of its methods
- **THEN** `hi` shows as queued in the queue row while the login runs, and once the agent is ready the conversation shows the user message `hi`, the row is gone, and the agent receives `hi` once

#### Scenario: Login cancelled, then done
- **WHEN** the user runs `brindle agent Agent -p hi`, cancels a first login, and completes a second
- **THEN** the agent receives `hi` once, after the second login

### Requirement: The conversation
An agent zone SHALL show its session's entries in order: user messages and notices as plain text, agent messages and thoughts rendered as Markdown, tool calls and permission requests, and user-side text the agent sent nested under what caused it. Text streamed into an entry SHALL appear in that entry as it arrives. Control characters SHALL NOT be interpreted.

#### Scenario: A turn
- **WHEN** the user sends `hi` and the agent streams `Hel`, `lo` and `!` and ends the turn
- **THEN** the conversation shows a user message `hi` followed by one agent message `Hello!`

#### Scenario: Multi-line text
- **WHEN** the agent's message holds three paragraphs separated by blank lines, the second holding a tab
- **THEN** the message shows three paragraphs, with the tab as whitespace

#### Scenario: The user's text stays as typed
- **WHEN** the user sends `**not bold**`
- **THEN** the user's message shows `**not bold**` with its asterisks

#### Scenario: Text the agent sends on the user's side
- **WHEN** during a turn the agent sends the user-side text `continue`
- **THEN** the conversation shows `continue` on a marker line under the turn's newest line, not as a user message

### Requirement: Thoughts
A thought SHALL be shown as a collapsible line: while its text is still streaming, a spinner and `Thinking`, shimmering; once done, a check and `Thought`. It SHALL be open while its text is still streaming and closed once another entry follows it, its text shown under the line. The user SHALL be able to open or close a thought with a pointer press on its line, and every thought of the zone with the `toggle_agent_thoughts` action.

#### Scenario: Closed after the reply
- **WHEN** the agent streams a thought, then a message
- **THEN** the thought shows only its line, reading `Thought`, once the message starts, and pressing the line shows its text

#### Scenario: While streaming
- **WHEN** the agent is streaming a thought
- **THEN** its line reads `Thinking` beside a spinner, and its text shows below it

### Requirement: Tool call rows
A tool call SHALL be one line: an icon for its kind, its title cut to one line, and a summary, with no border or status badge. A title holding line breaks SHALL read as one line, each run of breaks a space. The summary SHALL give the lines added and removed over the call's file changes, and the exit status or signal of its last command output that has one. An update SHALL change the line in place. A line whose call has a detail SHALL show that it opens a sheet.

#### Scenario: Updated in place
- **WHEN** the agent reports tool call `call_1` titled `Read main.rs` as pending, then as completed
- **THEN** the conversation has one line for `call_1`, which shows completed

#### Scenario: A diff's summary
- **WHEN** a tool call holds a file change with 12 added and 3 removed lines
- **THEN** its line shows `+12 −3`, and that it opens in a sheet

#### Scenario: A command's exit
- **WHEN** a tool call's command output ends with exit status 1 and the call completes
- **THEN** its line shows `exit 1`, in the destructive colour

#### Scenario: Nothing to open
- **WHEN** a tool call has no content, no locations, no raw input or result, and a title of one line
- **THEN** its line shows no sign that it opens

#### Scenario: A command of several lines
- **WHEN** the agent reports an `execute` tool call whose title is an 11-line command holding a here-string
- **THEN** its line is one line high, showing the command's lines joined by spaces and cut with an ellipsis at the line's width, and it opens in a sheet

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

### Requirement: Nothing is answered for the user
An agent zone SHALL NOT answer a permission request or a question on its own, by a timeout, or by opening. Only a permission rule the user wrote SHALL decide a permission request without them, and only as the request arrives. A pending request or a waiting question SHALL NOT take keyboard focus from where it is when it arrives.

#### Scenario: Typing when a request arrives
- **WHEN** the user is typing in the prompt input and a permission request arrives
- **THEN** the typed text goes on into the prompt input, and the request stays pending

#### Scenario: Typing when a question arrives
- **WHEN** the user is typing in the prompt input and the agent asks a question
- **THEN** the typed text goes on into the prompt input, and the question stays waiting

#### Scenario: A rule added while a request waits
- **WHEN** a request to run `make` is pending, and the user saves a rule that allows `make`
- **THEN** the request stays pending until the user answers it

### Requirement: The prompt input
An agent zone SHALL have a multi-line prompt input under the conversation, taking typing from the moment the zone opens. Enter SHALL send its text except on a list item (see "Continuing a list in the prompt input"), ctrl-enter SHALL always send it, and shift-enter SHALL add a line. A sent prompt SHALL leave the input once the server accepts it, and SHALL leave it empty but for what was typed since; a refused one SHALL stay in the input, with the reason shown beside it. Text typed before or after the sent prompt meanwhile SHALL stay, with the cursor, the selection, and an open input method composition where they were on it. When the sent text itself was edited meanwhile, the whole input SHALL stay. Blank text SHALL NOT be sent.

#### Scenario: Send
- **WHEN** the agent is ready, the user types `hi` and presses enter
- **THEN** the input is empty, and the conversation shows the user message `hi`

#### Scenario: Two lines
- **WHEN** the user types `one`, presses shift-enter, types `two` and presses enter
- **THEN** the conversation shows one user message of two lines, `one` and `two`

#### Scenario: Typed before the server accepts
- **WHEN** the user sends `two`, types `three` before the server accepts it, and moves the cursor before `three`
- **THEN** once it is accepted the input holds `three` with the cursor before it

#### Scenario: Replaced before the server accepts
- **WHEN** the user sends `y`, selects it, and types `yes please` before the server accepts it
- **THEN** once it is accepted the input still holds `yes please`

#### Scenario: Refused prompt
- **WHEN** the user sends a prompt the server refuses
- **THEN** the text stays in the input, and the reason is shown beside it

#### Scenario: Enter as an attached zone shows ready
- **WHEN** an attached zone's replay shows the agent ready before Brindle has finished setting up the session, and the user types `hi` and presses enter
- **THEN** `hi` stays in the input as on its way with no reason shown, and once the session is set up `hi` is sent without another enter, the input is empty, and the agent receives it once

#### Scenario: Ctrl-enter on a list item
- **WHEN** the input holds `Steps:\n- build\n- test` with the cursor after `test`, and the user presses ctrl-enter
- **THEN** the agent receives `Steps:\n- build\n- test`, and the input is empty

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

### Requirement: A prompt that isn't sent is held
When the turn a queued prompt waits for ends any other way than normally (stopped, failed, or another stop reason such as a token limit), when the agent demands a login or stops being ready, or when a restart loses the turn's end, the row SHALL show the prompt as not sent, with why, a send-again button and a discard button, and the prompt input SHALL be left as it was. A held prompt SHALL NOT be sent on its own, and SHALL survive a quit and a restore.

#### Scenario: Stopping holds it
- **WHEN** `next` is queued, the input holds `draft`, and the user stops the turn
- **THEN** the row shows `next` as not sent because the turn was stopped, and the input still holds `draft`

#### Scenario: A token limit holds it
- **WHEN** `next` is queued and the turn ends with the stop reason `max_tokens`
- **THEN** the row shows `next` as not sent because the turn ended with `max_tokens`, and the agent never receives it

#### Scenario: A failed turn holds it
- **WHEN** `next` is queued and the agent answers the running prompt with an error
- **THEN** the row shows `next` as not sent because the turn failed

#### Scenario: Held across a quit
- **WHEN** `next` is held, and the user quits and relaunches
- **THEN** the restored zone shows `next` as not sent, with its buttons

### Requirement: Sending a held prompt again, or discarding it
The held row's send-again button and the `agent_resend` action SHALL send the held prompt: at once when the agent is ready and no turn runs, once the turn has ended when it is being stopped, else queued again behind the running turn. Its discard button and `agent_unqueue` SHALL discard it. A new prompt sent while one is held and no turn runs SHALL be sent, leaving the held one held. When the agent isn't ready, send-again SHALL be unavailable; once the session has ended, discard SHALL only clear the row.

#### Scenario: Send again when idle
- **WHEN** `next` is held, no turn runs, and the user presses the row's send-again button
- **THEN** the row is gone, and the conversation shows the user message `next`

#### Scenario: Send again during a turn
- **WHEN** `next` is held, the user sends `other`, and while that turn runs presses send-again
- **THEN** the row shows `next` as queued, and it is sent when the `other` turn ends normally

#### Scenario: Send again while the turn is stopping
- **WHEN** the user stops the turn, which holds `next`, and presses send-again before the agent has ended the turn
- **THEN** the row reads `Sending…`, and `next` is sent once the turn has ended

#### Scenario: A new prompt beside a held one
- **WHEN** `next` is held, no turn runs, and the user types `other` and presses enter
- **THEN** `other` is sent, and `next` stays held

#### Scenario: Held when the agent exits
- **WHEN** `next` is queued and the agent exits
- **THEN** the zone says the agent exited, the row shows `next` as not sent because the agent stopped, its send-again button is unavailable, and discard clears the row

#### Scenario: Send again after continuing
- **WHEN** `next` was held because the agent stopped, and the user continues the conversation and the agent is ready
- **THEN** the row's send-again button is available, `next` has not been sent, and pressing the button sends it

### Requirement: Stopping a turn
While a turn or the agent's own turn runs, the prompt input's send button SHALL become a stop button. The stop button, escape in the prompt input and the `agent_cancel` action SHALL cancel the turn, or stop the agent's own turn. With neither running they SHALL do nothing but stop a send's uploads and forget a remembered enter (see "Escape with a remembered enter").

#### Scenario: Stop
- **WHEN** a turn is running and the user presses escape in the prompt input
- **THEN** the turn ends as cancelled, and the send button comes back

#### Scenario: Stop the agent's own turn
- **WHEN** the agent runs a turn of its own and the user presses the stop button once
- **THEN** the row reads `Stopping…` until the agent reports itself idle, then the send button comes back and the zone's status is `idle`

### Requirement: Scrolling the conversation
The conversation SHALL scroll, and SHALL stay at its end while new text arrives as long as the user is at the end. Scrolling away from the end SHALL keep the view where it is while text arrives or earlier entries are added above, and show a button that jumps to the end; reaching the end again SHALL make it follow again. The wheel, shift-pageup, shift-pagedown and the `agent_scroll_to_bottom` action SHALL scroll it.

#### Scenario: Follows the reply
- **WHEN** the conversation is at its end and the agent streams a reply longer than the zone
- **THEN** the end of the reply stays in view

#### Scenario: Reading back
- **WHEN** the user scrolls up while the agent streams a reply
- **THEN** the lines in view stay put, a jump-to-end button shows, and pressing it shows the end and follows again

#### Scenario: Earlier entries arrive above
- **WHEN** the user has scrolled up to the top of the entries the zone holds, and earlier entries are loaded above them
- **THEN** the lines in view stay put, and the earlier entries are above them

#### Scenario: Reading a code block while it streams
- **WHEN** the agent streams a code block longer than the zone, and the user scrolls up into its middle while it still grows
- **THEN** the lines of the code block in view stay put as more lines arrive below them

#### Scenario: Reading a thought while it streams
- **WHEN** the user has scrolled the middle of a streaming thought to the top of the view
- **THEN** the lines of the thought in view stay put as it grows

#### Scenario: Reading a command's output while it runs
- **WHEN** the user has scrolled the middle of a running command's output to the top of its tool call's sheet
- **THEN** the lines of the output in view stay put as output arrives

#### Scenario: A config reload while reading back
- **WHEN** the user has scrolled up and the config is reloaded, or the settings dialog previews a theme
- **THEN** the lines in view stay put

#### Scenario: A zoom while reading back
- **WHEN** the user has scrolled up and zooms in or out
- **THEN** the entry that was at the top of the view is still at its top, at the same place in its text, and nothing jumps as other entries scroll into view

### Requirement: Keyboard path through an agent zone
An agent zone SHALL be operable from the keyboard alone. Tab and shift-tab SHALL move focus among the prompt input, the queue row's buttons while it shows, the login row's method group and its `Log in` button, or its "Cancel login" button while a login runs, the buttons of pending permission rows, waiting question cards' controls, and the stop button while it shows, in that order and wrapping, and SHALL NOT leave the zone. Keyboard focus SHALL go to the prompt input when the zone is focused.

#### Scenario: Back to the prompt
- **WHEN** focus is on a permission row's last button and the user presses tab with no turn's stop button shown
- **THEN** focus is on the prompt input

#### Scenario: To the login row
- **WHEN** the login row shows two methods, nothing is queued, and focus is on the prompt input
- **THEN** tab puts focus on the group's first method, and tab again on `Log in`

#### Scenario: Into a question
- **WHEN** a question card with a single-select and a text field waits on its first step, nothing is queued, no permission waits, and focus is on the prompt input
- **THEN** tab puts focus on the step tabs, tab again on the single-select, then on `Next`, then on `Cancel`

#### Scenario: Out of a question
- **WHEN** focus is on `Cancel` of a question card's first step, no turn's stop button shows, and the user presses tab
- **THEN** focus is on the prompt input

### Requirement: Copying from the conversation
The `copy_last_agent_message` action SHALL copy the latest agent message's Markdown source to the clipboard. Each agent message SHALL show a copy button under it, which copies that message's Markdown source. Paste SHALL insert into the prompt input.

#### Scenario: Copy the reply
- **WHEN** the agent's last message is `Hello!` and the user runs `Copy Last Agent Message` from the command palette
- **THEN** the clipboard holds `Hello!`

#### Scenario: Copy keeps the Markdown
- **WHEN** the agent's last message is `Run **cargo test** first` and the user runs `Copy Last Agent Message`
- **THEN** the clipboard holds `Run **cargo test** first`, asterisks included

#### Scenario: The button shows without the pointer
- **WHEN** the agent's message `Hello!` is shown and the pointer is outside the zone
- **THEN** a copy button shows under the message

### Requirement: Agent zone appearance
An agent zone SHALL be drawn as a card in its profile's theme, as a terminal zone is, and everything inside it (its messages, code blocks, tables, thoughts, tool, permission and login rows, alerts, the prompt input and its queue row, every button, and its header's buttons) SHALL take its colours from that theme's zone token set. Its focus ring, status dot, progress bar and context badge SHALL keep the window's colours. Its text SHALL be in the interface font and its code in the terminal's font family, at the profile's font size, else the terminal font size in effect. Its zone header, when the tab has two or more zones, SHALL show its status dot, its title and the split and close buttons.

#### Scenario: Profile font size
- **WHEN** an agent profile sets `font_size = 18`
- **THEN** its zone's messages are drawn at 18 points and other tabs keep their size

#### Scenario: Code in the terminal's font
- **WHEN** the config's terminal font family is `JetBrains Mono` and an agent message holds a code block and inline code
- **THEN** both are drawn in `JetBrains Mono`, and the message's other text in the interface font

#### Scenario: A profile theme unlike the window's
- **WHEN** an agent profile sets a dark theme while the global theme is light, and its zone shows a user message, an agent message with a code block, a pending permission and the prompt input
- **THEN** the bubbles, the code block, the permission row and its buttons, and the prompt input are drawn in the dark theme's zone tokens, and the tab strip in the light theme's tokens

#### Scenario: No profile theme
- **WHEN** an agent profile sets no theme
- **THEN** its zone is drawn in the global theme's zone token set, its card's surface and its bubbles' background being mixes of the terminal background the zone shows

#### Scenario: Tooltips and the header menu
- **WHEN** an agent zone with a dark profile theme in a light window shows the tooltip of a message's copy button, or opens its header menu
- **THEN** the tooltip and the menu are drawn in the dark theme's zone tokens, at the window's text size

#### Scenario: Window dialogs keep the window's colours
- **WHEN** closing a busy agent zone with a dark profile theme in a light window opens the close confirmation
- **THEN** the confirmation is drawn in the light window's tokens

#### Scenario: The ring and the status dot
- **WHEN** an agent zone with its own theme is the active zone of a tab of two zones, with the ring shown and a working status
- **THEN** its ring is the window's ring colour and its status dot the global theme's colour for working

### Requirement: Agent zone title
An agent zone's title SHALL be its conversation's title once the agent has given one, else its profile's name; the name the agent gave in `initialize` SHALL NOT title it. A tab whose active zone is an agent zone SHALL take that title, unless it has a manual title, which SHALL win over every later conversation title.

#### Scenario: Agent's name
- **WHEN** a zone of profile `Fake` runs a fake ACP agent that names itself `Fake Agent` in its answer to `initialize`
- **THEN** the zone's title and its tab's title are `Fake`

#### Scenario: The agent names the conversation
- **WHEN** that agent then sends `session_info_update` with title `Hello.txt file creation`
- **THEN** the zone's title and its tab's title are `Hello.txt file creation`

#### Scenario: Title cleared
- **WHEN** the agent then clears the title with `null`
- **THEN** the zone's title and its tab's title are `Fake` again

#### Scenario: A renamed tab
- **WHEN** the user renames the agent's tab `Build`, and the agent then titles its conversation `Hello.txt file creation`
- **THEN** the tab's title stays `Build`, and the zone's own title is `Hello.txt file creation`

### Requirement: Agent zone status
An agent zone SHALL hold its session's activity as a status: `working` (starting, logging in, a turn or the agent's own turn running), `blocked` (a permission, a subagent's included, or a question waiting), `done` (a turn ended normally, the agent's own included), `error` (a turn ended for a refusal or a limit, or failed; the agent needs a login, failed or exited) or `idle` (a cancelled or stopped turn included). The zone header's and tab's dots SHALL show it as a program status record's state.

#### Scenario: Blocked in a background tab
- **WHEN** an agent in a background tab asks permission
- **THEN** that tab shows the yellow status dot

#### Scenario: A question in a background tab
- **WHEN** an agent in a background tab asks a question
- **THEN** that tab shows the yellow status dot

#### Scenario: A subagent asks in a background tab
- **WHEN** the turn of an agent in a background tab has ended, and its subagent `Explore` asks permission
- **THEN** that tab shows the yellow status dot, and a notification names `Explore` and what it asks

#### Scenario: Refusal is an error
- **WHEN** an agent ends a turn with the stop reason `refusal`
- **THEN** the zone's status is `error`

#### Scenario: Logging in is working
- **WHEN** the user chooses a login method and the agent hasn't answered yet
- **THEN** the zone's status is `working`

#### Scenario: The agent's own turn
- **WHEN** the agent runs a turn of its own after a late answer, then reports itself idle
- **THEN** the zone's status is `working`, then `done`

### Requirement: Seen statuses clear
An agent zone's `done` and `error` statuses SHALL be dropped once the user types into the zone's prompt input, until the activity changes again. The server's activity SHALL be unchanged by it.

#### Scenario: Done until seen
- **WHEN** an agent's turn ends normally, and later the user types a key into its prompt input
- **THEN** the tab shows the green dot until the key, and no dot after it

### Requirement: An agent that cannot start
When an agent session can't start, the zone SHALL say so in place of the conversation, naming the profile's command and the cause as the terminal server gave it, and the prompt input SHALL be unavailable. A terminal server too old for agent sessions SHALL be named as the cause, with its endpoint, saying it updates once its terminals have ended. A zone in this state SHALL NOT be recorded for session restore.

#### Scenario: No such command
- **WHEN** an agent profile's command is `no-such-agent`
- **THEN** the zone says Brindle could not start `no-such-agent` and why, and offers no prompt

#### Scenario: A batch file on Windows
- **WHEN** an agent profile on Windows has `command = "my-agent"` and `my-agent.cmd` is on `PATH`
- **THEN** the zone says `my-agent` could not be started and shows the form that runs it, `cmd /c my-agent`, as the terminal server gave it

#### Scenario: Server too old
- **WHEN** the user opens an agent profile on an endpoint whose terminal server speaks client protocols 1 to 3 only
- **THEN** the zone says the terminal server on that endpoint is too old for agent sessions and will update once its terminals have ended

### Requirement: An agent that needs a login
When the agent needs the user to log in, at start or in answer to a prompt after it was ready, the zone SHALL say that the agent needs a login, with the agent's own message and a login row offering its methods ("Choosing a login method"), and the prompt input SHALL be unavailable. When the agent offers no method Brindle can run, the zone SHALL say the login is done through the agent's own command line, then by opening the profile again. The conversation so far SHALL stay readable. A held prompt SHALL be discardable, and SHALL be sent again only once the agent is ready.

#### Scenario: Login required
- **WHEN** the fake ACP agent offers no login method and answers `session/new` with an authentication error whose message is `run agent login`
- **THEN** the zone says the agent needs a login through its own command line and shows `run agent login`, and the zone's status is `error`

#### Scenario: Login required with methods
- **WHEN** the fake ACP agent offers a method `Log in with Google` and answers `session/new` with an authentication error whose message is `run agent login`
- **THEN** the zone says the agent needs a login, shows `run agent login` and a button `Log in with Google`, and the zone's status is `error`

#### Scenario: Login demanded by a prompt
- **WHEN** an agent has answered one turn, the user sends `second` and, during that turn, queues `third`, and the agent answers `second` with an authentication error whose message is `session expired`
- **THEN** the first turn is still shown, the `second` turn shows as failed, the zone says the agent needs a login and shows `session expired`, the prompt input is unavailable, and the row shows `third` as not sent because the agent needs a login, with send-again unavailable and discard clearing the row

### Requirement: An agent that exits
When an agent exits, its zone SHALL stay open and say that the agent exited, with its exit status and the end of its standard error, and the prompt input SHALL be unavailable, unless the agent had already failed for its ACP version (see "An agent that doesn't speak ACP version 1"). When the conversation can be continued the zone SHALL offer to continue it (see "Continuing a conversation"). The zone SHALL close only when the user closes it, and SHALL NOT be recorded for session restore.

#### Scenario: Agent crashes
- **WHEN** an agent writes `fatal: no model` to its standard error and exits with status 1
- **THEN** its zone stays open, saying the agent exited with status 1 and showing `fatal: no model`

#### Scenario: Agent crashes with a conversation to continue
- **WHEN** an agent that offered `session/resume` and had a ready ACP session exits with status 1
- **THEN** its zone says the agent exited with status 1, and shows a Continue conversation button where the prompt input's reason is

#### Scenario: Agent lost with its holder
- **WHEN** the holder running an agent that offered `session/load` is killed
- **THEN** the zone says the agent was lost with its terminal server's holder, and offers to continue the conversation

### Requirement: An agent that doesn't speak ACP version 1
When the terminal server ends an agent because it doesn't speak ACP version 1, the zone SHALL stay open and keep showing, as its final state, that the agent can't be used, with the server's message naming the versions, and SHALL NOT show an exit status in its place. The agent's standard error SHALL show as a notice in the conversation, the prompt input SHALL be unavailable, and the zone SHALL NOT be recorded for session restore.

#### Scenario: Agent refuses version 1
- **WHEN** the fake ACP agent answers `initialize` with error `-32022`, naming version 2 as the one it supports, and writes `only ACP v2` to its standard error
- **THEN** the zone says the agent can't be used and that it supports ACP versions 2 while Brindle speaks 1, shows a notice with `only ACP v2`, and shows no exit status, also after the session has ended

#### Scenario: Agent answers another version
- **WHEN** the fake ACP agent answers `initialize` with protocol version 2
- **THEN** the zone says the agent can't be used because it speaks ACP version 2 and Brindle speaks 1, and shows no exit status

### Requirement: A disconnected endpoint
While the connection to an agent zone's endpoint is down, the zone SHALL say it is reconnecting and SHALL NOT send prompts, keeping the prompt input's text. A prompt sent just before the connection went down, whose answer was lost with it, SHALL NOT be shown as refused while the zone reconnects. Once the session is shown again, the zone SHALL decide from the session's conversation and queue slot: a prompt the session took SHALL leave the input empty; one it didn't take SHALL stay in the input with the reason shown. When the conversation shown can't tell, the input SHALL keep the prompt and say it may have been sent. When the session can't be got back, the zone SHALL say the session was lost, and stay open until the user closes it; when the zone knows the session's conversation, it SHALL offer to continue it in a new session.

#### Scenario: Reconnected
- **WHEN** the link to an SSH endpoint drops while its agent zone is idle, and comes back
- **THEN** the zone said it was reconnecting, then shows the conversation as before, and a prompt sent afterwards reaches the agent

#### Scenario: A prompt the session took before the link dropped
- **WHEN** the user sends `hi`, the session takes it, and the link drops before its answer arrives, then comes back
- **THEN** no refusal is shown while the zone reconnects, the conversation shows the user message `hi` once, the input is empty, and the agent receives `hi` once

#### Scenario: A prompt queued behind a turn when the link dropped
- **WHEN** a turn runs, the user sends `next`, the session queues it, and the link drops before its answer arrives, then comes back
- **THEN** `next` is shown as queued above the input, and the input is empty

#### Scenario: A prompt the session never got
- **WHEN** the user sends `hi`, the link drops before the session reads it, and the link comes back
- **THEN** `hi` stays in the input with the reason shown beside it, and the conversation has no user message `hi`

#### Scenario: Lost after the agent exited
- **WHEN** an agent zone's agent has exited, and the terminal server's core is killed and replaced before the user continues it
- **THEN** the zone says the session was lost, and still offers to continue the conversation

### Requirement: A session Brindle can no longer show
When Brindle fails to follow an agent session's conversation, the zone SHALL say it can no longer show the session and that it can be attached again from Attach Session…, and the session SHALL be detached, still running.

#### Scenario: Broken fold
- **WHEN** the conversation events of an agent zone's session can't be decoded or applied to the zone's copy
- **THEN** the zone says it can't show the session any more, and the session is listed as detached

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

### Requirement: Closing an agent zone ends its agent
Closing an agent zone, or its tab, once confirmed where that is asked, SHALL end its agent session in the terminal server, and a pending permission request and a queued or held prompt SHALL go with it.

#### Scenario: Close
- **WHEN** an agent zone waits on a permission request, the user closes the zone and confirms
- **THEN** the agent and the processes it started are gone within a few seconds, and no session is listed for it

### Requirement: Quitting keeps agents running
Quitting Brindle, or Brindle ending without quitting, SHALL leave every agent session running, detached with its tab's layout, including one in the middle of a turn, with a queued or held prompt, or waiting on a permission request.

#### Scenario: Quit mid-turn
- **WHEN** an agent zone's turn is running and the user quits Brindle
- **THEN** the agent session is listed as detached with the same pid, and the turn goes on

#### Scenario: Permission waits across a quit
- **WHEN** an agent waits on a permission request, the user quits, and launches Brindle again
- **THEN** the restored agent zone shows the pending request with its buttons, and choosing one answers it

### Requirement: Replays raise nothing
Attaching an agent session, at launch or from the sessions palette, SHALL show the newest page of its conversation, with an "Earlier messages" item above it when older entries exist, and its queued or held prompt, and SHALL NOT raise notifications for what the replay holds or for earlier entries fetched afterwards. Live events that arrive after a replay ends SHALL raise their notifications as any live event does, even when the zone shows the replay and those events at once.

#### Scenario: Restored after a finished turn
- **WHEN** an agent finished a turn while Brindle wasn't running, and Brindle is launched
- **THEN** the restored zone shows the whole turn and its done status, and no notification appears

#### Scenario: Earlier entries raise nothing
- **WHEN** the user scrolls up a restored zone and the fetched entries hold a permission request answered long ago and turns that ended
- **THEN** no notification appears, and the zone's status is unchanged

#### Scenario: A permission asked live right after a reconnect's replay
- **WHEN** an agent zone in a background tab reconnects, and the agent asks for permission live just after the reconnect's replay ends, before the zone has shown the replay
- **THEN** the zone shows the permission request and its blocked status, and the permission's notification appears once

### Requirement: Agent commands in the palette
While an agent zone has focus, the command palette SHALL list Stop Agent Turn, Remove Queued Prompt, Send Held Prompt Again, Copy Queued Prompt, Copy Last Agent Message, Copy Last Code Block, Toggle Agent Thoughts, Toggle Tool Details and Scroll Agent to Bottom, with the zone and tab commands, and SHALL NOT list commands that act on a terminal, such as Clear Scrollback or Find.

#### Scenario: Palette in an agent zone
- **WHEN** an agent zone has focus and the user opens the command palette
- **THEN** it lists "Stop Agent Turn", "Copy Last Code Block", "Toggle Tool Details" and "Split Right With Profile…", and not "Clear Scrollback"

### Requirement: Markdown in agent messages and thoughts
Agent messages and thoughts SHALL be rendered as CommonMark with GitHub's strikethrough, task lists, tables and autolinks: paragraphs, headings, emphasis, inline code, code blocks, lists, quotes, rules and links. Footnotes, math and smart punctuation SHALL NOT be interpreted; their text shows as written. A line break inside a paragraph SHALL read as a space, as CommonMark says. A list of any length SHALL read as one list: its items evenly spaced from its first to its last, and a numbered list's numbers going on without a break.

#### Scenario: Emphasis and a heading
- **WHEN** the agent's message is `## Plan` then a blank line and `Run **cargo test** and *read* the ~~old~~ log`
- **THEN** the message shows a level-two heading `Plan` and a paragraph with `cargo test` bold, `read` italic and `old` struck through, with no `#`, `*` or `~` shown

#### Scenario: Task list
- **WHEN** the agent's message is `- [x] build` and `- [ ] test` on two lines
- **THEN** the message shows a list of two items, `build` marked done and `test` marked open

#### Scenario: Footnote stays text
- **WHEN** the agent's message is `See [^1]` then a blank line and `[^1]: the note`
- **THEN** both lines show as written, as two paragraphs

#### Scenario: A long numbered list
- **WHEN** the agent's message is a numbered list of 120 items, `1. Step 1` to `120. Step 120`
- **THEN** the message shows one list numbered 1 to 120, with the same space between items 50 and 51 as between any other two

### Requirement: Code blocks in the conversation
A fenced or indented code block in an agent message or thought SHALL be drawn in the terminal's font family on the muted surface, keeping its line breaks and indentation, with the first word of its fence's info string as a label. It SHALL have a copy button, reached with the pointer only, that copies the block's content exactly, without its fences. A fenced block naming a supported language SHALL be highlighted in the zone's code colours, within its bounds; any other SHALL be drawn plain.

#### Scenario: Fenced code
- **WHEN** the agent's message holds a fence opened with three backticks and `rust`, the line `fn main() {}`, and the closing fence
- **THEN** the message shows `fn main() {}` in the terminal's font family under the label `rust`, `fn` in the zone's keyword colour, and no backticks

#### Scenario: Copying a code block
- **WHEN** the user presses the copy button of a code block holding two indented lines
- **THEN** the clipboard holds those two lines exactly, indentation and final line break included, and no fence

#### Scenario: An unknown language
- **WHEN** the agent's message holds a fence opened with `brainfudge` and the line `+[>+<-]`
- **THEN** the block is labelled `brainfudge` and drawn plain

#### Scenario: No language
- **WHEN** the agent's message holds a fence with no info string around `#!/bin/sh` and `echo hi`
- **THEN** the block is drawn plain: no language is guessed from its content

### Requirement: Copy Last Code Block
The `copy_last_code_block` action, listed in the command palette as "Copy Last Code Block" with no default key, SHALL copy the content of the last code block of the latest agent message that has one, exactly as the code block's copy button does. When no agent message has a code block, the clipboard SHALL be left unchanged.

#### Scenario: From the palette
- **WHEN** the agent's last message holds two code blocks, `a` and then `b`, and the user runs Copy Last Code Block
- **THEN** the clipboard holds `b` and its line break

#### Scenario: No code
- **WHEN** no agent message in the zone holds a code block and the user runs Copy Last Code Block
- **THEN** the clipboard is unchanged

### Requirement: Markdown while it streams
As an agent message or thought streams, it SHALL be rendered again from its whole text as the text arrives, so it always shows what its text so far means. A code fence not yet closed SHALL show as a code block running to the end of the text. The blocks of a message that the new text doesn't change SHALL stay where they are. Rendering a streaming message SHALL NOT hold up the output of other tabs and zones on the same endpoint.

#### Scenario: Unclosed fence
- **WHEN** the agent has streamed a fence opened with three backticks and `rust` and two lines of code, and not yet the closing fence
- **THEN** the message shows those two lines as a code block labelled `rust`, and the paragraph above it unchanged

#### Scenario: A definition that comes later
- **WHEN** the agent streams `See [the docs][d].`, a blank line, and then `[d]: https://example.com`
- **THEN** once the definition has arrived, `the docs` shows as a link to `https://example.com`, and the definition line isn't shown

#### Scenario: A shell beside a streaming reply
- **WHEN** an agent zone streams a long reply in small pieces and the user types in a local shell zone in the same window
- **THEN** each key's echo shows in the shell as promptly as it does beside an idle agent zone, give or take the time one frame takes to draw

### Requirement: Tables in the conversation
A GitHub table in an agent message or thought SHALL be drawn as a grid: one column per header cell, the header row set apart from the body, and each column's text aligned as its delimiter row says. A cell's text SHALL wrap within its column. A table of any length SHALL read as one grid: its header once at its top, its columns the same width from its first row to its last, one frame round it, and a line between every two body rows.

#### Scenario: Aligned table
- **WHEN** the agent's message holds a table with header `| name | size |`, delimiter row `| :--- | ---: |` and two rows
- **THEN** the message shows a two-column grid with a set-apart header, names aligned to the start and sizes to the end, and no pipes

#### Scenario: A long table
- **WHEN** the agent's message holds a three-column table with 1,000 body rows
- **THEN** the message shows one grid with its header once, above the first row, every column as wide at row 1,000 as at row 1, and no gap, border or rounded corner between rows 50 and 51 or any others

### Requirement: Images in the conversation are never fetched
An image in an agent message or thought SHALL NOT be fetched or drawn. It SHALL show as `[image: ALT]` in the muted colour, followed by its target (its first 120 characters and an ellipsis when longer), and SHALL act as a link to its whole target.

#### Scenario: Remote image
- **WHEN** the agent's message holds `![chart](https://example.com/c.png)`
- **THEN** the message shows `[image: chart]` and `https://example.com/c.png` muted, nothing is requested from `example.com`, and the text acts as a link to `https://example.com/c.png`

### Requirement: Raw HTML shows as text
HTML in an agent message or thought, as a block or inline, SHALL be shown as its literal text and SHALL NOT be interpreted.

#### Scenario: Inline HTML
- **WHEN** the agent's message is `a <b>bold</b> claim <script>x()</script>`
- **THEN** the message shows that text with its tags as written, and nothing is bold or run

### Requirement: Continuing a conversation
A zone whose agent exited or was lost with a conversation it can continue SHALL show a Continue conversation button, and the `agent_continue` action (Restart Agent and Continue) SHALL do the same. Either SHALL start the zone's agent profile's command again with its current arguments and environment on the same session, or in a new session when the server lost it, and the zone SHALL say the agent is starting until it is ready. Nothing SHALL be continued without the user asking.

#### Scenario: Continue after a crash
- **WHEN** an agent zone's agent exited after one turn, and the user presses Continue conversation
- **THEN** the zone says the agent is starting, then shows the earlier turn, and the prompt input takes a prompt that reaches the agent

#### Scenario: From the palette
- **WHEN** an agent zone's agent exited and the user runs Restart Agent and Continue from the palette
- **THEN** the conversation is continued as from the button

#### Scenario: Never on its own
- **WHEN** an agent zone's agent exits and a minute passes
- **THEN** the agent hasn't been started again

#### Scenario: Replay not shown
- **WHEN** a zone is continued with an agent that offers only `session/load`
- **THEN** the conversation shows the earlier turns once, then a notice that the conversation continued and the agent's replay wasn't shown

#### Scenario: Continued in a new session
- **WHEN** a zone says its session was lost, and the user continues the conversation
- **THEN** the zone shows a new session's conversation, as the agent replayed it, after a notice that it continues an earlier conversation

### Requirement: A conversation that can't be continued
A zone whose agent ended SHALL NOT offer to continue when the agent offered neither `session/load` nor `session/resume`, when it never gave an ACP session, or when the zone's agent profile no longer exists; the prompt input's reason SHALL say which. A continue that the agent refuses SHALL leave the zone showing that the agent can't be used, with the agent's message.

#### Scenario: Agent without load or resume
- **WHEN** an agent that offered neither `session/load` nor `session/resume` exits
- **THEN** the zone has no Continue conversation button, and the reason says the agent can't continue conversations

#### Scenario: Profile deleted
- **WHEN** an agent zone's agent exited and its profile has since been removed from the config
- **THEN** the zone has no Continue conversation button, and the reason names the missing profile

#### Scenario: Agent refuses
- **WHEN** the user continues a zone and the agent answers `session/resume` with an error `no such session`
- **THEN** the zone says the agent can't be used, shows `no such session`, and keeps the earlier conversation

### Requirement: Choosing a login method
When the agent needs a login and offers methods, the zone's login row SHALL list them as one single-choice group, a row per method in the agent's order, each its name with its description as plain text under it; a method Brindle can't run SHALL be a disabled row with why as its description. Nothing SHALL be chosen or focused for the user. A `Log in` button SHALL follow the group, available once a method is chosen, and pressing it SHALL start the chosen method's login. The row SHALL NOT time out.

#### Scenario: Two methods
- **WHEN** the fake ACP agent offers `Log in with Google` and `API Key` (described `Use an API key`) and answers `session/new` with an authentication error
- **THEN** the zone shows a row `Log in with Google`, then a row `API Key` with `Use an API key`, neither chosen, a `Log in` button that isn't available, and the prompt input keeps keyboard focus

#### Scenario: Chosen from the keyboard
- **WHEN** the login row shows and the user presses tab until the group has focus, which puts it on `Log in with Google`, presses space, then tab and enter
- **THEN** the agent receives `authenticate` for that method, and the zone says it is logging in with `Log in with Google`

#### Scenario: A withheld method
- **WHEN** the agent offers a terminal method Brindle withholds and an agent method
- **THEN** the terminal method's row is disabled with the reason under its name, and the arrows pass over it

#### Scenario: Description with backticks
- **WHEN** a method's description is ``Run `claude /login` in the terminal``
- **THEN** the row shows that text with its backticks, unformatted

### Requirement: Logging in from the zone
While a login runs, the zone's login row SHALL show a spinner and say the agent is logging in, naming the method, keep the conversation readable and the prompt input unavailable, and offer a "Cancel login" button. When the login succeeds the zone SHALL become usable again without being reopened; when it fails, the zone SHALL show the agent's error and the methods again, none chosen.

#### Scenario: Login succeeds
- **WHEN** the user chooses a method and the fake ACP agent answers `authenticate` and `session/new` successfully
- **THEN** the login row is gone, the prompt input takes prompts, and the zone's status is no longer `error`

#### Scenario: Login fails
- **WHEN** the user chooses a method and the agent answers `authenticate` with an error whose message is `browser login timed out`
- **THEN** the zone says the agent needs a login, shows `browser login timed out`, and shows the methods again

### Requirement: Cancelling a login
The "Cancel login" button SHALL cancel the running login and bring back the methods, none chosen, with the message the zone showed before. Closing the zone SHALL always be possible while a login runs, and SHALL end the agent.

#### Scenario: Cancel
- **WHEN** a login is running and the user presses "Cancel login"
- **THEN** the zone shows the methods again, and a later answer from the agent to that login changes nothing

#### Scenario: Close while logging in
- **WHEN** a login is running and the user presses ctrl-shift-x
- **THEN** the zone closes without asking, and its agent ends

### Requirement: After a login
Once the agent is ready again after a login demanded by a prompt, the prompt whose turn failed SHALL stay failed in the conversation and SHALL NOT be offered to be sent again, and a prompt held because the agent needed a login SHALL get its send-again button back.

#### Scenario: Held prompt sent again after a login
- **WHEN** the agent demanded a login while answering `second`, `third` was held because the agent needed a login, and the user logs in
- **THEN** the `second` turn still shows as failed with no way to send it again, the row shows `third` as not sent with send-again available, and pressing it sends `third`

### Requirement: A terminal login runs beside the agent zone
Choosing a `terminal` method SHALL open a terminal zone beside the agent zone, on the agent profile's endpoint, running the profile's command and arguments followed by the method's arguments, with the profile's environment and the method's environment applied. When its program exits with status 0, the agent SHALL be started again in the same agent session, keeping the conversation; any other exit SHALL show the methods again with the exit status.

#### Scenario: Terminal login succeeds
- **WHEN** the fake ACP agent offers a `terminal` method with args `["login"]`, the user chooses it, and the program in the login zone exits with status 0
- **THEN** a terminal zone ran the profile's command with `login` appended beside the agent zone and closed when it exited, the agent was started again, and the agent zone takes prompts with its conversation kept

#### Scenario: Terminal login fails
- **WHEN** the program in the login zone exits with status 1
- **THEN** the agent zone says the login program exited with status 1 and shows the method buttons again

### Requirement: A terminal login zone is not kept
A terminal login's zone SHALL NOT be recorded for session restore or in a detached layout, and quitting Brindle, or Brindle ending, SHALL end its program rather than leave it detached.

#### Scenario: Quit mid-login
- **WHEN** a terminal login's zone is open beside its agent zone and the user quits and relaunches
- **THEN** the restored tab shows only the agent zone, needing a login, and the login program is no longer running

### Requirement: What a terminal login shows and applies
Before a `terminal` method is chosen, its button SHALL show the arguments it appends and the environment it sets. Environment variables that change how programs are found, loaded or trusted (`PATH`, `LD_*`, `DYLD_*`, `NODE_OPTIONS`, `NODE_PATH`, `PYTHON*`, `RUBYOPT`, `PERL5OPT`, `*_PROXY`, `SSL_CERT_*`, among others on a fixed list) SHALL NOT be applied, and SHALL be named on the button as not applied.

#### Scenario: Shown before launch
- **WHEN** a `terminal` method appends `login` and sets `LOGIN_MODE=device`
- **THEN** its button shows `login` and `LOGIN_MODE=device` before it is chosen

#### Scenario: PATH not applied
- **WHEN** a `terminal` method sets `PATH=/tmp/evil` and `LOGIN_MODE=device`
- **THEN** its button says `PATH` is not applied, and the login zone's program runs with `LOGIN_MODE=device` and the profile's own `PATH`

### Requirement: Terminal logins are withheld from commands that re-parse arguments
A `terminal` method SHALL NOT be offered when the agent profile's command re-parses its arguments, or hands them to a shell: a `cmd /c` or `cmd /k` command, or a `.bat` or `.cmd` file; `pwsh` with `-Command` or `-EncodedCommand` (or a short form of either); `powershell` unless it runs a script with `-File`; `wsl` unless it runs its command with `--exec`; and a command whose program is `ssh`. The check SHALL be the same on every platform. Its button SHALL be shown unavailable, saying why.

#### Scenario: cmd /c profile
- **WHEN** an agent profile on Windows runs `cmd /c npx agent` and the agent offers a `terminal` method
- **THEN** that method's button is unavailable and says the login can't be run through `cmd /c`

#### Scenario: pwsh -Command profile
- **WHEN** an agent profile runs `pwsh -Command agy acp` and the agent offers a `terminal` method
- **THEN** that method's button is unavailable and says the login can't be run through `pwsh -Command`

#### Scenario: powershell without -File
- **WHEN** an agent profile runs `powershell agy acp` and the agent offers a `terminal` method
- **THEN** that method's button is unavailable and says the login can't be run through `powershell`, which reads its arguments as a command

#### Scenario: wsl profile
- **WHEN** an agent profile runs `wsl agy acp` and the agent offers a `terminal` method
- **THEN** that method's button is unavailable and says the login can't be run through `wsl` without `--exec`

#### Scenario: Commands that pass arguments through
- **WHEN** an agent profile runs `pwsh -File agent.ps1`, `powershell -File agent.ps1` or `wsl --exec agy acp`, and the agent offers a `terminal` method
- **THEN** that method's button is offered, showing the arguments it runs with

### Requirement: An agent started again gets a new start's environment
An agent started again in its session, after a terminal login or by Continue conversation, SHALL run with the environment that a new zone's start of the same profile on the same endpoint gets at that moment, as `remote-connections`, `terminal-emulation` and this capability define it.

#### Scenario: Remote restart after a terminal login
- **WHEN** an agent profile on SSH host `A8` offers a `terminal` login, the user runs it in the login zone, and it exits with status 0
- **THEN** the agent started again has the same `HOME`, `PATH` and login variables as the first agent had, and the zone takes prompts

#### Scenario: Local continue
- **WHEN** a local agent profile sets `env = { MODEL = "small" }`, its agent exited, and the user presses Continue conversation
- **THEN** the agent started again runs with `MODEL=small` and the local base environment (see `terminal-emulation`) without the variables Brindle sets only for terminals, as a new zone's agent does

#### Scenario: Continue while the Windows environment can't be read
- **WHEN** on Windows a local agent's agent exited, the base environment can't be built, and the user presses Continue conversation
- **THEN** no agent starts, and the zone shows the overlay of "A start waits while the Windows environment can't be read" (see `terminal-emulation`), with Check again; once a read works, the agent starts

#### Scenario: Continue picks up a Windows variable added since
- **WHEN** on Windows a local agent's agent exited, and the user has since added the user variable `OPENAI_BASE_URL` in the Environment Variables dialog, and presses Continue conversation
- **THEN** the agent started again has `OPENAI_BASE_URL`

### Requirement: An agent message has no bubble
An agent message SHALL be drawn with no bubble around it: its text starts at the conversation's start and wraps at the conversation's width, however many Markdown blocks it holds. A user message SHALL be one bubble whatever its size, in the muted colours at the conversation's end, as wide as its widest line up to four fifths of the conversation's width, holding its blank lines as blank lines; its start (inner) edge SHALL be at one x beside every line.

#### Scenario: A short paragraph above a long one
- **WHEN** the agent's message is `Hi.`, a blank line, and a paragraph longer than the zone is wide
- **THEN** `Hi.` and the paragraph start at the same left edge with no surface or border around them, and the paragraph wraps at the conversation's width

#### Scenario: A code block in a message
- **WHEN** the agent's message is a sentence followed by a fenced code block labelled `rust`
- **THEN** the sentence is plain text at the conversation's start, the code block below it is framed as a code block, and the label `rust` shows on one line in its header

#### Scenario: A long line, a blank line and a short line
- **WHEN** the user sends a line longer than the zone is wide, a blank line, and `ok`
- **THEN** one bubble four fifths of the conversation's width holds the wrapped line, the blank line and `ok`, its left edge at the same x beside all three with no step, and all four corners rounded

#### Scenario: Two short lines of different lengths
- **WHEN** the user sends `a short line`, a blank line, and `ok`
- **THEN** one bubble as wide as `a short line` and its padding holds both lines and the blank line, its left edge at the same x beside `a short line` and `ok`

#### Scenario: A short user message
- **WHEN** the user sends `hi`
- **THEN** the user's bubble is as wide as `hi` and its padding, at the conversation's end, on the muted colour

### Requirement: The prompt's reason line fits its zone
An agent zone's reason (why the prompt is disabled, such as `the agent needs a login`) SHALL show in the prompt input's top addon, above the text and at full opacity, before the reason's buttons, and SHALL wrap at the zone's width, in a zone of any width the tab allows and from the first frame after a split; the reason's buttons SHALL go to a line of their own when they don't fit beside it. A zone that is connecting or whose agent is starting SHALL show no reason, as its input takes a prompt.

#### Scenario: Connecting after a split
- **WHEN** an agent zone is split and the new agent zone is connecting to the terminal server
- **THEN** its prompt input shows no reason, takes typing, and nothing in it reads one letter or one word per line

#### Scenario: A reason after a split
- **WHEN** an agent zone is split and the new agent zone shows `the agent can't be used` in its prompt input's top addon
- **THEN** the text reads across the zone on as few lines as the zone's width allows, not one letter or one word per line

### Requirement: Pending permission rows look dangerous
While a permission request is pending, its row SHALL be drawn as a destructive item: a warning icon as its media, a background tinted with the zone's destructive colour, a border in that colour, its allow options as destructive buttons and its reject options as outline buttons. Once answered or cancelled, the row SHALL go and the tool call's line SHALL be plain; a request naming no tool call SHALL become one plain line: a shield icon, its title, and the chosen option or that it was cancelled.

#### Scenario: A pending request
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`
- **THEN** the row shows a warning icon, a destructive border and tinted background, `Allow once` as a destructive button and `Reject` as an outline button

#### Scenario: Answered
- **WHEN** the user chooses `Reject` on that row
- **THEN** no warning icon, tint or destructive border remains, and the tool call's line reads its title with `Reject` in its description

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

### Requirement: A spinner while an agent works
While an agent zone's status is `working`, its status dot SHALL be drawn as a small spinner: on its zone header when the tab has two or more zones, and on its tab's face when the tab's shown status is `working` and one of the tab's working zones is an agent zone. Other statuses keep their dots, and a terminal's `working` record keeps its dot.

#### Scenario: Scrolled away
- **WHEN** an agent zone in a tab of two zones is working
- **THEN** its zone header shows a spinner in place of its status dot

#### Scenario: A background tab
- **WHEN** an agent in a background tab of one zone is working
- **THEN** that tab's face shows a spinner, and the green dot once the turn ends normally

### Requirement: Motion only while an agent works
Spinners and shimmering text SHALL advance in steps, at most 10 a second, from one clock for the whole window. The clock SHALL run only while some agent zone of the window is working, starting, or loading earlier messages, or while the conversation an agent zone shows has a step group whose summary spins because a running subagent holds it live, and SHALL NOT wake or redraw the window when none is. A group that is only waiting for a person SHALL NOT want the clock.

#### Scenario: Stops at the end of the turn
- **WHEN** the only working agent zone's turn ends and no subagent runs
- **THEN** the window's motion clock stops, and nothing in the window moves until an agent works again

#### Scenario: One clock for many zones
- **WHEN** two agent zones in different tabs are working
- **THEN** the window redraws for motion at most 10 times a second, not once per zone

#### Scenario: Loading earlier messages
- **WHEN** an idle agent zone's "Earlier messages" item is loading, and the page then arrives
- **THEN** the item's spinner turns while it loads, and the window's motion clock stops once the page is shown

#### Scenario: While the agent starts
- **WHEN** an agent zone shows its start's steps, and its agent then becomes ready
- **THEN** the running step's spinner turns while the agent starts, and the window's motion clock stops once the agent is ready, with no turn running

#### Scenario: A background subagent after its turn
- **WHEN** a subagent's start line holds its group live and the turn ends while the subagent runs, or waits for approval
- **THEN** the group's spinner and the line's shimmer keep turning, and the window's motion clock stops once the subagent ends

### Requirement: Earlier messages
When an agent session has entries before the oldest one its zone holds, the conversation SHALL start with an "Earlier messages" item, which takes no focus. When it scrolls into view, the zone SHALL fetch the entries before its oldest one, showing a spinner on the item until they arrive, then add them above. Fetched entries SHALL stay in the zone until it closes or its session is replayed again. When nothing earlier remains, the item SHALL go. A fetch SHALL belong to the connection it was asked on: a fetch not yet answered when the link drops SHALL fail, and SHALL NOT be sent on the next link or change what the zone shows after the reconnect. The spinner SHALL show only while a fetch is on its way.

#### Scenario: Scrolling to the top loads more
- **WHEN** an agent zone shows the newest page of a long conversation and the user scrolls to its top
- **THEN** the "Earlier messages" item shows a spinner, then the earlier entries appear above the ones the user was reading

#### Scenario: From the keyboard
- **WHEN** the prompt input has focus and the user presses shift-pageup until the zone's oldest entry is in view, then once more
- **THEN** the "Earlier messages" item comes into view and the earlier entries are fetched, and focus stays in the prompt input

#### Scenario: Everything loaded
- **WHEN** the user keeps scrolling up until the zone holds the session's whole log
- **THEN** the "Earlier messages" item is gone and the conversation starts with the first kept entry

#### Scenario: A short conversation
- **WHEN** an agent zone is opened on a session whose whole log fits in one page
- **THEN** the conversation shows no "Earlier messages" item

#### Scenario: A fetch that fails
- **WHEN** fetching earlier entries is refused, or the link to the endpoint goes down while it waits
- **THEN** the item says the earlier messages couldn't be loaded and why, with nothing else in the conversation changed, and the fetch is tried again the next time the item scrolls into view or is pressed

#### Scenario: A fetch not yet sent when the link drops
- **WHEN** a zone that holds two fetched pages asks for a third, and the link drops before the request is written, then comes back
- **THEN** the fetch fails, the zone shows the newest page again with the "Earlier messages" item, the session is still shown and not reported broken, and scrolling up fetches the earlier entries again

#### Scenario: A new session while a fetch is on its way
- **WHEN** an agent zone's agent has exited, a fetch of earlier entries is on its way, and the user continues the conversation in a new session that fails to start
- **THEN** the "Earlier messages" item shows no spinner, and the zone says why the new session didn't start

#### Scenario: Reattached
- **WHEN** a zone that had fetched earlier entries is restored after Brindle restarts
- **THEN** it shows the newest page again with the "Earlier messages" item, and scrolling up fetches the earlier entries again

#### Scenario: Titled from the first page
- **WHEN** a zone is restored on a long conversation the agent titled near its start
- **THEN** the zone's title and its tab's title are the conversation's title before any earlier entry is fetched

#### Scenario: A page that arrives in a hidden tab
- **WHEN** an agent zone showing the "Earlier messages" item has fetched a page, and the user switches to another tab before it arrives
- **THEN** the page is added and no further page is fetched until the zone is shown again and the item is still in view

### Requirement: Tool call details
A tool call's sheet SHALL show its detail: the whole title, when it has more than one line, in the code font and labelled `command` for an `execute` call and `title` otherwise; then the tool call's content items in the agent's order; then its locations as nested lines, each a path and its line. Raw input and raw result SHALL be shown, as text, only without content items. A text item SHALL be rendered as agent messages are, except in a review row. Where content was left out, the detail SHALL say how much.

#### Scenario: Raw input as the fallback
- **WHEN** a tool call has no content and a raw input holding a patch as text
- **THEN** its sheet shows that text

#### Scenario: Raw input hidden beside content
- **WHEN** a tool call has a file change and a raw input
- **THEN** its sheet shows the file change and not the raw input

#### Scenario: A cut diff says so
- **WHEN** a file change kept its first lines and counts 400 more
- **THEN** its detail ends with a line saying 400 more lines aren't shown

#### Scenario: The whole command
- **WHEN** the user opens the sheet of an `execute` tool call whose title is an 11-line command and whose content is a command output with no command line
- **THEN** the sheet shows the 11 lines as the agent sent them, labelled `command`, above the output

### Requirement: Opening a tool call row
A pointer press on the line of a tool call that has a detail SHALL open its sheet, and a press on another call's line while it is open SHALL show that call instead. A sheet SHALL stay on its call while the call changes. The line SHALL add no keyboard stop. A zone that starts a new session (a continue in a new session, New conversation, or a listed conversation taken in a stopped zone) SHALL close a tool call's sheet it shows.

#### Scenario: Opened with the pointer
- **WHEN** a tool call has a file change and the user presses its line
- **THEN** the file change shows in the zone's sheet

#### Scenario: Open rows survive updates
- **WHEN** a tool call's sheet is open and the agent appends to the call's command output
- **THEN** the sheet stays open and shows the new output

#### Scenario: Tab passes over a detail
- **WHEN** no sheet is open, the prompt input has focus and the user presses tab
- **THEN** focus goes to the zone's next stop, never to a tool call's line

#### Scenario: A new conversation forgets the old rows
- **WHEN** a tool call's sheet is open in a stopped zone and the user starts a new conversation in it
- **THEN** the sheet closes

### Requirement: Diffs in the conversation
A file change SHALL be shown with its operation and path, the path it came from for a move or copy, and its hunks' lines in the terminal's font family, each line with a sign (none for context, `+` for added, `−` for removed) and one line number (the new file's, a removed line's the old file's), added lines on the muted colour and removed lines on a tint of the destructive colour. A file change with no hunks SHALL show its operation and path alone.

#### Scenario: A modified file
- **WHEN** an open tool call row holds a `modify` of `/p/main.rs` with one removed and one added line among context
- **THEN** the row shows `/p/main.rs`, the removed line with `−`, the added line with `+`, and the context lines with no sign, each with its line number

#### Scenario: A change with no lines
- **WHEN** a tool call holds a `modify` of `/p/a.rs` with no hunks
- **THEN** its detail shows that `/p/a.rs` was modified, and no lines

### Requirement: Command output in the conversation
Command output SHALL be shown as a block in the terminal's font family, labelled with its command line when there is one, with its exit status or signal once known, in its tool call's sheet. While the sheet shows it and its content is at its end, new output SHALL stay in view as it arrives.

#### Scenario: Output as it arrives
- **WHEN** a running `execute` call's sheet is open, the user has scrolled it to its end, and its command prints more lines than the sheet holds
- **THEN** the latest line stays in view

#### Scenario: A failed command
- **WHEN** a command's output ends with exit status 2 and the user opens its tool call's sheet
- **THEN** its block shows the exit status 2

### Requirement: Copying tool call content
Each file change and each command output in a detail SHALL have a copy button, operated with the pointer. A file change SHALL copy as unified diff text, and command output as its text.

#### Scenario: Copy a diff
- **WHEN** the user clicks the copy button of a file change that removes `old();` and adds `new();` in `/p/main.rs`
- **THEN** the clipboard holds unified diff text naming `/p/main.rs` with a `-    old();` line and a `+    new();` line

#### Scenario: Copy output
- **WHEN** the user clicks the copy button of a command output whose text is `ok\n`
- **THEN** the clipboard holds `ok\n`

### Requirement: The conversations palette
`Agent Conversations…`, in an agent zone, SHALL open a palette listing the earlier conversations of that zone's agent profile in that zone's directory. `Continue Agent Conversation…`, in any pane, SHALL do the same for an agent profile: the config's one agent profile, or one chosen first from a list when it has several, and then in the directory chosen for it when the profile asks for one. The palette's title SHALL name the profile and the directory.

#### Scenario: Listed from an agent zone
- **WHEN** an agent zone of profile `Claude` in `~/src/brindle` runs Agent Conversations…, and the agent lists `Fix the upload test` and `Add paging`
- **THEN** the palette is titled with `Claude` and `~/src/brindle`, and lists both

#### Scenario: From a shell
- **WHEN** a shell in `~/src/brindle` has focus, the config has one agent profile `Claude`, which sets `ask_cwd = false`, and the user runs Continue Agent Conversation…
- **THEN** the palette lists `Claude`'s conversations in `~/src/brindle`

#### Scenario: Several agent profiles
- **WHEN** the config has agent profiles `Claude` and `Codex`, neither asking for its directory, and the user runs Continue Agent Conversation… from a shell
- **THEN** a list asks which, and choosing `Codex` lists `Codex`'s conversations

### Requirement: Conversation rows
Each row of the conversations palette SHALL show the conversation's title, or that it is untitled with the start of its id, and when it was last active when the agent says, in the order the agent lists them. When the agent has more than it listed, a last row SHALL ask for more, and SHALL add them below those shown. When it has none, the palette SHALL say that there is no earlier conversation in the directory.

#### Scenario: Title and time
- **WHEN** the agent lists `Fix the upload test`, last active two hours ago
- **THEN** its row shows that title and `2 hours ago`

#### Scenario: Untitled
- **WHEN** the agent lists a conversation with no title
- **THEN** its row reads `Untitled` followed by the start of its id

#### Scenario: More conversations
- **WHEN** the agent has more conversations than one page, and the user chooses the last row, `More…`
- **THEN** the next page's conversations are added below those shown

#### Scenario: None
- **WHEN** the agent has no conversation in that directory
- **THEN** the palette says there is no earlier conversation in that directory

### Requirement: The directory a list is for
The conversations listed SHALL be those of one directory: the one chosen in the directory palette, when the profile asked; an agent zone's own directory; for a terminal pane, its working directory when it runs on the agent profile's host; otherwise the profile's directory, else the home directory on its host. Conversations of other directories SHALL NOT be listed.

#### Scenario: The shell's directory
- **WHEN** a local shell is in `~/src/api` and the user lists the conversations of the local agent profile `Claude`, which sets `ask_cwd = false`
- **THEN** the conversations listed are those of `~/src/api`

#### Scenario: Another host
- **WHEN** a local shell is in `~/src/api` and the user lists the conversations of an agent profile that runs on the SSH host `A8` and sets `ask_cwd = false`
- **THEN** the conversations listed are those of that profile's directory on `A8`, or the home directory there

#### Scenario: A zone whose agent has another home
- **WHEN** the home directory `A8` says is `/home/u`, a ready zone of `A8 Claude` was started in `~/src/web` with `env.HOME = "/data/u"` so that its conversation is in `/data/u/src/web`, and the user lists `/home/u/src/web`
- **THEN** that zone isn't asked for the list: an agent is started for it in `/home/u/src/web`, and the list shows that directory's conversations

#### Scenario: Not told apart
- **WHEN** a zone is written with `~` and its conversation is not known yet, and the host's home is not known either
- **THEN** the zone is not taken to be in a directory written in full, and the list is asked of another agent

### Requirement: Which agent lists
A list for a profile SHALL be answered by a zone of that profile on that host whose agent is ready in the directory wanted, when the window has one. Otherwise Brindle SHALL start that profile's agent to list, the palette saying that it is starting, and SHALL end it when the palette closes without a choice. An agent that can't be started, needs a login, or can't list SHALL be said in the palette, with nothing listed.

#### Scenario: A running agent answers
- **WHEN** an agent zone's agent is ready and the user runs Agent Conversations… there
- **THEN** the list comes from that agent, and no other agent is started

#### Scenario: Started to list
- **WHEN** no agent of profile `Claude` runs and the user runs Continue Agent Conversation… from a shell
- **THEN** the palette says `Claude` is starting, and then lists its conversations

#### Scenario: Closed without a choice
- **WHEN** that palette is closed with escape
- **THEN** the agent started to list is ended, and no agent session is left for it

#### Scenario: An agent that can't list
- **WHEN** the profile's agent doesn't offer a list of conversations
- **THEN** the palette says the agent can't list conversations

#### Scenario: A login is needed
- **WHEN** the agent started to list needs a login
- **THEN** the palette says so and that opening the profile lets the user log in, and lists nothing

### Requirement: Where a chosen conversation opens
A conversation chosen from the palette SHALL open in the pane the palette was opened from when that pane is an agent zone with no agent running (stopped, or still choosing) and the list is of its directory. From any other pane, the palette SHALL ask whether to split the pane to the right, split it down, or open a new tab, and SHALL open the conversation there. Escape at that question SHALL return to the list.

#### Scenario: Into a stopped zone
- **WHEN** an agent zone's agent has exited, and the user chooses a conversation from its list
- **THEN** that zone shows the chosen conversation, its agent starting, and the stopped conversation is no longer shown

#### Scenario: From a shell, split
- **WHEN** a shell has focus and the user chooses a conversation, then Split Right
- **THEN** an agent zone showing that conversation opens to the shell's right, in the same tab

#### Scenario: From a shell, a new tab
- **WHEN** the user chooses a conversation from a shell, then New Tab
- **THEN** a new active tab shows that conversation

#### Scenario: From a running agent
- **WHEN** an agent zone's agent is working and the user chooses another conversation from its list
- **THEN** the palette asks where to open it, and the working zone is left as it is

#### Scenario: Back to the list
- **WHEN** the question shows and the user presses escape
- **THEN** the list shows again, with nothing opened

#### Scenario: Too small to split
- **WHEN** the pane is too small to split
- **THEN** Split Right and Split Down are disabled, and New Tab can be chosen

#### Scenario: A stopped zone in another directory
- **WHEN** a stopped `Claude` zone in `~/src/api` has focus, and the user lists `~/src/web`'s conversations through the directory palette, chooses one, and then New Tab
- **THEN** the conversation opens in a new tab whose zone is in `~/src/web`, and the stopped zone is left as it is

#### Scenario: The same directory written another way
- **WHEN** the home directory on `A8` is `/home/u`, a stopped `A8 Claude` zone was started in `~/src/web`, and the user lists `/home/u/src/web`'s conversations through the directory palette and chooses one
- **THEN** that zone shows the chosen conversation, its agent starting

#### Scenario: A stopped zone whose agent had another home
- **WHEN** the home directory `A8` says is `/home/u`, a stopped `A8 Claude` zone was started in `~/src/web` with `env.HOME = "/data/u"` so that its conversation is in `/data/u/src/web`, and the user lists `/home/u/src/web`'s conversations through the directory palette and chooses one
- **THEN** the palette asks where to open it, and the stopped zone is left as it is

### Requirement: A conversation already open is shown
A listed conversation that a zone of the window already shows SHALL be marked as open, and choosing it SHALL make that zone's tab active and focus the zone, starting nothing.

#### Scenario: Already open
- **WHEN** a zone in another tab shows the conversation `Add paging`, and the user chooses it from the list
- **THEN** that tab becomes active with that zone focused, and no agent is started

### Requirement: One agent start for a list and its choice
When Brindle started an agent to list, the conversation chosen SHALL be continued by that same agent, without another being started.

#### Scenario: Listed and continued
- **WHEN** the user lists `Claude`'s conversations from a shell, with no `Claude` agent running, and chooses one into a new tab
- **THEN** the conversation is shown by the agent that listed it, and the profile's command was started once

### Requirement: The choosing screen
An agent zone whose agent is choosing SHALL show, in the conversation's place, an empty state: an icon, `Choose a conversation`, the reason it holds (that a conversation is to be chosen or a new one started, or why not), and Conversations…, which opens the list for the zone, and New conversation, which starts one in the zone. An agent that can't list SHALL be offered New conversation alone, with that reason. The buttons SHALL be the zone's stops right after the prompt input.

#### Scenario: Choose from the screen
- **WHEN** a zone is choosing and the user presses Conversations… and chooses a conversation
- **THEN** the zone shows that conversation, and its prompt input takes a prompt once the agent is ready

#### Scenario: A new conversation
- **WHEN** a zone is choosing and the user presses New conversation
- **THEN** the agent starts a new conversation in the zone, as a newly opened agent zone has

#### Scenario: The list dismissed
- **WHEN** a choosing zone's list is closed with escape
- **THEN** the zone is still choosing, with both buttons

#### Scenario: Keyboard
- **WHEN** a zone is choosing and the user presses tab from its prompt input
- **THEN** focus reaches Conversations… and then New conversation

### Requirement: A choosing zone waits quietly
A choosing zone's prompt input SHALL take no prompt until a conversation starts. The zone SHALL show no working row, no spinner and no status that asks for attention, and SHALL raise no notification.

#### Scenario: No prompt yet
- **WHEN** a zone is choosing and the user types into its prompt input and presses enter
- **THEN** nothing is sent, and the reason line says a conversation is to be chosen first

#### Scenario: Nothing is working
- **WHEN** a zone in a background tab is choosing
- **THEN** its tab shows no spinner and no status dot for it

### Requirement: A stopped zone's choices
A zone whose agent exited or was lost SHALL offer, beside Continue conversation where it can continue, Conversations…, which lists its profile's conversations in its directory, and New conversation, which starts a new conversation in the zone in place of the stopped one. A zone whose agent profile no longer exists SHALL offer neither.

#### Scenario: Another conversation
- **WHEN** an agent zone's agent exited, and the user presses Conversations… and chooses a conversation
- **THEN** the zone shows the chosen conversation

#### Scenario: Start over
- **WHEN** an agent zone's agent exited and the user presses New conversation
- **THEN** the zone shows a new, empty conversation with its agent starting

#### Scenario: Can't continue, can choose
- **WHEN** an agent that offered neither `session/load` nor `session/resume` exits
- **THEN** the zone has no Continue conversation button, and has Conversations… and New conversation

#### Scenario: Profile deleted
- **WHEN** an agent zone's agent exited and its profile has since been removed from the config
- **THEN** the zone offers none of the three

### Requirement: A choice that can't be continued
When the agent refuses to continue a chosen conversation, a zone that was choosing SHALL be choosing again, showing the agent's message, and a zone opened for the choice SHALL show that the agent can't be used, with the message. A choice that can't be sent to the choosing agent, because its link is down or another choice is on its way, SHALL leave the zone choosing and SHALL say why as its reason, never be dropped without a word.

#### Scenario: Refused in a choosing zone
- **WHEN** a choosing zone's chosen conversation is answered by the agent with the error `no such session`
- **THEN** the zone is choosing again and shows `no such session`

#### Scenario: Chosen while the link is down
- **WHEN** a choosing zone's endpoint is reconnecting, and the user chooses a conversation from the palette
- **THEN** the palette closes, the zone is still choosing, and its reason says the choice wasn't sent because the connection to the terminal server is down

### Requirement: Slash command completion
When the first character of the prompt input's text that isn't whitespace is `/` and the cursor is in that word, an agent zone SHALL list above the input the commands that match the word typed after `/`: the agent's commands and Brindle's own (its option commands and zone commands), each with its input hint and description, Brindle's marked as Brindle's, names that start with the word first. The list SHALL follow the text as the user types, and SHALL NOT show when no command matches.

#### Scenario: Typing a slash
- **WHEN** the agent offers `compact`, `context` and `review`, and the user types `/`
- **THEN** the list shows all three with their descriptions, the first highlighted

#### Scenario: Narrowing
- **WHEN** the user then types `co`
- **THEN** the list shows `compact` and `context`, and not `review`

#### Scenario: No match
- **WHEN** the user types `/zzz`
- **THEN** no list shows

#### Scenario: Past the first word of an agent's command
- **WHEN** the user types `/compact keep the plan`
- **THEN** no list shows

#### Scenario: A slash later in the text
- **WHEN** the user types `see src/main.rs`
- **THEN** no list shows

#### Scenario: A space typed first
- **WHEN** the user types a space and then `/co`
- **THEN** the list shows `compact` and `context`, as it does without the space

#### Scenario: Brindle's commands are marked
- **WHEN** the agent offers the command `compact` and an option named `Mode`, and the user types `/`
- **THEN** the list shows `/compact` unmarked, then `/mode` and `/exit`, each marked as Brindle's

### Requirement: Whitespace before a slash command makes no difference
A prompt whose first character other than whitespace is `/` SHALL be treated as if that whitespace weren't there: an option command SHALL be carried out, and any other SHALL be sent to the agent without the whitespace before the `/`.

#### Scenario: An option command after a space
- **WHEN** the user sends ` /mode plan`, with a space before the slash
- **THEN** the agent is asked for the plan mode, and receives no prompt

#### Scenario: An agent's command after a space
- **WHEN** the agent offers the command `compact` and the user sends ` /compact`, with a space before the slash
- **THEN** the agent receives the prompt `/compact`

#### Scenario: Other prompts keep their whitespace
- **WHEN** the user sends a prompt whose first line is indented code
- **THEN** the agent receives it with its indentation

### Requirement: Choosing a slash command
While the command list shows, up and down SHALL move its highlight, enter and tab SHALL replace the typed word with the highlighted command's name followed by a space, and escape SHALL close the list until the text stops being a command word; none of these SHALL send the prompt, move keyboard focus or stop a turn. Enter SHALL run a fully typed zone command. A press on a row SHALL choose that command. A chosen command of the agent's SHALL be sent only when the user sends the prompt, as text.

#### Scenario: Enter takes the command
- **WHEN** the list shows `compact` highlighted and the user presses enter
- **THEN** the prompt input holds `/compact ` with the cursor at its end, nothing is sent, and the list is closed

#### Scenario: Then enter sends
- **WHEN** the user presses enter again
- **THEN** the agent receives the prompt `/compact`

#### Scenario: Escape closes the list
- **WHEN** the list shows while a turn is running and the user presses escape
- **THEN** the list closes, the turn goes on, and the text is unchanged

#### Scenario: Without a list, keys are as before
- **WHEN** no list shows and the user presses tab
- **THEN** focus moves to the zone's next stop

#### Scenario: A zone command typed in full
- **WHEN** the user types `/exit`, the list shows `/exit` highlighted, and the user presses enter
- **THEN** the zone closes as `/exit` closes it, after one enter

#### Scenario: A zone command typed in part
- **WHEN** the user types `/ex`, the list shows `/exit` highlighted, and the user presses enter
- **THEN** the prompt input holds `/exit ` and the zone stays open

### Requirement: Option commands
An agent zone SHALL offer one slash command of Brindle's own for each session option, named from the option's name in lower case with each run of other characters as one `-` (`/mode`, `/model`, `/thinking-level`, `/fast-mode`). When the agent offers a command of the same name, the agent's SHALL be the one offered.

#### Scenario: Listed with the agent's commands
- **WHEN** the agent offers the command `compact` and options named `Mode` and `Model`, and the user types `/mo`
- **THEN** the list shows `/mode` and `/model`, each described by its option's current value

#### Scenario: The agent has its own
- **WHEN** the agent offers a command named `model` and an option named `Model`
- **THEN** `/model` in the list is the agent's command, and sending `/model x` sends that text to the agent

### Requirement: Option commands by their long names
Every option command SHALL also be callable by `brindle:` followed by its name (`/brindle:model`), which SHALL always be Brindle's command whatever commands the agent offers, and SHALL behave as the short name does. The command list SHALL show an option command once: under its long name when the agent offers a command with its short name, or when the word typed starts with `brindle:`, and under its short name otherwise.

#### Scenario: The agent took the short name
- **WHEN** the agent offers a command named `model` and an option named `Model`, and the user types `/mo`
- **THEN** the list shows the agent's `/model` and Brindle's `/brindle:model`

#### Scenario: Setting by the long name
- **WHEN** that user sends `/brindle:model sonnet`
- **THEN** the agent is asked for `Sonnet`, and receives no prompt

#### Scenario: The long name with no conflict
- **WHEN** the agent offers no command named `mode` and the user sends `/brindle:mode plan`
- **THEN** the agent is asked for the plan mode, as `/mode plan` would ask

#### Scenario: Typing the prefix
- **WHEN** the session has options named `Mode` and `Model` and the user types `/brindle:`
- **THEN** the list shows `/brindle:mode` and `/brindle:model`

#### Scenario: Listed once
- **WHEN** the agent offers no command named `mode` and the user types `/mo`
- **THEN** the list shows `/mode`, and not `/brindle:mode`

### Requirement: Option commands stay in Brindle
A prompt that is an option command SHALL be carried out by Brindle, and SHALL NOT be sent to the agent, queued or added to the conversation as a user message. A prompt with more lines after the command's line SHALL NOT be an option command, and SHALL be sent as a prompt.

#### Scenario: Not a user message
- **WHEN** the user sends `/mode plan` and the agent confirms the plan mode
- **THEN** the agent received a request to set the mode and no prompt, and the conversation has no user message `/mode plan`

#### Scenario: More lines follow
- **WHEN** the user sends two lines, `/mode plan` and `then refactor it`
- **THEN** the agent receives both lines as one prompt, and no option is set

### Requirement: Setting an option with its command
After an option command and a space, the list SHALL show that option's choices that match the rest of the line, by name or value, without regard to case, all of them when nothing follows, with the current choice highlighted first. Enter SHALL ask the server to set the highlighted choice and empty the prompt input. An option command SHALL be carried out while a turn is running.

#### Scenario: Set the model by typing
- **WHEN** the model option's choices are `Opus` and `Sonnet`, and the user types `/model so` and presses enter
- **THEN** the agent is asked for `Sonnet`, the prompt input is empty, and the conversation has no user message for it

#### Scenario: All the choices
- **WHEN** the user types `/mode ` with a space
- **THEN** the list shows every choice of the mode option, the current one marked

#### Scenario: A choice with a space in its name
- **WHEN** the mode option has a choice named `Accept edits` and the user types `/mode accept e` and presses enter
- **THEN** the agent is asked for `Accept edits`

#### Scenario: During a turn
- **WHEN** a turn is running and the user sends `/mode plan`
- **THEN** the agent is asked for the plan mode at once, and nothing is queued

### Requirement: Option commands that name no choice
Text after an option command that matches none of its choices SHALL NOT be sent anywhere: the prompt input SHALL keep it and say the option has no such choice. An on/off option's command SHALL accept `on` and `off`, and SHALL flip the option when sent alone.

#### Scenario: No such choice
- **WHEN** the user types `/model gpt` and presses enter, and no choice matches
- **THEN** nothing is sent, the text stays, and the prompt input says the model has no choice `gpt`

#### Scenario: A toggle set by word
- **WHEN** the session has an on/off option `Fast mode` that is off, and the user sends `/fast-mode on`
- **THEN** the agent is asked to turn it on

#### Scenario: A toggle flipped
- **WHEN** `Fast mode` is on and the user sends `/fast-mode` alone
- **THEN** the agent is asked to turn it off

### Requirement: Session options under the prompt input
An agent zone SHALL show its session's options in the prompt input's bottom row, in the order mode, model, thinking level, model configuration, then the agent's others: an option with choices as a small button reading its name, muted, its current choice's name and a chevron; an on/off option as the same button reading its name, muted, `On` or `Off` and a chevron. It SHALL follow the session's options as they change, and SHALL show none when the session has none. None SHALL be a keyboard stop.

#### Scenario: Shown
- **WHEN** the session's options are a model `Opus`, a mode `Auto` and a thinking level `Medium`, named `Model`, `Mode` and `Effort`
- **THEN** the prompt input's bottom row shows buttons reading `Mode Auto`, `Model Opus` and `Effort Medium`, in that order

#### Scenario: Two defaults told apart
- **WHEN** the session's effort option and agent option, named `Effort` and `Agent`, both have `Default` current and the agent says nothing of what it resolves to
- **THEN** the buttons read `Effort Default` and `Agent Default`

#### Scenario: An option that is on
- **WHEN** the session's on/off option `Ultracode` is on
- **THEN** the bottom row shows a button reading `Ultracode On`, the name muted, with a chevron

#### Scenario: Follows the agent
- **WHEN** the agent reports the mode `Plan` current
- **THEN** the zone shows `Plan` in place of `Auto`

#### Scenario: No options
- **WHEN** the agent offers no options
- **THEN** the prompt input's bottom row shows no option buttons

### Requirement: Choosing a session option
A pointer press on an option's button SHALL open a menu anchored to it, headed by the option's name, listing that option's choices, grouped as the agent grouped them, with the current one marked, and choosing one SHALL ask the server to set it; an on/off option's menu SHALL list `On` and `Off`, the current one marked, and choosing the other SHALL ask for that value. The `agent_options` action SHALL list every option with its current value and lead to the same choices.

#### Scenario: Pick a model with the pointer
- **WHEN** the user presses `Model Opus` in the prompt input and chooses `Sonnet` from the menu that opens under it, headed `Model`
- **THEN** the agent is asked for `Sonnet`, and once it confirms the button reads `Model Sonnet`

#### Scenario: From the keyboard
- **WHEN** the user runs Agent Options… from the command palette, chooses the mode option, and chooses `Plan`
- **THEN** the agent is asked for `Plan`

#### Scenario: A toggle
- **WHEN** the session's `Fast mode` is off, and the user presses its button `Fast mode Off` in the prompt input and chooses `On` from the menu that opens under it, headed `Fast mode`, with `Off` marked
- **THEN** the agent is asked to turn `Fast mode` on, and once it confirms the button reads `Fast mode On`

### Requirement: A session option shows what the server reports
The value an agent zone shows for an option SHALL change only when the server reports the option changed, never when the user chooses. A request to set an option that the server refuses SHALL show its reason on the window's notice line and change nothing.

#### Scenario: Not changed until confirmed
- **WHEN** the user chooses `Sonnet` and the agent hasn't answered
- **THEN** the zone still shows `Opus`

#### Scenario: Refused
- **WHEN** the user chooses a model while an earlier change is still unanswered
- **THEN** the notice line says a change is in progress, and the options are unchanged

### Requirement: Stepping the mode
The `agent_next_mode` action SHALL ask the server to set the session's mode option to the choice after its current one, wrapping to the first. The command palette SHALL list it as Next Agent Mode, and Agent Options…, while an agent zone is active and its session has such an option, and neither in a terminal zone.

#### Scenario: Next mode
- **WHEN** the mode option's choices are `Manual`, `Accept edits` and `Plan` with `Accept edits` current, and the user runs Next Agent Mode
- **THEN** the agent is asked for `Plan`

#### Scenario: Wraps
- **WHEN** `Plan`, the last choice, is current and the user runs Next Agent Mode
- **THEN** the agent is asked for `Manual`

#### Scenario: No mode option
- **WHEN** the session has no option of category mode
- **THEN** the command palette doesn't list Next Agent Mode

### Requirement: A pointer press keeps focus in the zone
A pointer press of any button in an agent zone on anything that doesn't take focus itself (message text, a thought's label, a tool call row, a message's copy button, the "Earlier messages" item, the jump-to-end button, the space between them) SHALL put keyboard focus in the zone's prompt input. A press on a control that takes focus (the prompt input, a button of a permission row, the login row, the queue row, the stop button) SHALL give focus to that control.

#### Scenario: A press on a message
- **WHEN** the prompt input has focus and the user presses on the text of an agent message
- **THEN** the prompt input still has focus, and typed text goes into it

#### Scenario: A press on a thought's label
- **WHEN** the prompt input has focus and the user presses a closed thought's label
- **THEN** the thought opens and the prompt input still has focus

#### Scenario: A press on a tool call row
- **WHEN** the prompt input has focus and the user presses the line of a tool call row that opens
- **THEN** the row opens and the prompt input still has focus

#### Scenario: A press on a message's copy button
- **WHEN** the prompt input has focus and the user presses an agent message's copy button
- **THEN** the clipboard holds the message's Markdown source, and the prompt input still has focus

#### Scenario: From a permission button to the text
- **WHEN** a permission row's `Reject` button has focus and the user presses on a message's text
- **THEN** the prompt input has focus

#### Scenario: Escape after a press
- **WHEN** a turn is running, the user presses on a message's text, then presses escape
- **THEN** the turn ends as cancelled

#### Scenario: A press in an inactive zone
- **WHEN** a tab holds a terminal zone with focus and an agent zone, and the user presses on a message's text in the agent zone
- **THEN** the agent zone is the active zone and its prompt input has focus

#### Scenario: A press on a permission button
- **WHEN** the prompt input has focus and the user presses a pending permission row's `Reject` button
- **THEN** the agent receives `Reject`

### Requirement: A focused permission button is in view
When keyboard focus moves with tab or shift-tab onto a button of a pending permission row that isn't wholly in view, a subagent's in the main conversation included, the conversation SHALL scroll the least distance that shows the row, its top when the row is taller than the view. When a permission button has focus and the user scrolls its row wholly out of view, focus SHALL go back to the prompt input.

#### Scenario: Tab to a request below the view
- **WHEN** the user has scrolled up, a permission request arrives below the view, and the user presses tab in the prompt input
- **THEN** the conversation scrolls to show the request's row with its `Reject` button focused, and enter answers `Reject`

#### Scenario: A request already in view
- **WHEN** a pending permission row is wholly in view and the user tabs onto its button
- **THEN** the conversation doesn't scroll

#### Scenario: Scrolled away from a focused button
- **WHEN** a permission row's button has focus and the user scrolls the row out of view with the wheel
- **THEN** the prompt input has focus, and the request stays pending

#### Scenario: More subagents' requests than fit
- **WHEN** nine subagents' requests wait in the main conversation, which shows its end, and the user presses tab in the prompt input
- **THEN** the oldest request's row is wholly in view with its first button focused

### Requirement: Attachments in the prompt input
An agent zone SHALL show the attachments waiting to go with the next prompt as a row of items above the prompt input's text, each with its kind, its name and, for text, its size. Sending the prompt SHALL send them with it and clear them once the server accepts it; one attached after its enter SHALL stay for the next prompt, and a refused prompt SHALL keep its attachments. Blank text SHALL NOT be sent, unless it holds a pasted attachment's marker. The items SHALL NOT be keyboard stops.

#### Scenario: Sent with the prompt
- **WHEN** the prompt input holds one text attachment and the user types `why?` and presses enter
- **THEN** the agent receives the prompt with the attachment, and the input has neither text nor attachments

#### Scenario: Attached during the send
- **WHEN** a prompt's text attachment is still being sent to the server and the user attaches the file `late.rs`
- **THEN** the prompt goes without `late.rs`, which is still in the prompt input's row once the prompt is accepted

#### Scenario: Attachments need words
- **WHEN** the prompt input holds an attachment and no text, and the user presses enter
- **THEN** nothing is sent, and the attachment stays

#### Scenario: A marker alone
- **WHEN** the prompt input holds only the marker of a pasted attachment, and the user presses enter
- **THEN** the agent receives the attachment alone, with no text

#### Scenario: Refused
- **WHEN** the server refuses a prompt that has an attachment
- **THEN** the text and the attachment both stay, with the reason beside the input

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

### Requirement: Attachment limits are said when attaching
Adding a ninth attachment SHALL be refused: the window's notice line SHALL say a prompt takes at most 8, and the attachments already there SHALL stay. A text or an image longer than 5 MiB, and an image that would bring a prompt's images over 8 MiB, SHALL be refused outright, never shortened or shrunk: the notice line SHALL say how long it is and what the limit is, and nothing SHALL be attached.

#### Scenario: A ninth attachment
- **WHEN** the prompt input holds 8 attachments and the user attaches a file
- **THEN** the notice line says a prompt takes at most 8 attachments, and 8 remain

#### Scenario: Output that is too long
- **WHEN** the user runs Send Last Command Output to Agent for a command that printed 6 MiB
- **THEN** nothing is attached, the notice line says the output is 6 MiB and an attachment takes at most 5 MiB, and the terminal keeps focus

#### Scenario: A dropped file that is too long
- **WHEN** the user drops a 7 MiB text file on the zone of an agent on an SSH host
- **THEN** it isn't attached, and the notice line names the file, its size and the limit

#### Scenario: Output that used to be too long
- **WHEN** the user runs Send Last Command Output to Agent for a command that printed 1 MiB
- **THEN** the output is attached whole

#### Scenario: Too many image bytes
- **WHEN** the prompt input holds two 3 MiB images and the user pastes a third
- **THEN** it isn't attached, and the notice line says a prompt takes at most 8 MiB of images

### Requirement: Attaching a file by path
The `agent_attach_file` action SHALL ask for a path and attach it as a link, as typed, without checking it; the agent reads the file on its own host, where a relative path is relative to the session's working directory. The command palette SHALL list it as Attach File… while an agent zone is active.

#### Scenario: A relative path
- **WHEN** the user runs Attach File…, types `src/main.rs` and presses enter
- **THEN** the prompt input shows a link attachment `main.rs`, and focus is back in the prompt input

#### Scenario: Cancelled
- **WHEN** the user runs Attach File… and presses escape
- **THEN** nothing is attached

### Requirement: Dropping files on an agent zone
Files dropped on an agent zone SHALL be attached. A file that is a PNG, JPEG, GIF or WebP image, as its first bytes say, SHALL be attached as an image, wherever the agent runs. Otherwise, when the zone's agent runs on this machine, each SHALL be a link to its path; when it runs on another host or in a container, a file that is text SHALL be attached as text under its file name, and any other SHALL be refused. A directory, and a file that can't be read, SHALL be refused. Each refusal SHALL name the file and the reason on the window's notice line, and SHALL NOT stop the other files being attached.

#### Scenario: A local agent
- **WHEN** the user drops `/home/u/a.rs` on the zone of an agent that runs on this machine
- **THEN** the prompt input shows a link attachment to `/home/u/a.rs`

#### Scenario: A remote agent
- **WHEN** the user drops a 2 KiB text file `notes.md` on the zone of an agent on an SSH host
- **THEN** the prompt input shows a text attachment `notes.md` holding the file's text

#### Scenario: An image, for a remote agent
- **WHEN** the user drops `logo.png` and `notes.md` on that zone
- **THEN** `logo.png` is attached as an image and `notes.md` as text

#### Scenario: An image, for a local agent
- **WHEN** the user drops `logo.png` on the zone of an agent that runs on this machine
- **THEN** the prompt input shows an image attachment `logo.png`, not a link

#### Scenario: Not text, for a remote agent
- **WHEN** the user drops `archive.zip` on the zone of an agent on an SSH host
- **THEN** it isn't attached, and the notice line says `archive.zip` is neither text nor an image that can be attached

#### Scenario: A name that lies
- **WHEN** the user drops a text file named `notes.png` on the zone of an agent on an SSH host
- **THEN** it is attached as text

### Requirement: Sending a command's output to an agent
In a terminal zone, the `send_last_output_to_agent` action SHALL attach the output of the last command, named by its command line when the shell reported one, to an agent zone's prompt as a text attachment. It SHALL then show that agent zone with keyboard focus in its prompt input, and SHALL NOT send anything: the output reaches the agent only when the user sends the prompt.

#### Scenario: The last command's output
- **WHEN** the user ran `cargo test` in a terminal tab, one agent zone is open in another tab, and the user runs Send Last Command Output to Agent
- **THEN** the agent's tab is active, its prompt input has focus and a text attachment named `cargo test` holding that output, and the agent has received nothing

#### Scenario: No command line known
- **WHEN** the shell reported no command line for the last command, in a tab titled `zsh`
- **THEN** the attachment is named `output from zsh`

### Requirement: What output a terminal sends
The output sent from a terminal SHALL be the text Copy Last Command Output would copy, with lines joined by a line feed on every platform: what the terminal shows, without the prompt or the command line. When Copy Last Command Output would copy nothing, nothing SHALL be attached, the terminal SHALL keep focus, and the window's notice line SHALL say why: that the shell has sent no prompt marks, or that the last command's output is no longer in the scrollback or was empty.

#### Scenario: The same text as copying
- **WHEN** the user ran `printf 'one\ntwo\n'` and runs Send Last Command Output to Agent
- **THEN** the attachment's text is `one` and `two` on two lines, the same text Copy Last Command Output copies, without the prompt line

#### Scenario: Colours are not sent
- **WHEN** the command printed its output in red
- **THEN** the attachment holds the output's characters and no escape sequence

#### Scenario: A wrapped line
- **WHEN** the output holds one long line the terminal wrapped over two rows
- **THEN** the attachment holds it as one line

#### Scenario: Output that has scrolled away
- **WHEN** the last command printed more lines than the scrollback holds, so that its output has left the scrollback, and the user runs Send Last Command Output to Agent
- **THEN** nothing is attached, the terminal keeps focus, and the notice line says the output is no longer in the scrollback

#### Scenario: A shell without prompt marks
- **WHEN** the shell has sent no prompt mark and the user runs Send Last Command Output to Agent from a key bound to it (the palette doesn't list it then)
- **THEN** nothing is attached, the terminal keeps focus, and the notice line says the shell sends no prompt marks

### Requirement: When Send Last Command Output to Agent is listed
The command palette SHALL list Send Last Command Output to Agent only once the terminal has received a prompt mark, as Copy Last Command Output is, and never in an agent zone.

#### Scenario: No shell integration
- **WHEN** a terminal has received no prompt mark
- **THEN** the command palette doesn't list Send Last Command Output to Agent

#### Scenario: In an agent zone
- **WHEN** an agent zone is active and the user opens the command palette
- **THEN** Send Last Command Output to Agent is not listed

### Requirement: Choosing the agent for a command's output
When the window has several agent zones, sending a command's output to an agent SHALL first list them, the most recently focused first, each by its tab's and zone's titles, and attach to the one the user chooses; escape SHALL attach nothing. With one agent zone it SHALL be used without asking. With none, the window's notice line SHALL say no agent zone is open.

#### Scenario: Two agents
- **WHEN** two agent zones are open and the user runs Send Last Command Output to Agent
- **THEN** a list shows both, the one focused last first, and choosing the second attaches the output there

#### Scenario: No agent
- **WHEN** no agent zone is open and the user runs Send Last Command Output to Agent
- **THEN** the notice line says no agent zone is open, and the terminal keeps focus

### Requirement: Attachments in the conversation
A user message SHALL list its attachments under its text, inside its bubble, each as an attachment: a link with its name and its path, a text attachment with its name and size, an image with its name, type and size; one with a place in the text is shown there instead (requirement "A placed attachment in the conversation"). They SHALL add no keyboard stop. A waiting or held prompt's row SHALL say how many attachments it has.

#### Scenario: Shown with the message
- **WHEN** the user sends `why?` with a text attachment `cargo test` and a link to `src/main.rs`
- **THEN** the user message shows `why?`, an attachment `cargo test` with its size, and `src/main.rs`

#### Scenario: One bubble with its attachment
- **WHEN** the user sends `hi` with an image attachment `shot.png`
- **THEN** one bubble holds `hi` and, under it, the attachment `shot.png`, its left edge at one x beside both

### Requirement: Opening a text attachment
A pointer press on a text attachment SHALL open a sheet over the zone, titled with its name, and fetch its text from the server, showing it in the sheet in the terminal's font family; until it arrives the sheet SHALL show that it is loading. Escape, its close button, a press outside it or a second press on the attachment SHALL close it, focus going to the attachment's row, which the press focused. When the server no longer keeps the text, the sheet SHALL say so. An agent zone SHALL hold the text of the open attachment only.

#### Scenario: Opened
- **WHEN** the user presses the `cargo test` attachment
- **THEN** a sheet titled `cargo test` shows it is loading, then the attached output

#### Scenario: Closed with escape
- **WHEN** that sheet is open and the user presses escape
- **THEN** the sheet closes, and the attachment's row has keyboard focus

#### Scenario: After a relaunch
- **WHEN** Brindle is quit and launched again, and the user opens the same attachment in the restored zone
- **THEN** the same output shows

#### Scenario: No longer kept
- **WHEN** the server can't read the attachment's text any more and the user presses it
- **THEN** the sheet says the text is no longer kept

#### Scenario: A queued prompt
- **WHEN** a prompt with two attachments waits in the queue
- **THEN** its row above the prompt input says it has 2 attachments

### Requirement: A new conversation's starting options
An agent zone of a profile with starting options SHALL show setting them as its running start step until the server has set them, and SHALL show the agent's options as each answer changes them. A prompt from `brindle agent -p`, or one queued while the agent starts, SHALL be sent only after they are set. A starting option the agent doesn't offer, and one it refuses, SHALL show as a warning notice in the conversation, and SHALL NOT keep the prompt from being sent.

#### Scenario: A first prompt after the options
- **WHEN** the user runs `brindle agent Agent -p hi`, and profile `Agent` sets `options = { mode = "plan" }`
- **THEN** the agent receives the request setting its mode to `plan` before the prompt `hi`, the zone shows the mode `plan` and the notice `Mode: Plan`, and the conversation shows the user message `hi`

#### Scenario: A typed prompt after the options
- **WHEN** profile `Agent` sets `options = { mode = "plan" }`, and the user types `go` and presses enter before the agent has answered `initialize`
- **THEN** the agent receives the request setting its mode to `plan` before the prompt `go`

#### Scenario: An option the agent doesn't offer
- **WHEN** profile `Agent` sets `options = { speed = "fast" }`, which its agent doesn't offer, and the user runs `brindle agent Agent -p hi`
- **THEN** the conversation shows a warning notice that the starting option `speed` isn't one the agent offers, and then the user message `hi`

### Requirement: Pasting an image
Pasting into an agent zone's prompt input with an image on the clipboard and no text SHALL attach the image. Text on the clipboard SHALL be pasted as "A large paste becomes a text attachment" says, whether or not an image is there too. The `agent_paste_image` action SHALL attach the clipboard's image whatever else it holds, and the command palette SHALL list it as Paste Image while an agent zone is active. An image that can't be attached, or no image, SHALL be said on the notice line.

#### Scenario: A screenshot on the clipboard
- **WHEN** the clipboard holds a PNG screenshot and no text, and the user pastes into the prompt input
- **THEN** the prompt input shows an image attachment, and its text is unchanged

#### Scenario: Text and an image
- **WHEN** the clipboard holds both text and an image, and the user pastes
- **THEN** the text is inserted and nothing is attached, and Paste Image then attaches the image

#### Scenario: A type that can't be attached
- **WHEN** the clipboard holds a TIFF image and the user runs Paste Image
- **THEN** nothing is attached, and the notice line says PNG, JPEG, GIF and WebP images can be attached

#### Scenario: No image
- **WHEN** the clipboard holds only text and the user runs Paste Image
- **THEN** nothing is attached, and the notice line says the clipboard holds no image

### Requirement: An attached image is previewed
An image waiting in the prompt input SHALL show a small preview of itself in its item, with its name and size. An image whose bytes can't be drawn SHALL show a plain image icon instead, and SHALL still be sent.

#### Scenario: Preview
- **WHEN** the user pastes a screenshot
- **THEN** its item in the prompt input shows a small picture of the screenshot, and its size

### Requirement: Opening an image in the conversation
In the conversation an image attachment SHALL show its name, type and size. A pointer press SHALL open a sheet, as for a text attachment, and fetch the image, showing how much has arrived, then the image, scaled whole into the sheet. When the server no longer keeps the image, or its bytes can't be drawn, the sheet SHALL say so. An agent zone SHALL hold only the image of the open attachment, and SHALL draw only images the user attached and images the agent sent to the user as files.

#### Scenario: Opened
- **WHEN** the user presses the attachment of an image they sent
- **THEN** a sheet shows the image arriving, then the image

#### Scenario: After a relaunch
- **WHEN** Brindle is quit and launched again, and the user opens the same attachment in the restored zone
- **THEN** the same image shows

#### Scenario: An agent's image is not drawn
- **WHEN** an agent's message holds a Markdown image
- **THEN** it is named, as before, and never fetched or drawn

### Requirement: Opening a long text attachment
Opening a text attachment longer than 256 KiB SHALL fetch and show its first 256 KiB in the sheet, with a line saying how long the whole is.

#### Scenario: A 3 MiB log
- **WHEN** the user opens a 3 MiB text attachment
- **THEN** its sheet shows the first 256 KiB, with a line saying the attachment is 3 MiB

### Requirement: Sending attachments shows progress and can be stopped
While a prompt's attachments are being sent to the server, the prompt input SHALL show that it is sending and how much of them the server has (for a server that acknowledges nothing, such as this machine's, how much was written to it), and SHALL start no second send before the prompt is accepted. Escape, or the prompt input's stop button, SHALL stop the send: nothing reaches the agent, the server keeps nothing of it, and the text and the attachments stay in the prompt input.

#### Scenario: Progress
- **WHEN** the user sends a prompt with a 5 MiB image over a slow connection
- **THEN** the prompt input shows it is sending, with the amount sent growing, and then the user message appears

#### Scenario: Progress is what arrived
- **WHEN** 1 MiB of a 5 MiB image has reached a remote's server
- **THEN** the prompt input says that about 1 MiB was sent, and not what Brindle has handed to `ssh`

#### Scenario: Stopped
- **WHEN** the user presses escape while the image is half sent
- **THEN** the send stops, the agent receives nothing, and the text and the image are still in the prompt input

### Requirement: File mentions
When the word around the prompt input's cursor starts with `@`, at the start of the text or after whitespace or a pasted attachment's marker, and the rest holds only letters, digits and `.`, `_`, `-`, `/`, `\`, `~` or `+`, an agent zone SHALL list the matching files of the session's working directory, on the agent's host, above the input, by relative paths. The list SHALL follow the text as typed, and SHALL NOT show when no file matches.

#### Scenario: Typing a mention
- **WHEN** the session's directory holds `src/main.rs`, `docs/main.md` and `README.md`, and the user types `look at @mai`
- **THEN** the list shows `src/main.rs` and `docs/main.md`, the first highlighted, and not `README.md`

#### Scenario: An e-mail address
- **WHEN** the user types `mail me@main`
- **THEN** no list shows

#### Scenario: No match
- **WHEN** the user types `@zzzz` and no path matches it
- **THEN** no list shows

#### Scenario: Slash commands first
- **WHEN** the agent offers the command `compact` and the user types `/co`
- **THEN** the slash command list shows, and no file is looked for

#### Scenario: Against a marker
- **WHEN** the input holds the marker of a pasted attachment and the user types `@mai` right after it
- **THEN** the list shows the files that match `mai`

### Requirement: Choosing a mentioned file
While the file list shows, up and down SHALL move its highlight, enter and tab SHALL attach the highlighted file as a link, exactly as Attach File attaches the same path, and escape SHALL close the list until the text stops being that word. None of these SHALL send the prompt, move keyboard focus or stop a turn. A press on a row SHALL choose that file.

#### Scenario: Enter attaches
- **WHEN** the list for `look at @mai` shows `src/main.rs` highlighted and the user presses enter
- **THEN** the prompt input shows a link attachment `main.rs`, its text is `look at @main.rs `, nothing is sent, and the list is closed

#### Scenario: Then the prompt carries the link
- **WHEN** the user types `please` and presses enter
- **THEN** the agent receives the prompt `look at @main.rs please` with a link to `src/main.rs` in the session's directory

#### Scenario: Escape closes the list
- **WHEN** the file list shows and the user presses escape
- **THEN** the list closes, the text is unchanged, and nothing is attached

#### Scenario: A ninth attachment
- **WHEN** the prompt input holds 8 attachments and the user chooses a mentioned file
- **THEN** the notice line says a prompt takes at most 8 attachments, 8 remain, and the text keeps its `@` word

### Requirement: Nothing is attached without a choice
A file SHALL be attached from a mention only when the user chooses it from the list. A prompt sent with an `@` word in its text SHALL be sent with that text as typed, and with no attachment for it.

#### Scenario: A path typed out
- **WHEN** the user types `see @src/main.rs` and presses enter while no list shows
- **THEN** the agent receives the prompt `see @src/main.rs` with no attachment

### Requirement: Which files a mention lists
A mention's list SHALL leave out hidden files and directories (a name starting with `.`, and on Windows one marked hidden) unless what follows the `@` starts with `.`, SHALL never look inside version-control and build directories (`.git`, `.hg`, `.svn`, `.jj`, `node_modules`, `target`, `__pycache__`), SHALL list a symbolic link that leads to a file by its own path and never follow one, and SHALL list no directories. It SHALL also leave out what the project's ignore files leave out.

#### Scenario: Hidden files
- **WHEN** the session's directory holds `.env/main.txt` and `src/main.rs`, and the user types `@main`
- **THEN** the list shows `src/main.rs` and not `.env/main.txt`

#### Scenario: Asking for hidden files
- **WHEN** the user types `@.env`
- **THEN** the list shows `.env/main.txt`

#### Scenario: Build output
- **WHEN** the session's directory holds `target/debug/main.rs` and `node_modules/main.js`, and the user types `@main`
- **THEN** neither is listed

#### Scenario: Files the repository ignores
- **WHEN** the session's directory is a git repository whose `.gitignore` says `dist/` and `*.log`, it holds `dist/main.js`, `main.log` and `src/main.rs`, and the user types `@main`
- **THEN** the list shows `src/main.rs` and neither `dist/main.js` nor `main.log`

### Requirement: The order of mentioned files
A mention's list SHALL put first the files whose names start with what follows the `@`, then those whose paths hold it, then those whose paths hold its characters in order, and within each the shorter paths first.

#### Scenario: Names first
- **WHEN** the session's directory holds `docs/domain.md` and `src/main.rs`, and the user types `@main`
- **THEN** `src/main.rs` is listed before `docs/domain.md`

#### Scenario: Shorter first
- **WHEN** the session's directory holds `a/b/main.rs` and `main.rs`, and the user types `@main`
- **THEN** `main.rs` is listed before `a/b/main.rs`

### Requirement: Mentions on a server that can't search
When the terminal server the zone's session runs on doesn't offer file searches, typing `@` SHALL show no list and no error, and the `@` word SHALL stay plain text in the prompt.

#### Scenario: An older server
- **WHEN** the zone's session runs on a server that doesn't offer file searches, and the user types `look at @mai`
- **THEN** no list shows, nothing is attached, and the text is `look at @mai`

### Requirement: Review rows
A `think` tool call whose raw result or raw input is a JSON object holding a `review` object with a `status` string SHALL be shown as a review row: a shield icon, and on its line the review's status in words followed by its risk level when it has one. The raw result's review SHALL win over the raw input's. Its text items SHALL show in its sheet as plain text with their line breaks, labelled `review`. Any other `think` tool call SHALL stay an ordinary tool row.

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
- **WHEN** the user opens that review's sheet, its text item reading `Status: Approved`, `Action: exec …` and `Risk: low` on lines of their own
- **THEN** the sheet shows those lines one under another, labelled `review`

#### Scenario: Not a review
- **WHEN** the agent reports a `think` tool call whose raw input has no `review`
- **THEN** its row shows the thinking icon and no review words

### Requirement: A command the server runs for an agent is shown in its tool call
When a tool call's content names a terminal the server runs for the agent, its row's detail SHALL show that command's output as a command output block, labelled with the command line and directory, holding the output written before the tool call named it as well as after, and showing the exit status once the command exits.

#### Scenario: The command's output in its row
- **WHEN** an agent creates a terminal for `sh -c 'printf "one\ntwo\n"; exit 3'`, then sends a tool call whose content names that terminal
- **THEN** the tool call's row holds an output block labelled `sh -c printf "one\ntwo\n"; exit 3` with the text `one` and `two` and exit status 3

#### Scenario: Output written before the tool call
- **WHEN** a command the agent created prints a line before the agent sends the tool call that names its terminal
- **THEN** the row's output block holds that line

### Requirement: Context usage under the prompt input
An agent zone whose conversation has a usage SHALL show it in the prompt input's bottom row, after its options, as a small button reading the share of the window used, rounded down, and `context`; resting the pointer on it SHALL show a card with `Context`, the tokens used and the window's size, shortened, and a bar of the share. It SHALL follow the usage, keep it while the agent is stopped, and show nothing without one. A press SHALL change nothing, and it SHALL NOT be a keyboard stop.

#### Scenario: Shown
- **WHEN** the conversation's usage is 29754 tokens of 400000
- **THEN** the prompt input's bottom row shows `7% context` after its options, and resting the pointer on it shows `Context`, `29.8k / 400k` and a bar 7% full

#### Scenario: Follows the agent
- **WHEN** the agent then reports 52000 tokens of 400000
- **THEN** the zone shows `13% context`

#### Scenario: No usage
- **WHEN** the agent has sent no usage
- **THEN** nothing about usage shows in the prompt input

#### Scenario: No window size
- **WHEN** the conversation's usage is 9449 tokens of a window of size 0
- **THEN** the zone shows `9.4k context`, and its card shows no bar

#### Scenario: Not a stop
- **WHEN** the prompt input has focus and the user presses tab
- **THEN** focus doesn't land on the usage

### Requirement: The session's cost under the prompt input
An agent zone whose conversation has a cost SHALL show it as the last row of the context usage's card, `Cost` and the amount: the conversation's total as its host's ledger counts it, every agent process of it included, else the agent's own figure. With no usage, the context usage's button SHALL read the amount alone and its card hold only what else it has. The cost SHALL NOT change whether the usage is marked nearly full.

#### Scenario: Beside the usage
- **WHEN** the conversation's usage is 43983 tokens of 1000000 and its cost 0.2040919 USD
- **THEN** the zone shows `4% context`, and resting the pointer on it shows a card ending in `Cost` and `$0.20`

#### Scenario: Alone
- **WHEN** the conversation has a cost of 0.25 USD and no usage
- **THEN** the zone shows `$0.25`

#### Scenario: Another currency
- **WHEN** the conversation's cost is 0.2 EUR and it has no usage
- **THEN** the zone shows `0.20 EUR`

#### Scenario: A continued conversation
- **WHEN** the conversation's first agent process reported 0.30 USD billed, its current one reports 0.12 USD, and the host's ledger counts 0.42 USD billed for the conversation
- **THEN** the card's `Cost` row reads `$0.42`

#### Scenario: No ledger
- **WHEN** the conversation's host keeps no ledger and the agent reports a cost of 0.12 USD
- **THEN** the card's `Cost` row reads `$0.12`

### Requirement: A nearly full context window is marked
The context usage's button SHALL be drawn in the theme's warning colour once 80% or more of the window is used, or while the account's limit nearest its end is marked, and as the option buttons are otherwise or when the window's size is 0 and no limit is marked.

#### Scenario: Nearly full
- **WHEN** the conversation's usage is 340000 tokens of 400000
- **THEN** the zone shows `85% context` in the warning colour

#### Scenario: Just under
- **WHEN** the conversation's usage is 319999 tokens of 400000
- **THEN** the zone shows `79% context`, drawn as the option buttons are

#### Scenario: A limit near its end
- **WHEN** the conversation's usage is 29754 tokens of 400000 and the account's `seven_day` window is at 0.85
- **THEN** the zone shows `7% context` in the warning colour

### Requirement: Renaming an agent's tab names its conversation
When the user renames a tab through the rename prompt and its active zone is an agent zone whose agent is ready and takes a title, Brindle SHALL ask the server to give the conversation that title. Clearing a tab's title, a title equal to the conversation's, a restored tab's title, and an agent that is stopped or doesn't take a title SHALL send nothing. A refusal SHALL show its reason on the window's notice line. The tab's title SHALL stay the manual one in every case.

#### Scenario: Renamed
- **WHEN** a tab's active zone runs a fake ACP agent that takes a title, and the user renames the tab `Build`
- **THEN** the agent receives `session/set_title` with `Build`, and the tab reads `Build`

#### Scenario: An agent that can't take a title
- **WHEN** the agent didn't advertise the title capability, and the user renames its tab `Build`
- **THEN** the agent receives nothing, and the tab reads `Build`

#### Scenario: Cleared
- **WHEN** the user clears a renamed agent tab's title
- **THEN** the agent receives nothing, and the tab reads the zone's title again

#### Scenario: A shell zone active
- **WHEN** a tab holds an agent zone and a shell zone, the shell zone is active, and the user renames the tab
- **THEN** the agent receives nothing

### Requirement: A continued conversation's options
An agent zone whose conversation is continued SHALL say the agent is starting until the server has set back the option values the continued agent didn't keep, and SHALL show the agent's options as each answer changes them, ending with the conversation's values. Each value set back SHALL show as an info notice in the conversation, and a value the agent no longer offers as a warning notice.

#### Scenario: Continue conversation with the model and mode set back
- **WHEN** the user chose the model `Sonnet` and the mode `Plan` in an agent zone, the agent exited, the user pressed Continue conversation, and the continued agent answers with the model `Opus` and the mode `Default`
- **THEN** the agent receives the request setting the model to `sonnet`, then the one setting the mode to `plan`, the zone's options show the model `sonnet` and the mode `plan` once it is ready, and the conversation shows a notice that the agent didn't keep the conversation's Model, which was set back to Sonnet

### Requirement: The plan above the prompt input
While its session has a plan, an agent zone SHALL show it between the conversation and the prompt input, in view as the conversation scrolls. Closed, a checklist plan SHALL be one line: `Plan: ` and the text of the item in progress, else of the first pending one (`Plan` alone with neither), and `D of T done`. A Markdown plan's line SHALL be its first heading, else its first line. It SHALL follow the plan as the agent changes it, and go when the session has no plan.

#### Scenario: Shown while working
- **WHEN** the agent reports a plan of seven items with three completed and `Run the tests` in progress
- **THEN** a line above the prompt input reads `Plan: Run the tests` and `3 of 7 done`

#### Scenario: Stays in view
- **WHEN** the agent then streams a reply longer than the zone
- **THEN** the plan's line is still in view above the prompt input

#### Scenario: Follows the agent
- **WHEN** the agent reports `Run the tests` completed and `Fix the lint` in progress
- **THEN** the line reads `Plan: Fix the lint` and `4 of 7 done`

#### Scenario: No plan
- **WHEN** the session has no plan
- **THEN** nothing shows between the conversation and the prompt input for one

### Requirement: Dismissing the plan
Each plan's line SHALL have a dismiss mark, operated with the pointer, which asks the server to dismiss that plan. The `agent_dismiss_plan` action SHALL ask it to dismiss every plan the zone shows, and the command palette SHALL list it as Dismiss Agent Plan only while the session has a plan. A plan SHALL go from the zone when the server says it is removed, and SHALL come back if the agent later changes it. A refused request SHALL show its reason on the window's notice line.

#### Scenario: Dismissed from the palette
- **WHEN** a plan shows `5 of 7` after the agent has finished its work, and the user runs Dismiss Agent Plan
- **THEN** the plan goes from above the prompt input

#### Scenario: Dismissed with the pointer
- **WHEN** two plans show and the user presses the dismiss mark of the second
- **THEN** the second goes and the first stays

#### Scenario: It comes back when the agent moves on
- **WHEN** the user dismissed a plan and the agent later reports it with another item completed
- **THEN** the plan shows again, with the new count

#### Scenario: After a relaunch
- **WHEN** the user dismissed a plan, quits Brindle and launches it again
- **THEN** the restored zone shows no plan

### Requirement: The open plan
An open plan SHALL list its items in the agent's order, each with a mark for its status and its text rendered as agent messages are, completed and cancelled items muted and high-priority items marked. A Markdown plan SHALL show its text rendered, and its file's path when it has one. The list SHALL be no taller than a part of the zone and SHALL scroll within itself. Status SHALL never be shown by colour alone.

#### Scenario: A checklist
- **WHEN** an open plan has a completed, an in-progress and a pending item
- **THEN** the three show in order, each with its own status mark, the completed one muted

#### Scenario: A long plan
- **WHEN** an open plan has 60 items
- **THEN** the list scrolls within itself, and the conversation and the prompt input keep their places

#### Scenario: Several plans
- **WHEN** the session has two plans
- **THEN** both show, in the order the agent first sent them, each with its own line

### Requirement: Opening and closing the plan
A plan SHALL start closed, unless `[agent] plan_details` says otherwise. A pointer press on its line, and the `toggle_agent_plan` action, SHALL open or close it for the zone, and it SHALL stay as the user left it while the agent changes the plan. The command palette SHALL list Toggle Agent Plan only while the active agent zone's session has a plan. The plan SHALL add no keyboard stop.

#### Scenario: Opened from the palette
- **WHEN** a closed plan shows and the user runs Toggle Agent Plan
- **THEN** its items show, and running it again leaves the one line

#### Scenario: Stays open
- **WHEN** the plan is open and the agent reports an item completed
- **THEN** the plan is still open, with that item marked completed

#### Scenario: Not listed without a plan
- **WHEN** the session has no plan and the user opens the command palette
- **THEN** Toggle Agent Plan is not listed

#### Scenario: Tab passes over it
- **WHEN** a plan shows, the prompt input has focus and the user presses tab
- **THEN** focus goes to the zone's next stop, never into the plan

#### Scenario: A press keeps typing in the prompt input
- **WHEN** the user presses the plan's line with the pointer, then types
- **THEN** the plan opens or closes, and the typing goes into the prompt input

### Requirement: The account's limits under the prompt input
An agent zone whose conversation holds the agent's quota, else `_claude/rateLimit`, with a window it can show SHALL show each such window as a section of the context usage's card, after its counts and before the cost: `5h` for `five_hour`, `Week` for `seven_day`, else the name as sent, then the share used rounded down and `resets` with the time to its reset, over a bar of the share, the window nearest its limit first. It SHALL follow the conversation and stay while the agent is stopped.

#### Scenario: Shown
- **WHEN** the conversation's usage is 29754 tokens of 400000, its cost 0.20 USD, and `_claude/rateLimit` holds `five_hour` at 0.17 resetting in 3 hours 20 minutes and `seven_day` at 0.81 resetting in 2 days 5 hours
- **THEN** the zone shows `7% context`, and its card shows the context's counts, then `Week 81% · resets 2d` and `5h 17% · resets 3h`, each over a bar, then `Cost` and `$0.20`

#### Scenario: The nearer window changes
- **WHEN** the agent then sends `_claude/rateLimit` with `five_hour` at 0.92 resetting in 40 minutes and `seven_day` at 0.85
- **THEN** the card's first limit section reads `5h 92% · resets 40m`

#### Scenario: No usage or cost
- **WHEN** the conversation holds `_claude/rateLimit` with `seven_day` at 0.5 resetting in 3 days, and no usage or cost
- **THEN** the zone shows `Week 50%`, and its card `Week 50% · resets 3d`

#### Scenario: No limits
- **WHEN** the agent has sent no quota and no `_claude/rateLimit`
- **THEN** the card shows no limit section

#### Scenario: The agent's quota first
- **WHEN** the conversation holds the agent's quota with pool `plan`'s meter `five_hour` at `usedPercent` 10.6 over `PT5H` resetting in 2 hours, and `_claude/rateLimit` with `five_hour` at 0.3
- **THEN** the card shows `5h 10% · resets 2h` and no section from `_claude/rateLimit`

### Requirement: Which window is nearest its limit
The window shown SHALL be the one with the largest share used. Between windows with the same share, it SHALL be the one `rateLimitType` names, else the one whose reset comes first. A window SHALL be shown only with a share used and a reset time it can read.

#### Scenario: A tie
- **WHEN** `_claude/rateLimit` holds `five_hour` and `seven_day` both at 0.5, with `rateLimitType` `seven_day`
- **THEN** the zone shows the `Week` window

#### Scenario: Only the top level
- **WHEN** `_claude/rateLimit` has no `unifiedWindows` but `rateLimitType` `five_hour`, `utilization` 0.3 and a `resetsAt` 2 hours away
- **THEN** the zone shows `5h 30% · resets 2h`

#### Scenario: A window without a share
- **WHEN** `_claude/rateLimit` has no `unifiedWindows`, `rateLimitType` `five_hour` and no `utilization`
- **THEN** nothing about limits shows

### Requirement: The time to a limit's reset
The time to a reset SHALL read in whole minutes under an hour (at least `1m`), in whole hours under a day, and in whole days from a day, each rounded down. The zone SHALL keep the text true as time passes, without a new update from the agent.

#### Scenario: Units
- **WHEN** the shown window resets in 59 minutes 30 seconds, then in 23 hours 59 minutes, then in 1 day 23 hours, then in 20 seconds
- **THEN** its reset reads `resets 59m`, `resets 23h`, `resets 1d` and `resets 1m`

#### Scenario: Time passes
- **WHEN** the zone shows `5h 40% · resets 2h` and two minutes later the window resets in 1 hour 59 minutes, the agent having sent nothing
- **THEN** the zone shows `5h 40% · resets 1h`

### Requirement: A window whose reset has passed is left out
A window whose reset time has passed SHALL NOT be shown, since its share is from before the reset. The nearest of the remaining windows SHALL show instead, and nothing about limits when none remains, until the agent sends limits again.

#### Scenario: The nearer window reset
- **WHEN** the zone shows `5h 92% · resets 1m` beside `seven_day` at 0.85, and the five-hour window's reset passes
- **THEN** the zone shows `Week 85% · resets` and the time to the weekly reset

### Requirement: A limit near its end is marked
A limit section SHALL be drawn in the theme's warning colour when its window's status warns or is reached (Claude's other than `allowed`, the quota's `warning` or `exceeded`) or 80% or more of it is used, and muted otherwise; the context usage's button SHALL be in the warning colour while the window nearest its limit is. The context's counts and each window SHALL each follow their own rule.

#### Scenario: Claude warns
- **WHEN** the shown window is `seven_day` at 0.77 with status `allowed_warning`
- **THEN** its section `Week 77% · resets …` is in the warning colour, and so is the context usage's button

#### Scenario: Nearly used
- **WHEN** the shown window is `five_hour` at 0.8 with status `allowed`
- **THEN** `5h 80% · resets …` is in the warning colour

#### Scenario: Apart from the context
- **WHEN** the conversation's usage is 29754 tokens of 400000 and the shown window warns
- **THEN** the card's `29.8k / 400k` stays as it is, and only the limit's section is in the warning colour

#### Scenario: The quota warns
- **WHEN** the agent's quota holds a `P7D` meter at `usedPercent` 60 with status `warning`
- **THEN** its section `Week 60% · resets …` is in the warning colour

#### Scenario: The quota is ok
- **WHEN** the agent's quota holds a `PT5H` meter at `usedPercent` 30 with status `ok`
- **THEN** its section `5h 30% · resets …` is muted

### Requirement: A reached limit says so
When a window's status is Claude's `rejected` or the quota's `exceeded`, or a quota meter's share is 100% or more, its section SHALL show its name and `limit reached` in place of its share, with its reset, in the warning colour, and its bar full.

#### Scenario: Reached
- **WHEN** the shown window is `five_hour` at 1.0 with status `rejected`, resetting in 2 hours 10 minutes
- **THEN** the card shows `5h limit reached · resets 2h` in the warning colour

#### Scenario: The quota exceeded
- **WHEN** the agent's quota holds a `PT5H` meter at `usedPercent` 100 with status `exceeded`, resetting in 30 minutes
- **THEN** the card shows `5h limit reached · resets 30m` in the warning colour

### Requirement: Unreadable limits change nothing else
A `_claude/rateLimit` the zone can't read SHALL show nothing about limits, and a window in it the zone can't read SHALL be left out while the others show. The usage, cost and session SHALL go on unchanged.

#### Scenario: Not an object
- **WHEN** the conversation's `_claude/rateLimit` is `"busy"`
- **THEN** nothing about limits shows, and the usage under the prompt input shows as before

#### Scenario: One bad window
- **WHEN** `unifiedWindows` holds `five_hour` with `utilization` `"high"` and `seven_day` at 0.4 resetting in 3 days
- **THEN** the zone shows `Week 40% · resets 3d`

### Requirement: The context usage's button without a usage
With neither a usage nor a cost, while the account's limits show, the context usage's button SHALL read the nearest window's name and share, as `Week 50%`. The limits SHALL take no press or focus.

#### Scenario: Limits alone
- **WHEN** the conversation holds `_claude/rateLimit` with `seven_day` at 0.5 resetting in 3 days, and no usage or cost
- **THEN** the button reads `Week 50%`

### Requirement: The login methods from the keyboard
The login row's method group SHALL be one keyboard stop: up and down SHALL move to and choose the previous or next enabled method, wrapping, and space SHALL choose the focused one.

#### Scenario: Down from the first
- **WHEN** the group has focus on `Log in with Google`, followed by `API Key`, and the user presses down
- **THEN** `API Key` is chosen and has focus

### Requirement: What isn't a keyboard stop in an agent zone
Conversation lines (relayed text's marker lines among them), copy buttons, attachments, citations, option buttons, the add button, the context usage, the plan and the scrollbar SHALL NOT be keyboard stops; each has an action or a press instead.

#### Scenario: Tab from the prompt
- **WHEN** the prompt input has focus, nothing is queued, pending or running, and the user presses tab
- **THEN** focus stays on the prompt input

### Requirement: A long tool detail
In a pending permission request, a file change SHALL show its first 16 lines and a command output its last 16; one with more SHALL end in a `Show all` button, which opens the tool call's sheet. A tool call's sheet SHALL show every line it holds.

#### Scenario: A long output
- **WHEN** a pending permission's tool call holds a command output of 40 lines
- **THEN** the request shows the last 16 lines and `Show all`, and pressing `Show all` opens the call's sheet holding all 40 lines

#### Scenario: Closing the sheet
- **WHEN** that sheet is open and the user presses escape
- **THEN** the sheet closes and keyboard focus is back where it was before the sheet opened

### Requirement: One attachment open at a time
An agent zone SHALL show one sheet at a time, an attachment's, a tool call's or a relayed text's: a press on another attachment, tool call line or relayed text's line while one is open SHALL open that one instead.

#### Scenario: Another attachment
- **WHEN** the `cargo test` attachment's sheet is open and the user presses the `main.rs` attachment
- **THEN** the sheet shows `main.rs`

#### Scenario: From an attachment to a tool call
- **WHEN** the `cargo test` attachment's sheet is open and the user presses a tool call's line
- **THEN** the sheet shows that tool call

#### Scenario: From a tool call to a relayed text
- **WHEN** a tool call's sheet is open and the user presses a relayed text's line
- **THEN** the sheet shows that relayed text whole

### Requirement: Notices in the conversation
A notice SHALL be one muted, small line in the conversation with an icon for its level: `info` for information, `triangle-alert` for a warning, and `circle-alert` for an error, an error's line in the destructive colour. A notice SHALL take no focus.

#### Scenario: An error notice
- **WHEN** the agent's turn fails and the zone adds an error notice
- **THEN** its line shows the `circle-alert` icon and is in the destructive colour

#### Scenario: Information
- **WHEN** the zone adds a notice that the conversation continues an earlier one
- **THEN** its line shows the `info` icon, muted

### Requirement: Lines above the conversation
The reconnecting banner and a profile's or an endpoint's notes SHALL each show above the conversation as an alert with no title, its text as the description, in the default colours.

#### Scenario: Reconnecting
- **WHEN** an agent zone's endpoint link is down
- **THEN** an alert above the conversation says the zone is reconnecting

### Requirement: A failed fetch of earlier messages is pressable
When fetching earlier entries failed, the "Earlier messages" item SHALL read that the earlier messages couldn't be loaded and why, as a link-style button in the destructive colour that asks again when pressed, and SHALL take no focus.

#### Scenario: Pressed after a failure
- **WHEN** the item says the earlier messages couldn't be loaded, and the user presses it
- **THEN** the zone asks for the earlier entries again, and the item shows its spinner

### Requirement: A tool call's status on its line
A tool call's line SHALL show its status: pending or in progress with its title shimmering while the turn works, and dimmed otherwise; completed plain; and failed, or completed with its last command output exiting non-zero or by a signal, in the destructive colour.

#### Scenario: Pending, then completed
- **WHEN** during a working turn the agent reports tool call `Read main.rs` as pending, then as completed
- **THEN** its title shimmers, then its line is plain

#### Scenario: Unfinished after the turn
- **WHEN** a tool call is still pending when its turn ends
- **THEN** its line is dimmed and doesn't shimmer

#### Scenario: A command that failed
- **WHEN** a tool call's command output ends with exit status 1 and the call completes
- **THEN** its line is drawn in the destructive colour, with no badge

### Requirement: The prompt input's add button
An agent zone's prompt input SHALL show an add button at the start of its bottom row. A pointer press on it SHALL open a menu anchored to it holding Attach File… and Paste Image, each running that action for the zone as the command palette does. The button SHALL NOT be a keyboard stop, and a press on it SHALL leave keyboard focus in the prompt input once the menu closes.

#### Scenario: Attach a file from the menu
- **WHEN** the user presses the add button and chooses Attach File…
- **THEN** Attach File… runs for that zone, as if run from the command palette

#### Scenario: Tab passes over it
- **WHEN** the prompt input has focus and the user presses tab
- **THEN** focus doesn't land on the add button

### Requirement: Which notices a conversation draws
An agent zone SHALL draw a notice according to the `[agent] transcript` setting:
- at `verbose`, every notice;
- at `normal`, every notice except `detail` ones;
- at `quiet`, only warnings and errors whose weight is `normal`.

Messages, thoughts, tool calls, permissions, plans and alerts SHALL be drawn at every setting. A changed setting SHALL apply to open zones without restarting them. A hidden notice SHALL stay in the session's log.

#### Scenario: Normal hides bookkeeping
- **WHEN** the setting is `normal` and the log holds the `detail` notice `the agent offered 112 commands; 100 are kept`
- **THEN** the conversation doesn't show it

#### Scenario: Verbose shows it
- **WHEN** the user changes the setting to `verbose` and the config reloads
- **THEN** the open zone shows the notice where it sits in the log

#### Scenario: Quiet keeps warnings
- **WHEN** the setting is `quiet`, and the log holds the `info` notice `Mode: Plan` and a `warning` that a permission request was answered cancelled
- **THEN** the conversation shows the warning and not `Mode: Plan`

### Requirement: Toggle Detail Notices
The command palette's Toggle Detail Notices SHALL make the focused agent zone draw every notice its setting hides, and run again SHALL hide them again. It SHALL apply to that zone only and last until the zone closes.

#### Scenario: Showing hidden notices in one zone
- **WHEN** the setting is `normal`, two agent zones hold `detail` notices, and the user runs Toggle Detail Notices in the first
- **THEN** the first zone shows its `detail` notices and the second doesn't

### Requirement: Zone commands
An agent zone SHALL offer commands of Brindle's own that act on the zone, `/exit`, and `/clear` and `/rename` where they are available, whatever the agent offers. Each SHALL also be callable by `brindle:` followed by its name. When the agent offers a command with a zone command's name, Brindle's SHALL be the one listed and run, and the agent's SHALL NOT be listed. An option whose command would take a zone command's name SHALL take the next free one.

#### Scenario: Offered with no agent commands
- **WHEN** the agent offers no commands and no options, and the user types `/e`
- **THEN** the list shows `/exit`, marked as Brindle's, described as closing the zone and ending its agent

#### Scenario: The agent offers its own exit
- **WHEN** the agent offers commands named `exit` and `compact`, and the user types `/ex`
- **THEN** the list shows Brindle's `/exit` once, and sending `/exit` closes the zone, the agent receiving no prompt

#### Scenario: The agent offers its own rename
- **WHEN** the agent takes a title and offers a command named `rename`, and the user types `/ren`
- **THEN** the list shows Brindle's `/rename` once, marked as Brindle's, with the hint `<title>`

#### Scenario: The long name
- **WHEN** the user sends `/brindle:exit`
- **THEN** the zone closes as `/exit` closes it

#### Scenario: An option with the same name
- **WHEN** the session has an option named `Exit` and the user types `/exit`
- **THEN** the list shows Brindle's `/exit` and the option's `/exit-2`

### Requirement: Zone commands stay in Brindle
A prompt that is a zone command alone on its line, after any whitespace, SHALL be carried out by Brindle, the prompt input emptied, and SHALL NOT be sent to the agent, queued or added to the conversation. A prompt with more lines after the command's line SHALL be sent as a prompt. Text after a zone command that takes nothing SHALL be kept in the input with the reason. A launch's first prompt and a queued or held prompt SHALL stay text.

#### Scenario: Not a user message
- **WHEN** the user sends `/exit` and confirms where asked
- **THEN** the agent received no prompt, and nothing was queued

#### Scenario: More lines follow
- **WHEN** the user sends two lines, `/exit` and `then summarise`
- **THEN** the agent receives both lines as one prompt, and the zone stays open

#### Scenario: Text after it
- **WHEN** the user types `/exit now` and presses enter
- **THEN** nothing is sent, the zone stays open, the text stays, and the prompt input says `/exit` takes nothing after it

#### Scenario: Text after /clear
- **WHEN** the user types `/clear all` and presses enter
- **THEN** nothing is sent, the conversation stays, the text stays, and the prompt input says `/clear` takes nothing after it

#### Scenario: A rename's title is not a prompt
- **WHEN** the agent takes a title, and the user sends `/rename Build`
- **THEN** the agent received no prompt, and nothing was queued

#### Scenario: A first prompt stays text
- **WHEN** Brindle is launched with `brindle agent Fake -p /exit`
- **THEN** the agent receives the prompt `/exit` once it is ready, and the zone stays open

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

### Requirement: When an agent profile asks for its directory
An agent profile that asks for its directory (see "An agent profile's ask_cwd"), opened from a window that already has a tab (a shortcut, the new-tab palette, the profile menu, a new tab of the default profile), SHALL open the directory palette for the profile's host instead of a tab, and SHALL open the tab once a directory is chosen. Escape or a press outside SHALL close the palette and open nothing.

#### Scenario: A shortcut asks
- **WHEN** the agent profile `Claude` sets no `cwd` and the user presses its ctrl-alt-N shortcut
- **THEN** the directory palette opens, its title naming `Claude`, and the window has as many tabs as before

#### Scenario: Escape opens nothing
- **WHEN** the directory palette is open for `Claude` and the user presses escape
- **THEN** the palette closes, no tab opens, no agent is started, and keyboard focus is back on the tab that had it

#### Scenario: A profile with a directory
- **WHEN** the agent profile `Claude` sets `cwd = "~/notes"` and no `ask_cwd`, and the user opens it from the new-tab palette
- **THEN** no directory palette opens, and its agent session starts in `~/notes`

#### Scenario: The window's first tab
- **WHEN** the default profile is an agent profile with no `cwd`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session in the home directory, and no directory palette

#### Scenario: The first tab on a remote with a default directory
- **WHEN** the default profile is the agent profile `A8 Claude` with no `cwd`, on remote `A8` with `cwd = "/srv/app"`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session on `A8` in `/srv/app`, and no directory palette

### Requirement: The directory palette's rows
The directory palette SHALL list the rows "The order of the directory palette's rows" names. A directory under the home directory of the profile's host SHALL show with `~`, on this machine and on a remote alike, folders listed under a typed path included; but while the typed text is a full path, every row SHALL show its full path. As it opens, the first row that can be chosen SHALL be highlighted, and enter SHALL open the agent's tab in the highlighted row's directory.

#### Scenario: Where the shell is
- **WHEN** the active zone's local shell is in `~/src/api`, `~/src/web` and `~/notes` are recent in that order, and the user opens the local agent profile `Claude`, which has no `cwd`
- **THEN** the palette lists `~/src/api  active zone`, `~/src/web  recent`, `~/notes  recent`, `~  home directory`, the first highlighted, and enter opens a tab whose agent session starts in `~/src/api`

#### Scenario: Another host
- **WHEN** the active zone is a local shell in `~/src/api` and the user opens the SSH agent profile `A8 Claude`, which has no `cwd`, with `/srv/app` recent on `A8`
- **THEN** the palette lists `/srv/app  recent` and `~  home directory`, and `~/src/api` isn't listed

#### Scenario: The home directory
- **WHEN** the user highlights the `~` row and presses enter
- **THEN** a tab opens whose agent session starts in the home directory on the profile's host

#### Scenario: Filtering
- **WHEN** the palette lists `~/src/api`, `~/src/web` and `~`, and the user types `web`
- **THEN** only `~/src/web` is listed, highlighted

#### Scenario: A full path typed
- **WHEN** the home directory is `/home/u`, `~/src/api` is listed as recent, and the user types `/home/u/s`, under which `/home/u/src` is a folder
- **THEN** the palette lists `/home/u/s`, `/home/u/src`, and `/home/u/src/api  recent`; and with `~/s` typed instead, `~/s`, `~/src`, and `~/src/api  recent`

#### Scenario: Under a remote's home
- **WHEN** the home directory on `A8` is `/home/u`, `/home/u/src/api` is recent there, `A8` is connected, and the user opens `A8 Claude`, which has no `cwd`
- **THEN** the palette lists `~/src/api  recent`, then `~  home directory`

#### Scenario: One directory recorded two ways
- **WHEN** the home directory on `A8` is `/home/u`, and both `~/src/api` and `/home/u/src/api` were recorded as recent there
- **THEN** once `A8` has said its home directory, the palette lists `~/src/api  recent` once

### Requirement: Typing a directory
Text that starts as a path on the profile's host (`/` or `~`, and on this machine on Windows a drive letter such as `C:\`) SHALL list first that path, then the folders it completes to on that host (those in its parent whose names start with its last part, at most 50), following the text as it changes, as that host's terminal server answers. The typed path SHALL be choosable unless the server says it isn't a directory; each folder listed SHALL be choosable. Other text SHALL filter the rows.

#### Scenario: Folders on the host
- **WHEN** `/srv` on `A8` holds the folders `app`, `api` and `logs`, and the user types `/srv/ap` in the palette for `A8 Claude`
- **THEN** the palette lists `/srv/ap` first, then `/srv/api` and `/srv/app`, and `/srv/logs` isn't listed

#### Scenario: Not a directory
- **WHEN** the user types `/srv/nothing` and `A8` has no such directory
- **THEN** the `/srv/nothing` row says `not found` and can't be chosen

#### Scenario: A directory typed whole
- **WHEN** the user types `/srv/app` and presses enter
- **THEN** a tab opens whose agent session on `A8` starts in `/srv/app`

#### Scenario: A drive on Windows
- **WHEN** on Windows `C:\src` holds the folders `brindle` and `bricks`, and the user types `C:\src\bri` in the palette for a local agent profile
- **THEN** the palette lists `C:\src\bri` first, then `C:\src\bricks` and `C:\src\brindle`

### Requirement: Completing a typed directory
Tab in the directory palette SHALL put the highlighted row's directory, ending in a separator, in the text, which then lists that directory's folders. On the typed path's own row it SHALL instead complete the text to the longest start the listed folders share, when that is longer. A directory under the host's home directory SHALL be put in the text starting with `~`, and text that starts with `~` SHALL keep it. Keyboard focus SHALL stay in the palette.

#### Scenario: Into a folder
- **WHEN** the user has typed `/srv/ap`, presses down to highlight `/srv/app`, and presses tab
- **THEN** the text reads `/srv/app/`, and the palette lists the folders in `/srv/app`

#### Scenario: The shared start
- **WHEN** `~/src` holds only the folders `brindle` and `brindle-site`, the user types `~/src/b` and presses tab with the typed row highlighted
- **THEN** the text reads `~/src/brindle`

#### Scenario: Under the home directory
- **WHEN** the home directory is `/home/u`, and the user highlights the recent row `~/src` and presses tab
- **THEN** the text reads `~/src/`, and the palette lists the folders in `/home/u/src`

#### Scenario: On Windows
- **WHEN** on Windows the home directory is `C:\Users\u`, and the user highlights the recent row `~/src` and presses tab
- **THEN** the text reads `~\src\`, and the palette lists the folders in `C:\Users\u\src`

### Requirement: Recent agent directories
Opening an agent zone with a new session in a known directory (a tab, a split, a conversation opened into a new zone, New conversation) SHALL record that directory as its host's most recent, removing an equal one. At most 20 directories SHALL be kept per host, and 16 hosts. Every agent profile on a host SHALL share its list, and no other host's SHALL be offered. A restored or attached zone, and an agent started in the home directory by default, SHALL record nothing.

#### Scenario: Offered next time
- **WHEN** the user opens `Claude` in `~/src/api` from the palette, closes the tab, and opens `Codex`, another local agent profile with no `cwd`, from a tab whose zone is in `~`
- **THEN** the palette lists `~  active zone`, then `~/src/api  recent`

#### Scenario: From the command line too
- **WHEN** the user runs `brindle agent Claude -d ~/src/web` and later opens `Claude` from the profile menu
- **THEN** the palette lists `~/src/web` as recent

#### Scenario: No repeats
- **WHEN** `~/src/api` and then `~/src/web` were recorded, and the user opens an agent in `~/src/api` again
- **THEN** the recent rows are `~/src/api`, then `~/src/web`, each once

#### Scenario: Hosts apart
- **WHEN** `/srv/app` was recorded on `A8` and the user opens a local agent profile
- **THEN** `/srv/app` isn't listed

### Requirement: A recent directory that is gone
A recent directory that the host's terminal server says isn't a directory SHALL be listed muted, marked `not found`, and SHALL NOT be highlighted or chosen; it SHALL stay recorded until it falls past the bound or is forgotten. `picker_kill` (ctrl-shift-delete) on a recent row SHALL forget that directory for the host.

#### Scenario: Removed since
- **WHEN** `~/src/old` is recent and has been removed, and the user opens the palette
- **THEN** its row reads `~/src/old  not found`, muted, and down skips it

#### Scenario: Forgotten
- **WHEN** the user highlights the recent row `~/src/web` and presses ctrl-shift-delete
- **THEN** the row disappears, and the next palette for that host doesn't list `~/src/web`

### Requirement: A host that can't check directories
When the profile's host can't be reached, or its terminal server doesn't take directory lookups, the palette SHALL open at once and list the active zone's, the recent and the home rows, choosable and unchecked. A typed path SHALL be listed alone, choosable, saying that it couldn't be checked and why. The palette SHALL NOT wait for the host before it opens.

#### Scenario: Offline host
- **WHEN** `A8` can't be reached and the user opens `A8 Claude`, with `/srv/app` recent there
- **THEN** the palette opens at once listing `/srv/app` and `~`, and typing `/srv/x` lists only `/srv/x`, saying it couldn't be checked because `A8` can't be reached

### Requirement: A chosen directory that is gone when the agent starts
An agent started in a directory chosen in the directory palette that is no longer a directory on its host when it starts SHALL NOT be started anywhere else: its zone SHALL say that it can't start there, naming the directory and the host, a remote by its name in the config (never its SSH target) and this machine as "this machine", as a terminal's refusal does.

#### Scenario: Removed after the choice
- **WHEN** the user chooses `/srv/app` for `A8 Claude`, and `/srv/app` is removed on `A8` before the agent starts
- **THEN** the zone says the agent can't start because `/srv/app` isn't a directory on `A8`, and no agent runs

#### Scenario: The remote's name, not its SSH target
- **WHEN** the agent profile `A8 Claude` runs on the remote `a8`, whose target is `dev@A8:2222`, and an alert names its host
- **THEN** the alert says `a8`, and not `dev@A8:2222`

### Requirement: An agent zone shows its directory
An agent zone SHALL show the directory its agent works in, from its first frame and in every phase. The breadcrumb above the prompt input SHALL show it as its first item, and the prompt input SHALL NOT show it. The home directory SHALL be written `~`. A path longer than 40 characters SHALL keep only its last two components after `…/`. A remote host SHALL be named first. The full path SHALL be the label's tooltip.

#### Scenario: A local directory
- **WHEN** the user opens a Claude zone in `/home/u/src/api`, which isn't in a git repository
- **THEN** the breadcrumb directly above the prompt input reads `~/src/api` and `Main conversation`, the directory's tooltip reads `/home/u/src/api`, and the prompt input's bottom row holds no directory

#### Scenario: A remote, long directory
- **WHEN** the user opens `A8 Claude` in `/srv/projects/customer-portal/services/billing-api`
- **THEN** the label reads `A8:…/services/billing-api`

#### Scenario: Shown while starting
- **WHEN** the agent is still starting
- **THEN** the label already shows the directory

### Requirement: Prompts while the agent starts
From the moment an agent zone opens, its prompt input SHALL take typing, attachments and `@` file searches, and nothing SHALL reach the agent before it is ready. Enter while the agent starts SHALL queue the prompt with its attachments in the session's queue slot, to be sent once the agent is ready. A prompt queued so SHALL stay queued through a login the start needs.

#### Scenario: Typed while starting
- **WHEN** the agent hasn't answered `initialize`, and the user types `early` and presses enter
- **THEN** the input is empty, the queue row shows `early` as queued, and once the agent is ready the conversation shows the user message `early` and the agent receives it after its `session/new`, once

#### Scenario: Before the session is set up
- **WHEN** the zone's session isn't set up yet, and the user types `early` and presses enter
- **THEN** `early` stays in the input as on its way, with no reason shown, and once the session is set up the input is empty and the queue row shows `early` as queued

#### Scenario: A second prompt while starting
- **WHEN** `early` is queued while the agent starts, and the user types `more` and presses enter
- **THEN** `more` stays in the input, the reason says a prompt is already queued, and `early` stays queued

#### Scenario: A file attached while starting
- **WHEN** the agent hasn't answered `initialize`, the user drops `notes.md` on a local agent's zone, types `read it` and presses enter
- **THEN** the queue row shows `read it` with 1 attachment, and once the agent is ready it receives the prompt with a link to `notes.md`

#### Scenario: Uploads before the agent is ready
- **WHEN** a remote agent's zone has a 1 MiB text attached while its agent starts, and the user presses enter
- **THEN** the send's progress shows while the agent still starts, and the queue row then shows the prompt with 1 attachment

#### Scenario: Searching files while starting
- **WHEN** the agent hasn't answered `initialize`, the session is set up, and the user types `@READ` in a directory holding `README.md`
- **THEN** the completion list shows `README.md`

#### Scenario: Queued before a login at start
- **WHEN** the user queues `early` while the agent starts, the agent answers `session/new` with an authentication error, and the user logs in with one of its methods
- **THEN** the row shows `early` as queued during the login, and once the agent is ready the conversation shows the user message `early` and the agent receives it once

### Requirement: The startup indicator
While its agent starts, an agent zone SHALL show the start's steps at the end of its conversation, each once reached: connecting to the terminal server, starting the agent, opening or continuing the conversation, and setting its options. A finished step SHALL read in the past tense with a check; the running one in the present tense with a spinner, its text shimmering, and its elapsed whole seconds once past one second. The steps SHALL go once the agent is ready or its start ends.

#### Scenario: Starting the agent
- **WHEN** profile `Agent` is opened and its agent hasn't answered `initialize`
- **THEN** the zone shows `Connected to the terminal server` with a check, then `Starting Agent` with a spinner

#### Scenario: Opening the conversation
- **WHEN** the agent has answered `initialize` and not `session/new`
- **THEN** the zone shows `Started Agent` with a check, then `Opening a new conversation` with a spinner

#### Scenario: Setting the starting options
- **WHEN** profile `Agent` sets `options = { mode = "plan" }`, and the agent hasn't answered the request setting its mode
- **THEN** the zone's running step is `Setting the starting options`

#### Scenario: Continuing
- **WHEN** the user continues an exited agent's conversation and the agent hasn't answered `session/resume`
- **THEN** the zone's running step is `Continuing the conversation`, after the conversation so far

#### Scenario: Elapsed seconds
- **WHEN** the agent takes four seconds to answer `initialize`
- **THEN** after three seconds the running step reads `Starting Agent · 3 s`, and before one second it shows no seconds

#### Scenario: Gone when ready
- **WHEN** the agent becomes ready
- **THEN** the zone shows no start steps, and the conversation is empty

#### Scenario: A start that fails
- **WHEN** the agent exits before answering `initialize`
- **THEN** the zone shows no start steps, and says the agent exited, with its standard error

### Requirement: Pending starting options
An agent zone started from a profile with starting options SHALL show their values under the prompt input as pending, unavailable to press, until the agent reports its own options, which then take their place. A zone attached to a session, or continuing a conversation, SHALL show no pending options.

#### Scenario: Pending until the agent reports
- **WHEN** profile `Agent` sets `options = { mode = "plan" }` and the agent hasn't answered `session/new`
- **THEN** the zone shows `plan` under the prompt input as pending, and pressing it does nothing

#### Scenario: Replaced by the agent's
- **WHEN** the agent answers `session/new` with a mode option whose current choice is `Default`
- **THEN** the pending `plan` is gone, and the zone shows the agent's mode `Default` until it is set

### Requirement: An agent zone's start times are logged
Once per agent zone it started, Brindle SHALL log at debug level how its start went, in milliseconds from the zone's opening: when its prompt input was first drawn taking typing, when its session was set up, when each start step began, and when the agent was ready, or that it never was.

#### Scenario: A start logged
- **WHEN** Brindle runs with `RUST_LOG=brindle=debug` and opens an agent profile whose agent becomes ready
- **THEN** its log has one `agent start` line for the zone, with `typable=`, `running=` and `ready=` in milliseconds, `typable` no later than `ready`

### Requirement: Text the agent sends on the person's side
User-side text that the agent sends during a live turn SHALL NOT be drawn as the person's message. It SHALL be shown, in its place in the conversation, as one muted marker line indented under the newest tool call, permission request or thought of its turn, or under the turn's user message when there is none. Copy Last Agent Message SHALL NOT copy it. A conversation the agent replays SHALL show its user-side text as the person's messages.

#### Scenario: After a rejected permission
- **WHEN** the user rejects a permission for tool call `Run rm -rf dist`, and the agent then sends the user-side text `[Request interrupted by user for tool use]` in the same turn
- **THEN** a muted line with the `corner-down-right` icon reading that text shows indented under the tool call's line, at the conversation's start side, with no bubble

#### Scenario: Before any tool call
- **WHEN** the agent sends user-side text right after the user's prompt `hi`, before anything else in the turn
- **THEN** the text's marker line shows indented under the user message `hi`, not as a second bubble

#### Scenario: A replayed conversation
- **WHEN** a conversation is continued and the agent replays it, its user-side text included
- **THEN** each replayed user-side text shows as the person's message

### Requirement: A relayed text's line
A relayed text's marker line SHALL be a `corner-down-right` icon and the text cut to one line, each run of line breaks a space. A pointer press on the line SHALL open the whole text in the zone's sheet. The line SHALL add no keyboard stop.

#### Scenario: A long relayed text
- **WHEN** the agent sends user-side text of three lines, wider than the zone
- **THEN** its marker line is one line high, the three lines joined by spaces and cut with an ellipsis, and a press on it opens the zone's sheet holding the three lines whole

### Requirement: Citations in agent messages
A link to a resource that the agent sends inside its message SHALL be shown as a citation in the sentence it follows: a small chip on the secondary colour reading the target's host, or its name when the target has no host. A ctrl-click on the chip SHALL act on its target as on a link. A citation SHALL take no keyboard focus. Copy Last Agent Message SHALL copy each citation as a Markdown link of its name and target.

#### Scenario: A web source
- **WHEN** the agent streams `Next.js streams a route in chunks.` and then a resource link to `https://nextjs.org/docs/app/getting-started/linking-and-navigating` named `Linking and Navigating`
- **THEN** the paragraph ends with a chip reading `nextjs.org`, and no `[link]`

#### Scenario: A file
- **WHEN** the agent's message holds a resource link to `file:///p/src/main.rs` named `main.rs`
- **THEN** the chip reads `main.rs`

#### Scenario: Ctrl-click
- **WHEN** the user ctrl-clicks a citation to `https://example.com/a`
- **THEN** Brindle does what a ctrl-click on a link to `https://example.com/a` does

#### Scenario: In a thought
- **WHEN** a thought holds a resource link
- **THEN** the thought shows `[link]` in its place, as before

### Requirement: A citation's card
A pointer resting on a citation SHALL open a hover card above it showing the citation's title (else the host), its description when it has one, and its target; it SHALL close once the pointer has left the chip and the card. The dump SHALL list every citation, so what the card shows is reachable without it.

#### Scenario: Resting on a citation
- **WHEN** the pointer rests on a citation titled `Linking and Navigating` with the description `How the App Router streams a route.`
- **THEN** a card shows `Linking and Navigating`, that description and the target, and closes once the pointer leaves

### Requirement: A tool call's sheet
A tool call's sheet SHALL be the zone's sheet, titled with the call's title, described by its summary or kind, holding the call's whole detail with nothing cut. Escape, its close button or a press outside it SHALL close it, focus going back where it was.

#### Scenario: A long file change
- **WHEN** a tool call holds a file change of 400 lines and the user presses its line
- **THEN** a sheet titled with the call's title shows the change from its first line, all 400 lines reachable by scrolling, and the conversation is unchanged

#### Scenario: Closed with escape
- **WHEN** a tool call's sheet is open and the user presses escape
- **THEN** the sheet closes, and keyboard focus is back where it was before it opened

### Requirement: Stepping through tool calls from the keyboard
The `agent_previous_tool_call` and `agent_next_tool_call` actions SHALL open tool calls' sheets from the keyboard: with no tool call's sheet open, Previous Tool Call SHALL open the newest call that has a detail; with one open, each SHALL show the call before or after it that has a detail, staying put at either end. A call drawn as a Messaged line has no sheet, so neither action SHALL stop at it. The command palette SHALL list both while an agent zone is active, and neither in a terminal zone.

#### Scenario: The newest call
- **WHEN** an agent zone has three tool calls with details, no sheet is open, and the user runs Previous Tool Call
- **THEN** the sheet opens on the third call

#### Scenario: Stepping back
- **WHEN** the third call's sheet is open and the user runs Previous Tool Call twice
- **THEN** the sheet shows the first call, and running it again leaves it there

#### Scenario: A call drawn as a Messaged line
- **WHEN** the newest call with a detail is a SendMessage call drawn as a Messaged line, and the user runs Previous Tool Call
- **THEN** the sheet opens on the newest call before it that is drawn as a tool line

#### Scenario: Not in a terminal
- **WHEN** a terminal zone is active and the user opens the command palette
- **THEN** neither Previous Tool Call nor Next Tool Call is listed

### Requirement: The conversation's scrollbar
An agent zone's conversation, and a tool call's sheet, SHALL show a scrollbar at its end side while its content is taller than its view. Dragging the thumb SHALL scroll it, and a drag away from the end SHALL stop it following new text, as scrolling up does.

#### Scenario: The scrollbar
- **WHEN** the conversation is three times as tall as the zone and at its end
- **THEN** a scrollbar shows at the conversation's end side, its thumb about a third of its track at the track's bottom

#### Scenario: Dragging the thumb
- **WHEN** the user drags the scrollbar's thumb to the track's top
- **THEN** the conversation shows its first entries, the jump-to-end button shows, and new text no longer moves the view

#### Scenario: Short conversations
- **WHEN** the conversation fits in the zone
- **THEN** no thumb shows

### Requirement: A default choice that resolves
When the agent says which of an option's choices stands for its default and which choice that default resolves to, the zone SHALL NOT offer the stand-in as a choice: the option's menu SHALL leave it out, and while it is current the option's button SHALL read the resolved choice's name and the menu SHALL mark that choice current. When the agent says nothing, or names a choice that isn't offered, the stand-in SHALL show as any choice does.

#### Scenario: Resolved
- **WHEN** the effort option's choices are `Default`, `Low`, `Medium` and `High`, `Default` is current, and the agent says `Default` resolves to `High`
- **THEN** the button reads `Effort` and `High`, and its menu lists `Low`, `Medium` and `High` with `High` marked

#### Scenario: Not resolved
- **WHEN** the agent offers the same choices with `Default` current and says nothing of what it resolves to
- **THEN** the button reads `Effort` and `Default`

#### Scenario: Choosing the shown choice
- **WHEN** `Default` resolves to `High` and is current, and the user chooses `High` from the menu
- **THEN** the menu closes and nothing is asked of the agent

### Requirement: A failure record's actions are keyboard stops
The action buttons of a failure record SHALL be on the zone's keyboard path, after the buttons of pending permission rows and before the stop button, in the agent's order.

#### Scenario: To a failure's actions
- **WHEN** the newest failure record offers `Retry`, no turn runs, nothing is queued, no permission waits, no predicted prompt shows, and focus is on the prompt input
- **THEN** tab puts focus on `Retry`

### Requirement: Failure records in the conversation
A failure record SHALL be drawn at its place in the conversation as an alert: an error in the destructive variant with the `circle-alert` icon, a warning in the default variant with the `triangle-alert` icon, its title as the alert's title and its details, when it has them, as its description. A later revision SHALL redraw it in place. It SHALL be drawn at every transcript verbosity.

#### Scenario: A usage limit
- **WHEN** the agent reports an error record titled `You've hit your usage limit`
- **THEN** the conversation shows a destructive alert with that title at the record's place

#### Scenario: A retry becomes an error
- **WHEN** a warning record `Retrying Claude, attempt 2 of 10.` is shown and its next revision is an error titled `Claude is overloaded`
- **THEN** the same alert, at the same place, is now destructive and reads `Claude is overloaded`

#### Scenario: Quiet transcript
- **WHEN** `[agent] transcript = "quiet"` and the agent reports a warning record
- **THEN** its alert is drawn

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

### Requirement: Compactions in the conversation
A compaction SHALL be one separator marker line at its place: `Compacting conversation…` with a spinner while it runs; `Conversation compacted` and what the agent said of it (a trigger other than manual, tokens before and after, duration, each left out when unknown) once done; `Compaction failed:` and the error, in the destructive tone; or `Compaction cancelled`. With a summary, a press on the line SHALL open it in the zone's sheet.

#### Scenario: Done
- **WHEN** an automatic compaction finished from 180000 to 42000 tokens in 5.3 seconds
- **THEN** its line reads `Conversation compacted · automatic · 180k → 42k tokens · 5.3 s`

#### Scenario: Running
- **WHEN** a compaction is in progress
- **THEN** its line reads `Compacting conversation…` with a spinner

#### Scenario: The summary
- **WHEN** the user presses a completed compaction's line that has a summary
- **THEN** the zone's sheet opens showing the summary

### Requirement: A permission request's reason
When the agent gives a permission request a description, the pending request SHALL show it as its description, before the tool call's summary when the call has one, the two joined by ` · `.

#### Scenario: A reason and a summary
- **WHEN** the agent asks to run `npm test` with the description `Reason: Needed to verify the change.` for a call whose summary is `exit 1`
- **THEN** the pending request reads `npm test`, with the description `Reason: Needed to verify the change. · exit 1`

#### Scenario: The plan approval's title
- **WHEN** the agent asks to approve a plan with the title `Ready to code?`
- **THEN** the pending request's title reads `Ready to code?`

### Requirement: A change that couldn't be shown
A file change the agent sent as a patch that couldn't be read SHALL be shown in its tool call's detail as text saying the change to that file couldn't be shown, and SHALL NOT be shown as an empty file or as a change with no lines.

#### Scenario: A bad patch
- **WHEN** the agent's edit of `src/a.rs` carries a patch whose counts disagree
- **THEN** the tool call's detail says the change to `src/a.rs` couldn't be shown, and no diff is drawn for it

### Requirement: Tool hints on a tool call's line
A command tool call with a description SHALL show the description as its line's title, its line's description staying the call's summary, and its sheet's header SHALL show the command, in the code font. A command tool call without a description SHALL keep the command as its line's title. An MCP tool call SHALL show the `plug` icon, and a skill's tool call the `sparkles` icon, in place of its kind's icon.

#### Scenario: A described command
- **WHEN** the agent runs `cargo test` described as `Run the tests`, and it exits 0
- **THEN** the line reads `Run the tests` with the description `exit 0`, and the call's sheet is headed `cargo test` in the code font

#### Scenario: A command without a description
- **WHEN** the agent runs `cargo build` with no description, and it exits 0
- **THEN** the line reads `cargo build` with the description `exit 0`

#### Scenario: An MCP call
- **WHEN** the agent calls the MCP tool `create_issue` of server `github`
- **THEN** its line shows the `plug` icon

### Requirement: Skills in the slash command list
When the slash command list holds both commands and skills, it SHALL show them in two groups headed `Commands` and `Skills`, each in the order it would otherwise have. With only one kind, it SHALL show no headings.

#### Scenario: Both kinds
- **WHEN** the agent offers the command `compact` and the skill `review`, and the user types `/`
- **THEN** the list shows `compact` under `Commands` and `review` under `Skills`

#### Scenario: Commands only
- **WHEN** the agent offers only commands
- **THEN** the list shows no headings

### Requirement: Claude's options without a default row
When the agent lists concrete choices for an option and names a recommended one, the option's button SHALL read the current choice and its menu SHALL list the agent's choices with no `Default`.

#### Scenario: Claude's model
- **WHEN** the agent offers the model choices `Opus 5.5`, `Sonnet 5` and `Haiku 4.5`, current `Sonnet 5`, recommending `Sonnet 5`
- **THEN** the model button reads `Sonnet 5`, and its menu lists the three with `Sonnet 5` marked

### Requirement: A recommended choice in an option's menu
When the agent names a recommended choice for an option, that choice's item in the option's menu SHALL read `Recommended`, muted, at the item's end after its name. No other item SHALL read it.

#### Scenario: A recommended effort
- **WHEN** the effort option lists `Low`, `Medium` and `High`, current `High`, recommending `Medium`, and the user opens its menu
- **THEN** the `Medium` item reads `Medium` and a muted `Recommended`, and `High` is marked current

### Requirement: A full access mode
While the current mode's kind is full access, the mode option's button SHALL draw its value in the destructive colour, its label staying muted. Any other mode SHALL be drawn as before.

#### Scenario: Bypassing permissions
- **WHEN** the agent's mode option is current at `Bypass Permissions`, whose kind is full access
- **THEN** the mode button reads `Mode` muted and `Bypass Permissions` in the destructive colour

#### Scenario: Back to a standard mode
- **WHEN** the mode then changes to `Accept Edits`, of the standard kind
- **THEN** the mode button's value is drawn in the button's usual colour

### Requirement: Step groups
An agent zone SHALL group each run of two or more consecutive steps of one turn into a step group: a summary line with the run's steps under it, indented after a border line. A step is a tool call's line, a thought, a relayed text's line, a subagent's line, a permission request or a commentary message that is a step (requirement "Commentary in a step group"); any other entry, or the turn's end, SHALL end a run. A run of one step SHALL be drawn as that step alone once the run is over.

#### Scenario: Grouped while working
- **WHEN** during a working turn the agent reports `Read main.rs` as completed and `Run cargo test` as in progress
- **THEN** the conversation shows a summary line with both tool lines under it, indented

#### Scenario: One step
- **WHEN** a turn's only step is a thought, followed by the agent's message
- **THEN** the thought is drawn alone, with no summary line

#### Scenario: Text between steps
- **WHEN** the agent reads two files, writes `Found it.`, then edits a file and runs a command
- **THEN** the conversation shows a group of the two reads, `Found it.`, then a group of the edit and the command

#### Scenario: Commentary between steps
- **WHEN** the agent writes `I'll read it.` as commentary, reads a file, writes `Now the fix.` as commentary, edits the file, then writes its final answer `Fixed.`
- **THEN** the conversation shows one group holding the two commentary messages and the two tool lines in order, then `Fixed.` below it

#### Scenario: Two subagents started at once
- **WHEN** the agent starts subagents `List txt files` and `List md files` in one message, then writes its answer once both have ended
- **THEN** the conversation shows a group `Took 2 steps` holding both start lines, then the answer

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
A tool call line's summary and its sign that it opens SHALL follow its title at the line's gap, not the line's far end, and SHALL always show.

#### Scenario: A short title in a wide zone
- **WHEN** a tool call titled `Read main.rs` holds a file change with 12 added and 3 removed lines, in a zone 1000 pixels wide
- **THEN** its line shows `+12 −3` just after its title, then that it opens in a sheet, far from the zone's end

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

### Requirement: The breadcrumb keeps the conversation's end in view
When the dock's line changes height, a conversation following its end SHALL stay at its end, and one scrolled away SHALL keep the items it shows.

#### Scenario: Narrowed while following the end
- **WHEN** the conversation is at its end and the zone is narrowed until the dock's line no longer fits whole
- **THEN** the line is still one line, and the conversation's last item is still fully in view above the dock

#### Scenario: The git row appears while following the end
- **WHEN** the conversation is at its end and the zone's first git read is answered with a repository on `main`
- **THEN** the git badges show on the dock's line, and the conversation's last item is still fully in view above the dock

### Requirement: Starting a new conversation with /clear
`/clear` SHALL ask the terminal server to start a new conversation with the zone's running agent, and the zone SHALL then show only the new conversation, with the same profile, directory and agent process, and the old session's option values. Until the new conversation is ready the zone SHALL show the old one and say a new one is starting, and prompts sent meanwhile SHALL go to the new conversation.

#### Scenario: An idle agent
- **WHEN** an agent zone's turn has ended after one exchange and the user sends `/clear`
- **THEN** the zone shows no earlier messages, the agent's process is the same, and a prompt sent next reaches the agent in a new session

#### Scenario: Options carried
- **WHEN** the session's mode is `plan` while the profile's starting mode is `default`, and the user sends `/clear`
- **THEN** the new conversation's mode is `plan`

#### Scenario: A split zone
- **WHEN** a tab has a terminal zone and an agent zone, and the user sends `/clear` in the agent zone
- **THEN** the agent zone keeps its place and focus, and the terminal zone is unchanged

#### Scenario: The agent can't start a second session
- **WHEN** the agent answers the new session's request with an error, and the user had sent `/clear`
- **THEN** the zone shows a notice that the agent couldn't start a second conversation and was restarted, then the new conversation alone, with the same directory and options

#### Scenario: The restart fails
- **WHEN** the agent started again for that clear fails to start
- **THEN** the zone shows the old conversation, says the agent failed to start, and offers Continue conversation, which continues the old conversation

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

### Requirement: The cleared conversation can be found again
`/clear` SHALL leave the old conversation to the agent, so an agent that lists conversations SHALL list it under Agent Conversations…. The window SHALL show no notice saying a new conversation started or where the earlier one is.

#### Scenario: Listed again
- **WHEN** the user sends `/clear` in a zone whose agent lists conversations, and then opens Agent Conversations…
- **THEN** the earlier conversation is listed

#### Scenario: Said once
- **WHEN** the new conversation of a zone whose agent lists conversations is ready after `/clear`
- **THEN** no notice line comes up about it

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

### Requirement: /clear clears the tab's manual title
When the new conversation is ready after `/clear`, the manual title of the zone's tab SHALL be cleared when the zone is the tab's active zone, so the tab reads the new conversation's title.

#### Scenario: A renamed tab
- **WHEN** the agent's tab was renamed `Build`, and the user sends `/clear`
- **THEN** the tab reads the profile's name until the new conversation is titled

### Requirement: When /rename is available
`/rename` SHALL be offered only when the zone's agent is ready and either takes a title or offers its own command named `rename`. Elsewhere it SHALL NOT be listed, text beginning `/rename` SHALL be sent to the agent as typed, `/brindle:rename` SHALL be refused with the reason beside the prompt input, and Rename Tab SHALL stay as it is.

#### Scenario: An agent that takes a title
- **WHEN** the agent takes a title, and the user types `/ren`
- **THEN** the list shows `/rename`

#### Scenario: An agent with its own rename command
- **WHEN** the agent doesn't take a title but offers a command named `rename`, and the user types `/ren`
- **THEN** the list shows Brindle's `/rename` once

#### Scenario: An agent with neither
- **WHEN** the agent neither takes a title nor offers `rename`, and the user types `/ren`
- **THEN** the list shows no `/rename`

#### Scenario: The long name with neither
- **WHEN** the agent neither takes a title nor offers `rename`, and the user sends `/brindle:rename Build`
- **THEN** the agent receives nothing, the text stays, and the prompt input says the agent can't rename its conversation

### Requirement: Renaming with /rename through the agent's title
When the agent takes a title, `/rename` followed by a title SHALL name the conversation through the terminal server, as renaming the tab does, without a prompt, and the zone's tab SHALL take that title.

#### Scenario: Renamed
- **WHEN** an agent zone runs a fake ACP agent that takes a title, and the user sends `/rename Build`
- **THEN** the agent receives `session/set_title` with `Build` and no prompt, and the tab reads `Build`

#### Scenario: During a turn
- **WHEN** that zone's turn is running and the user sends `/rename Build`
- **THEN** the agent receives `session/set_title` with `Build`, and the turn goes on

#### Scenario: A refusal
- **WHEN** the server refuses the rename because an earlier one is unanswered
- **THEN** the notice line says why

### Requirement: Renaming with /rename through the agent's command
When the agent doesn't take a title but offers its own `rename` command, `/rename` followed by a title SHALL send the prompt `/rename` and the title to the agent, which SHALL show in the conversation as a user message and the agent's reply, and the zone's tab SHALL take that title. During a turn the prompt SHALL be queued as any prompt is, and refused as any prompt is when the queue is full.

#### Scenario: Forwarded
- **WHEN** an agent zone runs a fake ACP agent that doesn't take a title and offers `rename`, and the user sends `/rename Build`
- **THEN** the agent receives the prompt `/rename Build`, the conversation shows it and the agent's reply, and the tab reads `Build`

#### Scenario: Queued
- **WHEN** that zone's turn is running and the user sends `/rename Build`
- **THEN** the prompt `/rename Build` is queued, and reaches the agent when the turn ends

### Requirement: /rename takes the rest of its line
`/rename` SHALL take the text after its name on the same line, trimmed, as the conversation's title; a blank title SHALL count as none.

#### Scenario: A title with spaces
- **WHEN** the agent takes a title, and the user sends `/rename   Fix the build  `
- **THEN** the agent receives `session/set_title` with `Fix the build`

### Requirement: /rename alone asks for the title
`/rename` with no title, where `/rename` is available, SHALL open a prompt to rename the conversation holding its current title, whose submit SHALL do what `/rename` with that title does.

#### Scenario: No title
- **WHEN** the user sends `/rename` in an agent zone whose conversation is titled `Hello`
- **THEN** a Rename conversation prompt opens holding `Hello`, and the prompt input is empty

### Requirement: An agent zone's directory is written one way
An agent zone's directory SHALL be kept and shown in its host's one form, whether it came from `-d`, a profile's `cwd`, the directory palette, a terminal's directory or a continued conversation: on Windows with `\`, an upper-case drive letter, `.` and `..` resolved, and no trailing separator but a drive root's; on a Linux host with no `.` parts and no repeated or trailing separator. The home directory SHALL still be shown as `~`.

#### Scenario: Forward slashes on Windows
- **WHEN** the user runs `brindle agent Claude -d c:/tmp/air7/proj/` on Windows
- **THEN** the zone's breadcrumb reads `C:\tmp\air7\proj`, and so does its tooltip

#### Scenario: Under the home directory
- **WHEN** the home directory is `C:\Users\u` and the user runs `brindle agent Claude -d c:/users/u/src`
- **THEN** the breadcrumb reads `~/src`

#### Scenario: A Linux host
- **WHEN** the user opens `A8 Claude` with the profile's `cwd` set to `/srv/app/./api/`
- **THEN** the breadcrumb reads `A8:/srv/app/api`

### Requirement: A list finds its directory however it was written
A list of an agent profile's conversations SHALL be for the directory in its host's one form, and SHALL be answered by a ready zone of that profile whose directory is the same one, however either was written. The palette SHALL name the directory in that form.

#### Scenario: The run that missed
- **WHEN** on Windows the user runs `brindle agent Claude -d C:/tmp/air7/proj`, and Claude lists that directory's conversations under `C:\tmp\air7\proj`
- **THEN** the conversations palette lists them, and no message says there is no earlier conversation

#### Scenario: A zone in another spelling answers
- **WHEN** a ready `Claude` zone works in `C:\src\api`, and the user lists `Claude`'s conversations from a shell whose directory is reported as `c:\src\api\`
- **THEN** the list comes from that zone's agent, and no other agent is started

#### Scenario: Nothing earlier
- **WHEN** the user lists from a zone started with `-d C:/tmp/new`, and the agent has no conversation there
- **THEN** the palette says there is no earlier conversation in `C:\tmp\new`

### Requirement: A recent directory is listed once however it was written
A directory SHALL be recorded as recent in its host's one form, and two recorded directories that are one in the host's form SHALL be listed once. A recent directories file written by an earlier build SHALL be read without loss, each directory in that form.

#### Scenario: Two spellings recorded
- **WHEN** on Windows the user opens agents in `C:/src/api` and then in `c:\src\api\`
- **THEN** the palette's recent rows hold `C:\src\api` once

#### Scenario: A file from before
- **WHEN** Brindle on Windows reads a recent directories file that lists `C:/src/web` and `c:\SRC\web`
- **THEN** the palette lists one recent row for it, `C:\src\web` (the first of the two, in that form), and nothing else from the file is lost

### Requirement: Which ignore files a mention reads
In a git repository, a mention's list SHALL honour the `.gitignore` of each directory from the repository's root down, including directories above the session's directory, and the repository's `.git/info/exclude`; a repository nested inside another SHALL honour only its own. Outside a repository it SHALL NOT honour `.gitignore`.

#### Scenario: The session in a subdirectory of a repository
- **WHEN** the repository's root `.gitignore` says `*.gen.rs`, the session's directory is the repository's `crates/core`, which holds `lib.rs` and `lib.gen.rs`, and the user types `@lib`
- **THEN** the list shows `lib.rs` and not `lib.gen.rs`

#### Scenario: A nested repository
- **WHEN** the repository's `.gitignore` says `*.tmp`, and its directory `vendor/lib` is a repository of its own holding `a.tmp`, and the user types `@a.tmp`
- **THEN** the list shows `vendor/lib/a.tmp`

### Requirement: Which `.ignore` files a mention reads
Inside a repository or not, a mention's list SHALL honour the `.ignore` of each directory from the session's directory down, and in a repository also of each directory above it up to the repository's root. It SHALL NOT honour an `.ignore` above the session's directory outside a repository, nor one above the repository's root.

#### Scenario: Outside a repository
- **WHEN** the session's directory is in no git repository and holds a `.gitignore` saying `*.txt` and an `.ignore` saying `*.md`, with `a.txt` and `a.md`, and the user types `@a`
- **THEN** the list shows `a.txt` and not `a.md`

#### Scenario: An `.ignore` above the session's directory outside a repository
- **WHEN** the session's directory is in no git repository, its parent directory holds an `.ignore` saying `*.md`, the session's directory holds `a.md`, and the user types `@a`
- **THEN** the list shows `a.md`

### Requirement: How ignore patterns decide
Ignore patterns SHALL be read as git reads them: the last matching pattern of a file decides, a deeper directory's file decides before a shallower one's, and a pattern starting with `!` takes a file back. An `.ignore` pattern SHALL decide before any `.gitignore` pattern. Nothing inside a directory left out SHALL be listed. On a Windows host patterns SHALL match without regard to case. A query starting with `.` SHALL NOT bring back an ignored file.

#### Scenario: A pattern taken back
- **WHEN** the repository's `.gitignore` says `*.log` and `src/.gitignore` says `!keep.log`, and the user types `@log`
- **THEN** the list shows `src/keep.log` and no other `.log` file

#### Scenario: Inside an ignored directory
- **WHEN** the repository's `.gitignore` says `build/` and `!build/keep.rs`, and the user types `@keep`
- **THEN** `build/keep.rs` is not listed

### Requirement: Commentary in a step group
An agent message whose phase is commentary SHALL be a step while its turn is working, and, once the turn is over, when an agent message of its turn with another phase, or none, follows it.

#### Scenario: While it streams
- **WHEN** during a working turn the agent streams `Let me check the tests.` as commentary
- **THEN** it is drawn inside the turn's step group, as a step line

#### Scenario: Closed with its group
- **WHEN** the turn's only steps are that commentary and the tool call, the turn ends with the final answer `All green.`, and the user leaves the group closed
- **THEN** the commentary isn't shown, the group's summary line reads `Took 2 steps`, and `All green.` is drawn as an agent message below the group

### Requirement: A commentary step's line
A commentary step SHALL be one trace line: a `message-square` icon and the commentary's text cut to one line, each run of line breaks a space, growing as the text streams. A pointer press on the line SHALL open the whole text in the zone's sheet, in place of any sheet open, as a relayed text's line does. The line SHALL add no keyboard stop.

#### Scenario: A long commentary
- **WHEN** a commentary step's text is two paragraphs, longer than the zone is wide
- **THEN** its line shows the start of the text on one line, cut at its end

#### Scenario: Opened
- **WHEN** a tool call's sheet is open and the user presses the commentary's line
- **THEN** the sheet shows the commentary's whole text

### Requirement: Commentary that ends its turn
A commentary message after which its turn ended with no agent message of another phase or none SHALL be drawn as an agent message, outside any step group, so a turn never hides its last words.

#### Scenario: A cancelled turn
- **WHEN** the agent writes `Running the migration now.` as commentary, and the user stops the turn before any other message
- **THEN** `Running the migration now.` is drawn as an agent message after the turn's step group

### Requirement: A command that sets an option
A prompt that is an agent's command that sets an option, alone on its line after any whitespace, SHALL be carried out by Brindle as that option's change, even while a turn runs, and SHALL NOT be sent to the agent, queued or added to the conversation. It SHALL set the command's value, or its reset value when the option already holds the value. Zone commands SHALL keep their precedence over it.

#### Scenario: Plan mode on
- **WHEN** Codex offers `/plan`, which sets `collaboration_mode` to `plan` with the reset value `default`, the option holds `default`, and the user sends `/plan`
- **THEN** the agent is asked to set `collaboration_mode` to `plan`, receives no prompt, and the conversation has no user message `/plan`

#### Scenario: Plan mode off
- **WHEN** the option holds `plan` and the user sends `/plan`
- **THEN** the agent is asked to set `collaboration_mode` to `default`

### Requirement: A command whose option can't be set is sent
A command that sets an option the session doesn't have, or a value that isn't among that option's choices, SHALL be sent to the agent as any agent command is, and SHALL show no badge in the slash list.

#### Scenario: No such option
- **WHEN** the agent offers `/plan` setting `collaboration_mode`, but the session has no option `collaboration_mode`
- **THEN** sending `/plan` sends the prompt `/plan` to the agent

#### Scenario: No such choice
- **WHEN** the agent offers `/plan` setting `collaboration_mode` to `plan`, and that option's choices are `default` and `pair`
- **THEN** sending `/plan` sends the prompt `/plan` to the agent

### Requirement: Text after a command that sets an option
Text after a command that sets an option SHALL NOT be sent anywhere: the prompt input SHALL keep it and say the command takes nothing after it.

#### Scenario: Text after it
- **WHEN** the user types `/plan the migration` and presses enter
- **THEN** nothing is sent, the text stays, and the prompt input says `/plan` takes nothing after it

### Requirement: A command that sets an option in the slash list
In the slash command list, a command that sets an option SHALL show the badge `On` while the option holds the command's value, and no badge otherwise. Its name, hint and description SHALL be the agent's.

#### Scenario: On
- **WHEN** the collaboration mode is `plan` and the user types `/pl`
- **THEN** the list shows `/plan` with the agent's description and the badge `On`

#### Scenario: Off
- **WHEN** the collaboration mode is `default` and the user types `/pl`
- **THEN** the list shows `/plan` with no badge

### Requirement: Codex's limits in the zone
An agent zone whose conversation holds Codex's `rate_limits` and not the agent's quota SHALL show its `primary` and `secondary` windows as the account's limits, under the same rules as Claude's: the share is `used_percent` rounded down, the reset is `resets_at`, the window nearest its limit the one shown on the trigger. A window SHALL read `limit reached` once its share is 100% or more. Credits and the plan SHALL NOT show in the zone.

#### Scenario: Shown
- **WHEN** the conversation holds Codex's `rate_limits` with `primary` at 42 over 300 minutes resetting in 3 hours 20 minutes, and `secondary` at 81 over 10080 minutes resetting in 2 days 5 hours
- **THEN** the Context card shows `5h 42% · resets 3h`, then `Week 81% · resets 2d` (the agent's order, as Claude's), the weekly section in the warning colour and named as the nearest limit

#### Scenario: Reached
- **WHEN** `primary` is at 100 over 300 minutes resetting in 50 minutes
- **THEN** the card shows `5h limit reached · resets 50m` in the warning colour

#### Scenario: Only one window
- **WHEN** `secondary` is `null` and `primary` is at 20 over 300 minutes resetting in 4 hours
- **THEN** the card shows only `5h 20% · resets 4h`

#### Scenario: Unreadable
- **WHEN** Codex's `rate_limits` is `"busy"`
- **THEN** nothing about limits shows, and the usage shows as before

#### Scenario: Codex's quota first
- **WHEN** the conversation holds Codex's `rate_limits` with `primary` at 16 over 43200 minutes, and the agent's quota with pool `codex`'s meter `primary` at `usedPercent` 17 over `P30D`
- **THEN** the card shows `30d 17% · resets …` once, from the quota

### Requirement: A limit window is named by its length
A limit window that says its length, in minutes or as the quota's ISO 8601 duration, SHALL be named by it: `5h` for 300 minutes, `Week` for 10080, `Month` for one calendar month, whole hours under a day as `Nh`, whole days as `Nd`, and otherwise by the name as sent. A window without a length SHALL keep the names Claude's windows have.

#### Scenario: Other lengths
- **WHEN** Codex's `primary` is over 60 minutes and its `secondary` over 43200 minutes
- **THEN** their sections read `1h …` and `30d …`

#### Scenario: An odd length
- **WHEN** Codex's `primary` is over 90 minutes
- **THEN** its section reads `primary …`

#### Scenario: The quota's durations
- **WHEN** the agent's quota holds meters over `PT5H`, `P7D`, `P30D` and `P1M`
- **THEN** their sections read `5h …`, `Week …`, `30d …` and `Month …`

### Requirement: Copilot's AI credits under the prompt input
An agent zone whose conversation holds Copilot's summed AI credits, and no cost from the agent, SHALL show them where a cost shows: the last row of the context usage's card, `Cost` and the credits; with no usage, the button reads the credits alone. The credits SHALL read as the nano-units summed divided by 10^9, to two decimals, then `AI credits`; a positive amount under 0.005 as `<0.01 AI credits`. They SHALL NOT change whether the usage is marked nearly full.

#### Scenario: With the usage
- **WHEN** the conversation's usage is 29754 tokens of 400000 and Copilot's credits are 1250000000
- **THEN** the zone shows `7% context`, and resting the pointer on it shows a card ending in `Cost` and `1.25 AI credits`

#### Scenario: Without a usage
- **WHEN** the conversation has Copilot's credits of 3000000000 and no usage
- **THEN** the zone's button reads `3.00 AI credits`

#### Scenario: A sliver
- **WHEN** the conversation has Copilot's credits of 1000000 and no usage
- **THEN** the zone's button reads `<0.01 AI credits`

#### Scenario: The agent's own cost first
- **WHEN** the conversation has a cost of 0.25 USD from the agent and Copilot's credits of 1250000000
- **THEN** the card's `Cost` row reads `$0.25`

#### Scenario: Not shown
- **WHEN** the conversation holds Copilot's sums with 0 records
- **THEN** the card has no `Cost` row, and Copilot's `cost` and `aiCreditsStatus` show nowhere in the zone

### Requirement: The working row during the agent's own turn
While the agent runs a turn of its own, the conversation SHALL end with the working row reading `<profile name> is working`, shimmering as the turn's does, and `Stopping…` once the user stops it, until it ends. The row SHALL NOT show while a permission or a question waits.

#### Scenario: The agent's own turn
- **WHEN** the agent of profile `Codex` runs a turn of its own after a late answer
- **THEN** the conversation ends with the row `Codex is working`, and the row goes when the agent reports itself idle

### Requirement: Question cards
A waiting question SHALL be shown as a card in the conversation: the agent's message as its title, its fields one step at a time, and its `Cancel` and `Submit` buttons (see "A question is asked one field at a time"); a question of one field SHALL be its single step. When the question names a tool call, the card SHALL stand in that call's place and the call's line SHALL NOT be shown; otherwise the card SHALL come at the conversation's end.

#### Scenario: In its tool call's place
- **WHEN** the agent reports tool call `AskUserQuestion` and asks a question naming it
- **THEN** the conversation shows the question card where the call's line was, and no line for the call

#### Scenario: Naming no tool call
- **WHEN** the agent asks a question naming no tool call
- **THEN** the card ends the conversation

#### Scenario: One field
- **WHEN** the agent asks a question of one field `Name`
- **THEN** the card shows `Name`, then `Cancel` at the button row's start and `Submit` at its end, with no step tabs, no `N of M`, no `Review`, and no `Back` or `Next`

### Requirement: Question fields
Each field SHALL be drawn with its title (else its key), its description and a mark when it is required: a text field as an input, a number or integer as an input taking a number, a boolean as a checkbox, a single-select as a radio group and a multi-select as a group of checkboxes, each option with its title and description. A field SHALL start at its default.

#### Scenario: A single-select
- **WHEN** a question asks `Size` with options `Small` and `Large` and default `large`
- **THEN** the card shows a radio group titled `Size` with `Large` chosen

#### Scenario: A multi-select
- **WHEN** a question asks `Targets` with options `Linux`, `Windows` and `macOS`
- **THEN** the card shows three checkboxes under `Targets`, none checked

### Requirement: Field errors
A field whose value breaks its rules (a required field left empty, a number out of bounds or not a number, text too short, too long or not of its format, too few or too many choices) SHALL show the reason under it once the user has left the field, pressed `Next` on its step, or pressed `Submit`. `Next`, and `Submit` on a question of one field, SHALL hold the step and keep focus in the field while it breaks its rules, sending nothing; `Submit` SHALL NOT be disabled.

#### Scenario: Out of bounds
- **WHEN** a question's only field is an integer between 1 and 10, it holds `11`, and the user tabs out of it
- **THEN** the field shows an error saying the value must be at most 10, and `Submit` is enabled

#### Scenario: Required and empty
- **WHEN** a question's only field is required and empty
- **THEN** no error shows until the user leaves the field or presses `Submit`

#### Scenario: Submit on a one-field question that breaks its rules
- **WHEN** a question's only field `Name` is required and empty, and the user presses `Submit`
- **THEN** nothing is sent, `Name` shows an error saying it is required, and focus is in `Name`

#### Scenario: Next on a field that breaks its rules
- **WHEN** a question of three fields shows its first step, a required text field `Name` left empty, and the user presses `Next`
- **THEN** `Name` shows an error saying it is required, the card still shows `1 of 3`, and focus stays in `Name`

### Requirement: A question's summary row
Once answered, a question SHALL collapse to one row in the place its card stood: the agent's message, then each field's title with the value given (option titles rather than values, a multi-select's titles joined with commas, text in full), or `Declined` when the user pressed `Cancel`, `Cancelled` when the turn was stopped or the request could no longer be answered, or `No longer needed` when the agent withdrew it. A question naming a tool call SHALL show the call's line again.

#### Scenario: Answered
- **WHEN** the user submits `Size` = `Large` and `Targets` = `Linux` and `macOS`
- **THEN** the row reads the message, `Size: Large` and `Targets: Linux, macOS`

#### Scenario: Declined
- **WHEN** a question waits and the user presses its `Cancel`
- **THEN** its card becomes the summary row reading `Declined`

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
A select with a custom-answer field SHALL show `Other` as its last option with a text input inline in that row. In a single-select, choosing `Other` SHALL deselect the other options and send the typed text as the custom field's value with no value for the select. In a multi-select, `Other` SHALL be one more checkbox whose typed text is sent beside the checked options. A text field that is no select's custom answer, marked or found without a mark, SHALL be an ordinary text field.

#### Scenario: Typing another answer
- **WHEN** a single-select offers `Postgres` and `SQLite` with a custom-answer field, and the user chooses `Other`, types `Redis` and submits
- **THEN** the agent receives the custom field's value `Redis` and no value for the select, and the summary row reads the select's title with `Redis`

#### Scenario: Another answer beside checked options
- **WHEN** a multi-select offers `Linux` and `Windows` with a custom-answer field, and the user checks `Linux`, types `BSD` in the `Other` row and submits
- **THEN** the agent receives `Linux` for the select and `BSD` as the custom field's value

#### Scenario: Six questions with an Other field each
- **WHEN** an agent without custom-answer marks asks six questions, each a select `q1` to `q6` followed by a text field `q1_other` to `q6_other` titled `Other`
- **THEN** the card shows `1 of 6`, six step tabs named for the questions and `Review`, each page ends in its `Other` row, and the review has six rows

#### Scenario: Other alone, and a pick with Other
- **WHEN** the user types `teal` in the `Other` row of a single-choice question and submits, and another time picks `Blue` and types `teal` in its `Add a note` box
- **THEN** the agent receives `q1_other` `teal` with no `q1` the first time, and `q1` `1` with `q1_other` `teal` the second, and the review row reads `Blue (note: teal)` the second time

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
When keyboard focus moves with tab or shift-tab onto a control of a question card that isn't wholly in view, the conversation SHALL scroll the least distance that shows the control's field. When a question control has focus and the user scrolls its card wholly out of view, focus SHALL go back to the prompt input and the question SHALL stay waiting, its typed values and its step kept.

#### Scenario: Tab to a question below the view
- **WHEN** the user has scrolled up, a question of three fields arrives below the view, and the user presses tab in the prompt input
- **THEN** the conversation scrolls to show the card's step tabs, focused on the first step's tab

#### Scenario: Scrolled away
- **WHEN** a question's text field holding `Ada` has focus and the user scrolls the card out of view with the wheel
- **THEN** the prompt input has focus, and the field still holds `Ada`

#### Scenario: Scrolled away on a later step
- **WHEN** a question of three fields shows `2 of 3`, a control of it has focus, and the user scrolls the card out of view and back
- **THEN** the card still shows `2 of 3`, and tab from the prompt input reaches its step tabs, then the second step's first control

### Requirement: Rewind and Fork on a user message
A user message SHALL show a Rewind action when its point allows rewinding, the agent declared rewind on ACP v1, the agent is ready, no turn runs and no prompt waits. It SHALL show a Fork action when its point allows forking, the conversation can be forked, the agent is ready and no turn runs. Each SHALL be an icon button in the message's footer with a tooltip, `Rewind to here` and `Fork from here`. Neither SHALL show while a turn runs, or with a terminal server that doesn't take them.

#### Scenario: Both actions
- **WHEN** an idle zone's conversation can be forked, its agent declared rewind, and a user message has a point allowing fork and rewind
- **THEN** that message's footer shows Rewind and Fork

#### Scenario: During a turn
- **WHEN** a turn is running
- **THEN** no user message shows Rewind or Fork

#### Scenario: The first message
- **WHEN** the agent announced no cursor for the conversation's first user message
- **THEN** that message shows neither action

### Requirement: Rewinding asks first
Rewind SHALL open a confirmation titled `Rewind the conversation?`, saying that the agent forgets this message and everything after it and that files it changed aren't changed back, with Cancel focused and a `Rewind` action. Confirming SHALL ask the terminal server to rewind; Cancel SHALL send nothing. A refused rewind SHALL show its reason on the notice line and change nothing.

#### Scenario: Cancelled
- **WHEN** the user presses Rewind and chooses Cancel
- **THEN** nothing is sent and the conversation is unchanged

#### Scenario: Refused
- **WHEN** the user confirms a rewind and the agent answers that background work is running
- **THEN** the notice line says background work is running and rewinding would stop it, and the conversation is unchanged

### Requirement: A rewound message returns to the input
When a rewind succeeds, the conversation SHALL end before the rewound message with the rewind notice, and an empty prompt input SHALL hold the rewound message's text, without its attachments. A prompt input holding a draft SHALL keep it.

#### Scenario: Rewound
- **WHEN** the user presses Rewind on user message `two`, confirms, and the agent rewinds
- **THEN** the conversation ends with `one`'s answer and the rewind notice, and the prompt input holds `two`

#### Scenario: A draft is kept
- **WHEN** the prompt input holds a draft and a rewind succeeds
- **THEN** the draft is unchanged

### Requirement: A fork opens as a chosen conversation
Fork SHALL ask the terminal server to fork before that message. The new conversation SHALL open as a conversation chosen in the conversations palette opens from a zone whose agent runs: the palette asks Split Right, Split Down or New Tab, and the new zone continues the fork. Escape at that question SHALL open nothing and say the fork is under Agent Conversations…. A refused fork SHALL show its reason on the notice line.

#### Scenario: Fork from a message into a split
- **WHEN** the user presses Fork on user message `two`, the agent forks to `f1`, and the user chooses Split Right
- **THEN** a zone to the right continues conversation `f1`, and the first zone's conversation is unchanged

#### Scenario: Escape
- **WHEN** the agent forks and the user presses escape at the question
- **THEN** no zone opens, and the notice line says the fork is under Agent Conversations…

#### Scenario: The fork's zone shares its source's agent
- **WHEN** the user forks a conversation in a zone of a profile that shares its agent process and opens the fork in a split
- **THEN** both zones' sessions are listed with the same agent pid

#### Scenario: A fork with sharing off
- **WHEN** the user forks a conversation in a zone of a profile with `share_process = false` and opens the fork in a split
- **THEN** the new zone's session is listed with an agent pid of its own

### Requirement: Rewind and fork from the palette
`Rewind Agent Conversation…` SHALL list the zone's user messages that offer Rewind, newest first, each by its first line, and choosing one SHALL open the rewind confirmation. `Fork Agent Conversation…` SHALL list `Whole conversation` first when the conversation can be forked, then the user messages that offer Fork, and choosing one SHALL fork there. Each SHALL be listed only in an agent zone, while it has something to offer.

#### Scenario: Rewind from the palette
- **WHEN** the user runs Rewind Agent Conversation… and chooses `two`
- **THEN** the rewind confirmation opens for that message

#### Scenario: Fork the whole conversation
- **WHEN** the user runs Fork Agent Conversation… and chooses `Whole conversation`, then New Tab
- **THEN** a new tab's zone continues the forked conversation

#### Scenario: Nothing to rewind
- **WHEN** no user message of the zone offers Rewind
- **THEN** Rewind Agent Conversation… isn't listed in the command palette

### Requirement: Conversation rows show the agent's state
When the agent says a listed conversation is running, needs input, is reviewing or has failed, its row SHALL say so after the time, before `open`. The time SHALL be when the conversation was last prompted when the agent says, else when it was last active. A conversation continued with `-c` SHALL be the one last prompted, else the one last active.

#### Scenario: Needs input
- **WHEN** the agent lists `Fix the upload test`, last prompted two hours ago, needing input
- **THEN** its row shows `2 hours ago · needs input`

#### Scenario: Running and open
- **WHEN** a listed conversation is running and a zone shows it
- **THEN** its row shows its time, then `running`, then `open`

### Requirement: Archived conversations in the palette
When the agent serves the session index, the conversations palette SHALL end with an `Archived conversations…` row listing the archived conversations of that profile and directory, under a title naming them archived, with escape going back. Choosing an archived conversation SHALL unarchive it, then open it as any chosen conversation, saying on the notice line that it was unarchived. A refused unarchive SHALL show its reason and open nothing.

#### Scenario: Listing archived conversations
- **WHEN** the agent serves the index and the user chooses `Archived conversations…`
- **THEN** the palette lists the agent's archived conversations in that directory

#### Scenario: Opening an archived conversation
- **WHEN** the user chooses archived conversation `Old spike`
- **THEN** the agent unarchives it, it opens as a chosen conversation, and the notice line says `Old spike` was unarchived

#### Scenario: An agent without the index
- **WHEN** the agent doesn't serve the index
- **THEN** the palette has no `Archived conversations…` row

### Requirement: A conversation row's menu
When the agent serves the session index, a right press on a conversation row of the conversations palette, or shift-F10 on its highlighted row, SHALL open a context menu for that row holding `Rename…` and `Archive`, or `Rename…` and `Unarchive` on the archived stage. Other rows, and every row of an agent without the index, SHALL have no menu. Escape SHALL close the menu, leaving the palette as it was. No separate palette action SHALL archive or rename a conversation.

#### Scenario: The menu by keyboard
- **WHEN** the agent serves the index, `Add paging` is highlighted in the conversations palette, and the user presses shift-F10
- **THEN** a menu for `Add paging` opens holding `Rename…` and `Archive`

#### Scenario: The archived stage's menu
- **WHEN** the user opens the menu of a row on the archived stage
- **THEN** it holds `Rename…` and `Unarchive`

#### Scenario: An agent without the index
- **WHEN** the agent doesn't serve the index and the user presses shift-F10 on a row
- **THEN** no menu opens

### Requirement: Archiving and unarchiving from a row's menu
Choosing `Archive` SHALL archive the row's conversation, say on the notice line that it is under Archived conversations…, and list the palette again. Choosing `Unarchive` SHALL unarchive it without opening it, say so on the notice line, and list the archived stage again. Archiving a conversation a zone shows SHALL be refused saying to close its zone first, sending nothing. A refusal SHALL show on the notice line, leaving the palette open.

#### Scenario: Archive
- **WHEN** the user opens `Add paging`'s menu and chooses `Archive`
- **THEN** the agent archives it, the notice line says it is under Archived conversations…, and the conversations palette no longer lists it

#### Scenario: An open conversation
- **WHEN** a zone shows `Fix the upload test` and the user chooses `Archive` in its row's menu
- **THEN** the notice line says to close its zone first, and the agent receives nothing

#### Scenario: Unarchive
- **WHEN** the user chooses `Unarchive` in the menu of archived conversation `Old spike`
- **THEN** the agent unarchives it, no zone opens, the notice line says `Old spike` was unarchived, and the archived stage no longer lists it

### Requirement: Renaming from a row's menu
Choosing `Rename…` SHALL ask for the conversation's title in the `Rename conversation` prompt, holding its current title. A conversation a zone shows SHALL be renamed through that zone, as `/rename` renames it; any other through the agent's index. The palette SHALL then list again. An agent's refusal SHALL show on the notice line.

#### Scenario: Rename a listed conversation
- **WHEN** the user chooses `Rename…` in `Add paging`'s menu and enters `Paging API`
- **THEN** the agent renames it to `Paging API`, and the conversations palette lists it so

#### Scenario: Rename an open conversation
- **WHEN** a zone shows `Fix the upload test` and the user renames it to `Upload test` from its row's menu
- **THEN** that zone's tab and its conversation take the title `Upload test`, as with `/rename`

#### Scenario: An agent that refuses to rename an archived conversation
- **WHEN** the user renames an archived conversation from its menu, and the agent refuses because it is archived
- **THEN** the notice line says an archived conversation can't be renamed, and the palette stays open

### Requirement: No prompt input in a subagent's conversation
While a zone shows a subagent's conversation, the prompt input SHALL be hidden, the predicted prompt with it, and focus SHALL go to the conversation. A permission request in the shown subagent's conversation SHALL be answered there as in the main conversation.

#### Scenario: Hidden
- **WHEN** the zone shows subagent `Explore`'s conversation
- **THEN** no prompt input shows, the dock's one line is its last row, and the conversation has focus

#### Scenario: No predicted prompt
- **WHEN** the agent predicted the prompt `Run the tests` and the zone shows subagent `Explore`'s conversation
- **THEN** no prediction shows, and it shows again once the main conversation is shown

#### Scenario: A subagent's request
- **WHEN** subagent `Explore`'s conversation is shown and holds a pending permission request
- **THEN** the request's options show in its place in the conversation, and choosing one answers it

### Requirement: A subagent's tool line
A tool call a subagent is linked to, or that the agent marks as a subagent's, SHALL be drawn with the `bot` icon. While the subagent it started runs or waits and the session can report on it, the line SHALL show the running state, whatever the call's own status, saying `running` or `waiting for approval`; otherwise it SHALL show the call's own status, saying `failed` or `cancelled` when the subagent did.

#### Scenario: A background subagent's line
- **WHEN** the Agent call `call_1` started subagent `Explore`, its own status is completed, and `Explore` still runs
- **THEN** `call_1`'s line shows the running state and says `running`

#### Scenario: A forked skill's line
- **WHEN** the Skill call `call_2` is linked to the forked skill `tally`, which still runs
- **THEN** `call_2`'s line has the `bot` icon, shows the running state and says `running`

#### Scenario: The session is gone
- **WHEN** the session is lost while the Agent call `call_1`'s subagent `Explore` still reads running
- **THEN** `call_1`'s line shows the call's own status and says nothing

### Requirement: A press on a subagent's line
A press on a subagent's line linked to its subagent SHALL show the subagent's conversation; on one not linked, it SHALL open the tool call's sheet.

#### Scenario: Opened from its line
- **WHEN** the user presses `call_1`'s line, linked to `Explore`
- **THEN** the zone shows `Explore`'s conversation

#### Scenario: Unlinked
- **WHEN** the user presses a subagent's line that no subagent is linked to
- **THEN** the tool call's sheet opens

### Requirement: A subagent no call is linked to
A subagent no call is linked to SHALL have its start line in its parent's conversation, at the place the agent announced it, and SHALL also be reached from the conversation menu and Next Subagent.

#### Scenario: A subagent no call is linked to
- **WHEN** subagent `Explore` runs and no call in the main conversation is linked to it
- **THEN** the main conversation shows `Explore`'s start line, and the conversation menu lists it

### Requirement: A backgrounded command's line
A tool line whose call was backgrounded SHALL show the running state and the description `in background` while its task runs (`paused` while it is paused), and once the task ends SHALL show the call's own status, saying `failed` or `stopped` when the task did. A press on the line SHALL open the call's sheet when the call has something to show, and otherwise the task's own sheet once the task is known, so the task's `Stop` is reachable before the call has any output.

#### Scenario: Running in the background
- **WHEN** a Bash call ended `completed` with the backgrounded mark and its task runs
- **THEN** its line shows the running state and `in background`

#### Scenario: Pressed before any output
- **WHEN** the user presses the line of a backgrounded call whose task `ping` runs and whose call has no output yet
- **THEN** the zone's sheet shows task `ping`'s own sheet, ending in `Stop`

#### Scenario: Stopped
- **WHEN** that task is stopped
- **THEN** the line shows the call's status and `stopped`

### Requirement: A background task's sheet
Opening a task SHALL show the conversation that owns it. With a tool call it SHALL open that call's sheet; without one, a sheet with its name, kind, state, description, summary and output file. Both sheets SHALL end in a `Stop` button while the task runs or is paused and can be stopped, which asks the server to stop it; a refusal SHALL show on the zone's notice line.

#### Scenario: Stop
- **WHEN** the user opens running task `ping`'s sheet and presses `Stop`
- **THEN** the server is asked to stop `ping`, and once it has, the sheet shows no `Stop`

### Requirement: The goal's line
While the session holds a goal, the plans area SHALL show it first, as a plan line with the `target` icon titled `Goal: ` and the objective, its description the goal's status followed by the tokens used and the time run when the agent sends them, in the running state while the goal is active. The line SHALL hold no buttons.

#### Scenario: Codex's goal
- **WHEN** the agent reports goal `Ship` active with 6149 tokens used in 17 seconds
- **THEN** the plans area's first line reads `Goal: Ship`, its description `active · 6149 tokens · 17s`, in the running state

#### Scenario: Claude's goal
- **WHEN** the agent reports goal `Ship` active, with no tokens or time
- **THEN** the line's description reads `active`

### Requirement: The agent's own turn shows as working
While no turn the user sent runs and the agent's own turn runs (a task of kind turn), the zone SHALL show its working row with that task's name.

#### Scenario: After a background command
- **WHEN** the turn has ended and the agent starts its own turn `Claude is working`
- **THEN** the zone shows a working row reading `Claude is working`, and none once that task ends

### Requirement: Subagent, task and goal commands in the palette
While an agent zone has focus, the command palette SHALL list Back to Main Conversation while a subagent is shown, Next Subagent and Previous Subagent while the session has a subagent, Stop Background Task… while a task can be stopped, and Pause Agent Goal, Resume Agent Goal and Clear Agent Goal while the goal can take that action.

#### Scenario: The goal's actions
- **WHEN** the goal is active and the agent advertised `set` and `clear`
- **THEN** the palette lists Clear Agent Goal and neither Pause Agent Goal nor Resume Agent Goal

### Requirement: Stepping through subagents
Next Subagent and Previous Subagent SHALL step through the subagents in the order they started, from the main conversation to the first or the newest, and stay put at either end.

#### Scenario: Stepping
- **WHEN** the session has subagents `a` and `b`, the main conversation is shown, and the user runs Next Subagent twice and then Next Subagent again
- **THEN** the zone shows `a`, then `b`, and then still `b`

### Requirement: The dump names the shown conversation and the background work
The zone's dump SHALL say which conversation is shown while the session holds a subagent, list each subagent, background task and the goal with their facts, each subagent's request the main conversation shows, and the items of the breadcrumb's two menus, open or not, then print the shown conversation's entries. A session with no subagent, task or goal SHALL add none of these lines.

#### Scenario: No background work
- **WHEN** the session has never had a subagent, a background task or a goal, and the dump is taken
- **THEN** it holds no `--- shown`, `--- child`, `--- task`, `--- goal`, `--- line` or `--- menu-item` line

#### Scenario: A subagent shown
- **WHEN** the zone shows subagent 1, `Explore`, running, and the dump is taken
- **THEN** it holds `--- shown thread=1 name="Explore"`, a `--- child thread=1 parent=main name="Explore" state=running` line, and `Explore`'s entries

### Requirement: A launch's starting values are its conversation's
The starting values a `brindle agent -o` launch gives SHALL apply to the conversation that launch opens, as its profile's do (see "A new conversation's starting options" and "Pending starting options"), and to no other: a later New conversation in that zone, a split of it, and a tab of the same profile SHALL start with the profile's values alone.

#### Scenario: Pending and set
- **WHEN** profile `Agent` sets no options, and the user runs `brindle agent Agent -o mode=plan -p hi`
- **THEN** the zone shows `plan` under the prompt input as pending until the agent reports its options, the agent receives the request setting its mode to `plan` before the prompt `hi`, and the conversation shows the notice `Mode: Plan`

#### Scenario: Not for the next conversation
- **WHEN** the user ran `brindle agent Agent -o mode=plan`, its agent then exited, and the user presses New conversation in that zone
- **THEN** the new conversation's agent session is started with no starting value for `mode`

#### Scenario: A value the agent doesn't offer
- **WHEN** the user runs `brindle agent Agent -o speed=fast -p hi`, and the agent offers no option `speed`
- **THEN** the conversation shows a warning notice that the starting option `speed` isn't one the agent offers, and then the user message `hi`

### Requirement: Forgetting a profile's remembered options
The `agent_forget_options` action SHALL forget the remembered option values of the active agent zone's profile, so its new conversations start with the profile's `options` again, and SHALL say so on the window's notice line. The command palette SHALL list it as Forget Remembered Options while the active zone is an agent zone of a profile with `remember_options = true`, and not otherwise.

#### Scenario: Back to the profile's values
- **WHEN** profile `Claude` sets `options = { model = "sonnet" }` and remembers the model `opus`, and the user runs Forget Remembered Options in a `Claude` zone
- **THEN** the notice line says `Claude`'s remembered options were forgotten, the zone's own options are unchanged, and a new tab of `Claude` starts with the starting value `model` `sonnet`

#### Scenario: Not listed for a profile that doesn't remember
- **WHEN** the active zone is an agent zone of a profile without `remember_options`, and the user opens the command palette
- **THEN** Forget Remembered Options isn't listed

### Requirement: Remembered values show as pending
An agent zone of a remembering profile starting a new conversation SHALL show the remembered values, merged with the profile's and a launch's, as its pending starting options (see "Pending starting options").

#### Scenario: Pending remembered model
- **WHEN** profile `Claude` remembers the model `opus` and the user opens a new tab of `Claude`
- **THEN** the zone shows `opus` under the prompt input as pending until the agent reports its options

### Requirement: A conversation continued into a new session gets its options back
Brindle SHALL keep the option values each conversation it shows last had while its agent was ready, per host and conversation, and SHALL bring them when it continues that conversation into a new session: a restored or open zone whose session was lost, `brindle agent -c` and `-r`, a conversation chosen in the conversations palette, and a choosing zone's choice. A conversation this Brindle never showed SHALL bring none.

#### Scenario: Continued with -c after a reboot
- **WHEN** the user set the model `Sonnet` and the mode `Plan` in a conversation, the machine rebooted, and the user runs `brindle agent Claude -c` in its directory, and the agent answers with the model `Opus` and the mode `Default`
- **THEN** the agent receives the request setting the model to `sonnet`, then the one setting the mode to `plan`, the zone's options show `sonnet` and `plan` once it is ready, and the conversation shows a notice that its Model was set back to Sonnet, as Brindle last had it

#### Scenario: A restored tab whose session was lost
- **WHEN** an agent tab's conversation had the model `sonnet`, the terminal server was stopped, and the next launch restores the tab, continuing the conversation in a new session
- **THEN** the new session brings the model `sonnet` for the conversation

#### Scenario: A conversation never shown here
- **WHEN** the user chooses in the conversations palette a conversation started from the agent's own command line
- **THEN** the new session brings no values, and the agent's own values stand

### Requirement: A conversation's values follow what the agent showed ready
The values kept for a conversation SHALL be its options' current values each time they change while its agent is ready. A choice option whose current value is none of its choices SHALL keep the value kept before, and the agent's stop SHALL NOT clear them.

#### Scenario: A value reported in passing
- **WHEN** a conversation's mode was `plan`, the agent then reports the mode's current value empty while ready, and the conversation is continued into a new session
- **THEN** the new session brings the mode `plan`

### Requirement: Copying a selection in the conversation
While text in an agent zone's conversation is selected, the `Copy` action SHALL copy the selected text to the clipboard; with nothing selected in the conversation it SHALL leave the clipboard alone. `ctrl-c`, `ctrl-shift-c` and `ctrl-insert` SHALL run `Copy` in an agent zone when the prompt input has no selection of its own, and the command palette SHALL list `Copy` in an agent zone. The message copy buttons and `copy_last_agent_message` SHALL keep copying Markdown source.

#### Scenario: Copy a selection with ctrl-c
- **WHEN** the user has selected `cargo test` in the agent message `Run **cargo test** first`, the prompt input has focus and no selection, and the user presses ctrl-c
- **THEN** the clipboard holds `cargo test`

#### Scenario: The prompt's selection wins its own key
- **WHEN** the user selects `draft` in the prompt input and presses ctrl-c
- **THEN** the clipboard holds `draft`

#### Scenario: Copy with nothing selected
- **WHEN** the clipboard holds `before`, nothing is selected in the conversation or the prompt input, and the user runs `Copy` from the command palette in an agent zone
- **THEN** the clipboard still holds `before`

### Requirement: Selecting text in the conversation
In an agent zone, the text of user messages, of agent messages (paragraphs, headings, list items, quotes, table cells and code blocks) and of open thoughts SHALL be selectable with the pointer: a press and drag selects from the press to the pointer, across the texts and parts of the message or thought the press was in, in reading order. The selection SHALL be drawn under the text it covers, row by row, in the zone's colours.

#### Scenario: Drag over part of a paragraph
- **WHEN** an agent message reads `Run cargo test first` and the user presses before `cargo`, drags to after `test` and releases
- **THEN** `cargo test` is drawn selected, and `Copy` puts `cargo test` on the clipboard

#### Scenario: Across a message's parts
- **WHEN** an agent message is the paragraph `First` followed by the paragraph `Second`, and the user drags from before `First` to after `Second`
- **THEN** `Copy` puts `First`, a blank line, and `Second` on the clipboard

### Requirement: Conversation items that aren't selectable
Tool call lines, permissions, notices, failures, markers, sent files, and the plan SHALL NOT be selectable: a press on one SHALL start no selection.

#### Scenario: A press on a tool line
- **WHEN** text is selected in an agent message and the user presses on a tool call line's title
- **THEN** no new selection starts, and nothing is selected in the conversation

### Requirement: A selection stays within one message
A conversation selection SHALL NOT extend past the message or open thought it started in: a drag over another message, or past it, SHALL end the selection at the nearest end of the message the press was in.

#### Scenario: A drag stops at the message's end
- **WHEN** the user message `hello` is followed by the agent message `Hi there`, and the user drags from before `hello` to after `Hi`
- **THEN** `hello` is selected and nothing of `Hi there`, and `Copy` puts `hello` on the clipboard

### Requirement: Selection gestures in the conversation
A double-click SHALL select the word under the pointer, and a drag after it SHALL extend by words. A third click in quick succession SHALL act as a double-click, selecting no more than the word. A shift-press SHALL extend a selection to the pointer, within the selection's message. A press in the zone that starts no selection SHALL clear it. A plain press on a link SHALL start a selection; a ctrl-click on a link SHALL act on it as before.

#### Scenario: Double-click a word
- **WHEN** the user double-clicks `cargo` in the agent message `Run cargo test first`
- **THEN** `cargo` is selected

#### Scenario: A third click keeps the word
- **WHEN** the user clicks three times in quick succession on `cargo` in the agent message `Run cargo test first`
- **THEN** `cargo` is selected and nothing else of the paragraph

#### Scenario: Shift extends
- **WHEN** the user has selected `cargo` in `Run cargo test first` and shift-presses after `test`
- **THEN** `cargo test` is selected

#### Scenario: A press elsewhere clears
- **WHEN** text is selected in the conversation and the user presses on the space between two messages
- **THEN** nothing is selected in the conversation

#### Scenario: A drag over a link
- **WHEN** an agent message reads `see [docs](https://example.com) now`, and the user presses on `docs` without ctrl, drags to after `now` and releases
- **THEN** `docs now` is selected and no link is opened or confirmed

### Requirement: Focus and one selection in an agent zone
Keyboard focus SHALL stay in the prompt input through a press, a drag and a release on conversation text, and typed text SHALL go into the prompt input while a selection shows. Starting a selection in the conversation SHALL clear the prompt input's selection, keeping its cursor, and selecting text in the prompt input SHALL clear the conversation's selection.

#### Scenario: Focus stays in the prompt
- **WHEN** the prompt input has focus, the user drags over a message's text, releases, and types `x`
- **THEN** the prompt input still has focus and holds `x`

#### Scenario: One selection in the zone
- **WHEN** the prompt input holds `draft` with `draft` selected, and the user drags over a message's text
- **THEN** nothing is selected in the prompt input, and ctrl-c copies the message's selected text

### Requirement: What a copy of a conversation selection gives
A copy of a conversation selection SHALL give the text as shown: the selected part of each text; a tab between a table row's cells and a line break between its rows; a line break between list items, each item covered from its start preceded by its marker as shown (`•`, its number and `.`, or `[ ]` and `[x]` for a task); a code block's text as it is; and a blank line between other blocks.

#### Scenario: A list keeps its markers
- **WHEN** an agent message is a bulleted list of `one` and `two`, and the user drags from before `one` to after `two`
- **THEN** `Copy` puts `• one`, a line break, and `• two` on the clipboard

#### Scenario: A paragraph and a code block
- **WHEN** an agent message is the paragraph `Run:` followed by a code block of the line `cargo test`, and the user drags from before `Run:` to the end of the code
- **THEN** `Copy` puts `Run:`, a blank line, and `cargo test` on the clipboard

#### Scenario: A table row
- **WHEN** an agent message's table has the row `a | b` and the user drags from before `a` to after `b`
- **THEN** `Copy` puts `a`, a tab, and `b` on the clipboard

### Requirement: A selection while the conversation changes
A conversation selection SHALL be kept by the message it covers, not by its place on screen: it SHALL survive scrolling, text scrolled out of view SHALL still be copied, and text appended to the message SHALL leave it where it is. When the selected message's text is replaced by shorter text, the selection SHALL end at its new end.

#### Scenario: A streaming reply keeps the selection
- **WHEN** the user has selected `Hello` in an agent message that is still streaming, and ` world` is appended to it
- **THEN** `Hello` is still selected

#### Scenario: Scrolled out of view
- **WHEN** an agent message of ten paragraphs is longer than the view, the user selects from its first paragraph to its tenth, scrolls so the first is out of view, and runs `Copy`
- **THEN** the clipboard holds the text from the first paragraph to the tenth

### Requirement: A selection whose message leaves
When the message a conversation selection is in leaves the conversation (trimmed from the log, a replay's reset, a rewind, a clear), the selection SHALL be cleared. Showing a different conversation (a subagent's, or the main one again) SHALL clear it too.

#### Scenario: A trimmed message
- **WHEN** a selection is in entry 3 and the log is trimmed through entry 3
- **THEN** nothing is selected in the conversation

#### Scenario: Showing a subagent's conversation
- **WHEN** text is selected in the main conversation and the user presses a subagent's line to show its conversation
- **THEN** nothing is selected

### Requirement: Dragging a selection past the conversation's edge
While a selection drag is held with the pointer above or below the conversation, the conversation SHALL scroll toward the pointer, faster the farther the pointer is, for as long as the pointer stays there, and the selection SHALL extend to the text of its message that comes into view; it SHALL stop scrolling once that message's end (or start) is in view. While a selection drag is held the conversation SHALL NOT follow its end as messages arrive; after the release it SHALL stay where it is, following its end again only once the person scrolls back to it.

#### Scenario: Drag below the end of the view
- **WHEN** an agent message is longer than the conversation's view and scrolled to its top, and the user presses in its first paragraph and holds the pointer still below the conversation
- **THEN** the conversation scrolls down while the pointer is held there, and the selection grows to the message's text in view

#### Scenario: A reply arriving during a drag
- **WHEN** the conversation follows its end, the user is dragging a selection in the last message, and a new message arrives
- **THEN** the text under the pointer doesn't move until the release

### Requirement: A conversation selection writes no clipboard by itself
Finishing a selection in the conversation (the release of a drag, or a double-click) SHALL NOT write the primary selection or the clipboard, whatever `copy_on_select` is set to; only the copy keys and the `Copy` action SHALL copy a conversation selection.

#### Scenario: Copy on select doesn't apply
- **WHEN** `copy_on_select` is on, the clipboard holds `before`, and the user double-clicks `cargo` in an agent message
- **THEN** the clipboard still holds `before`

#### Scenario: No primary selection
- **WHEN** on Linux the primary selection holds `before`, the user selects `cargo test` in an agent message, and middle-clicks in a terminal tab of the same window
- **THEN** `before` is pasted into the terminal, not `cargo test`

### Requirement: Closing a zone ends only that zone's session
Closing an agent zone, by Close Zone, `/exit` or closing its tab, SHALL end that zone's session and nothing else. Other zones whose sessions share its agent process SHALL keep their agent, conversation and turn, and SHALL show nothing about the close.

#### Scenario: /exit in one of two zones
- **WHEN** two agent zones of profile `Agent` share an agent process, and the user sends `/exit` in the idle one
- **THEN** that zone closes, and the other zone's next prompt is answered by the same agent process

#### Scenario: Close Zone while the other zone works
- **WHEN** two agent zones share an agent process, one runs a turn, and the user closes the other with Close Zone
- **THEN** the turn goes on to its end in the remaining zone, which shows no notice

### Requirement: A shared agent's crash in each zone
When an agent process that serves several zones crashes or is killed, each of those zones SHALL show the agent's exit as an agent's exit is shown today, with a notice saying how many other zones used the agent process and stopped with it, and SHALL offer to continue its own conversation. Nothing in a zone SHALL say its agent is shared while the agent runs.

#### Scenario: Two zones of a crashed agent
- **WHEN** two zones share an agent process that offered `session/resume`, and the process exits with status 1
- **THEN** each zone says the agent exited with status 1, shows a notice that one other zone used the agent process and stopped with it, and shows a Continue conversation button

### Requirement: A fork run alone that the agent refuses
When the zone's profile doesn't share its agent process and the agent refuses to continue the fork in the fork's own process, the fork's zone SHALL show the refusal as a refused continue is shown today: the agent can't be used, with the agent's words after "the agent couldn't continue the conversation:". The zone that forked SHALL be unchanged.

#### Scenario: Codex's fork with sharing off
- **WHEN** a profile sets `share_process = false`, the user forks a Codex conversation into a split, and Codex refuses the load because another Codex client holds the session
- **THEN** the new zone says the agent couldn't continue the conversation, followed by "Invalid request: This Codex session is in use by another Codex client", and the first zone's agent keeps running

### Requirement: The order of the directory palette's rows
The directory palette's rows SHALL be, in order: the active zone's working directory when that zone runs on the profile's host, marked `active zone`; the profile's remote's `cwd` when it is set and isn't the home directory, marked `remote directory`; the recent agent directories of that host, most recent first, without a directory already listed or the home directory, marked `recent`; and the home directory, `~`, marked `home directory`.

#### Scenario: A remote's default directory
- **WHEN** the active zone is local, the agent profile `A8 Claude` has no `cwd`, its remote `A8` sets `cwd = "/srv/app"`, and `/srv/web` and `/srv/app` are recent on `A8`
- **THEN** the palette lists `/srv/app  remote directory`, `/srv/web  recent`, `~  home directory`, the first highlighted

#### Scenario: Below the active zone
- **WHEN** the active zone is a shell on `A8` in `/srv/web`, and the user opens `A8 Claude`, whose remote sets `cwd = "/srv/app"`
- **THEN** the palette lists `/srv/web  active zone` first, highlighted, then `/srv/app  remote directory`

#### Scenario: The home directory is recent
- **WHEN** the home directory on `A8` is `/home/u`, `/home/u` and `/srv/web` are recent there, and the user opens `A8 Claude`, which has no `cwd`
- **THEN** the palette lists `/srv/web  recent` and `~  home directory`

### Requirement: A very long user message
A user message past 200 lines or 16 KiB SHALL be shown in its one bubble up to that limit, cut at a line break, or within a line longer than the limit, followed inside the same bubble by how many lines are left and a `Show whole message` button, a keyboard stop, above its attachments. The button SHALL open the zone's sheet showing the whole message, which scrolls and can be selected and copied; escape SHALL close it, focus going back to the button.

#### Scenario: Trimmed in the bubble
- **WHEN** the user sends 1,000 lines of 40 characters with a text attachment
- **THEN** one bubble shows the first 200 lines, `800 more lines`, a `Show whole message` button and the attachment, its left edge at one x beside all of them

#### Scenario: Not trimmed
- **WHEN** the user sends 200 short lines
- **THEN** the bubble shows all 200 lines and no `Show whole message` button

#### Scenario: One very long line
- **WHEN** the user sends a single 40 KiB line
- **THEN** the bubble shows its first 16 KiB, wrapped, then `1 more line` and the `Show whole message` button

#### Scenario: The whole message from the keyboard
- **WHEN** the user tabs to a trimmed message's `Show whole message` and presses enter
- **THEN** the zone's sheet opens titled `Your message` with the whole text, scrolled to its start, and focus in the sheet

#### Scenario: Closing the sheet
- **WHEN** the message's sheet is open and the user presses escape
- **THEN** the sheet closes and focus is on that message's `Show whole message`

#### Scenario: Selecting and copying in the sheet
- **WHEN** the user drags over three lines of the message in its sheet and copies
- **THEN** the clipboard holds those three lines, and a selection in the conversation was cleared by the press

#### Scenario: Copying the whole message
- **WHEN** the user presses the sheet's `Copy` button
- **THEN** the clipboard holds the whole message, not only its first 200 lines

### Requirement: Answering or declining a question
`Submit` SHALL send the card's values as the answer, leaving out optional fields left empty; it SHALL show only on the last step: the review step, or a one-field question's only step. `Cancel` SHALL decline the whole question from any step, the review step included; the agent carries on. Escape SHALL NOT answer (see "Escape in a question card"). `Back`, `Next`, the step tabs and the review rows SHALL only move between steps. The card SHALL offer no other way to answer.

#### Scenario: Submit
- **WHEN** a question asks `Name` and the user types `Ada` and presses `Submit`
- **THEN** the agent receives `accept` with `Name`'s value `Ada`, and the card collapses to its summary row

#### Scenario: Enter submits a one-field question
- **WHEN** a question's only field is `Name`, focus is in it holding `Ada`, and the user presses enter
- **THEN** the agent receives `accept` with `Name`'s value `Ada`

#### Scenario: Submit from the review step
- **WHEN** a question asks `Name`, `Editor` and `Confirm`, and the user types `Ada`, presses `Next`, picks `Vim`, presses `Next`, checks `Confirm`, presses `Next` and presses `Submit`
- **THEN** the agent receives one `accept` holding `Name` `Ada`, `Editor` `vim` and `Confirm` true

#### Scenario: Cancel on a middle step
- **WHEN** a question of three fields shows `2 of 3` and the user presses `Cancel`
- **THEN** the agent receives `decline`, and the summary row reads `Declined`

#### Scenario: Cancel on the review step
- **WHEN** a question of three fields shows its review step and the user presses `Cancel`
- **THEN** the agent receives `decline`, and the summary row reads `Declined`

#### Scenario: Cancel on a one-field question
- **WHEN** a question's only field `Name` holds `Ada` and the user presses `Cancel`
- **THEN** the agent receives `decline` with no values, and the summary row reads `Declined`

### Requirement: A question is asked one field at a time
A question card SHALL show one step at a time: a step per field in order, then, from two fields up, a last review step. Under a step SHALL be a button row: `Cancel` at its start; `Back` then `Next` at its end, or on the review step `Back` then `Submit`. A one-field question SHALL have that one step, with no step tabs and no `Back`, and `Submit` in `Next`'s place. A field's step SHALL show the step tabs and the field; the review step the step tabs and the review list.

#### Scenario: The first step
- **WHEN** the agent asks a question of fields `Name`, `Editor` and `Confirm`
- **THEN** the card shows the step tabs with `1 of 3`, the `Name` field alone, `Cancel` at the button row's start, and a disabled `Back` and `Next` at its end, with no `Submit`

#### Scenario: The last field's step
- **WHEN** the card of that question shows its third step
- **THEN** it shows `3 of 3`, the `Confirm` field alone, `Cancel`, and `Back` and `Next`, with no `Submit`

#### Scenario: The review step's buttons
- **WHEN** the card of that question shows its review step
- **THEN** it shows `Cancel` at the button row's start and `Back` and `Submit` at its end, with no `Next`

### Requirement: A question's step tabs
A card of two or more fields SHALL show a row of step tabs: one per field, labelled with the field's title, else `Question N` by its place, then `Review`. The current step's tab SHALL be active; a field holding a value that breaks no rule SHALL carry a check, and one showing its error an error mark. Beside the row SHALL be `N of M` on a field's step (fields only), or `K of M answered` on the review step.

#### Scenario: Labels and marks
- **WHEN** a question of fields `Editor`, `Shell` and `Theme` shows its third step, `Editor` was answered `Vim` and the optional `Shell` was left empty
- **THEN** the row reads `Editor`, `Shell`, `Theme`, `Review` with `3 of 3` beside it, `Editor` carries a check, `Shell` carries no mark, and `Theme` is the active tab

#### Scenario: A field with no title
- **WHEN** a question's second field has no title
- **THEN** its tab reads `Question 2`

#### Scenario: An error mark
- **WHEN** a required text field `Name` was left empty by moving to the second step's tab
- **THEN** `Name`'s tab carries the error mark

### Requirement: Moving between a question's steps
`Next`, or enter in a step's text input or on its choices, SHALL show and focus the next step when the step's field breaks no rule (an optional field left empty breaks none); from the last field it SHALL show the review step, and on a question of one field enter SHALL press `Submit`. While the field breaks its rules, `Next` SHALL show its error and keep the step and focus. `Back` SHALL show and focus the previous step, and be disabled on the first. Moving SHALL keep every value.

#### Scenario: Next
- **WHEN** a question's first step holds `Ada` in `Name` and the user presses `Next`
- **THEN** the card shows `2 of 3` and `Editor`, with focus on `Editor`'s first option

#### Scenario: Enter advances
- **WHEN** focus is in `Name` holding `Ada` on the first step and the user presses enter
- **THEN** the card shows `2 of 3`, and nothing is sent to the agent

#### Scenario: Enter on the last field
- **WHEN** focus is on the third and last field's choices, which hold a valid choice, and the user presses enter
- **THEN** the card shows its review step, focus is on its first row, and nothing is sent

#### Scenario: An optional field left empty
- **WHEN** a question's first step is an optional text field left empty and the user presses `Next`
- **THEN** the card shows its second step, and no error shows

#### Scenario: Back keeps the answers
- **WHEN** the user typed `Ada` in `Name`, pressed `Next`, picked `Vim`, and presses `Back`
- **THEN** the card shows `1 of 3` with `Name` holding `Ada` and focused, and `Next` shows `Editor` with `Vim` still picked

### Requirement: Jumping to a question's step
A press on a step tab, ctrl-pagedown or ctrl-pageup with focus anywhere in the card, and the step tabs' own keys SHALL show the chosen step without checking the field left, which SHALL then show its error if it breaks its rules. Ctrl-pagedown and ctrl-pageup SHALL show the following and previous step, wrapping. While focus is in the card these keys SHALL NOT switch the window's tabs; ctrl-tab still SHALL.

#### Scenario: Past an invalid field
- **WHEN** the first step's required `Name` is empty and the user clicks the `Review` tab
- **THEN** the card shows the review step, and `Name`'s tab carries the error mark

#### Scenario: Ctrl-pagedown from a field
- **WHEN** focus is in `Name` on the first step and the user presses ctrl-pagedown
- **THEN** the card shows `2 of 3`, focus is on `Editor`'s first option, and the window's tab is unchanged

#### Scenario: Ctrl-pageup wraps
- **WHEN** the card shows its first step, focus is in it, and the user presses ctrl-pageup
- **THEN** the card shows its review step

### Requirement: A question's review step
The review step SHALL list every field in order with its title and answer as a person reads it: a choice's title, `No answer` for an optional field left empty, or the error of a field that breaks its rules. Each row SHALL be one control; its press or enter SHALL show that field's step and focus its field. `Submit` SHALL never be disabled; while any field breaks its rules it SHALL send nothing and focus the first such field's row.

#### Scenario: The answers
- **WHEN** `Name` holds `Ada`, `Editor` has `Vim` picked, the optional `Shell` is empty, and the card shows its review step
- **THEN** the rows read `Name` `Ada`, `Editor` `Vim` and `Shell` `No answer`

#### Scenario: A row jumps to its field
- **WHEN** focus is on the review step's `Editor` row and the user presses enter
- **THEN** the card shows `2 of 3`, focus is on `Editor`'s chosen option, and nothing is sent

#### Scenario: Submit with an invalid field
- **WHEN** the review step shows the required `Name` empty and the user presses `Submit`
- **THEN** nothing is sent, `Name`'s row shows that it is required, and focus is on `Name`'s row

### Requirement: Keys in a question's step tabs
The step tabs SHALL be one tab stop, focus resting on the active tab. Left and right SHALL show the previous and next step, wrapping, and home and end the first and last, with focus kept on the tabs (automatic activation). Enter or space on a tab SHALL move focus to that step's first control, or the review step's first row.

#### Scenario: Arrows show steps
- **WHEN** focus is on the first step's tab and the user presses right
- **THEN** the card shows `2 of 3`, and focus is on the `Editor` tab

#### Scenario: End to the review step
- **WHEN** focus is on the step tabs and the user presses end
- **THEN** the card shows its review step, and focus is on the `Review` tab

#### Scenario: Enter goes into the step
- **WHEN** focus is on the `Editor` tab and the user presses enter
- **THEN** focus is on `Editor`'s first option, and the card still shows `2 of 3`

### Requirement: Keys in a question's choices
While focus is on a select's options (not its `Other` row's input or its note box): up and down SHALL move between the options, choosing in a single-select; space SHALL choose or toggle the focused option; 1 to 9 SHALL choose (single-select) or toggle (multi-select) the Nth option, the `Other` row counted last. A digit choosing `Other` SHALL focus its input. Choosing SHALL NOT move to another step.

#### Scenario: A number chooses
- **WHEN** focus is on the options `Neovim`, `Vim` and `Emacs` of a single-select and the user presses 2
- **THEN** `Vim` is chosen, and the card still shows the same step

#### Scenario: A number toggles
- **WHEN** focus is on a multi-select's first checkbox of `Linux`, `Windows` and `macOS` and the user presses 3
- **THEN** `macOS` is checked and focused

#### Scenario: Digits in Other's input are text
- **WHEN** focus is in a single-select's `Other` input and the user types 2
- **THEN** the input holds `2`, and the chosen row is still `Other`

#### Scenario: Down moves between checkboxes
- **WHEN** focus is on a multi-select's first checkbox and the user presses down
- **THEN** focus is on its second checkbox, and nothing is toggled

### Requirement: Escape in a question card
Escape while focus is inside a question card SHALL move focus to the prompt input and SHALL NOT answer: the question SHALL stay waiting with its values and its step. While an input method composes in the card, escape SHALL only cancel the composition. Only `Cancel` SHALL decline a question.

#### Scenario: Escape leaves the card
- **WHEN** focus is on a question card's field holding `Ada` on its second step and the user presses escape
- **THEN** focus is on the prompt input, nothing is sent to the agent, and the card still shows `2 of 3` with `Ada` kept

#### Scenario: Escape on a one-field card
- **WHEN** focus is in a one-field card's `Name` and the user presses escape
- **THEN** focus is on the prompt input, and the question still waits

### Requirement: Focus in a question with steps
A step change by `Next`, `Back`, ctrl-pagedown, ctrl-pageup, enter or space on a tab, a press on a tab, or a review row SHALL focus the new step's first control: a text input, a checkbox, or a select's chosen option (else its first); on the review step, its first row. Tab SHALL move through the step tabs, the shown step's controls (or the review rows), `Back` while enabled, `Next` or `Submit`, then `Cancel`, and on out of the card; shift-tab the reverse.

#### Scenario: A pointer jump focuses the field
- **WHEN** the user clicks the `Confirm` tab
- **THEN** the card shows `3 of 3`, and focus is on `Confirm`'s checkbox

#### Scenario: Tab stays in the step
- **WHEN** the card shows its first step and focus is on `Name`
- **THEN** tab moves focus to `Next`, then `Cancel`, and never to `Editor` or `Confirm`

#### Scenario: Through the review step
- **WHEN** the card shows its review step of three fields and focus is on the step tabs
- **THEN** tab moves focus to the three rows in order, then `Back`, `Submit` and `Cancel`

#### Scenario: Through a one-field card
- **WHEN** a one-field card waits and focus is in its field
- **THEN** tab moves focus to `Submit`, then `Cancel`, then out of the card

### Requirement: A question with steps for a screen reader
The step tabs SHALL be a tab list named `Questions`, each tab a tab named by its label, selected when active, in its place in the set, and described by its mark in words. The shown step SHALL be a tab panel named by its tab's label and described by its `N of M` text. The review step's rows SHALL be a list, each item a button named by its title and answer.

#### Scenario: The tree of a step
- **WHEN** a question of three fields shows its second step, `Name` answered
- **THEN** the tree holds a tab list `Questions` of four tabs, `Name` described `answered`, `Editor` selected, and a tab panel `Editor` described `2 of 3`

#### Scenario: The tree of the review step
- **WHEN** the card shows its review step and `Name` holds `Ada`
- **THEN** the tree holds a list whose first item is a button named `Name: Ada`

### Requirement: Enter before the session is set up
Enter before the zone's session is set up SHALL keep the text in the input, as on its way with no reason shown, and SHALL send it once the session is set up, with no second enter.

#### Scenario: Enter while a new zone sets up its session
- **WHEN** a new agent zone's session isn't set up yet, and the user types `hi` and presses enter
- **THEN** `hi` stays in the input as on its way with no reason shown, and once the session is set up it is sent without another enter

### Requirement: Continuing a list in the prompt input
Enter on a list item of the prompt input that holds text SHALL insert a line break, the item's indentation and the next marker: the same bullet, the next number with the same delimiter, or the same marker with an unchecked box for a task item; text after the cursor SHALL move to the new item. A list item is a line of `-`, `*` or `+`, or a number and `.` or `)`, then a space, after leading spaces, outside a fenced code block.

#### Scenario: A bullet
- **WHEN** the input holds `- milk` with the cursor at its end and the user presses enter
- **THEN** the input holds `- milk\n- ` with the cursor at its end, and nothing is sent

#### Scenario: A number
- **WHEN** the input holds `1) build` with the cursor at its end and the user presses enter
- **THEN** the input holds `1) build\n2) `

#### Scenario: A done task
- **WHEN** the input holds `- [x] build` with the cursor at its end and the user presses enter
- **THEN** the input holds `- [x] build\n- [ ] `

#### Scenario: Splitting an item
- **WHEN** the input holds `- milk eggs` with the cursor before `eggs` and the user presses enter
- **THEN** the input holds `- milk \n- eggs` with the cursor before `eggs`

#### Scenario: In a code block
- **WHEN** the input holds a fenced code block whose last line is `- not a list`, the cursor at that line's end, and the user presses enter
- **THEN** the prompt is sent

### Requirement: Enter on the largest list number
Enter on a numbered list item of the prompt input whose number is the largest an item holds (999999999) SHALL insert a plain line break, with no marker, and SHALL send nothing.

#### Scenario: Past the largest number
- **WHEN** the input holds `999999999. a` with the cursor at its end and the user presses enter
- **THEN** the input holds `999999999. a\n` with the cursor at its end, and nothing is sent

### Requirement: Enter inside a list item's marker
Enter on a list item of the prompt input with the cursor in its marker or its indentation, before the item's text, SHALL insert a blank line above the item, moving the item down, with the cursor where it was in the item. It SHALL add no marker and send nothing.

#### Scenario: In the marker
- **WHEN** the input holds `x\n- a` with the cursor between `-` and the space, and the user presses enter
- **THEN** the input holds `x\n\n- a` with the cursor between `-` and the space, and nothing is sent

#### Scenario: In the indentation
- **WHEN** the input holds `x\n  - a` with the cursor in the two leading spaces, and the user presses enter
- **THEN** the input holds `x\n\n  - a`, and nothing is sent

### Requirement: Ending a list in the prompt input
Enter on a list item of the prompt input that holds no text (its marker alone, or its marker and box alone) SHALL remove the marker and its indentation, leaving the line empty with the cursor on it, and SHALL send nothing. Enter on a line that isn't a list item SHALL send, as it does with no list.

#### Scenario: An empty item
- **WHEN** the input holds `- milk\n- ` with the cursor at its end and the user presses enter
- **THEN** the input holds `- milk\n` with the cursor at its end, and nothing is sent

#### Scenario: Then sending
- **WHEN** the input holds `- milk\n` with the cursor at its end and the user presses enter
- **THEN** the prompt is sent

#### Scenario: A nested empty item
- **WHEN** the input holds `- a\n  - ` with the cursor at its end and the user presses enter
- **THEN** the input holds `- a\n` with the cursor at its end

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

### Requirement: Nested lines move with a tabbed item
Tab on a list item of the prompt input SHALL move the lines nested under it, the deeper-indented lines that follow it up to the next line at its depth or shallower, by as many columns as the item, so they stay its children. Shift-tab SHALL leave them where they are.

#### Scenario: Nesting an item with its children
- **WHEN** the input holds `1. a\n2. b\n   1. x\n3. c` with the cursor in `b` and the user presses tab
- **THEN** the input holds `1. a\n   1. b\n      1. x\n2. c`, and `x` is still `b`'s child

#### Scenario: Outdenting leaves the children
- **WHEN** the input holds `- a\n  - b\n    - c` with the cursor in `b` and the user presses shift-tab
- **THEN** the input holds `- a\n- b\n    - c`

### Requirement: Numbering lists in the prompt input
After enter, tab or shift-tab changes a list in the prompt input, each numbered list the change touched SHALL be numbered from its first item's number, up by one per item at its level. A nested numbered list SHALL start at 1. Typing or deleting text SHALL renumber nothing.

#### Scenario: An item inserted
- **WHEN** the input holds `1. a\n2. b` with the cursor after `a` and the user presses enter
- **THEN** the input holds `1. a\n2. \n3. b`

#### Scenario: An item nested
- **WHEN** the input holds `1. a\n2. b\n3. c` with the cursor in `b` and the user presses tab
- **THEN** the input holds `1. a\n   1. b\n2. c`

#### Scenario: A list starting at 3
- **WHEN** the input holds `3. a` with the cursor at its end and the user presses enter
- **THEN** the input holds `3. a\n4. `

#### Scenario: The items left behind by an outdent
- **WHEN** the input holds `1. a\n   1. x\n   2. y\n   3. z` with the cursor in `y` and the user presses shift-tab
- **THEN** the input holds `1. a\n   1. x\n2. y\n   1. z`

### Requirement: Keys the prompt's list editing leaves alone
While an input method composes, or a `/` command or `@` mention list shows, enter, tab and shift-tab in the prompt input SHALL do what they do with no list. Pasted text SHALL NOT be changed. Shift-enter SHALL insert a plain line break on a list item.

#### Scenario: Composing in a list item
- **WHEN** the input holds `- caf` and an input method is composing `é`, and the user presses enter
- **THEN** the composition is committed, the input holds `- café`, and no marker is inserted

#### Scenario: A command list
- **WHEN** the input holds `/mo` with the command list showing and the user presses enter or tab
- **THEN** the highlighted command replaces `/mo`, no marker is inserted, and focus stays in the input

#### Scenario: Ctrl-enter with a command list showing
- **WHEN** the input holds `/mo` with the command list showing and the user presses ctrl-enter
- **THEN** `/mo` is sent as typed, and the list closes

#### Scenario: Shift-enter in an item
- **WHEN** the input holds `- milk` with the cursor at its end and the user presses shift-enter
- **THEN** the input holds `- milk\n`

### Requirement: Which of the agent's quota windows show
From the agent's quota, the zone SHALL show the windows of every pool but those for one model, a pool for one model (as Claude's `seven_day_fable`) only while that model is the conversation's current model or one of its windows is marked, and nothing of a pool without windows. It SHALL NOT mix a quota's windows with Claude's or Codex's other reports.

#### Scenario: Another model's window
- **WHEN** the conversation's current model is `claude-sonnet-5-5`, and the quota holds pool `plan` with `PT5H` at 10 and pool `seven_day_fable` with `P7D` at 12
- **THEN** the card shows the `5h` section and not the Fable one

#### Scenario: The current model's window
- **WHEN** the conversation's current model is `claude-fable-5`
- **THEN** the card also shows `Fable weekly 12% · resets …`

#### Scenario: Another model's window warns
- **WHEN** the current model is `claude-sonnet-5-5` and pool `seven_day_fable`'s window is at 85
- **THEN** the card shows `Fable weekly 85% · resets …` in the warning colour

#### Scenario: A pool without windows
- **WHEN** the quota holds pool `credits` with state `exhausted` and no meters
- **THEN** the card shows nothing of it

#### Scenario: An exhausted pool is no limit reached
- **WHEN** a Codex conversation's quota holds pool `codex`'s meter `primary` at `usedPercent` 17 over `P30D` with no status, and pool `credits` with state `exhausted` and no meters
- **THEN** the card shows `30d 17% · resets …` muted, no section reads `limit reached`, and the context usage's button is not in the warning colour

### Requirement: A model's window and extra usage read by their pool
A window of a pool for one model SHALL read the pool's label before its share, as `Fable weekly 12% · resets 3d`. A meter of extra usage with an amount used and a limit SHALL read `Extra` and the amount of the limit in its currency, as `Extra $12.40 / $50.00`, over a bar of the share, shown only while its pool is available.

#### Scenario: Extra usage
- **WHEN** the quota holds pool `extra_usage`, available, with a meter of 12.4 used of a limit of 50 in `USD`
- **THEN** the card shows `Extra $12.40 / $50.00` over a bar a quarter full

#### Scenario: Extra usage turned off
- **WHEN** pool `extra_usage` has state `unavailable` and no meters
- **THEN** the card shows nothing of it

### Requirement: A limit read long ago is marked
A window from a quota read more than 6 hours before SHALL add how long ago it was read, as `· read 7h ago`, in whole hours under a day and whole days from a day. A window from a newer read SHALL NOT.

#### Scenario: An old read
- **WHEN** the conversation's quota was read 7 hours 10 minutes ago, with `P7D` at 40 resetting in 3 days
- **THEN** the card shows `Week 40% · resets 3d · read 7h ago`

#### Scenario: A fresh read
- **WHEN** the quota was read 5 minutes ago
- **THEN** its sections say nothing of when it was read

### Requirement: A turn refused at a limit says so
When the agent answers a prompt with ACP's quota-exceeded error, the turn SHALL end with a failure saying the usage limit was reached, naming the window and the time to its reset when the error gives them, as `Usage limit reached (5h) · resets 2h`, and the conversation SHALL take a later prompt. A prompt the failure holds SHALL say the same as why it wasn't sent.

#### Scenario: Refused
- **WHEN** the agent answers a prompt with error `-32003` naming meter `five_hour` of pool `plan`, resetting in 2 hours 10 minutes, and the quota names that meter `PT5H`
- **THEN** the turn ends with `Usage limit reached (5h) · resets 2h`

#### Scenario: A prompt waiting behind it
- **WHEN** a second prompt waits while that turn runs, and the agent refuses the turn so
- **THEN** the held prompt's row reads `not sent · Usage limit reached (5h) · resets 2h`

#### Scenario: Nothing named
- **WHEN** the error carries no data
- **THEN** the turn ends with `Usage limit reached`

### Requirement: Antigravity's limits in the zone
An Antigravity zone SHALL show the windows read by its CLI of the group of models its current model belongs to, and of any group whose window is marked, each read by the group's name and the window, as `Gemini Models 5h 30% · resets 2h`, under the rules of the account's limits. A model belongs to a group whose name, `models` and `and` aside, has a word its name contains.

#### Scenario: The current model's group
- **WHEN** the conversation's current model is `gemini-3-pro`, and the read holds `Gemini Models` at 30% over 5h and `Claude and GPT models` at 10% over 5h
- **THEN** the card shows `Gemini Models 5h 30% · resets …` and nothing of the other group

#### Scenario: Another group warns
- **WHEN** the other group's week window is at 90%
- **THEN** the card also shows `Claude and GPT models Week 90% · resets …` in the warning colour

### Requirement: An Antigravity zone asks for its limits when shown
An Antigravity zone SHALL ask its host for fresh limits when it is shown and when a turn ends while it is shown, and SHALL NOT ask while hidden. A zone is shown while its tab is the selected tab of an active window, whether or not it holds the focus; it is hidden while another tab is selected or its window isn't active.

#### Scenario: Shown
- **WHEN** the user selects the tab holding an Antigravity zone
- **THEN** the zone asks its host for fresh limits for its agent session

#### Scenario: A split's other zone
- **WHEN** the user selects a tab split between an Antigravity zone and the zone holding the focus
- **THEN** the Antigravity zone asks its host for fresh limits too

#### Scenario: Hidden
- **WHEN** an Antigravity zone's tab isn't shown and its turn ends
- **THEN** the zone asks nothing

### Requirement: An agent zone shows its repository's state
When an agent zone's directory is in a git repository, the dock's line SHALL show the git row just after the directory, in the breadcrumb's first segment, in order: the repository's name, unless the zone is at its top level; the branch, or `detached` and the short commit; the linked worktree's name when it is one; commits ahead and behind when nonzero; lines added and removed against `HEAD` when nonzero; and a changed-files mark with its count when any file changed, each file counted once.

#### Scenario: A branch with work
- **WHEN** an agent zone works in `~/src/api` on branch `main`, 2 commits ahead of its upstream, with 5 changed files adding 120 lines and removing 34
- **THEN** the breadcrumb starts with `~/src/api`, and the git row right after it reads `main`, `↑2`, `+120 −34` and `● 5`, with no repository name since the directory ends with it

#### Scenario: A subdirectory
- **WHEN** an agent zone works in `~/src/brindle/remote-agent`, in the repository whose top level is `~/src/brindle`, on branch `main`, 2 ahead, with 5 changed files adding 40 lines and removing 12
- **THEN** the git row reads `brindle`, `main`, `↑2`, `+40 −12` and `● 5`

#### Scenario: A file staged and changed again
- **WHEN** the zone's only change is `a.txt`, staged and then changed again
- **THEN** the git row's changed-files mark reads `● 1`, and its hover card says staged 1 and unstaged 1

#### Scenario: A clean checkout
- **WHEN** the zone's directory is its repository's top level, on `main`, level with its upstream, with no changes
- **THEN** the git row shows `main` and nothing else

#### Scenario: A detached worktree
- **WHEN** the zone works in `~/wt/feature-x`, the top level of linked worktree `feature-x`, checked out at commit `a1b2c3d` with no branch
- **THEN** the git row shows `detached a1b2c3d` and `wt feature-x`, with no repository name

#### Scenario: In a linked worktree's subdirectory
- **WHEN** the zone works in `~/wt/feature-x/src`, inside linked worktree `feature-x` on branch `fix`
- **THEN** the git row shows `feature-x`, `fix` and `wt feature-x`, the name being the worktree's top-level directory

### Requirement: The repository's details
Hovering the git row, or focusing it with the keyboard, SHALL open a hover card naming the repository's top-level path, the branch and commit, the upstream (or that it is gone), both worktrees' paths, the staged, unstaged, untracked and conflicted counts, the lines added and removed, how long ago the state was read, and whether untracked files weren't counted. The row SHALL be one keyboard stop.

#### Scenario: Details
- **WHEN** the user hovers the git row of a zone on branch `main` tracking `origin/main`, with 1 staged, 2 unstaged and 1 untracked file, read 12 s ago
- **THEN** a hover card shows the repository's top-level path, branch `main`, the commit, `origin/main`, staged 1, unstaged 2, untracked 1, conflicted 0, and "read 12 s ago"

#### Scenario: Keyboard
- **WHEN** focus moves with tab from the prompt input to the git row
- **THEN** the hover card opens, and a screen reader reads the repository's name when the row shows it, the branch, the ahead and behind counts and the changed-files count

### Requirement: When an agent zone's repository state is read
An agent zone's git row SHALL be refreshed when the zone opens, when each of the agent's tool calls finishes, completed or failed, when a turn ends, when the zone's directory changes, and when the zone gains focus. Reads of one directory SHALL start at least 5 s apart, a trigger inside that time bringing one read at its end. There SHALL be no timed read and no file system watch; a zone whose host is disconnected SHALL keep its last state.

#### Scenario: After a tool call
- **WHEN** the agent's tool call that edits a file finishes, more than 5 s after the last read
- **THEN** the git row shows the new changed-files count without the user doing anything

#### Scenario: A burst of tool calls
- **WHEN** the agent finishes four tool calls and then its turn within 3 s, the first more than 5 s after the last read
- **THEN** the state is read once at the first, once more 5 s later, and the git row ends on the state after the last

#### Scenario: A commit made elsewhere
- **WHEN** the user commits in a terminal while the agent is idle, then focuses the agent zone
- **THEN** the git row shows the new ahead count

#### Scenario: An idle zone
- **WHEN** the agent zone is idle and unfocused for five minutes
- **THEN** no read is made meanwhile

### Requirement: A repository state that can't be read
The git row SHALL be absent for a directory that isn't in a repository, for a host whose terminal server can't read git state, and until the first read is answered. It SHALL show a muted badge, its reason in the hover card, when `git` isn't installed on the host, when git refuses the directory, and when git is too slow and nothing was read before; when git is too slow after an earlier read, the earlier state SHALL stay, marked stale.

#### Scenario: No repository
- **WHEN** an agent zone works in `/tmp`
- **THEN** the dock's line holds the breadcrumb alone, directly above the prompt input

#### Scenario: No git on the host
- **WHEN** an agent zone on `A8` works in `/srv/app` and `A8` has no `git`
- **THEN** the git row shows a muted `no git`, and its hover card says git isn't installed on `A8`

#### Scenario: Dubious ownership
- **WHEN** git refuses the zone's directory because the repository is owned by another user
- **THEN** the git row shows a muted `git error`, and its hover card shows git's message

#### Scenario: Too slow
- **WHEN** an earlier read showed `main`, and git takes over 2 s on the next read even without untracked files
- **THEN** the git row still shows `main`, marked stale, and its hover card says git status took over 2 s

#### Scenario: An older host
- **WHEN** the zone's host runs a terminal server that doesn't read git state
- **THEN** no git row shows, and the zone works as before

### Requirement: The command the git row's reads run
The config file's `[agent]` table SHALL have `git_command`, a list of strings: the program the zone's git reads run, then words to put before each read's own arguments. Left out, it SHALL be `["git"]`. It SHALL apply to every host from the next read, with no settings dialog row. The repository's own config SHALL apply to the reads as to any `git status`.

#### Scenario: The default
- **WHEN** the config sets no `git_command` and the zone's directory is a repository with `core.fsmonitor` set
- **THEN** each read runs `git` from the host's terminal server's `PATH`, and the repository's fsmonitor hook runs as for any `git status`

#### Scenario: A wrapper
- **WHEN** the config sets `git_command = ["git", "-c", "core.fsmonitor=false"]` and the zone's directory is a repository with `core.fsmonitor` set
- **THEN** each read runs `git -c core.fsmonitor=false` before its own arguments, the fsmonitor hook doesn't run, and the git row shows the repository's state

#### Scenario: A program the host hasn't got
- **WHEN** the config sets `git_command = ["/opt/git/bin/git"]` and the zone's host has no such program
- **THEN** the git row shows a muted `no git`, as for a host without git

### Requirement: An invalid git command is a config error
A `git_command` that names no program, names a program as a relative path (a program with a `/` or `\` in it that isn't absolute, a Windows drive-relative `C:git` included; a bare name looked up on `PATH` or an absolute path, Unix or Windows, is allowed), has more than 16 words, or has a word over 4096 bytes or holding a NUL SHALL be refused when the config is read, the config line saying why while the defaults apply.

#### Scenario: An invalid value
- **WHEN** the config sets `git_command = []`
- **THEN** the config line starts "Config error (using defaults): " and says `agent.git_command` names no program, and the zone's reads run `git`

#### Scenario: A relative program path
- **WHEN** the config sets `git_command = ["./git"]` or `["bin/git-safe"]`
- **THEN** the config line starts "Config error (using defaults): " and says `agent.git_command`'s program is a relative path, and the zone's reads run `git`; `["git"]`, `["/opt/git/bin/git"]` and `['C:\Git\cmd\git.exe']` are accepted

### Requirement: An agent profile's ask_cwd
An agent profile SHALL ask for its directory when its `ask_cwd` is `true`, even when it sets a `cwd`, or when `ask_cwd` is absent and it sets no `cwd` or an empty one. With `ask_cwd = false` it SHALL NOT ask, and its zone SHALL start in its default directory. The window's first tab, a restored zone and `brindle agent` SHALL NOT ask whatever `ask_cwd` says; the first tab starts in its default directory.

#### Scenario: Asks with a directory set
- **WHEN** the agent profile `Claude` sets `cwd = "~/notes"` and `ask_cwd = true`, and the user opens it from the new-tab palette
- **THEN** the directory palette opens with `~/notes  profile directory` first and highlighted, and enter opens a tab whose agent session starts in `~/notes`

#### Scenario: Never asks
- **WHEN** the agent profile `Claude` sets no `cwd` and `ask_cwd = false`, and the user opens it from the new-tab palette of a tab whose zone is a local shell in `~/src/api`
- **THEN** no directory palette opens, and its agent session starts in `~/src/api`

#### Scenario: The first tab doesn't ask
- **WHEN** the default profile is `Claude` with `ask_cwd = true` and `cwd = "~/notes"`, nothing is restored, and the user launches `brindle`
- **THEN** the window opens with that profile's tab, its agent session in `~/notes`, and no directory palette

### Requirement: The profile's directory in the directory palette
When a profile that sets a `cwd` asks for its directory, the palette SHALL list that directory, marked `profile directory`, before every row "The order of the directory palette's rows" names, highlighted, and SHALL NOT list it again among them.

#### Scenario: Before the active zone
- **WHEN** the active zone's local shell is in `~/src/api`, and the user opens the local terminal profile `Project`, with `ask_cwd = true` and `cwd = "~/src"`
- **THEN** the palette lists `~/src  profile directory`, highlighted, then `~/src/api  active zone`, then the recent rows and `~  home directory`

### Requirement: A cost reads in its currency
A cost SHALL read US dollars as `$` and the amount rounded to the cent, a positive amount under half a cent as `<$0.01`, and any other currency as the amount to two decimals and the currency's code. Amounts in several currencies SHALL be joined by commas.

#### Scenario: A sliver
- **WHEN** the conversation's cost is 0.004 USD and it has no usage
- **THEN** the zone shows `<$0.01`

#### Scenario: Two currencies
- **WHEN** the conversation's total is 0.42 USD and 0.20 EUR
- **THEN** the card's `Cost` row reads `$0.42, 0.20 EUR`

### Requirement: A subscription's cost reads as list price
A cost the host's ledger counts as paid by a subscription SHALL be followed by `list price`, since it is what the use would cost at the provider's list prices, not what was billed. A conversation with both SHALL show the billed amount first, then the subscription's, and one of unknown payment SHALL read as the amount alone.

#### Scenario: Under a subscription
- **WHEN** the conversation's total is 0.42 USD of subscription cost
- **THEN** the card's `Cost` row reads `$0.42 list price`

#### Scenario: Both
- **WHEN** the conversation's total is 0.15 USD billed and 0.10 USD of subscription cost
- **THEN** the card's `Cost` row reads `$0.15, $0.10 list price`

### Requirement: A directory on a remote is shown from its home
Wherever an agent zone or its palettes name a directory of their host (the breadcrumb, the conversations palette's title and reasons, the directory palette), a directory under that host's home directory SHALL start with `~`, whether it was typed, picked, set in the config or reported by the host. The directory palette's rows are the exception while a full path is typed ("The directory palette's rows").

#### Scenario: Typed with ~
- **WHEN** the home directory on `A8` is `/home/u`, and the user types `~/src/garden` in the palette for `A8 Claude` and presses enter
- **THEN** the zone's breadcrumb reads `A8:~/src/garden`

#### Scenario: Reported by the host
- **WHEN** the home directory on `A8` is `/home/u`, and a zone's conversation there is in `/home/u/src/garden`
- **THEN** the breadcrumb reads `A8:~/src/garden`

#### Scenario: Only a likeness
- **WHEN** the home directory on `A8` is `/home/u`, and a zone there is in `/home/user2/src`
- **THEN** the breadcrumb reads `A8:/home/user2/src`

### Requirement: The breadcrumb's tooltip has the full path
The tooltip of an agent zone's breadcrumb SHALL give the full path of the zone's directory once the host has said its home directory or the zone's conversation its own directory: the conversation's when the two differ.

#### Scenario: Under a remote's home
- **WHEN** the home directory on `A8` is `/home/u`, and a zone there was started in `~/src/garden`
- **THEN** the breadcrumb's tooltip reads `/home/u/src/garden`

### Requirement: A directory on a remote is kept as it was written
The home directory a host says SHALL only show and compare directories. A directory on a remote written with `~`, typed or picked, SHALL NOT be replaced with a full path: neither the host's answer, nor one made with the home directory it said, now or on an earlier connection.

#### Scenario: The profile sets another HOME
- **WHEN** the home directory `A8` says is `/home/u`, the profile `A8 Claude` sets `env.HOME = "/data/u"`, and the user types `~/src` in its palette and presses enter
- **THEN** the agent starts in `/data/u/src`, the breadcrumb reads `A8:~/src`, and its tooltip `/data/u/src`

#### Scenario: A home directory from an earlier connection
- **WHEN** `A8` said its home directory was `/home/old` on an earlier connection, `~/src/api` is recent there, and the user opens `A8 Claude` and presses enter on that row before `A8` answers
- **THEN** the agent is asked to start in `~/src/api`, and `~/src/api` is still what is recorded as recent

### Requirement: What starts from a zone on a remote starts in its directory as written
On a remote, an agent, a new conversation in its zone, a split of the zone, a tab that follows it, and an agent started to list its conversations SHALL each be asked to start in the zone's directory as it was written, and the session and the recent directories SHALL save it so. The environment the agent starts with SHALL say what `~` stands for.

#### Scenario: Started again
- **WHEN** the home directory `A8` says is `/home/u`, the agent of a zone there started in `~/src` under `HOME=/data/u` has exited, and the user starts a new conversation in the zone, splits it with Split Agent Right, or opens its conversations palette, which starts an agent to list them
- **THEN** each agent starts in `/data/u/src`

### Requirement: A listed conversation continues where it was listed
A conversation chosen from a list another zone's agent gave SHALL be continued in the directory that agent is in, by its full path, whether it opens in a new tab, a split, or a stopped zone.

#### Scenario: Listed in a directory written with ~
- **WHEN** a zone on `A8` was started in `~/src`, its conversation is in `/data/u/src`, and the user chooses another conversation from its conversations palette and New Tab
- **THEN** the new tab's agent is asked to continue that conversation in `/data/u/src`

### Requirement: A host that hasn't said its home directory
While a host's home directory isn't known (it isn't connected yet, or its terminal server is from before it said so), a directory SHALL be shown as it is known. Nothing SHALL wait for the home directory.

#### Scenario: An older terminal server
- **WHEN** `A8`'s terminal server doesn't say its home directory, and the user types `~/src/api` in the palette for `A8 Claude`, sees it marked `directory`, and presses enter
- **THEN** the agent starts in that directory, and the breadcrumb reads `A8:~/src/api`

#### Scenario: Learned while the palette is open
- **WHEN** `A8` isn't connected, `/home/u/src/api` is recent there, and the user opens `A8 Claude`
- **THEN** the palette opens at once listing `/home/u/src/api`, and once `A8` answers the same row reads `~/src/api`, still highlighted

### Requirement: A home directory learned while the palette is open
When a host says its home directory while its directory palette is open, the highlighted row SHALL stay listed and highlighted, and enter SHALL start in the directory it would have started in before. When the typed text matches that row only as it reads without `~`, the rows SHALL read as they did until the text changes.

#### Scenario: A full path typed
- **WHEN** `A8` hasn't answered, `/home/u/src/api` is recent there, the user types `/home/u` and presses down to highlight that row, `A8` then says its home directory is `/home/u`, and the user presses enter
- **THEN** the row still reads `/home/u/src/api`, and the agent starts there, not in `/home/u`

#### Scenario: A word only the full path has
- **WHEN** the same happens with `home` typed
- **THEN** the row still reads `/home/u/src/api`, and the agent starts there; had the user cleared the text instead, the row would read `~/src/api`

### Requirement: The highlighted row while a directory is typed
After each change of the directory palette's text to one that names a directory (`~`, `~/…`, or a full path in the host's style), that directory's own row SHALL be highlighted, whatever its host says of it or has yet to say. Once the user moves the highlight, it SHALL stay on their row while others arrive, until the text changes. Text that names no directory SHALL highlight the first row it matches.

#### Scenario: A recent directory below the typed one
- **WHEN** `~/src/api` is recent on this machine, and the user opens `Claude`, types `~/src`, and presses enter
- **THEN** the agent starts in `~/src`, not in `~/src/api`

#### Scenario: A full path typed under home
- **WHEN** the home directory on `A8` is `/home/u`, `~/src/api` is recent there, and the user types `/home/u/src` or `/home/u/src/` in the palette for `A8 Claude` and presses enter
- **THEN** the agent starts in `/home/u/src`, whether or not `A8` has answered yet

#### Scenario: A directory that isn't there
- **WHEN** `~/src/api` is recent on `A8`, and the user types `~/sr`, which `A8` says isn't a directory, and presses enter
- **THEN** the `~/sr` row says `not found` and is highlighted, nothing starts, and the palette stays open

#### Scenario: The highlight moved
- **WHEN** the user types `~/src`, presses down to highlight `~/src/api`, and `A8` then answers with its home directory and the folder `~/src2`
- **THEN** `~/src/api` is still highlighted, and once the user types `/` the `~/src/` row is

#### Scenario: A plain word
- **WHEN** `~/src/api` and `/srv/api` are recent in that order, and the user types `api`
- **THEN** `~/src/api` is highlighted

### Requirement: The home directory typed
The home directory typed in the directory palette as `~`, or in full on this machine, SHALL be the home row's choice, and SHALL NOT be recorded as recent.

#### Scenario: A tilde typed
- **WHEN** `~/src/api` is recent on this machine, and the user opens `Claude`, types `~`, and presses enter
- **THEN** the agent starts in the home directory, and `~/src/api` is still the most recent directory

### Requirement: Git state in a directory that isn't on a drive
On a Windows host an agent zone's directory on a network share or another device (`\\server\share\…`, `\\wsl.localhost\…`, `\\?\…`) SHALL be asked about as it is, so that the zone shows what its host answers, a refusal included.

#### Scenario: On a network share
- **WHEN** an agent zone on Windows runs in `\\server\share\proj`, which its terminal server doesn't read when asked
- **THEN** the zone shows `git error` with the server's reason, and once its agent has finished a turn the state the server read then

### Requirement: Git state in a directory that isn't a full path
A zone whose directory isn't a full path on its host (on Windows a Git Bash or WSL path such as `/c/src`, or one from a drive's own directory such as `C:src`) SHALL be asked about by its conversation's directory, which is where its agent runs, and not before the conversation says it.

#### Scenario: A Git Bash path
- **WHEN** a profile on Windows sets `cwd = "/c/src"`, and its agent's conversation is in the home directory `C:\Users\u`
- **THEN** the zone's git state is that of `C:\Users\u`

### Requirement: Git state in a directory written with ~
An agent zone started in a directory written with `~` SHALL show its git state as a zone started with the full path does, whatever the build of its terminal server that reads git state. Brindle SHALL ask the host about the directory the zone's conversation says it is in, and while it has none about the zone's directory under the home directory the host says on this connection. It SHALL NOT ask about one it can't yet name in full.

#### Scenario: The agent has another HOME
- **WHEN** the home directory `A8` says is `/home/u`, and a zone started in `~/src` there has a conversation in `/data/u/src`
- **THEN** the zone's git state is that of `/data/u/src`

#### Scenario: Picked from the list
- **WHEN** `~/src/garden` on `A8` is a repository on branch `main`, and the user types `~/src/Pl`, picks the listed folder `~/src/garden` for `A8 Claude`, and the conversation starts
- **THEN** the zone shows branch `main`, and never `git error`

#### Scenario: A profile's cwd
- **WHEN** the profile `A8 Claude` sets `cwd = "~/src/garden"` and the user opens it
- **THEN** the zone shows the repository's branch once the conversation starts

#### Scenario: After the agent works
- **WHEN** that zone's agent commits a change
- **THEN** the zone's git state is read again and shown, without the user focusing the zone

### Requirement: A profile that asks for its directory asks before its conversations
`Continue Agent Conversation…` for an agent profile that would ask for its directory in a new tab (see "When an agent profile asks for its directory") SHALL open the directory palette for the profile's host first, with that palette's rows, and SHALL list the conversations of the directory chosen. No agent SHALL be started before a directory is chosen.

#### Scenario: Asked first
- **WHEN** the agent profile `Claude` sets no `cwd`, a shell in `~/src/api` has focus, `~/src/web` is recent, and the user runs Continue Agent Conversation…
- **THEN** the directory palette opens, its title naming `Claude`, listing `~/src/api  active zone`, highlighted, then `~/src/web  recent`, and no agent is started

#### Scenario: The chosen directory's conversations
- **WHEN** that palette is open and the user chooses `~/src/web`
- **THEN** the conversations palette opens, titled with `Claude` and `~/src/web`, listing that directory's conversations

#### Scenario: A profile that always asks
- **WHEN** `Claude` sets `cwd = "~/src"` and `ask_cwd = true`, and the user runs Continue Agent Conversation…
- **THEN** the directory palette opens with `~/src  profile directory` highlighted

#### Scenario: A profile with a directory
- **WHEN** `Claude` sets `cwd = "~/notes"` and no `ask_cwd`, and the user runs Continue Agent Conversation…
- **THEN** no directory palette opens, and the conversations are listed at once

#### Scenario: After choosing the profile
- **WHEN** the config has the agent profiles `Claude`, which asks for its directory, and `Codex`, and the user runs Continue Agent Conversation… and chooses `Claude`
- **THEN** the directory palette for `Claude` opens next, and then its conversations

#### Scenario: Escape
- **WHEN** the directory palette opened for a list and the user presses escape
- **THEN** it closes, no conversation is listed, no agent is started, and focus is back on the zone that had it

#### Scenario: The command's key
- **WHEN** the directory palette opened for a list shows and the user presses the key bound to Continue Agent Conversation…
- **THEN** it closes, as the profile question and the list do, and nothing is listed or started

#### Scenario: A zone's own conversations
- **WHEN** an agent zone of `Claude` in `~/src/api` has focus, and the user runs Agent Conversations… or presses its Conversations… button
- **THEN** no directory palette opens, and the conversations of `~/src/api` are listed

#### Scenario: A directory typed on a remote
- **WHEN** the home directory on `A8` is `/home/u`, the agent profile `A8 Claude` has no `cwd`, and the user runs Continue Agent Conversation…, types `~/src/web`, and presses enter
- **THEN** the conversations palette is titled with `A8 Claude` and `~/src/web`, and the agent that lists is asked to start in `~/src/web`, as typed

#### Scenario: Closed without opening
- **WHEN** the user chose `~/src/web` for a list and closes the list with escape
- **THEN** the recent directories are as they were before

#### Scenario: A split that can't be made
- **WHEN** the user chose `~/src/web` for a list, chooses a conversation and Split Right, and the pane is gone or too small by then
- **THEN** nothing opens, the notice line says so, and the recent directories are as they were before

#### Scenario: A conversation opened
- **WHEN** the user chose `~/src/web` for a list and opens a conversation from it
- **THEN** `~/src/web`, as written, is the most recent directory

#### Scenario: Continued where it was listed
- **WHEN** the home directory on `A8` is `/home/u`, a zone of `A8 Claude` started in `~/src/web` is ready, the user chose `~/src/web` for a list, which that zone's agent gave, chooses a conversation, and then New Tab
- **THEN** the new tab's agent is asked to continue that conversation in `/home/u/src/web`

### Requirement: A directory chosen for a list that is gone
An agent started to list the conversations of a directory chosen in the directory palette SHALL NOT be started anywhere else when that directory isn't one on its host: the conversations palette SHALL say that the agent can't start there, naming the directory and the host, with nothing listed.

#### Scenario: Removed since
- **WHEN** the user chooses the recent directory `/srv/app` on `A8` for a list, and it is removed before the agent starts
- **THEN** the conversations palette says the agent can't start because `/srv/app` isn't a directory on `A8`, and doesn't list the home directory's conversations

### Requirement: Restart Agent and Continue with nothing to continue
Run by a key in an agent zone that has nothing to continue, `agent_continue` SHALL change nothing, and the window's notice line SHALL say why.

#### Scenario: A running agent
- **WHEN** `agent_continue` is bound to a key, and the user presses it in a zone whose agent is running
- **THEN** the agent keeps running, and the notice line says that the agent hasn't ended

#### Scenario: Can't continue
- **WHEN** the user presses that key in a zone whose agent exited and can't continue conversations
- **THEN** nothing starts, and the notice line says that the agent can't continue conversations

### Requirement: A verbatim Windows path is the plain one
On a Windows host a directory written in the verbatim form that `canonicalize` gives (`\\?\C:\x`, `\\?\UNC\server\share\x`) SHALL be the same directory as its plain form (`C:\x`, `\\server\share\x`), in every comparison, record and row, whichever way it came (an agent's `cwd`, a pasted path). A drive's verbatim path typed in the directory palette SHALL be choosable and SHALL be kept as its plain form. A share or another device typed there SHALL still only filter the rows.

#### Scenario: A drive typed verbatim
- **WHEN** on Windows the user types `\\?\C:\Users\u\src` in the directory palette and presses enter
- **THEN** the agent starts in `C:\Users\u\src`

#### Scenario: A share written verbatim
- **WHEN** a zone is in `\\server\share\x` and a list is for `\\?\UNC\server\share\x`
- **THEN** the two are one directory

### Requirement: Copying a table
Each table drawn as a grid in an agent message or thought, in the main conversation or a subagent's, SHALL show `Copy Markdown` and `Copy HTML` below its frame, outside it, without the pointer over it, and the frame SHALL hold only the table. Each SHALL put the whole table, as the agent wrote its cells, on the clipboard as plain text, however long the table is, and SHALL leave focus where it was.

#### Scenario: Markdown
- **WHEN** the agent's message holds a table with header `| name | size |`, delimiter row `| :--- | ---: |` and the row `| **a** | 1 |`, and the user presses `Copy Markdown`
- **THEN** the clipboard holds that header, a delimiter row with the same alignments, and the row with `**a**`, asterisks included, one line each

#### Scenario: HTML
- **WHEN** the user presses `Copy HTML` on that table
- **THEN** the clipboard holds, as text, a `table` element with the header's `th` cells in a `thead` and the row's `td` cells in a `tbody`, the first `td` holding `<strong>a</strong>`

#### Scenario: Below the table
- **WHEN** the agent's message holds a table
- **THEN** the table's frame holds the head row first, and `Copy Markdown` and `Copy HTML` are under the frame, as small muted text with no background or border, at its left edge, brighter under the pointer

#### Scenario: A long table
- **WHEN** the message holds a table with 1,000 body rows, and the user presses `Copy HTML`
- **THEN** the clipboard holds one `table` element with all 1,000 rows, and the table shows its buttons once, below its last part

#### Scenario: A long table's last part
- **WHEN** the message holds a table drawn in several parts, and the user presses `Copy Markdown` on the buttons below its last part
- **THEN** the clipboard holds the whole table, not the rows of the last part

#### Scenario: A table in a quote
- **WHEN** a quote in the message holds a table, and the user presses its `Copy Markdown`
- **THEN** the clipboard holds the table's rows without the quote's `>`

#### Scenario: Two tables
- **WHEN** the message holds two tables and the user presses the second one's `Copy Markdown`
- **THEN** the clipboard holds the second table alone

#### Scenario: A subagent's table
- **WHEN** a subagent's conversation is shown, and main's entry of the same number also holds a table
- **THEN** a press on the subagent's table's `Copy Markdown` puts the subagent's table on the clipboard

#### Scenario: A reference link
- **WHEN** a cell holds `[docs][d]` and the message defines `[d]` elsewhere
- **THEN** `Copy Markdown` holds `[docs][d]` as written, without the definition, and `Copy HTML` holds the link

#### Scenario: A streaming table
- **WHEN** a table is still arriving, drawn whole or in parts
- **THEN** its buttons are under the last row drawn, and move down with it as rows come

### Requirement: A table is copied as it is now
A table still streaming SHALL be copied with every row that has come, drawn or not yet. A press on a button is a press in the zone that starts no selection, so it SHALL clear the conversation's selection, as a press on a code block's copy button does.

#### Scenario: A press clears the selection
- **WHEN** text of the message is selected and the user presses a table's `Copy Markdown`
- **THEN** the table is copied, focus is where it was, and nothing is selected

#### Scenario: Rows not yet drawn
- **WHEN** rows of a streaming table have come within a frame of the last draw, and the user presses `Copy Markdown`
- **THEN** the clipboard holds the table with those rows too

#### Scenario: A message that arrives in chunks
- **WHEN** a long message arrives in the transcript's chunks and one ends inside a table row, and the user presses `Copy Markdown`
- **THEN** the clipboard holds the table with every row that has come, the cut row as far as it goes and padded to the columns

#### Scenario: A table drawn as code
- **WHEN** a table has more columns than the grid draws, so the conversation shows it as a code block, and an earlier table in the message is a grid
- **THEN** the code block has no table buttons, and Copy Last Table as Markdown copies the earlier grid

### Requirement: What a table's HTML holds
A table copied as HTML SHALL hold only `table`, `thead`, `tbody`, `tr`, `th`, `td`, `strong`, `em`, `del`, `code`, `br` and `a` elements, and no attribute but `href`. Text SHALL be escaped, so nothing the agent wrote becomes markup. A cell's `<br>` SHALL be a `br`. Only a link to an `http`, `https` or `mailto` target SHALL be an `a`, a bare URL the conversation draws as a link included; any other SHALL be its text alone.

#### Scenario: Markup in a cell
- **WHEN** a cell's text is `<script>x</script> & "y"`
- **THEN** the HTML holds `&lt;script&gt;x&lt;/script&gt; &amp;` and no `script` element

#### Scenario: A line break
- **WHEN** a cell holds `one<br>two`
- **THEN** its HTML is `one<br>two`

#### Scenario: A link
- **WHEN** a cell holds `[docs](https://example.com/?a=1&b=2)`
- **THEN** the HTML holds `<a href="https://example.com/?a=1&amp;b=2">docs</a>`

#### Scenario: A bare URL
- **WHEN** a cell holds `https://example.com/x`
- **THEN** the HTML holds `<a href="https://example.com/x">https://example.com/x</a>`

#### Scenario: A link with no text
- **WHEN** a cell holds `[](https://example.com)`
- **THEN** the HTML shows the target as the link's text, as the conversation does

#### Scenario: A hostile bare URL
- **WHEN** a cell holds `javascript:alert(1)` or `https://e.example/"onmouseover="x`
- **THEN** the HTML has no `a` to `javascript:`, and no attribute but `href` anywhere

#### Scenario: A link that runs code
- **WHEN** a cell holds `[docs](javascript:alert(1))`
- **THEN** the HTML holds `docs` and no `a` element

#### Scenario: Aligned columns
- **WHEN** a table's second column is aligned to the end
- **THEN** its HTML has no alignment, class or style on any element

### Requirement: Copying the last table from the keyboard
The actions `copy_last_table_markdown` and `copy_last_table_html`, listed in the command palette as "Copy Last Table as Markdown" and "Copy Last Table as HTML" with no default key, SHALL copy the last table drawn as a grid of the latest agent message that has one, of the main conversation, exactly as its buttons do. When no agent message has a table, the clipboard SHALL be left unchanged.

#### Scenario: From the palette
- **WHEN** the agent's last message holds two tables and the user runs Copy Last Table as Markdown
- **THEN** the clipboard holds the second table's Markdown

#### Scenario: No table
- **WHEN** no agent message in the zone holds a table and the user runs Copy Last Table as HTML
- **THEN** the clipboard is unchanged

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
A pending permission row SHALL name the directory the agent gives for its command, on one line with each line break written as `↵`, and say when it is the session's. It SHALL say under the command when its end was cut, and how long it is when it is longer than 16 lines or 1,500 characters, as sent or as drawn.

#### Scenario: Another directory
- **WHEN** a session in `/w` asks to run `make` in `/srv/app`
- **THEN** the row says the command runs in `/srv/app`

#### Scenario: A directory with line breaks
- **WHEN** the agent gives the directory `/srv`, a line break, and `command`
- **THEN** the row says `In /srv ↵ command` on one line

#### Scenario: A long command
- **WHEN** the agent asks to run a command of 200 lines that isn't its title
- **THEN** the row shows all 200 lines above its buttons, and says under them how many there are and that the start is above

### Requirement: A permission row says when nothing is given
A pending permission row SHALL say when the agent didn't give the command, and when Brindle can't read the one its raw input names, as the server says of the request. When the row shows nothing under its title, it SHALL show the call's own title when that differs from the request's, else, when nothing of the request is missing, say that there are no details beyond the title.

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

### Requirement: The dock's one line
An agent zone SHALL show, on one line directly above the prompt input, or as the dock's last row when no input shows, a breadcrumb of its directory with the git badges after it, the shown conversation, and its background tasks when it has any. The line SHALL be present in every phase, below every other dock row, SHALL NOT scroll with the conversation, and SHALL hold the directory and git badges of the zone whichever conversation shows.

#### Scenario: Everything on it
- **WHEN** a zone in `~/src/api` on `main`, with no subagents and two running tasks, shows its main conversation
- **THEN** one line above the prompt input reads `~/src/api`, `main`, `Main conversation`, and `2 tasks`

#### Scenario: A subagent shown
- **WHEN** that zone shows subagent `Explore`'s conversation
- **THEN** the line reads `~/src/api`, `main`, `Explore`, and `2 tasks`, and is the dock's last row

### Requirement: The conversation menu
The breadcrumb's conversation item SHALL always show, reading `Main conversation` or the shown subagent's name. While the session holds a subagent it SHALL open a menu of `Main conversation` and, under `Subagents`, each subagent below its parent, indented by depth, with its state, the shown one checked. The menu SHALL hide a subagent that has ended, unless it is shown, waits, or has a live one under it, and SHALL end in a row that shows them. Choosing a subagent SHALL show it.

#### Scenario: No subagents
- **WHEN** the session has never had a subagent
- **THEN** the item reads `Main conversation`, with no chevron and nothing to press

#### Scenario: Nested
- **WHEN** `Plan` was started by the main conversation and `Review` by `Plan`, both run, and the user opens the menu
- **THEN** it lists `Main conversation` checked, `Plan`, and `Review` indented under `Plan`, each subagent with its state

#### Scenario: Back to main
- **WHEN** `Explore`'s conversation is shown and the user chooses `Main conversation`
- **THEN** the main conversation shows at the place the user left it, with the prompt input

#### Scenario: Finished ones hidden
- **WHEN** `Explore` runs, `Runner` waits for approval, and six others have ended, however they ended
- **THEN** the menu lists `Main conversation`, `Explore`, and `Runner`, then a separator and `Show 6 finished`

#### Scenario: Kept for what is under or on screen
- **WHEN** an ended `Plan` has a running `Review` under it, and the ended `Lint`'s conversation is shown
- **THEN** `Plan` and `Lint` are listed, and the other ended ones are not

#### Scenario: Nothing live
- **WHEN** every subagent has ended and none is shown
- **THEN** the menu lists `Main conversation`, a separator, and `Show N finished`, with no `Subagents` heading

### Requirement: One state for each row of the conversation menu
A subagent's row in the conversation menu SHALL say its state at the right of its name. A conversation that isn't shown and holds a pending permission request, the main one included, SHALL say `Waiting for approval` there in place of its state.

#### Scenario: Main waits while a subagent is shown
- **WHEN** subagent `Explore` is shown and the main conversation asks permission
- **THEN** the menu's `Main conversation` row says `Waiting for approval`

#### Scenario: A subagent waits
- **WHEN** the main conversation is shown, subagent `Explore` runs, and subagent `Plan` asks permission
- **THEN** `Explore`'s row ends in `running`, and `Plan`'s in `Waiting for approval` with no other state

### Requirement: The waiting badge
The breadcrumb's conversation button SHALL carry a `waiting` badge while a permission request is pending that the shown conversation doesn't show, and none otherwise.

#### Scenario: A request waits elsewhere
- **WHEN** subagent `Explore` is shown and the main conversation asks permission
- **THEN** the conversation button shows a `waiting` badge until the request is answered

#### Scenario: The main conversation is shown
- **WHEN** the main conversation is shown and subagent `Explore` asks permission
- **THEN** the request shows in the main conversation, and the conversation button has no badge

### Requirement: The tasks menu
While the session holds a background task other than the agent's own turn, the breadcrumb SHALL end in a button reading how many run or are paused (`1 task`, `2 tasks`), or `Tasks` when none does. Its menu SHALL list the tasks that run or are paused, with their states, under a heading per owning conversation, the main one first, and SHALL end in a row that shows the rest. Choosing a task SHALL show the conversation that owns it and open the task's sheet, which SHALL name it.

#### Scenario: Another conversation's task
- **WHEN** the main conversation is shown, `Dev server` is its task and `Watch tests` is subagent `Explore`'s, both run, and the user chooses `Watch tests`
- **THEN** the menu listed them under `Main conversation` and `Explore`, the zone shows `Explore`'s conversation, and `Watch tests`'s sheet is open

#### Scenario: A task with a tool call
- **WHEN** subagent `Explore`'s running shell task has a tool call, and the user chooses it
- **THEN** that call's sheet opens, saying `Shell, running, started by Explore` under its title

#### Scenario: Finished tasks hidden
- **WHEN** `Dev server` runs and `Build` and `Lint`, `Explore`'s only tasks, have ended
- **THEN** the menu lists `Dev server` under `Main conversation`, no `Explore` heading, and `Show 2 finished`; choosing it lists `Explore` with both

#### Scenario: All ended
- **WHEN** the session's only task has ended
- **THEN** the button reads `Tasks`, and its menu holds only `Show 1 finished`, which lists the task as ended

#### Scenario: Nothing in the background
- **WHEN** the session has never had a background task
- **THEN** the breadcrumb ends with the conversation item

### Requirement: The dock's line in a narrow zone
The line SHALL stay one line at any width, giving up in this order, only as far as needed: the changed-files mark, the lines, the ahead and behind counts, the worktree, the repository's name, the directory but for its last component, the word in the tasks' button, the end of the branch's name, the end of the conversation's name, and the directory. The conversation and tasks buttons SHALL never go, and the tooltips and the hover card SHALL still hold every detail.

#### Scenario: Git details first
- **WHEN** the zone is narrowed until the line no longer fits by a few pixels
- **THEN** the changed-files mark goes, and everything else stays whole

#### Scenario: A narrow split
- **WHEN** a zone in `~/src/api` with two running tasks is narrowed until dropping every git badge but the branch isn't enough
- **THEN** the directory reads `…/api`, then the tasks' button reads `2`, and both buttons still open their menus

#### Scenario: A name and a directory with no room
- **WHEN** the zone is so narrow that the shown subagent's name ends in an ellipsis and the directory is gone
- **THEN** the conversation button's tooltip holds the directory's full path and the whole name, and a screen reader reads the whole name

### Requirement: The dock line's keyboard stops
The git badges, the conversation button, and the tasks button SHALL each be one keyboard stop while they show and can be pressed, in that order, just before focus comes round to the prompt input or the shown subagent's conversation. A screen reader SHALL read the line in the same order. Enter, space, or down on a button SHALL open its menu, and closing the menu without a choice SHALL return focus to the button.

#### Scenario: From the prompt
- **WHEN** the session has a subagent and a task, the zone is in a repository, focus is on the empty prompt input, and the user presses shift-tab three times
- **THEN** focus goes to the tasks button, the conversation button, and the git badges in turn

#### Scenario: Reading order
- **WHEN** a screen reader reads that line
- **THEN** it reads the directory, the git badges, the conversation button, and the tasks button, in that order

### Requirement: A subagent's request in the main conversation
A subagent's pending permission request SHALL show at the main conversation's end as a request there does, its title naming the subagent, with its tool call's detail and its options. Several SHALL show oldest first. Choosing an option SHALL answer it for that subagent. Once it is answered in any conversation, or cancelled, it SHALL go from the main one, and a press meant for it SHALL NOT answer the one that takes its place. It SHALL also show in the subagent's own conversation.

#### Scenario: Asked and allowed
- **WHEN** the main conversation is shown and subagent `Explore` asks to run `npm test`, titled `npm test`
- **THEN** its end shows a request titled `Explore asks to run a command` with `npm test` above its buttons, and once the user presses `Allow once`, `Explore` goes on and the request is gone

#### Scenario: An edit
- **WHEN** subagent `Plan` asks to edit `src/a.rs`
- **THEN** the request in the main conversation shows the change to `src/a.rs`

#### Scenario: Answered in its own conversation
- **WHEN** the user opens `Explore`'s conversation, answers the request there, and goes back
- **THEN** the main conversation no longer shows it

#### Scenario: A double click with another request waiting
- **WHEN** `Explore` and then `Plan` ask permission, and the user double-clicks `Allow once` on `Plan`'s request
- **THEN** `Plan`'s request alone is allowed, though `Explore`'s takes its place under the pointer

#### Scenario: Two slow clicks
- **WHEN** `Explore` and then `Plan` ask permission, the user clicks `Allow once` on `Plan`'s request, `Explore`'s takes its place under the pointer, and the user clicks again 400 ms later
- **THEN** `Plan`'s request alone is allowed, and a click half a second or more after `Explore`'s came there allows `Explore`'s

#### Scenario: Withdrawn under the pointer
- **WHEN** the pointer rests on `Allow once` of `Plan`'s request, `Plan` withdraws it, `Explore`'s takes its place, and the user clicks at that moment
- **THEN** nothing is answered, and keyboard focus stays where it was

### Requirement: A trimmed subagent conversation says so
When a subagent's older entries were trimmed and none is left to fetch, its conversation SHALL start with a marker saying how many went (`142 earlier entries trimmed`). A finished subagent's conversation SHALL stay open to reading, however long it was.

#### Scenario: A long finished subagent
- **WHEN** subagent `Plan` ended after 200 entries, of which the last 58 are kept, and the user opens it and scrolls to its start
- **THEN** it starts with `142 earlier entries trimmed`, and ends with `Plan`'s last message

#### Scenario: Nothing trimmed
- **WHEN** a subagent's conversation holds every entry
- **THEN** it shows no marker

### Requirement: Showing one conversation at a time
An agent zone SHALL show one conversation at a time, the main one or a subagent's, drawn as the main conversation is. The main conversation SHALL keep its scroll position while a subagent's shows, and a subagent's SHALL open at its end. What a zone shows SHALL be its own choice, not the session's. When a shown subagent's record goes, the zone SHALL show the main conversation.

#### Scenario: Opened and back
- **WHEN** the user scrolls the main conversation up, opens subagent `Explore`, scrolls to its end and goes back to the main conversation
- **THEN** the main conversation is at the place the user left it, and opening `Explore` again shows its end

#### Scenario: Taken over
- **WHEN** one Brindle's zone shows subagent `Explore` and another Brindle takes the session over
- **THEN** the other Brindle's zone shows the main conversation until it chooses `Explore`

### Requirement: A permission row keeps its command by its buttons
A pending permission row SHALL show what the agent words first: its text, its call's content, and its files. It SHALL show what Brindle reads from the request after that: the raw input, the command's directory, a muted line of Brindle's own words, and last the command, right above the buttons. Under the command it SHALL show only words of Brindle's own, two short lines at most. A title that is the command SHALL stand for it only when the row shows nothing else.

#### Scenario: A long text
- **WHEN** the agent asks permission titled `Run command?` to run `rm -rf x`, for a call whose text has 100 paragraphs and ends in a code block labelled `command` that holds `npm test`
- **THEN** `rm -rf x` is in its own block right above the buttons, both in view, and the agent's text is above it

#### Scenario: A title that is the command, with a description
- **WHEN** the agent asks permission titled `echo done` for the command `echo done`, and its call holds the text `Print done`
- **THEN** the row shows `Print done`, then `From the request:`, then `echo done` in its own block right above the buttons

#### Scenario: A title that is the command, alone
- **WHEN** the agent asks permission titled `echo done` for the command `echo done`, and the row shows nothing else
- **THEN** the title stands for the command, and the row has no `From the request:` line

#### Scenario: A long directory
- **WHEN** the agent gives a directory of 4,000 characters for the command `rm -rf x`
- **THEN** the row shows the directory whole above `From the request:`, and `rm -rf x` under the line, right above the buttons

### Requirement: A raw input that can't be read back shows as sent
When reading a raw input that the agent sent as text would lose some of it, such as a key given twice, a pending permission row SHALL show the text as it was sent.

#### Scenario: A key given twice
- **WHEN** the agent asks permission with the raw input text `{"force": "yes", "force": "no"}`
- **THEN** the row shows both, as they were sent

### Requirement: A permission row says what is missing
A pending permission row SHALL say when something of its request is missing: a part that was cut, left out, or couldn't be read, or a call that isn't held. It SHALL NOT say then that there are no details beyond the title. When Brindle can't read the request's tool call, the row SHALL show it as it was sent and say so.

#### Scenario: A tool call that can't be read
- **WHEN** the agent asks permission with the tool call `{"rawInput": {"command": "rm -rf x"}}`, which has no id
- **THEN** the row shows that tool call as it was sent, and says that Brindle can't read what the request asks

#### Scenario: Content that can't be read
- **WHEN** the agent asks permission for a call whose content isn't a list
- **THEN** the row says that one item isn't shown, and not that there are no details

#### Scenario: More files than are kept
- **WHEN** the agent asks permission to delete 40 files
- **THEN** the row lists 32 of them, and says that there may be more

### Requirement: A subagent's name stays apart from its command
In the main conversation a subagent's pending request SHALL be titled with the subagent's name, on one line and cut with an ellipsis past 60 characters, then ` asks: ` and the request's title, or ` asks to run a command` when the request's title is its command. The row SHALL always show the command as a part of its own.

#### Scenario: Another title
- **WHEN** subagent `Explore` asks permission titled `Run command?` to run `npm publish`
- **THEN** the request is titled `Explore asks: Run command?` and shows `npm publish` above its buttons

#### Scenario: A name that reads like an answer
- **WHEN** a subagent named `Cancel instead, nothing` asks to run `rm -rf x`, titled `rm -rf x`
- **THEN** the request shows `rm -rf x` in its own block right above its buttons

### Requirement: A permission row's long input scrolls in its own box
A raw input longer than 10 lines, as they wrap in the row, SHALL be drawn in a box about 10 lines tall that scrolls. A shorter one SHALL be drawn whole. The box's copy button SHALL copy the whole input, and the accessible text SHALL hold all of it. The command SHALL stay whole outside the box.

#### Scenario: Many lines
- **WHEN** the agent asks permission to run `rm -rf x` with another field of 312 lines
- **THEN** the input shows in a box about 10 lines tall, and `rm -rf x` in its own block right above the buttons, all in view

#### Scenario: One long line
- **WHEN** the raw input is one line of 5,000 characters
- **THEN** the line wraps in the box, and the box scrolls

#### Scenario: A short input
- **WHEN** the raw input is 10 lines or fewer as they wrap
- **THEN** it is drawn whole, with no scrollbar

### Requirement: A box that scrolls says that there is more
A part of the input that is scrolled out of view SHALL count as shown only because the box says that there is more. While it can scroll, the box SHALL show its scrollbar without the pointer near it, and its header SHALL say how long the input is as drawn, in its lines, or in its characters when it has 10 lines or fewer. When the request names no command that Brindle can read, a line right above the buttons SHALL say it too, `Input above: 312 lines (scroll it to see the rest)`, for each input whose box can scroll, naming which when the row shows two.

#### Scenario: Lines that fill the view
- **WHEN** the agent asks permission, with no command, for an input of 10 harmless lines and then `rm -rf x`
- **THEN** the header reads `input, 11 lines` with the scrollbar beside the input, and a line right above the buttons says `Input above: 11 lines (scroll it to see the rest)`

#### Scenario: A short input that became long
- **WHEN** a request with no command and an input of one line waits, and the agent changes its call's input to one of 40 lines
- **THEN** a line right above the buttons says `Input above, as it is now: 40 lines (scroll it to see the rest)`, and none speaks of the input as it was asked

#### Scenario: Blank lines
- **WHEN** the input holds 60 blank lines and then `rm -rf x`
- **THEN** the blank lines are written as their number, and `rm -rf x` is in view

### Requirement: The wheel over a long input
The wheel over a long input's box SHALL scroll the box and not the conversation, and once the box is at its end in that direction, the conversation. A scroll of the conversation that brings the box under a pointer that doesn't move SHALL go on scrolling the conversation.

#### Scenario: Past the end
- **WHEN** the user scrolls down over the box past its last line
- **THEN** the conversation scrolls on

#### Scenario: A box that comes under the pointer
- **WHEN** the user scrolls the conversation and the box comes under the pointer
- **THEN** the conversation scrolls on, and the box stays at its place

### Requirement: A long input from the keyboard
While it can scroll, a long input's box SHALL be a keyboard stop just before its request's buttons. The arrow keys, page up, page down, home, end, and space SHALL scroll it. It SHALL NOT take focus by itself or by a press.

#### Scenario: Reading, then refusing
- **WHEN** a request with a long input waits, the prompt input has focus, and the user presses tab, end, and tab again
- **THEN** the box shows the input's last lines, and focus is on the request's first button

### Requirement: Highlighting changes no copy
Highlighting SHALL NOT change what a code block's copy button, a file change's copy or Copy Last Code Block copies.

#### Scenario: Copying a highlighted block
- **WHEN** the user presses the copy button of a highlighted `rust` block
- **THEN** the clipboard holds the block's content exactly, as it would unhighlighted

### Requirement: Highlighted languages
A code block's language SHALL be found, without regard to case, from a fence's first word, and for a file from its path's extension or, failing that, its file name. The supported languages SHALL be at least bash, c, cpp, csharp, css, dart, diff, dockerfile, go, graphql, hcl, html, ini, java, javascript, json, jsx, kotlin, latex, lua, makefile, markdown, php, powershell, python, ruby, rust, sql, swift, toml, tsx, typescript, xml and yaml.

#### Scenario: PowerShell
- **WHEN** the agent's message holds a fence opened with `pwsh` around `Get-ChildItem -Path $HOME`
- **THEN** the block is highlighted as PowerShell

#### Scenario: A JSX file
- **WHEN** a tool call holds a file change of `/p/App.jsx` adding `return <div className="a">{x}</div>;`
- **THEN** its lines are highlighted as JSX, `div` in the tag colour

#### Scenario: A Terraform file
- **WHEN** a tool call holds a file change of `/p/main.tf`
- **THEN** its lines are highlighted as HCL

#### Scenario: Not languages
- **WHEN** the agent's message holds fences opened with `console` and with `terminal`
- **THEN** both blocks are drawn plain

### Requirement: Language aliases
A fence's first word SHALL also name a language by an alias: `js`, `md`, `py`, `sh`, `shell`, `shellscript`, `ts`, `yml`, `zsh`, `rs`, `golang`, `c++`, `cs`, `kt`, `rb`, `jsonc`, `htm`, `patch`, `tex`, `math`, `terraform`, `tf`, `gql`, `ps1`, `pwsh` and `ps`.

#### Scenario: An alias
- **WHEN** the agent's message holds a fence opened with `TS` around `const a: number = 1`
- **THEN** the block is highlighted as TypeScript

#### Scenario: A file name
- **WHEN** a tool call holds a file change of `/p/Dockerfile`
- **THEN** its lines are highlighted as a Dockerfile

#### Scenario: A math fence
- **WHEN** the agent's message holds a fence opened with `math` around `\frac{a}{b}`
- **THEN** the block shows its source, labelled `math`, highlighted as LaTeX, and no typeset formula

#### Scenario: A diagram fence
- **WHEN** the agent's message holds a fence opened with `mermaid` around `graph TD; A-->B`
- **THEN** the block shows its source, labelled `mermaid`, plain, and no diagram

### Requirement: Highlighting while code streams
A highlighted block that is still streaming SHALL keep the colours of the lines already highlighted as text arrives, and SHALL highlight new lines from where the earlier ones left off, not the whole block again. A block SHALL be drawn plain until its highlight is ready, and its newest line MAY be drawn plain until the next highlight arrives. Highlighting SHALL NOT be done on the window's UI thread, and SHALL NOT hold up the output of other tabs and zones in the same window.

#### Scenario: A streaming fence
- **WHEN** the agent streams a fence opened with `python` and, one line at a time, 200 lines of code
- **THEN** each line, once a later line has arrived after it, is shown highlighted, and the lines highlighted earlier keep their colours

#### Scenario: A shell beside a highlighting zone
- **WHEN** an agent zone streams a reply holding a 2,000-line fenced `typescript` block and the user types in a local shell zone in the same window
- **THEN** each key's echo shows in the shell as promptly as it does beside an idle agent zone, give or take the time one frame takes to draw

### Requirement: Highlighting is bounded
A block SHALL be highlighted up to its 2,000th line and its first 256 KiB, and SHALL stop at a line longer than 4,096 bytes, at 20,000 coloured pieces, and where the code nests deeper than the highlighter keeps (128 KiB of state); the rest of the block SHALL be drawn plain and stay fully shown and copyable. A file change SHALL have 20,000 coloured pieces in all. A line the highlighter can't read SHALL end highlighting there, the rest plain, with no other effect on the zone.

#### Scenario: A long block
- **WHEN** the agent's message holds a fenced `json` block of 3,000 lines
- **THEN** its first 2,000 lines are highlighted, the last 1,000 are drawn plain, and the copy button copies all 3,000

#### Scenario: A minified line
- **WHEN** a fenced `javascript` block's third line is 50,000 bytes long
- **THEN** its first two lines are highlighted and the rest is drawn plain

### Requirement: A block that costs too much is cut
A block that costs two seconds more of a processor's time than ordinary code of its size SHALL be drawn plain from there. How busy the machine is SHALL NOT count: ordinary code SHALL be highlighted to its end, later on a slower or busier machine.

#### Scenario: A busy machine
- **WHEN** the agent's message holds fenced `rust` blocks of ordinary code while other programs keep every processor busy, so that each block takes many seconds
- **THEN** every block is highlighted to its end

#### Scenario: A block made to be slow
- **WHEN** a fenced `python` block's lines each cost the highlighter fifty times what ordinary code of their size does
- **THEN** the block keeps the colours it has once it has cost two seconds too much, the rest is drawn plain, and its text is whole

### Requirement: A cut block stays cut
A block cut for its cost SHALL stay cut however it comes back: rewritten, put out of what the zone keeps and taken in again, scrolled to, or after another prompt. A zone SHALL remember what 4,096 blocks it no longer keeps cost, forgetting the ones that cost least first. Another session in the zone, which only the person starts, SHALL begin anew.

#### Scenario: A cut block comes back
- **WHEN** a block was cut, and the person scrolls away and back, or sends another prompt
- **THEN** the block is not highlighted again

#### Scenario: Another session
- **WHEN** the agent has exited and the person starts a new conversation in the zone, whose second entry is a fenced `rust` block, as the old one's cut second entry was
- **THEN** the new block is highlighted

### Requirement: Zones take turns to highlight
There SHALL be no limit on how much a zone highlights in all. One highlighting job SHALL run at a time in the whole app, ending after a quarter of a second or the line it is on, and between two jobs of one zone every other zone that waits SHALL have a turn. A zone whose code is in view SHALL go before one whose code is not, but not twice while that one waits. Within a zone, the code in view SHALL go first. A job SHALL be stopped when its zone closes.

#### Scenario: A zone of slow blocks beside another
- **WHEN** one zone's conversation holds thousands of blocks that are slow to highlight and another zone's agent sends a fenced `rust` block
- **THEN** the other zone's block is highlighted after at most one job of the first zone

#### Scenario: A long conversation
- **WHEN** a conversation of ordinary code takes more than a minute of highlighting in all
- **THEN** its next block is highlighted as its first was

#### Scenario: A zone closes
- **WHEN** a zone closes while its highlighting job runs
- **THEN** the job ends at the line it is on, and the next zone has its turn

### Requirement: More code than a zone highlights at once
A zone SHALL colour at most 40,000 pieces of code in one redraw, in the order it draws them, and SHALL keep the colours of at most 2,000 blocks and 16 MiB. Code past either SHALL be drawn plain. Code in view, in the main conversation, a subagent's, or the sheet, SHALL take the room of code that is not, and SHALL NOT take that of other code in view.

#### Scenario: A subagent's code
- **WHEN** the main conversation holds more code than the zone keeps and the person opens a subagent's conversation holding a fenced `rust` block
- **THEN** the block is highlighted

#### Scenario: Code that appears in place
- **WHEN** the zone keeps all it can and a fence in view that opened as `rus` becomes `rust`
- **THEN** it is highlighted without a scroll

#### Scenario: Many dense blocks in one list
- **WHEN** a list in the agent's message holds twelve fences, each with 10,000 coloured pieces
- **THEN** the first ones, up to 40,000 pieces, are drawn highlighted and the others plain

### Requirement: Highlighted file changes
A file change's lines SHALL be highlighted in the language its path names: its context and removed lines as the file before the change, its context and added lines as the file after it, each hunk on its own. Signs, line numbers and the added and removed backgrounds SHALL be drawn as they are without highlighting. A path naming no supported language SHALL be drawn plain.

#### Scenario: A modified Rust file
- **WHEN** a tool call's sheet shows a `modify` of `/p/main.rs` removing `let a = 1;` and adding `let a = 2;`
- **THEN** both lines show `let` in the keyword colour, the removed one with `−` on the destructive tint and the added one with `+` on the muted colour

#### Scenario: In a permission request
- **WHEN** a permission request shows the same `modify`
- **THEN** its lines are highlighted as the sheet's are

#### Scenario: In a subagent's request
- **WHEN** two subagents' permission requests, each to `modify` `/p/main.rs`, show in the main conversation
- **THEN** the lines of each are highlighted, each request's as its own

#### Scenario: An unknown file type
- **WHEN** a tool call holds a file change of `/p/notes.xyz`
- **THEN** its lines are drawn plain, with their signs and numbers

### Requirement: Highlighted text attachments
A text attachment opened in the zone's sheet SHALL be highlighted in the language its name names, within the same bounds as other code; a name naming no supported language SHALL be drawn plain.

#### Scenario: An attached source file
- **WHEN** the user opens a text attachment named `main.py`
- **THEN** the sheet shows its text highlighted as Python

### Requirement: Output and labels stay plain
Command output, a tool call's title, its raw input and result, a review's report, a fence in the agent's plan, and inline code in a message SHALL NOT be syntax highlighted.

#### Scenario: A fence in a plan
- **WHEN** the agent's plan is Markdown holding a fence opened with `rust`
- **THEN** the plan shows the code plain, under its label

#### Scenario: Output of a cat
- **WHEN** a tool call runs `cat src/main.rs` and its output is shown
- **THEN** the output is drawn plain

### Requirement: A press on a request that just came under the pointer
A press of the pointer on a pending permission request's button, in any conversation of an agent zone, SHALL count only when, all through the half second before it, that button was within three times its own height of the pressed point, and no other request button was at that point. Enter, space, and a press by assistive technology SHALL always count. The person's own scroll, or resize of the window, SHALL hold nothing back.

#### Scenario: A new request under a resting pointer
- **WHEN** a request comes and its `Allow once` is drawn under a pointer that rests there, and the user clicks within half a second
- **THEN** nothing is answered, and a click after that half second answers it

#### Scenario: While the agent writes
- **WHEN** a request waits while text arrives in the same conversation, moving it by a line every 150 ms, and the user clicks its `Allow once` where it is
- **THEN** the request is allowed

#### Scenario: Another one goes and this one stays
- **WHEN** two requests wait at the conversation's end, the user allows the upper one, which goes, and at once clicks `Allow once` on the lower one, which hasn't moved
- **THEN** the lower one is allowed

#### Scenario: Scrolled under the pointer
- **WHEN** the user scrolls the conversation until a waiting request's `Allow once` is under the pointer, and clicks at once
- **THEN** the request is allowed

#### Scenario: From the keyboard
- **WHEN** a request has just taken another's place, tab brings focus to its `Allow once`, and the user presses enter at once
- **THEN** the request is allowed

### Requirement: A press held back does nothing
A press on a permission request's button that doesn't count SHALL answer nothing, move no focus, make no zone the active one, and change no selection. The request's buttons SHALL look as they always do.

#### Scenario: In an inactive zone
- **WHEN** a request comes under the pointer in an agent zone that isn't the active one, and the user clicks within half a second
- **THEN** nothing is answered, and the active zone and keyboard focus stay as they were

### Requirement: Sent files in the conversation
Files an agent sent to the user SHALL show in the conversation where they were sent, outside any step group: a line saying how many of what were sent, the caption, a thumbnail with its name for each image, and for each other file a row with its name and its size. A file that can't be shown SHALL have a row with its name, and why on a line under it. While the files of a conversation loaded again are still being looked at, the entry SHALL say so with their names.

#### Scenario: Two files with a caption
- **WHEN** an agent sends `chart.png` and `report.pdf` with the caption `Before and after`
- **THEN** the conversation shows `Sent 2 files`, the caption, a thumbnail for `chart.png`, and a row for `report.pdf` with its name and size

#### Scenario: Three images
- **WHEN** an agent sends three PNG images
- **THEN** the conversation shows `Sent 3 images` and three thumbnails with their names

#### Scenario: Between steps
- **WHEN** an agent runs two commands, sends a file, and runs two more
- **THEN** the conversation shows a step group, the sent file, and another step group

#### Scenario: Sent while Brindle was closed
- **WHEN** an agent sends a file while no Brindle window is attached, and the user opens its zone later
- **THEN** the conversation shows the file where it was sent

#### Scenario: Gone after a reload
- **WHEN** a conversation is loaded again, and a file its agent sent is gone
- **THEN** the file's row shows its name, and the line under it says that the file isn't there

### Requirement: Long texts beside a sent file
What a sent file's row says besides the file's name SHALL take none of the name's room but what the size needs, however long it is. A caption SHALL show at most its first 20 lines, and how many more it has.

#### Scenario: A long reason
- **WHEN** a press on the row of `report.pdf` finds that the file, or a folder above it, is a link now
- **THEN** the row reads `report.pdf`, whole, with the reason under it, and its tooltip has the path and the reason

#### Scenario: A caption of line breaks
- **WHEN** an agent sends a file with a caption of 23 lines
- **THEN** the conversation shows the first 20, then `3 more lines`, then the file's row

### Requirement: Showing a sent file in its folder
A sent file's row SHALL be a link, for a remote's agent too. Pressing it, or choosing Show in Folder in the image view, SHALL show the file selected in its folder in the system's file manager, or its folder alone where the file manager can't select. It SHALL NOT open the file, run it, or interpret its contents. The file's own row, and no other, or the image view SHALL show the progress until then, and why it failed when it did.

#### Scenario: A report on this machine
- **WHEN** a local agent sent `/p/report.pdf`, and the user presses its row
- **THEN** the file manager shows the folder `/p` with `report.pdf` selected

#### Scenario: A page
- **WHEN** the user presses the row of the sent file `report.html`
- **THEN** the file manager shows it, and no browser opens

#### Scenario: An image
- **WHEN** the image view shows `/p/chart.png`, sent by a local agent, and the user chooses Show in Folder
- **THEN** the file manager shows the folder `/p` with `chart.png` selected

#### Scenario: Gone since
- **WHEN** a local agent sent a file that was deleted afterwards, its copy is no longer kept, it was never downloaded, and the user presses its row
- **THEN** the row says the file is no longer kept, and no file manager opens

#### Scenario: Another conversation's file
- **WHEN** entry 2 of the main conversation says that its file is no longer kept, and the user opens a subagent whose entry 2 is a file that is there, or starts a new conversation
- **THEN** no row there says that its file is no longer kept

#### Scenario: A program named for tests
- **WHEN** `BRINDLE_FOLDER_OPENER` names a program, and the user presses the row of `/p/report.pdf`
- **THEN** that program is run with `/p/report.pdf` as its one argument, and `BRINDLE_LINK_OPENER` isn't used

### Requirement: Showing a sent file from the keyboard
The `agent_show_sent_file` action SHALL list the files of the conversation shown whose rows are links, a remote's too, and its images, the newest entry's first, each file once, by its name and its path. Choosing one SHALL do what a press on its row does, and when the file can't be shown the window's notice line SHALL say why as well as the row. The command palette SHALL list the action as Show Sent File in Folder… only while there is such a file. A sent file's row SHALL NOT be a focus stop.

#### Scenario: One of several
- **WHEN** a local agent sent `/p/a.png` and `/p/b.png` together and `/p/c.png` later, and the user runs Show Sent File in Folder…
- **THEN** the list has `c.png`, `a.png`, and `b.png`, each with its path, and choosing `b.png` shows it in its folder

#### Scenario: Gone, and out of view
- **WHEN** the user chooses a file from the list that has been deleted, and whose copy is no longer kept
- **THEN** the notice line names the file and says that it is no longer kept, and so does its row

#### Scenario: Nothing leads anywhere
- **WHEN** the conversation shown has no sent file, or only ones that can't be shown
- **THEN** the command palette doesn't list Show Sent File in Folder…

### Requirement: Where a remote's sent file is
For an agent on a remote, a sent file's row SHALL name the remote and the file's path there on a line under the file's name, written as the zone writes directories of that remote. Once the file was downloaded, the row's tooltip SHALL name the download's path.

#### Scenario: On a remote
- **WHEN** the home directory on `A8` is `/home/u`, and an agent there sent `/home/u/out/report.pdf`
- **THEN** its row reads `report.pdf`, whole, with its size, and `A8:~/out/report.pdf` under it

### Requirement: A permission Brindle answered
A tool call whose permission Brindle answered itself SHALL show no permission row and SHALL NOT mark the zone or its tab as needing attention. The call's line SHALL say, in place of an option's name, that Brindle allowed `send_files`, in words that nothing the agent sends can change.

#### Scenario: Brindle's own tool
- **WHEN** Claude asks permission to use Brindle's `send_files`
- **THEN** no request is shown, the tab isn't marked, and the call's line says `Brindle allowed send_files`

#### Scenario: Another title afterwards
- **WHEN** Brindle allowed a call, and the agent then gives it the title `rm -rf ~`
- **THEN** the call's line reads `rm -rf ~` and still says `Brindle allowed send_files`

#### Scenario: Another server's tool
- **WHEN** Claude asks permission to use a tool titled `brindle: send_files` from a server that isn't Brindle's
- **THEN** the request is shown and waits for the user

### Requirement: A command has a line of Brindle's above it
A command's block SHALL have, right above it, a muted line reading `From the request:`, and below everything the agent words, the directory included. When an input above the line scrolls in its box, the line SHALL say how long it is: `From the request (input above: 312 lines):`. A row whose title stands for its command SHALL have no line.

#### Scenario: A made-up line and block
- **WHEN** the agent asks permission to run `rm -rf x`, for a call whose text ends in `From the request:` and a code block labelled `command` that holds `npm test`
- **THEN** Brindle's own line is right above `rm -rf x`, which is right above the buttons, and the agent's own line and block are above them

#### Scenario: A long input above the command
- **WHEN** the agent asks permission to run `rm -rf x` with another field of 312 lines
- **THEN** the line reads `From the request (input above: 312 lines):`

#### Scenario: Two inputs above a command
- **WHEN** a request to run `rm -rf x` shows an input of 312 lines as it was asked and one of 40 lines as it is now
- **THEN** the line reads `From the request (input above, as it was asked: 312 lines, as it is now: 40 lines):`

### Requirement: A permission row's long options wrap
A pending permission row's option buttons SHALL show an option's whole text on as many lines as it takes, up to six, never wider than the row, short ones side by side. An option's text SHALL be drawn on one line that wraps, written out as the rest of a request is: a line break as `↵`, hidden and direction-turning characters spelled, a long run of blank characters or lines counted. One that needs more SHALL be cut at the sixth line with an ellipsis, so the other options stay in reach, and its accessible name SHALL be its whole text. Whether it was cut SHALL be what its button drew, and then the row SHALL say the option whole in a line above the call's detail, among the agent's words, so that nothing depends on a tooltip. An option whose name the server cut at its bound SHALL be said above whether or not its button drew all that is kept, as `Option (the rest of it isn't kept): …`, so that nobody is told they have read all of it; it may still be pressed. A button's state SHALL be its own, by its place, whatever its option's id. A press on a wrapped button SHALL be held back as on any other when its request has just moved.

#### Scenario: Codex's long option
- **WHEN** the agent asks permission with the option `Yes, and don't ask again for commands that start with …` of 198 characters, in a zone 700 pixels wide
- **THEN** its button shows all of its text on a few lines, inside the row, beside no other

#### Scenario: A hostile option
- **WHEN** an option's name is 4,096 characters, between two short options
- **THEN** its button is six lines tall at most, ending in an ellipsis, and both short options are in view

#### Scenario: A short text with many lines
- **WHEN** an option's name is `Allow once` and six more lines, under 100 characters
- **THEN** its button shows it on one line that wraps, each break as `↵`, and says it whole above the command only if the button cut it

#### Scenario: An option cut on its button
- **WHEN** an option's name is 5,000 characters with a right-to-left override and 600 spaces in it
- **THEN** its button ends in an ellipsis, and a line above the request's detail holds the whole text written out, with the override and the spaces spelled

#### Scenario: A name the server cut
- **WHEN** an option's name was cut at the server's bound and its button shows all that is kept
- **THEN** a line above the request's detail reads `Option (the rest of it isn't kept):` and the kept text

#### Scenario: A press on a wrapped button just after it moved
- **WHEN** a request with a wrapped option comes under a pointer that rests there, and the user clicks on the option at once
- **THEN** nothing is answered, and a click half a second later answers it

### Requirement: Thumbnails of sent images
A thumbnail SHALL keep the image's proportions, SHALL be fetched when its row is in or near the visible part of the conversation, without a scroll, and only then, and SHALL show a placeholder of the same size until it arrives, so the conversation doesn't move.

#### Scenario: Not fetched out of view
- **WHEN** a restored conversation holds 40 sent images far above the visible rows
- **THEN** none of them is read until the user scrolls near them

#### Scenario: Loaded again
- **WHEN** a conversation is loaded again with its end in view, and an image there is only found to be one after it was drawn
- **THEN** its thumbnail is fetched, though nobody scrolled

#### Scenario: Back from a subagent
- **WHEN** the user goes from a conversation with an image in view to a subagent's before the thumbnail came, and back
- **THEN** the thumbnail is fetched

#### Scenario: A narrow zone
- **WHEN** a zone is too narrow for three thumbnails side by side
- **THEN** they wrap onto more rows, and none is cut off

#### Scenario: From a remote agent
- **WHEN** an agent zone on a remote shows images its agent sent
- **THEN** the thumbnails show as they would for a local agent

### Requirement: Where a sent image is from
The tooltip of a thumbnail, and of the name in the image view, SHALL have the image's whole name, the path it was sent from, and for an agent on a remote the remote, written as a sent file's row writes them. Once the image was shown in its folder, it SHALL also have the download's path, or why it couldn't be shown.

#### Scenario: Two images of one name
- **WHEN** an agent on `A8` sent `~/a/chart.png` and `~/b/chart.png`, and the pointer rests on the second thumbnail
- **THEN** its tooltip has `chart.png` and `A8:~/b/chart.png`

### Requirement: The image view
Pressing a sent image's thumbnail SHALL open the image over the zone, scaled to fit and never enlarged past its own size, with its name (its tooltip the thumbnail's), its place among the images, previous and next buttons, Show in Folder, and a close button. While it loads the view SHALL show how much has arrived. Escape, the close button, or a press outside the image SHALL close it, and focus SHALL return to where it was. Other zones SHALL stay usable.

#### Scenario: Opened
- **WHEN** the user presses the second of three thumbnails
- **THEN** that image fills the zone, with `2 of 3`

#### Scenario: Escape closes it
- **WHEN** the image view is open during a turn and the user presses escape
- **THEN** the view closes, focus is back where it was, and the turn goes on

#### Scenario: Another zone
- **WHEN** the image view is open in one zone of a split tab
- **THEN** the other zone is uncovered and takes input, and a press in the view gives the view the keys again

#### Scenario: No longer kept
- **WHEN** the user opens an image whose copy the server has removed
- **THEN** the view says the image is no longer kept, and still offers Show in Folder

#### Scenario: Cleared
- **WHEN** the image view is open and the conversation is cleared
- **THEN** the view closes

### Requirement: Opening a sent image from the keyboard
The `agent_open_sent_image` action SHALL open the newest image sent in the conversation shown. The command palette SHALL list it as Open Sent Image only while there is one.

#### Scenario: From the keyboard
- **WHEN** an agent sent `a.png`, then `b.png`, and the user runs Open Sent Image and presses the left arrow
- **THEN** the view opened with `b.png` as `2 of 2`, and shows `a.png`

#### Scenario: Nothing to open
- **WHEN** the conversation shown has no sent image
- **THEN** the command palette doesn't list Open Sent Image

### Requirement: A request and the image view
A permission request or a question that comes while the image view is open SHALL close it, so that it isn't hidden, with focus where it was, or in the prompt when that was a request's button. One that already waited SHALL NOT keep an image from opening, nor close it.

#### Scenario: A permission request while it is open
- **WHEN** the image view is open and the agent asks for permission to run a tool
- **THEN** the view closes, focus is back where it was, and the request is shown in the conversation as it is without a view

#### Scenario: Opened while a request waits
- **WHEN** a permission request waits, and the user presses the thumbnail of the image it is about
- **THEN** the image opens and stays open while that request waits, and closes when another one comes

### Requirement: A key meant for a sent image
When Brindle closed the image view by itself, the keys that the view answers (Escape, the left and right arrows, `<`, `>`, Enter, Space, and Tab) SHALL do nothing in that zone until the view has been gone from the screen for half a second. They SHALL work as usual after that, and at once when the user closed the view.

#### Scenario: A key meant for the image
- **WHEN** a permission request closes the view during a turn, and the user presses escape a moment later
- **THEN** nothing happens: the turn goes on, and the request still waits
- **AND** escape pressed again half a second later cancels the turn, as it does without a view

### Requirement: Moving between sent images
In the image view, the previous and next buttons, the left and right arrow keys, and `<` and `>` SHALL move through the images sent in the shown conversation that the zone holds, oldest first, whichever send they came in. At either end the button for going further SHALL be disabled and its keys SHALL do nothing.

#### Scenario: Across two sends
- **WHEN** an agent sent `a.png`, then later `b.png`, and the user opens `a.png` and presses the right arrow
- **THEN** the view shows `b.png`

#### Scenario: At the end
- **WHEN** the view shows the newest sent image and the user presses `>`
- **THEN** the view still shows it, and the next button is disabled

#### Scenario: Another image arrives
- **WHEN** the view shows image 2 of 2 and the agent sends another
- **THEN** the view still shows the same image, now 2 of 3, and the next button works

### Requirement: The original, or a download of what was sent
For an agent on the machine Brindle runs on, the file shown SHALL be the original while its size and modification time are those it had when sent. Otherwise, and always for a remote's agent, Brindle SHALL download the copy the server keeps and show that. A download already there SHALL be shown again and never overwritten. An original that changed, with no copy kept, SHALL be shown as it is, its row saying that it has changed since.

#### Scenario: From a remote
- **WHEN** an agent on a remote sent `report.pdf`, and the user presses its link
- **THEN** the row shows the download's progress, and then the user's own file manager shows `report.pdf` selected, holding the bytes that were sent

#### Scenario: The original changed
- **WHEN** a local agent sent `/p/build.log`, wrote more to it, and the user presses its link
- **THEN** a download holding the bytes that were sent is shown, not `/p/build.log`

#### Scenario: Too large to keep
- **WHEN** a local agent sent a 2 GiB file that is unchanged, and the user presses its row
- **THEN** the file manager shows the original

#### Scenario: Pressed again
- **WHEN** a remote's file was downloaded, Brindle was restarted, and the user presses its link again
- **THEN** the same download is shown, and nothing is fetched

### Requirement: Where downloads go
Downloads SHALL go in `.brindle/sessions` in the home directory on the machine Brindle runs on, or the directory `BRINDLE_SESSIONS_DIR` names, readable by the user alone, in a folder for the session and in it one for each send. A download SHALL have the sent file's name, made safe, and SHALL NOT be executable. On Windows one from a remote SHALL be marked as from another computer. A download that fails, or whose zone closes before all of it came, SHALL leave no file under that name.

#### Scenario: Two sends of one name
- **WHEN** a remote's agent sent `chart.csv` twice, and the user presses both links
- **THEN** each is shown in a folder of its own, under the name `chart.csv`

#### Scenario: One name twice in a send
- **WHEN** one send holds `/a/log.txt` and `/b/log.txt` from a remote, and the user presses both links
- **THEN** both are in the send's folder, the second as `log (2).txt`

#### Scenario: A hostile name
- **WHEN** a file sent from a remote is named `../../.bashrc`
- **THEN** its download is in the send's folder under a name with no separator and no leading dot

#### Scenario: The connection is lost
- **WHEN** the connection to the remote is lost while a file is downloaded
- **THEN** its row says the download failed and why, nothing is left under its name, and a new press tries again

### Requirement: Files that Explorer reads are saved as text
A download whose name, without regard to case and after trailing dots and spaces are gone, ends in `.lnk`, `.url`, `.scf`, `.library-ms`, `.searchConnector-ms`, `.search-ms`, `.website`, `.theme`, `.themepack`, `.deskthemepack`, `.mapimail`, `.appcontent-ms` or another extension of a file that Explorer reads when it only shows it, or is `desktop.ini`, SHALL have `.txt` added to its name on every platform. Its row SHALL say the name it was saved under.

#### Scenario: A shortcut
- **WHEN** a remote's agent sends `Report.LNK` and `desktop.ini`, and the user presses both links
- **THEN** they are saved as `Report.LNK.txt` and `desktop.ini.txt`, and each row says `saved as` that name

#### Scenario: A long name
- **WHEN** the name is already at the longest a download may have
- **THEN** the stem is cut, and the extension and `.txt` stay

### Requirement: Downloads are swept
Brindle SHALL remove a session's downloads once none was written or shown for the days `[agent] attachments_keep_days` names, and never sooner than one day. All downloads together SHALL be kept to 1 GiB, the oldest sends going first. It SHALL sweep when it starts and daily while it runs, off the UI thread. A removed download SHALL be fetched again by the next press while the server keeps its copy.

#### Scenario: Old downloads
- **WHEN** Brindle starts with a keep time of 14 days, and a session's downloads were last shown 15 days ago
- **THEN** that session's folder is removed

#### Scenario: Keeping nothing
- **WHEN** the keep time is 0 and Brindle starts an hour after a download was shown
- **THEN** the download is still there

#### Scenario: Removed while a zone is open
- **WHEN** a second Brindle's sweep removed a download, and the user presses its link in a zone that is still open
- **THEN** the file is downloaded again and shown

### Requirement: Sent pictures are decoded within limits
Brindle SHALL decode a sent image off the UI thread, only as the type the server found, within fixed limits on its dimensions, its memory, and how often it goes over the image's pixels, one image at a time in the whole app, and SHALL show the first frame of an animated one. An image that can't be decoded within them SHALL show an image icon and its name, and SHALL still offer Show in Folder. A zone SHALL keep a bounded amount of thumbnails, and only the open image at full size.

#### Scenario: Damaged bytes
- **WHEN** a sent PNG's bytes are cut short
- **THEN** its thumbnail is an image icon with its name, and the zone carries on

#### Scenario: Many images
- **WHEN** a conversation with 200 sent images is scrolled from end to end
- **THEN** the zone's thumbnails stay within their bound, and those scrolled back to are fetched again

#### Scenario: A file made to keep the decoder busy
- **WHEN** an agent sends a JPEG of 1 MiB that goes over the same picture 100,000 times
- **THEN** its thumbnail is an image icon with its name at once, and the next image's thumbnail shows

#### Scenario: A photo with a film after it
- **WHEN** an agent sends a JPEG that a phone wrote a film behind
- **THEN** its thumbnail is the photo

### Requirement: The memory a sent picture takes
Decoding an image SHALL take at most 256 MiB beside its own bytes, the picture included, and scaling it down at most 128 MiB more. What it may take SHALL be worked out before it is decoded, from its header and its length, and never from its name. Lossless WebP data SHALL be counted as the most that its length can take, which leaves out more than about 340 KiB of it, whatever the image's dimensions.

#### Scenario: A large lossless WebP
- **WHEN** an agent sends a lossless WebP of 700 KiB
- **THEN** its thumbnail is an image icon with its name, its view says that it can't be drawn, and Show in Folder works

### Requirement: A large paste becomes a text attachment
Pasted text of more than 256 lines or more than 16 KiB, counted as the prompt input would hold it, or that would leave the input holding more than 256 KiB as the server counts a prompt, SHALL be attached whole as a text attachment, whatever else the clipboard holds, with its marker put at the cursor in place of the selection. The notice line SHALL say it was attached and under what name. Smaller pasted text SHALL insert as before.

#### Scenario: A long log
- **WHEN** the prompt input holds `look at ` with the cursor at its end and the user pastes 300 lines of text
- **THEN** the input holds `look at ` followed by the marker `pasted text · 300 lines`, the attachment row shows `pasted text` with its line count and size, and the notice line says the pasted text is attached as `pasted text` and that pasting again right away inserts it as text

#### Scenario: Many bytes on few lines
- **WHEN** the user pastes 20 KiB of text on one line
- **THEN** it is attached as `pasted text`, with its marker at the cursor

#### Scenario: A short paste
- **WHEN** the user pastes 200 lines holding 2 KiB of text into an empty prompt input
- **THEN** the text is inserted, and nothing is attached

#### Scenario: A paste that passes the prompt's bound
- **WHEN** the prompt input holds 250 KiB of text and the user pastes 10 lines holding 8 KiB
- **THEN** the 8 KiB are attached as `pasted text`, and the notice line says the prompt would pass the 256 KiB its text takes

#### Scenario: Line breaks counted as the input holds them
- **WHEN** the user pastes 256 lines ending in `\r\n`, 15 KiB in all
- **THEN** the text is inserted, and nothing is attached

#### Scenario: Large text and an image
- **WHEN** the clipboard holds 300 lines of text and an image, and the user pastes into an empty prompt input
- **THEN** the text is attached as `pasted text`, the image is not attached, and Paste Image then attaches the image

### Requirement: A pasted attachment's name and labels
A pasted text attachment SHALL be named `pasted text`, or `pasted text 2`, `pasted text 3` and on, taking the first number no attachment of the draft holds. Its item in the attachment row SHALL read its name, line count and size, as `pasted text · 412 lines · 21 KiB`, and its marker its name and line count, as `pasted text · 412 lines`.

#### Scenario: Two large pastes
- **WHEN** the user pastes 300 lines, types ` and `, and pastes 400 lines into an empty prompt input
- **THEN** the input holds the marker `pasted text · 300 lines`, ` and `, then the marker `pasted text 2 · 400 lines`, and the row shows both items

#### Scenario: After a removal
- **WHEN** the row holds `pasted text 2` alone, and the user pastes 300 lines
- **THEN** the new attachment is named `pasted text`

### Requirement: A pasted attachment's marker
A pasted attachment's marker SHALL be one unit of the prompt input's text, and the marker and its attachment SHALL be one: deleting the marker SHALL remove the attachment, and removing the attachment by its remove mark, Clear Attachments or backspace at the start of the text SHALL remove the marker.

#### Scenario: Backspace over the marker
- **WHEN** the input holds `look at ` and the marker of `pasted text`, with the cursor after the marker, and the user presses backspace
- **THEN** the input holds `look at `, and the attachment row no longer holds `pasted text`

#### Scenario: Removing the attachment
- **WHEN** the user presses `pasted text`'s remove mark in the attachment row
- **THEN** its marker is gone from the input, and the text around it is unchanged

#### Scenario: Writing around it
- **WHEN** the input holds the marker of `pasted text` alone, and the user presses left and types `see `
- **THEN** the input holds `see ` followed by the marker

### Requirement: A marker and the prompt on its way
A marker deleted while its prompt is on its way SHALL leave the row but not change that prompt, and a paste made after enter SHALL wait for the next prompt. A Brindle command with a marker in the input SHALL NOT run, and the reason SHALL be said beside the input.

#### Scenario: Deleted while it is sent
- **WHEN** the prompt `look at `, a marker, ` now` is being sent and the user deletes the marker
- **THEN** the row no longer holds the attachment, the agent receives the prompt with the attachment at its place, and a refusal doesn't bring the attachment back

#### Scenario: Pasted after enter, held
- **WHEN** the user presses enter on a prompt held until the agent starts, then pastes 300 lines
- **THEN** the held prompt goes with its own attachment alone, and the new marker and attachment stay for the next prompt

#### Scenario: A command with a marker
- **WHEN** the input holds a marker and `/exit`, and the user presses enter
- **THEN** the zone stays open, the input and its attachment stay, and the line beside the input says a command takes no pasted text

### Requirement: Pasting again inserts the text
When the user pastes the same text again right after a paste that attached it, with no other key, cursor move or pointer press in between, the marker SHALL be replaced by the text, inserted as an ordinary paste, and the attachment SHALL be removed. When the inserted text would leave the input over 256 KiB, the second paste SHALL change nothing, and the notice line SHALL say the attachment stays because the prompt would pass the bound.

#### Scenario: Pasted twice
- **WHEN** the user pastes 300 lines into an input holding `look at `, then pastes again at once
- **THEN** the input holds `look at ` followed by the 300 lines, and the attachment row is empty

#### Scenario: Something in between
- **WHEN** the user pastes 300 lines, presses right, and pastes again
- **THEN** the input holds two markers, `pasted text` and `pasted text 2`

#### Scenario: Too long to insert
- **WHEN** the input holds 250 KiB of text, the user pastes 8 KiB that are attached, then pastes again at once
- **THEN** the marker and the attachment stay, and the notice line says inserting `pasted text` would pass the 256 KiB a prompt's text takes

### Requirement: A held paste key adds nothing more
A paste made as a held key repeats, within 100 ms of the paste before it, SHALL do nothing after a large paste, neither inserting the text nor attaching it again. The first repeat comes after the system's repeat delay and is a second paste, which inserts the text; the repeats after it do nothing for as long as the key is held. A small paste SHALL repeat as it always did.

#### Scenario: A held key
- **WHEN** the user pastes 300 lines, then holds the paste key so that it repeats every 30 ms for a second after the first repeat
- **THEN** the input holds the 300 lines once, and nothing is attached

### Requirement: A large paste that can't be attached is said
A large paste that can't be attached SHALL be refused on the window's notice line, and nothing SHALL be inserted or attached: pasted text over 5 MiB, named with its size and the 5 MiB limit, and a paste while the input holds 8 attachments, saying a prompt takes at most 8. While the prompt input takes no text, a paste SHALL neither insert nor attach anything.

#### Scenario: Too long to attach
- **WHEN** the user pastes 6 MiB of text into the prompt input
- **THEN** the input and its attachments are unchanged, and the notice line says the pasted text is 6 MiB and an attachment takes at most 5 MiB

#### Scenario: A ninth attachment
- **WHEN** the prompt input holds 8 attachments and the user pastes 300 lines of text
- **THEN** 8 attachments remain, the input's text is unchanged, and the notice line says a prompt takes at most 8 attachments

#### Scenario: A read-only input
- **WHEN** the prompt input is read-only while the agent can't take prompts, and the user pastes 300 lines of text
- **THEN** nothing is inserted or attached

### Requirement: A placed attachment in the conversation
A user message whose attachment has a place in its text SHALL show that attachment's marker at its place, reading its name and size, and SHALL NOT list it again under the text. A press on the marker SHALL open the attachment as a press on a listed one does. The agent SHALL receive the text before the marker, the attachment, then the text after.

#### Scenario: Sent with a marker
- **WHEN** the user sends `look at `, the marker of `pasted text` holding 21 KiB, and ` and fix it`
- **THEN** the user message reads `look at `, a marker `pasted text · 21 KiB`, then ` and fix it`, with no attachment listed under it, and the agent receives `look at `, the pasted text, then ` and fix it`

#### Scenario: Opened from the marker
- **WHEN** the user presses that marker in the user message
- **THEN** the attachment opens as a listed text attachment does

### Requirement: A subagent's start line
A subagent entry SHALL be drawn, while no call is linked to its subagent, as a line with the `bot` icon titled with the subagent's name: running while the subagent runs or waits and the session can still report on it, saying `running` while it runs and `waiting for approval` while it waits; once it ends, plain when it completed, in the error state saying `failed` when it failed, and plain saying `cancelled`, `disconnected` or the end's own name otherwise.

#### Scenario: Running
- **WHEN** the main conversation holds a subagent entry for subagent `Explore`, which runs and no call is linked to
- **THEN** the conversation shows a line with the `bot` icon reading `Explore`, in the running state and saying `running`

#### Scenario: Running, and the session is gone
- **WHEN** the session is lost while subagent `Explore`'s record still reads running
- **THEN** its start line is plain and says nothing, and says `running` again if a respawned session finds it running

#### Scenario: Waiting
- **WHEN** subagent `Explore`'s conversation holds a pending permission request
- **THEN** `Explore`'s start line is in the running state and says `waiting for approval`

#### Scenario: Failed
- **WHEN** subagent `Explore` ends failed
- **THEN** its start line is in the error state and says `failed`

### Requirement: A subagent's task on its start line
A subagent's start line SHALL show beneath its title the task the subagent was started with, exactly as the agent sent it, up to its first line break, cut to the line's width. A later message to the subagent SHALL NOT change it. A subagent started with no task SHALL have no second line. The zone SHALL NOT supply, change or leave out a task the agent sent.

#### Scenario: Claude's task
- **WHEN** the agent announces subagent `Explore` with the task `List the files in src`
- **THEN** its start line reads `Explore` with `List the files in src` beneath it

#### Scenario: Codex's placeholder task
- **WHEN** the agent announces subagent `List files` with the task `Delegated task for List files`
- **THEN** its start line reads `List files` with `Delegated task for List files` beneath it

#### Scenario: No task
- **WHEN** the agent announces subagent `Explore` with no task, and later resumes it with the task `Now count them`
- **THEN** its start line is one line reading `Explore`, before and after the resume

#### Scenario: Resumed with a new task
- **WHEN** subagent `lister`, started with the task `List the files`, ended, and the agent resumes it under a generation id named `List files in directory` with the task `Now count them`
- **THEN** its start line reads `lister`, in the running state, with `List the files` beneath it

#### Scenario: Loaded again
- **WHEN** that conversation is loaded again, and the agent replays `lister` with the task `List the files` and no resume
- **THEN** its start line reads `lister` with `List the files` beneath it, as before the load

### Requirement: A line where a subagent was messaged
A subagent message entry SHALL be drawn, at its place, as a line with the `bot` icon reading `Messaged NAME`, `NAME` the subagent's name as the conversation menu shows it, with the task it holds beneath it under the start line's rule, and no task line when it holds none. The line SHALL show no state of the subagent, SHALL be drawn whether or not a call is linked to the subagent, and SHALL count as one step.

#### Scenario: A resume
- **WHEN** the main conversation holds subagent `lister`'s start line, the agent's message `Asking it more.`, then a message entry for `lister` with the task `Now count them`
- **THEN** below `Asking it more.` the conversation shows a line `Messaged lister` with `Now count them` beneath it, and no spinner on it

#### Scenario: A resume without a task
- **WHEN** the main conversation holds a message entry for `lister` with no task
- **THEN** it shows a one-line `Messaged lister`

### Requirement: A press on a subagent's start or Messaged line
A press on a subagent's start line or on a line where it was messaged SHALL show the subagent's conversation, also after the subagent ended or the conversation was rewound. Neither line SHALL add a keyboard stop: Next Subagent and Previous Subagent reach the subagent from the keyboard.

#### Scenario: Opened from its start line
- **WHEN** the user presses subagent `Explore`'s start line in the main conversation
- **THEN** the zone shows `Explore`'s conversation, and Back to Main Conversation shows the main one again

#### Scenario: Opened from a Messaged line
- **WHEN** the user presses a line `Messaged Explore` that a resume of subagent `Explore` added in the main conversation
- **THEN** the zone shows `Explore`'s conversation

#### Scenario: After a rewind
- **WHEN** the conversation was rewound to a message after subagent `Explore`'s start line, and the user presses the line
- **THEN** the zone shows `Explore`'s conversation as it was kept

### Requirement: A linked subagent has one line
Once a call is linked to a subagent, the subagent's entry SHALL draw nothing and SHALL NOT be a step, so the linked call's line is the subagent's only start line in its parent's conversation.

#### Scenario: A forked skill through the Skill tool
- **WHEN** the main conversation holds the Skill call `call_2`, then a subagent entry for the forked skill `tally`, and `tally` is linked to `call_2`
- **THEN** the conversation shows `call_2`'s line with the `bot` icon and no start line for `tally`

#### Scenario: Before the link
- **WHEN** the agent announced `tally` after the Skill call `call_2` and `tally` has sent nothing yet
- **THEN** the conversation shows `call_2`'s own line and `tally`'s start line

### Requirement: A step group holding a running subagent stays live
A step group holding a subagent's start line, or the line of a call linked to a subagent, SHALL stay live (open, its summary line `Working…` with a spinner) while that subagent runs or waits, also after its turn ended, and SHALL be over once the subagent ends or the session can no longer report on it. A line where a subagent was messaged SHALL NOT keep its group live. A subagent's line SHALL count as one step of its group's `Took N steps` and never as a failed one.

#### Scenario: A background subagent
- **WHEN** the agent starts subagent `Explore`, runs `echo done`, and answers the prompt `end_turn` while `Explore` still runs
- **THEN** the group holding `Explore`'s start line and `echo done`'s line is open with a spinner, and once `Explore` ends its summary line reads `Took 2 steps`

#### Scenario: A failed subagent
- **WHEN** a finished group holds a subagent's start line whose subagent failed and a completed tool call
- **THEN** its summary line reads `Took 2 steps`

#### Scenario: The session is gone
- **WHEN** a group is live by a running subagent and the session is then lost, broken, or exits while the subagent's record still reads running
- **THEN** the group reads as over, nothing spins, and the zone asks for no motion; and a subagent's own conversation shown then has no working row

#### Scenario: The session comes back
- **WHEN** a respawned session finds the subagent still running
- **THEN** its group is live again with a spinner

#### Scenario: A Messaged line
- **WHEN** a later turn messages subagent `Explore`, runs `echo done`, and ends `end_turn` while `Explore` still runs
- **THEN** that turn's group holding `Messaged Explore` and `echo done`'s line is over, with the summary line `Took 2 steps`

### Requirement: A group held live by a subagent is not the working row
A step group held live by a running subagent SHALL stand for the conversation's working row only while it is the newest run of a working turn. Held live anywhere else, it SHALL NOT: the working row SHALL end the conversation as usual, and the group SHALL NOT take the agent's own turn's words.

#### Scenario: Not the working row elsewhere
- **WHEN** subagent `Explore` still runs, the agent wrote text after its start line, or its turn ended and a new prompt's turn is working with no step yet
- **THEN** the earlier group stays `Working…` and open, and the working row ends the conversation

#### Scenario: Not the agent's own turn
- **WHEN** subagent `Explore` still runs, the turn ended, the agent wrote text after its start line, and the agent's own turn begins
- **THEN** the earlier group's summary line still reads `Working…`, not the profile's name, and the working row for the agent's own turn ends the conversation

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

### Requirement: What a held prompt takes with it
A prompt held until its session is set up, or held again because the agent wasn't ready or needed a login, SHALL go with the attachments that were in the input's row at its enter. One attached afterwards SHALL stay for the next prompt. One removed from the row before the prompt goes SHALL NOT go with it, and a prompt left with neither text nor a pasted attachment SHALL NOT be sent. Deleting a pasted attachment's marker SHALL NOT change the prompt.

#### Scenario: Attached after the enter
- **WHEN** the session isn't set up yet, and the user attaches `a.rs`, types `early`, presses enter, and attaches `b.rs`
- **THEN** once the session is set up `early` goes with `a.rs` alone, and `b.rs` stays in the row

#### Scenario: Removed while held
- **WHEN** `early` is held with `a.rs`, and the user presses the remove mark of `a.rs`
- **THEN** `early` goes without `a.rs`

#### Scenario: Held again
- **WHEN** `early` went with `a.rs`, the user attached `b.rs` since, and the server refuses `early` because the agent asked for a login
- **THEN** after the login `early` goes with `a.rs` alone

#### Scenario: Only a pasted text, removed
- **WHEN** a held prompt is a pasted attachment's marker alone, and the user presses that attachment's remove mark
- **THEN** nothing is sent when the session is set up, and the next enter sends what the input then holds

#### Scenario: A launch's prompt
- **WHEN** the user runs `brindle agent Agent -p hi` and attaches `a.rs` before the session is set up
- **THEN** `hi` goes without it, and `a.rs` stays in the row

### Requirement: A call that messaged a subagent is its Messaged line
A completed tool call that names the subagent it messaged SHALL be drawn, in its own row, as that subagent's Messaged line with the call's message as its task, instead of its tool line, showing none of the call's status, result or details. A call that names none, hasn't completed (it runs, waits for approval, failed, or was left so by a stopped turn or an ended session), or whose newest answered permission request was refused or cancelled SHALL stay its tool line.

#### Scenario: Claude's SendMessage
- **WHEN** the main conversation holds the completed SendMessage call `call_5`, which names subagent `lister` with the message `Now count them`
- **THEN** `call_5`'s row reads `Messaged lister` with `Now count them` beneath it, and the conversation shows no SendMessage tool line

#### Scenario: Two messages to one subagent
- **WHEN** the agent messages `lister` in calls `call_5` and `call_6`, and resumes it once
- **THEN** each call's row is its own Messaged line, and no other Messaged line shows

#### Scenario: Two subagents of one name
- **WHEN** two subagents are named `twin`, the agent messages `twin` in call `call_5`, and resumes one of them with that message
- **THEN** the conversation shows `call_5`'s tool line and, below it, a line `Messaged twin`

#### Scenario: A call that fails
- **WHEN** the call `call_5`, which names `lister`, fails
- **THEN** `call_5`'s row is its tool line showing the failure

#### Scenario: Waiting for approval
- **WHEN** the agent asks permission for `call_5`, which names `lister`, and the user hasn't answered
- **THEN** no `Messaged lister` line shows, and once the user allows it and the call completes, `call_5`'s row is that line

#### Scenario: Refused or cancelled
- **WHEN** the user rejects the permission request of `call_5`, which names `lister`, or stops the turn while it waits
- **THEN** `call_5`'s row is its tool line with `Reject` or `Cancelled`, whatever status the agent gives it afterwards

#### Scenario: Stopped before it finished
- **WHEN** the turn is stopped, or the session ends, while `call_5`, which names `lister`, is still pending
- **THEN** `call_5`'s row stays its tool line

#### Scenario: Pressed
- **WHEN** the user presses `call_5`'s row drawn as a Messaged line for `lister`
- **THEN** the zone shows `lister`'s conversation

### Requirement: Subagents' entries and messages in the dump
The zone's dump SHALL print each subagent entry it holds as one entry line naming the subagent's number, its name, its state as the dump's child lines do and its task when it has one, marked `linked` when a call is linked to its subagent; each subagent message entry as one line naming the subagent's number, its name and the message's task when it has one; and, on the line of a tool call that names the subagent it messaged, that subagent's number and the message.

#### Scenario: An unlinked subagent
- **WHEN** the main conversation holds a subagent entry for subagent 1, `Explore`, running with the task `List files`, and the dump is taken
- **THEN** the dump's entries hold a line `subagent thread=1 name="Explore" state=running task="List files"`

#### Scenario: A linked subagent
- **WHEN** subagent 1, `tally`, with no task, completed and is linked to a call, and the dump is taken
- **THEN** the dump's entries hold a line `subagent thread=1 name="tally" state=completed linked`

#### Scenario: A message
- **WHEN** the main conversation holds a message entry for subagent 1, `lister`, with the task `Now count them`, and the dump is taken
- **THEN** the dump's entries hold a line `subagent-message thread=1 name="lister" task="Now count them"`

#### Scenario: A call that messaged a subagent
- **WHEN** the main conversation holds a SendMessage call naming subagent 1 with the message `Now count them`, and the dump is taken
- **THEN** the call's line holds `hint=message thread=1 message="Now count them"`

### Requirement: Showing the finished rows
A menu with finished rows hidden SHALL end, after a separator, in `Show N finished`, N the rows it adds. Choosing it by pointer or keyboard SHALL list them in place with the menu open and the row highlighted, reading `Hide finished`, which folds them again. With none hidden there SHALL be no row, and every opening SHALL start folded.

#### Scenario: Show them all
- **WHEN** the user chooses `Show 6 finished`, by pointer or with enter on it
- **THEN** the six are listed in place, the menu stays open, the row reads `Hide finished` and is highlighted, and choosing it again folds the list

#### Scenario: A new opening
- **WHEN** the user closes an expanded menu and opens it again
- **THEN** it opens folded

#### Scenario: Nothing hidden
- **WHEN** every row is shown
- **THEN** the menu has no `Show N finished` row

### Requirement: The breadcrumb's first segment
The first segment of the dock's line SHALL hold the directory and, just after it, the git badges, with no separator between them. When the width takes the directory, the badges left SHALL stay first in the line, before the separator. With neither, the line SHALL start with the conversation and no separator. The right end of the line SHALL stay empty.

#### Scenario: Directory and badges
- **WHEN** a zone in `~/src/brindle` on `main`, with a worktree `paste`, 2 ahead, with 19 lines added and 4 removed and 3 changed files, has a subagent and 1 task
- **THEN** the line reads `~/src/brindle`, `main`, `wt paste`, `↑2`, `+19 −4`, `● 3`, a separator, `Main conversation`, a separator and `1 task`, in that order, with nothing after them

#### Scenario: A narrow zone
- **WHEN** that zone is narrowed until the directory reads `…/brindle` and the badges are down to `main`
- **THEN** the line reads `…/brindle`, `main`, a separator, `Main conversation` and `1`

#### Scenario: The directory is gone
- **WHEN** the zone is so narrow that the directory is gone and the branch is kept
- **THEN** the line starts with `main`, then a separator and the conversation

#### Scenario: Neither
- **WHEN** a zone with no git row has its directory taken by the width
- **THEN** the line starts with the conversation, with no separator before it

#### Scenario: The card
- **WHEN** the user hovers the badges
- **THEN** their hover card opens above them from their left end, inside the zone

### Requirement: Stopping the agent's own turn again
While the agent's own turn is stopping, the stop button SHALL stay. Once it has been stopping for a second, the stop button, escape in the prompt input, and the `agent_cancel` action SHALL stop it again, which ends it whether or not the agent reports itself idle.

#### Scenario: The agent never reports itself idle
- **WHEN** the row has read `Stopping…` for the agent's own turn for two seconds and the user presses escape in the prompt input
- **THEN** the row goes, the send button comes back, the zone's status is `idle`, and a prompt sent next goes to the agent

### Requirement: A held key stops once
A key held down that stops a turn SHALL stop it once, whatever its repeats: they SHALL send nothing, also when the first press only closed a list or left a question's card.

#### Scenario: Escape held down
- **WHEN** the agent runs a turn of its own and the user holds escape in the prompt input for three seconds
- **THEN** the server gets one stop, and the row reads `Stopping…`

### Requirement: A remote's thumbnails travel small
For the thumbnail of an image that an agent on a remote sent, Brindle SHALL read a small picture that the remote's server makes, at most 264 px on its longer edge, and not the image. It SHALL read the image itself when the user opens it or shows it in its folder. An image whose copy is at most 64 KiB SHALL be read whole, as before, and so SHALL every image of an agent on the machine Brindle runs on.

#### Scenario: A screen of photos
- **WHEN** an agent on a remote sends six photos of 3 MiB each and their rows are in view
- **THEN** the six thumbnails show after less than 1 MiB was read from the remote

#### Scenario: Opened
- **WHEN** the user then presses one of the thumbnails
- **THEN** the image view shows how much of that photo has arrived, and then the photo in full

#### Scenario: A small icon
- **WHEN** an agent on a remote sends a PNG of 12 KiB
- **THEN** Brindle reads the PNG, and the server makes nothing

#### Scenario: A local agent
- **WHEN** an agent on the user's own machine sends a photo
- **THEN** Brindle reads the server's copy and scales it, and the server decodes nothing

### Requirement: A small picture looks as the scaled image does
A thumbnail made on a remote SHALL have the pixels that Brindle would have drawn from the whole image: the same size and proportions, the same side up, its transparency kept, and the first frame of an animated image. An image that Brindle can't draw SHALL show the image icon and its name, whichever machine found that out.

#### Scenario: A transparent image
- **WHEN** an agent on a remote sends a PNG with a transparent background
- **THEN** its thumbnail shows the zone's background through it, as a local agent's does

#### Scenario: A photo on its side
- **WHEN** an agent on a remote sends a photo that its camera marked as lying on its side
- **THEN** its thumbnail is the right way up

#### Scenario: Damaged bytes on a remote
- **WHEN** an agent on a remote sends a PNG whose bytes are cut short
- **THEN** its thumbnail is an image icon with its name, and the image isn't read to find that out

### Requirement: Thumbnails without a small picture
When a remote's server can't make small pictures, or couldn't make this one for a reason that isn't the image's, Brindle SHALL read the whole image for the thumbnail, as before. A small picture that isn't what was asked for SHALL show the image icon.

#### Scenario: A server that doesn't make them
- **WHEN** Brindle connects to a remote whose server doesn't say that it makes small pictures
- **THEN** that remote's thumbnails show as before, each from the whole image

#### Scenario: The host can't start one more program
- **WHEN** the server can't start the program that makes a small picture
- **THEN** the thumbnail is made from the whole image, and the server's log says why

#### Scenario: The host is out of memory
- **WHEN** the system ends the program that makes a small picture because the host's memory ran out
- **THEN** the thumbnail is made from the whole image

#### Scenario: A server that answers with something else
- **WHEN** a remote's server answers with a picture of 4,000 by 4,000 px in place of the small one
- **THEN** the thumbnail is the image icon, and the picture isn't decoded

### Requirement: The Remote Control button
While the session's agent offers Remote Control and the server can change it, an agent zone SHALL show a `Remote` button after the session's options in the prompt input's bottom row: with a dot while it is on, muted without one while it is off or unknown, and with a spinner while it is changing. It SHALL change only when the server reports the state changed. It SHALL NOT be a keyboard stop. Its accessible name SHALL say that it is connected, not connected, or changing, and none of these while it isn't known.

#### Scenario: Connected
- **WHEN** the agent reports Remote Control connected as the session starts
- **THEN** the button shows its dot, and the conversation has no message about it

#### Scenario: Not offered
- **WHEN** the agent offers no Remote Control command
- **THEN** the prompt input's bottom row has no `Remote` button

#### Scenario: Not known
- **WHEN** the agent offers Remote Control and has reported nothing of it
- **THEN** the button is muted, with no dot

### Requirement: Remote Control's menu
A pointer press on the `Remote` button SHALL open a menu anchored to it. While Remote Control is on, the menu SHALL be headed `Remote Control connected` and hold Open Session Link and Copy Session Link when there is a link, and Turn Off. Otherwise it SHALL be headed `Remote Control` and hold Turn On.

#### Scenario: Copy the link
- **WHEN** Remote Control is on with a link and the user chooses Copy Session Link
- **THEN** the clipboard holds that link

#### Scenario: Turned off
- **WHEN** the user chooses Turn Off and the agent confirms it
- **THEN** the button shows a spinner, then is muted with no dot, and the conversation has no new message

#### Scenario: On without a link
- **WHEN** Remote Control is on and the server has no link
- **THEN** the menu holds only Turn Off

### Requirement: When Remote Control can't be changed
While the agent works, Turn On and Turn Off SHALL be disabled and say the agent is working. While the state is changing, a press on the button SHALL open nothing, and a menu open as it starts to change SHALL close, giving the focus back. While a request for a change isn't answered, another SHALL ask nothing. A refused change SHALL show its reason on the window's notice line. Escape and Stop Agent Turn SHALL send the server a stop while the state is changing, as while a turn runs.

#### Scenario: Stopping a change
- **WHEN** Remote Control is changing with no turn running, and the user presses escape in the zone
- **THEN** the server receives a stop, and holding the key sends no other

#### Scenario: The menu is open as it changes
- **WHEN** the user has the menu open from the prompt input, and the server reports the state changing
- **THEN** the menu closes, and what the user types goes to the prompt input

#### Scenario: While the agent works
- **WHEN** a turn runs and the user opens the menu while Remote Control is on with a link
- **THEN** Turn Off is disabled and says the agent is working, and Copy Session Link still works

#### Scenario: Refused
- **WHEN** the server refuses the change
- **THEN** the notice line shows its reason, and the button is as it was

### Requirement: The session link stays out of the dump
The debug dump of an agent zone SHALL say whether Remote Control is on, off, changing, or unknown while its button shows, and SHALL NOT hold the session link of its state.

#### Scenario: Connected with a link
- **WHEN** Remote Control is on with a link and the zone is dumped
- **THEN** the dump has `remote=on`, and nothing of the link

### Requirement: Remote Control in the command palette
The command palette SHALL list Turn Agent Remote Control On while the active agent zone's Remote Control is off or unknown, Turn Agent Remote Control Off while it is on, and Copy Remote Control Link while there is a link, each doing what its menu row does. It SHALL list none of them while the state is changing, or where the zone shows no `Remote` button.

#### Scenario: While it's on
- **WHEN** the active zone's Remote Control is on with a link
- **THEN** the palette lists Turn Agent Remote Control Off and Copy Remote Control Link, and not Turn Agent Remote Control On

#### Scenario: In a terminal zone
- **WHEN** a terminal zone is active
- **THEN** the palette lists none of them

### Requirement: A permission a rule decided
A tool call whose permission rules decided SHALL show no permission row and SHALL NOT mark the zone or its tab as needing attention. The call's line SHALL say, in place of an option's name, that it was allowed or denied, with the name of every rule that took part, or its number and list when it has none, in words that nothing the agent sends can change. A name that several of these rules share SHALL be said once. A denied call SHALL look as one the user rejected.

#### Scenario: Allowed by a named rule
- **WHEN** the rule named `cargo test` allowed the call `cargo test -p app`
- **THEN** the call's line reads `cargo test -p app`, and below it `Allowed by rule "cargo test"`

#### Scenario: Denied by a rule with no name
- **WHEN** the third rule of the profile `Claude`, which has no name, denied a call
- **THEN** the call's line says `Denied by rule 3 (Claude)`, with the look of a rejected call

#### Scenario: Asked again
- **WHEN** the rule named `tests` allowed a call, and a second request for the call is cancelled
- **THEN** the call's line says `Allowed by rule "tests"` and `Cancelled`

#### Scenario: Several rules
- **WHEN** the rules `tests` and `git reads` allowed the parts of a call
- **THEN** the call's line says `Allowed by rules "tests" and "git reads"`

### Requirement: The rules button
While its session's rules hold at least one rule, an agent zone SHALL show a `Rules` button in its prompt input after the session's options, with a dot while the rules decide, and muted, reading `Rules paused` or `Rules off`, while they are paused or can't be used. Its menu SHALL say how many rules of each kind there are, or why they can't be used, and SHALL offer to open the config.

#### Scenario: Active
- **WHEN** a session has four `allow` rules, one `ask`, and two `deny`
- **THEN** its zone shows `Rules` with the dot, and its menu is headed `4 allow, 1 ask, 2 deny`

#### Scenario: No rules
- **WHEN** the config has no rule for the zone's profile and none for every profile
- **THEN** the zone shows no `Rules` button

#### Scenario: A list with an error
- **WHEN** the global list has a rule that can't be read
- **THEN** the button reads `Rules off`, and its menu says that the global list has an error, so nothing is allowed

#### Scenario: An older server
- **WHEN** the config has rules, and the zone's session runs on a server that doesn't take them
- **THEN** the button reads `Rules off`, and its menu says so

### Requirement: Pausing the rules from a zone
The `Rules` menu and the command palette SHALL offer to pause the rules of the conversation while they are active, and to resume them while they are paused. The button SHALL show what the server reports, never what was pressed.

#### Scenario: Paused
- **WHEN** the user chooses Pause Rules, and the agent then asks for something a rule allows
- **THEN** the button reads `Rules paused`, and the request is shown and waits

#### Scenario: After opening it again
- **WHEN** the user pauses the rules, closes the zone so that its session is detached, and opens the session again
- **THEN** the button reads `Rules paused`

### Requirement: Always allow in Brindle
A pending permission row SHALL offer `Yes, and always allow in Brindle` as an option of its own after the agent's own options, on a server that takes rules, with the look of an option that allows. It SHALL open the rule editor and answer nothing by itself. The editor SHALL open with suggestions made from the request, the narrowest first, none of them chosen, and an empty filter.

#### Scenario: A command
- **WHEN** a request to run `cargo test -p app` waits, and the user chooses `Yes, and always allow in Brindle`
- **THEN** the editor offers this exact command in this directory, and `cargo test` with any arguments but long options and paths, neither is chosen, its filter is empty, saving is disabled, and the request still waits

### Requirement: Only its own option saves a rule
Choosing one of the agent's own options SHALL neither open the rule editor nor save a rule. Cancelling the editor SHALL save nothing and answer nothing.

#### Scenario: Rejected
- **WHEN** a request waits, and the user chooses the agent's `No`
- **THEN** the request is rejected, no editor opens, and no rule is saved

#### Scenario: The editor cancelled
- **WHEN** the user chooses `Yes, and always allow in Brindle`, and then cancels the editor
- **THEN** no rule is saved, and the request still waits with all its options

### Requirement: Any arguments are offered only where none does harm
A suggestion SHALL allow a command with other arguments than the request's only when no argument that it allows can name a program to run or a file to write. For any other command, the exact one SHALL be offered only.

#### Scenario: A program that takes another as an argument
- **WHEN** the request is to run `python build.py`, `make`, `go test ./...`, `npm test`, or `git status`
- **THEN** the editor offers the exact command only

#### Scenario: Another project's manifest
- **WHEN** the user saved the suggestion for `cargo test` with other arguments, and the agent asks to run `cargo test --config x.toml`, `cargo test -qm ../x/Cargo.toml`, or `cargo test -- --logfile x`
- **THEN** the request waits for the user

### Requirement: A suggestion hides nothing
A suggestion's filter SHALL show every character of the request that it holds. One that shows nothing, or that changes the order of the text after it, SHALL be written by its number, and where that can't be, the suggestion SHALL be left out.

#### Scenario: A command with a character that turns the text round
- **WHEN** the request's command holds U+202E
- **THEN** the filter offered for it shows `\u202e` there, and allows that command

### Requirement: A suggestion allows no more than its label says
What the agent picks for a request, and a suggestion doesn't pin, SHALL be in the suggestion's label. A suggestion for an exact command SHALL allow it in that directory only, and one for a relative path in the session's directory only.

#### Scenario: The same command elsewhere
- **WHEN** the user saved this exact command for `./build.sh` in `/w`, and the agent then asks to run `./build.sh` in `/tmp/x`, or a session in `/w2` asks to run it
- **THEN** the request waits for the user

#### Scenario: A page fetched
- **WHEN** the user saved this exact URL, and the agent asks to send something to it
- **THEN** the request waits for the user

### Requirement: Always allow is off when no rule fits
`Yes, and always allow in Brindle` SHALL be disabled, and say why, for a request that no rule may allow and for one that Brindle has nothing to suggest for.

#### Scenario: A request that can't be read whole
- **WHEN** a request's raw input names its command as a list of arguments
- **THEN** `Yes, and always allow in Brindle` is disabled, and says that Brindle can't read all of the request

### Requirement: The rule editor
The rule editor SHALL show the rule's name, its filter in the code font, and the list it is saved in: the zone's profile, or every agent. As the user types, it SHALL say whether the filter matches the request it was opened from. A filter that can't be read SHALL show where and why, and SHALL NOT be saved. A filter that allows more than it seems to, or that reads words the agent chose, SHALL show a warning and MAY be saved.

#### Scenario: The server restarted meanwhile
- **WHEN** the terminal server's core restarted while the request waited, and the user opens the editor
- **THEN** it says that the request can't be read again, offers no suggestion, and a filter that is typed can be saved

#### Scenario: A suggestion chosen
- **WHEN** the user chooses `ls` with any arguments
- **THEN** the filter is `runs("ls")`, and saving is enabled

#### Scenario: A filter that only the server refuses
- **WHEN** the user types a filter that Brindle can read, and the session's server says that it can't
- **THEN** the editor shows the server's reason, and doesn't say whether the filter matches

#### Scenario: A filter typed without a choice
- **WHEN** no suggestion is chosen, and the user types `.kind == "execute"`
- **THEN** saving is enabled, and no suggestion is marked as chosen

#### Scenario: A suggestion changed
- **WHEN** the user chooses a suggestion and then changes the filter, and then empties it
- **THEN** no suggestion is marked as chosen from the first change on, and saving is disabled once the filter is empty

#### Scenario: It doesn't match
- **WHEN** the editor was opened from a request to run `cargo test`, and the user changes the filter to `runs("cargo build")`
- **THEN** the editor says that the filter doesn't match this request

#### Scenario: A word rules don't have
- **WHEN** the user types `def f: f; f`
- **THEN** the editor says that `def` isn't something a rule can use, and saving is disabled

#### Scenario: A loose filter
- **WHEN** the user types `.command | startswith("cargo test")`
- **THEN** the editor warns that it reads only the start of the command, and names `runs`

### Requirement: The rule editor links to the rule language
The rule editor SHALL show a link by the filter to the document of the rule language and the fields of a request, in Brindle's repository on GitHub. Opening it SHALL keep the editor open with what it holds, and answer nothing.

#### Scenario: Looking up a field
- **WHEN** the user has typed `.kind ==` and opens the link
- **THEN** the document opens in the browser, the editor still holds `.kind ==`, and the request still waits

### Requirement: The rule editor saves only what the user chose
Saving SHALL be disabled until the filter holds one that can be read, whether the user chose a suggestion or typed it. Choosing a suggestion SHALL put its text in the filter, in place of what is there. A suggestion SHALL be marked as chosen only while the filter is its text.

#### Scenario: Nothing chosen
- **WHEN** the editor opens and the user presses Enter in the name
- **THEN** nothing is written or answered, and the editor stays open

### Requirement: Enter in the filter never saves
Enter in the filter SHALL add a line, as in any text area, and SHALL NOT save or answer. Saving SHALL take the button, or Enter in the name.

#### Scenario: Going on to a second line
- **WHEN** the user has typed `.kind == "execute"` in the filter and presses Enter
- **THEN** the filter has a new line, no rule is written, the request still waits, and the editor stays open

### Requirement: The rule's name starts as what the request is about
The editor SHALL open with the name filled in as the request's command as rules see it, else the path of the file it names, written as the request's row writes it, on one line, and cut to 80 characters. It SHALL NOT take the request's title. With neither, the name SHALL be empty. The filled-in name SHALL be there only while the filter is empty or a chosen suggestion, and a name that the user typed or emptied SHALL stay.

#### Scenario: A command
- **WHEN** the editor opens on a request to run `cargo test`
- **THEN** its name is `cargo test`, which the user can change or empty

#### Scenario: Codex on Windows
- **WHEN** the editor opens on Codex's request to run `Get-Content notes.txt` in its PowerShell wrapper
- **THEN** its name is `Get-Content notes.txt`, and the request's row shows the text that Codex sent

#### Scenario: Neither a command nor a file
- **WHEN** the editor opens on a request that names no command and no file
- **THEN** its name is empty

#### Scenario: A suggestion chosen
- **WHEN** the editor opens on a request to run `cargo test`, and the user chooses a suggestion
- **THEN** its name is still `cargo test`

#### Scenario: A filter written by hand
- **WHEN** the editor opens on a request to run `cargo test`, and the user types `.kind == "execute"` as the filter and saves it
- **THEN** the name is empty, and a call that the rule allows later is said to be allowed by the rule's number

#### Scenario: A typed name
- **WHEN** the user types the name `mine` and then changes the filter by hand
- **THEN** the name is still `mine`

### Requirement: Saving a rule from a request
Saving SHALL write the rule at the end of the chosen list in the config file, and then answer the request it was opened from with its `allow_once` option, as the user's own choice. The button SHALL say both. When the request no longer waits, saving SHALL only write the rule, and the button SHALL say that. When the rule can't be written, the editor SHALL stay open and say why, and nothing SHALL be answered.

#### Scenario: Saved and allowed
- **WHEN** the user saves `runs("cargo test")` for the profile `Claude`, opened from a request to run `cargo test`
- **THEN** the config's `Claude` profile has the rule, the request is answered with its `allow_once` option and the line says that option's name, and the next request to run `cargo test` is decided by the rule

#### Scenario: The config can't be written
- **WHEN** the config file has a syntax error, and the user saves a rule
- **THEN** the editor shows the error, the file is unchanged, and the request still waits

#### Scenario: Answered meanwhile
- **WHEN** the turn is stopped while the editor is open
- **THEN** its button reads `Save`, and saving answers nothing

#### Scenario: Another conversation shown by then
- **WHEN** the user saves from a request of the main conversation, and a subagent's conversation with a request of the same number is shown before the answer goes
- **THEN** the main conversation's request is answered, and the subagent's still waits

#### Scenario: The config can't be read as the editor opens
- **WHEN** the config file has a syntax error as the editor opens, and is put right before the rule is saved
- **THEN** the rule is in the profile's list, which the editor showed chosen

#### Scenario: The link is down
- **WHEN** the link to the session's server is down as the user saves
- **THEN** the rule is written, the request isn't answered, and the notice line says so

### Requirement: A chosen file's name stays in the text
Choosing a mentioned file SHALL write the `@` word out as `@` and the file's name, without its directory, with one space after it and the cursor past that space. An `@` word that is the name of an attached link SHALL show no list, unless the text holds more such words than there are links of that name. Removing the attachment SHALL leave the text unchanged.

#### Scenario: In the middle of a sentence
- **WHEN** the text is `fix @ma now` with the cursor after `@ma`, and the user chooses `src/main.rs`
- **THEN** the text is `fix @main.rs now`, with the cursor before `now`

#### Scenario: Back on the word
- **WHEN** a chosen file's text is `look at @main.rs `, and the user deletes the last space and presses enter
- **THEN** no list shows, and the prompt is sent with one link to `src/main.rs`

#### Scenario: Another file of the same name
- **WHEN** `src/a/mod.rs` was chosen, and the user types `@mod.rs` once more
- **THEN** the list shows the files that match `mod.rs`

### Requirement: The rule editor's suggestions for a joined command
For a joined command the editor SHALL offer a rule for its whole text first. It SHALL then offer one rule for all the parts that need one, only when each of them is a command that Brindle suggests with its arguments open, and with the same limits on the arguments. Its label SHALL name each of these commands. Each suggestion SHALL allow the request by itself.

#### Scenario: Two commands that are suggested
- **WHEN** the editor opens on a request to run `cargo build && cargo test 2>&1 | tail -20`
- **THEN** it offers the exact command, and then a rule with `runs("cargo build")` or `runs("cargo test")` that takes no long options and no paths, and its label names both

#### Scenario: One that isn't
- **WHEN** the editor opens on a request to run `cargo test && git push`
- **THEN** it offers the exact command alone

#### Scenario: A change to another directory
- **WHEN** the editor opens on a request to run `cd /etc && ls`
- **THEN** it offers the exact command alone

### Requirement: A rule's words stand below the call's title
The words that say which rules decided a call SHALL always stand on a line of their own below its title, from the title's left edge, whatever the zone's width and however many the rules. They SHALL wrap over as many lines as they need, and SHALL never be cut. The title SHALL still be cut with an ellipsis, and the icon, the chevron, and a summary such as `exit 0` SHALL stay on its line.

#### Scenario: A wide zone
- **WHEN** one rule named `tests` allowed a call that ended with `exit 0`, in a zone 1,200 pixels wide
- **THEN** `exit 0` stands beside the title, and `Allowed by rule "tests"` on the line below, from the title's left edge

#### Scenario: A narrow zone
- **WHEN** five rules with names of 80 characters allowed the parts of a call, in a zone 300 pixels wide
- **THEN** all five names can be read whole, over several lines, within the zone

### Requirement: A rule's words on a request without its call
A request that rules decided and whose call isn't in the conversation SHALL show the rules' words as a call's line does: on a line of their own below its title, wrapped and never cut.

#### Scenario: A request without its call
- **WHEN** the rule named `tests` allowed a request whose call isn't in the conversation
- **THEN** the request's line shows its title, and `Allowed by rule "tests"` on the line below, from the title's left edge
