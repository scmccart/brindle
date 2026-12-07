## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: A launch's first prompt
A tab opened by `brindle agent … -p PROMPT` SHALL hand PROMPT to the terminal server as the zone's first prompt once its session is set up, whether or not the agent is ready, and SHALL send it only once; the server queues it until the agent is ready (see `agent-sessions`' "Prompts while the agent starts"), and the queue row SHALL show it as queued meanwhile. When the session is never set up (the agent session can't start, is lost, or Brindle can't show it), PROMPT SHALL be left in the prompt input as a draft, unsent. When the agent needs a login before it is ready, PROMPT SHALL stay queued and SHALL be sent once the agent is ready after a login in that zone. When the agent fails or exits before it is ready, the queue row SHALL show PROMPT as not sent. A prompt not yet handed to the server when Brindle quits SHALL be dropped; one the server has queued SHALL be sent when the agent is ready, whether or not Brindle is attached, and restoring or attaching the session SHALL NOT send it again.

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
- **THEN** the zone says the agent needs a login, and the queue row shows `hi` as queued, unsent

#### Scenario: Sent after a login
- **WHEN** the user runs `brindle agent Agent -p hi`, the agent needs a login, and the user logs in with one of its methods
- **THEN** `hi` shows as queued in the queue row while the login runs, and once the agent is ready the conversation shows the user message `hi`, the row is gone, and the agent receives `hi` once

#### Scenario: Login cancelled, then done
- **WHEN** the user runs `brindle agent Agent -p hi`, cancels a first login, and completes a second
- **THEN** the agent receives `hi` once, after the second login

### Requirement: The prompt input
An agent zone SHALL have a multi-line prompt input under the conversation, taking typing from the moment the zone opens. Enter SHALL send its text, and shift-enter SHALL add a line. A sent prompt SHALL leave the input empty once the server accepts it; a refused one SHALL stay in the input, with the reason shown beside it. Blank text SHALL NOT be sent. Enter before the zone's session is set up SHALL keep the text in the input, as on its way with no reason shown, and SHALL send it once the session is set up, with no second enter.

#### Scenario: Send
- **WHEN** the agent is ready, the user types `hi` and presses enter
- **THEN** the input is empty, and the conversation shows the user message `hi`

#### Scenario: Two lines
- **WHEN** the user types `one`, presses shift-enter, types `two` and presses enter
- **THEN** the conversation shows one user message of two lines, `one` and `two`

#### Scenario: Refused prompt
- **WHEN** the user sends a prompt the server refuses
- **THEN** the text stays in the input, and the reason is shown beside it

#### Scenario: Enter as an attached zone shows ready
- **WHEN** an attached zone's replay shows the agent ready before Brindle has finished setting up the session, and the user types `hi` and presses enter
- **THEN** `hi` stays in the input as on its way with no reason shown, and once the session is set up `hi` is sent without another enter, the input is empty, and the agent receives it once

### Requirement: The prompt's reason line fits its zone
An agent zone's reason (why the prompt is disabled, such as `the agent needs a login`) SHALL show in the prompt input's top addon, above the text and at full opacity, before the reason's buttons, and SHALL wrap at the zone's width, in a zone of any width the tab allows and from the first frame after a split; the reason's buttons SHALL go to a line of their own when they don't fit beside it. A zone that is connecting or whose agent is starting SHALL show no reason, as its input takes a prompt.

#### Scenario: Connecting after a split
- **WHEN** an agent zone is split and the new agent zone is connecting to the terminal server
- **THEN** its prompt input shows no reason, takes typing, and nothing in it reads one letter or one word per line

#### Scenario: A reason after a split
- **WHEN** an agent zone is split and the new agent zone shows `the agent can't be used` in its prompt input's top addon
- **THEN** the text reads across the zone on as few lines as the zone's width allows, not one letter or one word per line

### Requirement: A queue of one prompt
A prompt sent during a turn, or while the agent starts, SHALL wait in the session's queue slot, shown in a row above the prompt input as queued, with a remove button. It SHALL be sent when the turn ends normally (stop reason `end_turn`), or once the starting agent is ready. While a turn runs or the agent starts and the slot holds a prompt, enter SHALL keep the input's text, with the reason beside it. Nothing from the slot SHALL ever go into the prompt input.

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

### Requirement: Motion only while an agent works
Spinners and shimmering text SHALL advance in steps, at most 10 a second, from one clock for the whole window. The clock SHALL run only while some agent zone of the window is working, starting, or loading earlier messages, and SHALL NOT wake or redraw the window when none is.

#### Scenario: Stops at the end of the turn
- **WHEN** the only working agent zone's turn ends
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
