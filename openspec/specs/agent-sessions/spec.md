# agent-sessions Specification

## Purpose
The terminal server hosts ACP agents (Agent Client Protocol) as agent sessions: it runs the agent, acts as its ACP client, keeps its conversation as a transcript log across clients, core restarts and upgrades, and serves that log to clients on client protocol 4.

## Requirements

### Requirement: Agent sessions run on plain pipes
A client on protocol 4 SHALL be able to start an agent session with a command, arguments, working directory, environment, close policy and profile name. The server SHALL run the command under a holder, connected by plain pipes for its standard input, output and error and with no terminal, with exactly that environment. It SHALL report the session's id, the agent's pid and the session's key, or the reason the agent could not be started.

#### Scenario: No terminal
- **WHEN** a client starts an agent session on Linux
- **THEN** the agent's process has no controlling terminal, and its parent is a holder

#### Scenario: Bytes pass unchanged
- **WHEN** an agent writes a message whose text holds a tab, `\r\n` inside a JSON string and multibyte UTF-8
- **THEN** the transcript entry made from it holds exactly that text

#### Scenario: No pseudoconsole on Windows
- **WHEN** a client starts an agent session on Windows
- **THEN** the agent runs as a child of the holder with no pseudoconsole and no console window

#### Scenario: Agent cannot start
- **WHEN** a client starts an agent session whose command does not exist
- **THEN** the server replies with an error naming the program and the OS error, and no session is listed

#### Scenario: Batch file named bare on Windows
- **WHEN** a client starts an agent session on Windows with command `npx`, and `npx.cmd` is on `PATH`
- **THEN** the server replies with an error saying `npx` is a batch file and showing the `cmd /c npx …` form to use, and no session is listed

#### Scenario: Empty command
- **WHEN** a client starts an agent session with no command
- **THEN** the server refuses it with an error saying an agent session needs a command, and starts nothing

### Requirement: The server is the agent's ACP client
On starting an agent process the server SHALL send `initialize` asking for ACP protocol version 1, offering no file system methods, offering the terminal methods only when the session was started with terminals allowed, and giving its name and version. For each agent session on that process it SHALL then send `session/new` with the working directory as an absolute path and no MCP servers but Brindle's own. A session SHALL be ready for prompts once its `session/new` succeeds.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent, without allowing terminals or Brindle's tools
- **THEN** the agent receives `initialize` with `protocolVersion` 1, no `fs` and no `terminal` capability, and then `session/new` with the absolute working directory and an empty `mcpServers`

#### Scenario: Initialize offering terminals
- **WHEN** a client starts an agent session running the fake ACP agent with terminals allowed
- **THEN** the agent receives `initialize` with `clientCapabilities.terminal` true and no `fs` capability

#### Scenario: Home-relative directory
- **WHEN** a client starts an agent session with working directory `~/src` and `HOME=/home/u` in its environment
- **THEN** the agent receives `session/new` with `cwd` `/home/u/src`

### Requirement: An agent that doesn't speak ACP version 1 is closed with the reason
When the agent rejects `initialize` (`-32022` or another error) or answers with a protocol version other than 1, the server SHALL record the agent as failed with a message naming the agent's versions and the server's 1 (or the agent's error), send nothing more, and hang it up. That failed state SHALL be the last agent state the client receives: the agent's exit SHALL NOT replace it, and the session's exit follows.

#### Scenario: Agent refuses version 1
- **WHEN** the agent answers `initialize` with error `-32022` and data `{"requested":1,"supported":[2]}`
- **THEN** the client receives the agent's state as failed with a message saying the agent supports ACP version 2 and the server speaks 1, then the session's exit, and no exit status replaces that state

#### Scenario: Agent answers another version
- **WHEN** the agent answers `initialize` successfully with protocol version 2
- **THEN** the client receives the agent's state as failed with a message saying the agent speaks ACP version 2 and the server speaks 1, the agent receives no `session/new`, and the session ends once the agent has exited

### Requirement: The server answers the agent's requests
The server SHALL answer every request the agent sends. A request for a method the server did not offer (file system, terminal when not offered, or any other) SHALL get JSON-RPC error `-32601`. A notification the server does not know SHALL be ignored. A permission request SHALL be answered only as "Permission requests wait for the client's choice" says, a terminal request as the requirements on an agent's commands say, and an elicitation request as the requirements on form elicitations say. Each request SHALL be answered once, even when the core restarts or is upgraded between reading the request and the agent's next message.

#### Scenario: File read refused
- **WHEN** the agent sends `fs/read_text_file`
- **THEN** it receives error `-32601` for that request id, and the session carries on

#### Scenario: Terminal refused when not offered
- **WHEN** the agent of a session started without terminals allowed sends `terminal/create`
- **THEN** it receives error `-32601` for that request id, nothing is run, and the session carries on

#### Scenario: Unknown notification
- **WHEN** the agent sends a notification `_vendor/ping`
- **THEN** nothing is added to the transcript and the session carries on

#### Scenario: Refused request across a core restart
- **WHEN** the agent sends `fs/read_text_file` with id 7, and the core is killed with SIGKILL right after it answers, before anything else happens in the session
- **THEN** after a new core adopts the session, the agent has received exactly one answer for id 7, error `-32601`

#### Scenario: A form is not refused
- **WHEN** the agent sends `elicitation/create` in form mode for its session
- **THEN** it receives no error, and the request waits as a question in the log

### Requirement: The transcript log
The server SHALL keep each agent session's conversation as a log of entries, whether or not a client is attached: user messages, agent messages, thoughts, tool calls, permission requests with their outcome, questions (form elicitations) with their outcome, and notices, each with an id that stays the same for the session's life, plus the turn state, the agent's own turn and the agent's state. A message's chunks SHALL merge into one entry, and a tool call's updates SHALL change its entry.

#### Scenario: Chunks merge
- **WHEN** the agent sends three `agent_message_chunk` updates `Hel`, `lo` and `!` in one turn
- **THEN** the log holds one agent message entry with text `Hello!`

#### Scenario: Tool call updated by id
- **WHEN** the agent sends `tool_call` with id `call_1` and status `pending`, then `tool_call_update` for `call_1` with status `completed`
- **THEN** the log holds one tool call entry for `call_1`, with its title and status `completed`

#### Scenario: Unknown update kind
- **WHEN** the agent sends a `session/update` with an update kind the server does not know, then an agent message chunk
- **THEN** the unknown update changes nothing, and the chunk is added as usual

#### Scenario: A question in the log
- **WHEN** the agent sends a form elicitation asking `Which database?` and the client answers it
- **THEN** the log holds one question entry with the form and the values the client sent

### Requirement: Prompts
A client attached to a ready agent session SHALL be able to send a prompt of plain text. The server SHALL add it to the log as a user message, send it to the agent as `session/prompt`, and mark the turn working. When the agent answers the prompt, the turn SHALL end with the agent's stop reason, or as failed with the agent's error message.

#### Scenario: A turn
- **WHEN** a client sends the prompt `hi` and the agent streams `hello` and answers with stop reason `end_turn`
- **THEN** the client receives a user message `hi`, an agent message `hello`, and the turn's end with `end_turn`, in that order

#### Scenario: Prompt error
- **WHEN** the agent answers a prompt with a JSON-RPC error whose message is `rate limited`
- **THEN** the turn ends as failed, and the transcript shows `rate limited`

### Requirement: A queue of one prompt
A prompt sent during a turn SHALL wait in the session's queue slot, and attached clients SHALL be told. Unless a client asks for it now (see "A waiting prompt can be sent now"), only when the turn ends with stop reason `end_turn` and the agent ready SHALL the server send it as the next turn. While the slot holds a prompt and a turn runs, a further prompt SHALL be refused with an error saying a prompt is already queued. A prompt over 256 KiB of UTF-8 SHALL be refused with an error saying why.

#### Scenario: Prompt during a turn
- **WHEN** a client sends a second prompt while the first turn is running, and the first turn ends with `end_turn`
- **THEN** the client is told the second prompt is waiting, the agent receives it only after answering the first, and the client is then told the slot is empty and sees it as a user message

#### Scenario: Third prompt
- **WHEN** a client sends a third prompt while a turn is running and a prompt is waiting
- **THEN** it gets an error saying a prompt is already queued, and the waiting prompt and the agent are unchanged

#### Scenario: Prompt before ready
- **WHEN** a client sends a prompt before the agent has answered `initialize`, and the agent then answers `initialize` and `session/new`
- **THEN** the client is told the prompt is waiting, the agent receives `session/prompt` only after answering `session/new`, and the client is then told the slot is empty and sees it as a user message

#### Scenario: Oversized prompt
- **WHEN** a client sends a prompt of 300 KiB
- **THEN** it gets an error naming the 256 KiB limit, and nothing is added to the log or queued

### Requirement: A prompt that isn't sent is held
When the turn a prompt waits for, not being sent now, ends any other way than `end_turn` (cancelled, failed, or another stop reason), when the agent stops being ready or its start ends before it is ready, or when a restart loses the turn's end, the server SHALL keep the prompt in the slot as held, with the reason, and tell attached clients. It SHALL NOT send a held prompt on its own. A held prompt SHALL be in every replay and SHALL survive detaches, core restarts and upgrades.

#### Scenario: A failed turn holds it
- **WHEN** a prompt is waiting and the agent answers the running prompt with a JSON-RPC error
- **THEN** the client is told the prompt is held because the turn failed, with its text, and the agent never receives it

#### Scenario: Another stop reason holds it
- **WHEN** a prompt is waiting and the turn ends with stop reason `max_tokens`
- **THEN** the prompt is held with that stop reason, and the agent receives nothing more

#### Scenario: Held while detached
- **WHEN** a client detaches mid-turn with a prompt waiting, the turn fails, and a client attaches the session later
- **THEN** the replay shows the prompt held with its text, and the agent never received it

#### Scenario: Agent stops with a prompt waiting
- **WHEN** a prompt is waiting and the agent exits before its turn ends
- **THEN** the client is told the prompt is held because the agent stopped, then the agent's exit

#### Scenario: A start that ends with a prompt waiting
- **WHEN** a prompt is waiting while the agent starts, and the agent exits before answering `session/new`
- **THEN** the client is told the prompt is held because the agent stopped, then the agent's exit, and the agent never receives it

### Requirement: A held prompt is sent again or discarded by the client
A client attached to an agent session SHALL be able to send a held prompt again: with no turn running and the agent ready it is sent as a new turn, while a turn runs it waits again, and while the agent isn't ready the request is refused. Sent again while the turn is being cancelled, it SHALL be sent once that turn ends in any way with the agent ready, and that end SHALL NOT hold it again. A client SHALL be able to discard a waiting or held prompt, which empties the slot. Either request with no fitting prompt in the slot SHALL be refused with an error. A new prompt with no turn running SHALL be sent and leave a held prompt held.

#### Scenario: Sent again when idle
- **WHEN** a prompt is held, no turn is running, and the client sends it again
- **THEN** the slot is empty, the agent receives the prompt, and the client sees it as a user message

#### Scenario: Sent again during a turn
- **WHEN** a prompt is held, the client starts a new turn with another prompt, then sends the held one again
- **THEN** the held prompt waits, and the agent receives it after the new turn ends with `end_turn`

#### Scenario: Sent again while the turn is stopping
- **WHEN** a cancel holds the waiting prompt, the client sends it again before the agent has answered the running prompt, and that turn then ends with stop reason `cancelled`
- **THEN** the agent receives the held prompt once, after the turn's end, and it isn't held again

#### Scenario: Discarded
- **WHEN** a client discards a waiting prompt, and the turn then ends with `end_turn`
- **THEN** the client is told the slot is empty, and the agent never receives the prompt

#### Scenario: Nothing to discard or send again
- **WHEN** a client asks to discard or send again with an empty slot
- **THEN** it gets an error saying nothing is queued, or that no prompt is held

### Requirement: Cancelling a turn
A client attached to an agent session SHALL be able to cancel the running turn. The server SHALL first hold a waiting prompt, but not one being sent, then send `session/cancel`, answer each pending permission request with the `cancelled` outcome and record it, and end the turn when the agent answers the prompt. While the agent logs in, a cancel SHALL cancel the login instead. With no turn, agent's own turn, login, or steer, it SHALL do nothing.

#### Scenario: Cancel while waiting for permission
- **WHEN** a turn is waiting on a permission request and the client cancels
- **THEN** the agent receives `session/cancel` and the `cancelled` outcome for that request, and the turn ends with stop reason `cancelled` once the agent answers

#### Scenario: Cancel holds the waiting prompt
- **WHEN** a turn is running with a prompt waiting, and the client cancels
- **THEN** the client is told the prompt is held because the turn was cancelled, with its text, before the turn ends, and the agent never receives it

#### Scenario: Cancel while logging in
- **WHEN** the agent is logging in and the client cancels
- **THEN** the agent receives `$/cancel_request` and no `session/cancel`, and the agent state is "login required"

### Requirement: Transcript event forms are fixed for each protocol version
On a connection that negotiated client protocol 4, the server SHALL send only the transcript event kinds and enumerated values of protocol 4 as first released; once a release has shipped protocol 4, a new kind or value SHALL come with a new client protocol version. Within protocol 4 an event MAY gain optional fields, which a protocol 4 client SHALL be able to ignore.

#### Scenario: Every event decodes
- **WHEN** a protocol 4 client decodes every transcript event of an agent session's turn, queue, permission, cancel, login, trim and exit
- **THEN** each decodes as one of protocol 4's event forms

#### Scenario: An unknown field is ignored
- **WHEN** a protocol 4 client decodes a protocol 4 event that carries an extra field it doesn't know
- **THEN** it decodes to the same event as without the field

#### Scenario: A login demand without methods
- **WHEN** a protocol 4 client decodes the "login required" agent state with a message and no methods
- **THEN** its encoding is the same as before login methods existed

#### Scenario: A conversation without a title
- **WHEN** a protocol 4 client decodes a conversation event the agent gave no title
- **THEN** its encoding is the same as before conversation titles existed

#### Scenario: A tool call without content
- **WHEN** a protocol 4 client decodes a tool call entry with no content, locations, raw input or raw result
- **THEN** its encoding is the same as before tool call content existed

#### Scenario: Tool content decodes
- **WHEN** a protocol 4 client decodes every transcript event of a turn whose tool calls hold text, a file change and command output
- **THEN** each decodes as one of protocol 4's event forms

### Requirement: Permission requests wait for the client's choice
A permission request from the agent SHALL be added to the log with its options and mark the turn blocked. The server SHALL answer it only with the option an attached client chose, or `cancelled` on a cancel, never on its own, except a request for Brindle's own tool and a request that a permission rule of the user's decides. With no client attached it SHALL wait, however long. An answer to a request already answered, or naming an option the request does not offer, SHALL be refused with an error.

#### Scenario: Allowed by the client
- **WHEN** the agent asks permission with options `allow-once` and `reject-once`, and the attached client chooses `allow-once`
- **THEN** the agent receives outcome `selected` with option `allow-once`, the entry records it, and the turn is working again

#### Scenario: No client attached
- **WHEN** the agent asks permission in a detached session, no rule decides it, and no client attaches for a minute
- **THEN** the agent has received no answer, and the session is listed as blocked

#### Scenario: Answered after attaching
- **WHEN** a client attaches a session whose agent is waiting on a permission request, and chooses `reject-once`
- **THEN** the replay showed the pending request, and the agent receives outcome `selected` with option `reject-once`

#### Scenario: Answered twice
- **WHEN** a client answers a permission request that was already answered
- **THEN** it gets an error naming the request, and the agent receives nothing more

#### Scenario: Too many options
- **WHEN** the agent asks permission with 20 options, each named with 64 KiB of text
- **THEN** the attached client is shown the request with its first 16 options, each name cut at 4 KiB, the log says 4 options were left out, and choosing one sends the agent that option's id

#### Scenario: An option id too long to send back
- **WHEN** the agent asks permission with options `allow-once` and a second option whose id is 2 KiB
- **THEN** the request is shown with `allow-once` only, and the log says one option was left out

#### Scenario: Pending at a restart for a login
- **WHEN** a permission request waits as entry 7, the agent then answers the turn's prompt with `-32000`, and the client restarts the agent after a terminal login
- **THEN** entry 7 is recorded as cancelled before the agent is shown starting, the new agent receives no answer to it, and a client attaching afterwards gets a replay that starts at the newest page, not at entry 7

#### Scenario: Pending at a handling fault
- **WHEN** a permission request waits and the session's ACP handling fails
- **THEN** the request is recorded as cancelled, and the agent, which still runs, receives outcome `cancelled` for it

### Requirement: Attach replays the transcript
A client on protocol 4 SHALL be able to attach a detached agent session. Before any live event the server SHALL send a delimited replay of a page of the log, the queue slot, the conversation, the turn state and the agent's state as transcript events. The page SHALL hold the newest whole entries up to the page budget (256 KiB of encoded entries, or less when the client's `ATTACH` asks for less), and always at least the newest entry, every entry from the oldest permission request still waiting for an answer, and every entry from the tool call each such request names. When older entries exist, the replay SHALL say from which entry the page starts and how many entries before it can be fetched. After the replay the client's copy SHALL equal the server's log from the page's first entry on, tool call content included. Attaching follows the ownership and close policy rules of terminal sessions.

#### Scenario: Replay after a turn
- **WHEN** a session finished a turn while detached, and a client attaches it
- **THEN** the replay holds the user message, the agent message and the turn's end, and folding it gives the server's log

#### Scenario: Live after replay
- **WHEN** a client attaches a session in the middle of a turn
- **THEN** it receives the replay, then the turn's later chunks as live events, and none twice

#### Scenario: Attaching again replays from the start
- **WHEN** a client detaches an agent session after receiving part of a turn, and attaches it again
- **THEN** the new replay holds the newest page of the log, whatever the client had received or fetched before

#### Scenario: A long conversation sends a page
- **WHEN** a client attaches a session whose log holds 4 MiB of entries
- **THEN** the replay holds the newest entries up to 256 KiB, says that the entries before its first one can be fetched and how many there are, and ends with the slot, the conversation, the turn and the agent's state

#### Scenario: A smaller budget
- **WHEN** a client attaches a long session asking for a 16 KiB page
- **THEN** the replay holds the newest entries up to 16 KiB, and at least the newest entry

#### Scenario: An entry larger than the page
- **WHEN** a client attaches a session whose newest entry is a 1 MiB agent message
- **THEN** the replay holds that whole entry, and no older one

#### Scenario: A waiting permission is always in the page
- **WHEN** a client attaches a session waiting on a permission request that has 2 MiB of entries after it
- **THEN** the replay starts at or before the permission request's entry, and the client can answer it

#### Scenario: A waiting permission's tool call is in the page
- **WHEN** a client attaches a session waiting on a permission request for tool call `call_1`, whose entry holds a file change and has 2 MiB of entries between it and the request
- **THEN** the replay starts at or before `call_1`'s entry, and holds its file change

#### Scenario: A titled conversation's page
- **WHEN** a client attaches a long session whose agent titled its conversation `Hello.txt file creation` near its start
- **THEN** the replay holds the conversation with that title, however few of the entries the page holds

### Requirement: Agent sessions keep their client's layout
An agent session SHALL keep a layout as a terminal session does: given with `DETACH`, or with `SET_LAYOUT` while its client has it attached, kept across core restarts and upgrades and when the client's connection ends, listed while it is detached, dropped on attach, and never over 64 KiB.

#### Scenario: Split agent tab detached
- **WHEN** a client detaches two agent sessions, each with a layout naming both sessions' keys
- **THEN** listing sessions reports each agent session with that layout

#### Scenario: Layout set while attached survives a core restart
- **WHEN** a client on protocol 4 sets an attached agent session's layout, is killed with SIGKILL, and the core is killed and replaced
- **THEN** listing sessions from the new core reports that layout for the agent session

### Requirement: How agent sessions are listed
The session list SHALL report an agent session's working directory as the absolute directory its `session/new` was given, and its size as 0 columns by 0 rows. The server SHALL ignore the size in an `ATTACH` of an agent session, and SHALL refuse a resize of one with an error naming the session, changing nothing.

#### Scenario: Directory listed absolute
- **WHEN** a client starts an agent session with working directory `~/src` and `HOME=/home/u`, and lists sessions
- **THEN** the agent session's directory is `/home/u/src`

#### Scenario: No size
- **WHEN** a client lists sessions, then attaches the agent session with the 0×0 size it was listed with
- **THEN** the agent session was listed as 0×0, and the attach replays its transcript

#### Scenario: Resize refused
- **WHEN** a client sends a resize to 80×24 for an agent session it has attached
- **THEN** it gets an error naming the session, the agent receives nothing, and the session is still listed as 0×0

### Requirement: Agent sessions follow the close policies
Agent sessions SHALL have the close policies of terminal sessions: with `kill` the session ends when its client closes it or is gone, with `detach` it keeps running unattached, and an explicit detach keeps it running. Ending a session SHALL end its ACP session; when it was the last session on its agent process the agent is hung up, maybe after staying warm. Hanging up an agent SHALL close its standard input, then end it and the processes it started if they are still running after a short grace.

#### Scenario: Detached mid-turn
- **WHEN** a client detaches an agent session mid-turn and the agent finishes the turn
- **THEN** the session stays listed, and a client that attaches it later sees the whole turn

#### Scenario: Closed
- **WHEN** a client closes an agent session it started alone, whose agent ignores the end of its input
- **THEN** within a few seconds the agent and the processes it started are gone, and the session is no longer listed

#### Scenario: Closed beside another session
- **WHEN** a client closes one of two agent sessions on one agent process
- **THEN** the closed session is no longer listed, and the agent keeps running for the other

### Requirement: The agent's exit is reported
When an agent exits, the client SHALL receive a transcript event with its exit status and the last 16 KiB of its standard error; after a version mismatch the standard error is added as a notice instead, and the failed state stays. When the conversation can be continued (see "A session whose agent ended is kept for its conversation") the session SHALL stay; otherwise the session's exit SHALL follow, after which the session SHALL no longer be listed, except as a detached session's exit kept for its owner as for terminals. An owner that returns to such a kept exit SHALL first receive the session's replay, which ends with the agent's exit and its standard error, and then the session's exit.

#### Scenario: Agent crashes
- **WHEN** an attached agent that never offered `session/load` or `session/resume` writes `fatal: no model` to its standard error and exits with status 1
- **THEN** the client receives the agent's exit with status 1 and standard error ending `fatal: no model`, then the session's exit

#### Scenario: Agent that can continue crashes
- **WHEN** an attached agent that offered `session/resume` and had a ready ACP session exits with status 1
- **THEN** the client receives the agent's exit with status 1, receives no session exit, and the session is still listed

#### Scenario: Owner returns to an exit it missed
- **WHEN** an agent that never offered `session/load` or `session/resume` ends its turn and exits with status 1 while its owner's connection is gone and lingering, and the owner reconnects with its token in time
- **THEN** the owner receives a replay holding the turn's end and the agent's exit with status 1 and its standard error, then the session's exit, and the session is no longer listed

#### Scenario: Owner returns to an exit a new core adopted
- **WHEN** an agent that can't be continued exits while no core runs, a new core adopts its holder, and the owner reconnects
- **THEN** the owner's replay ends with the agent's exit and its standard error, then the session's exit follows

### Requirement: The session list shows agent sessions
On protocol 4 the session list SHALL mark each agent session with its activity (`idle`, `working`, `blocked`, `done` or `error`, the names of program status), the name the agent gave in `initialize`, its conversation's title when it has one, and the time the agent last said the conversation changed (`updatedAt`) when it said one, whatever the agent's state. `working` covers starting, logging in and a running turn, `blocked` a pending permission request, `done` a turn that ended with `end_turn`, `idle` a cancelled turn or a new session, and `error` everything that stopped the agent or a turn, a login demand included.

#### Scenario: Blocked and done
- **WHEN** one agent session waits on a permission request and another has finished a turn with `end_turn`
- **THEN** the list shows the first as `blocked` and the second as `done`

#### Scenario: Turn refused by the model
- **WHEN** an agent ends a turn with stop reason `refusal`
- **THEN** the session's activity is `error`

#### Scenario: Logging in
- **WHEN** an agent session's agent is logging in
- **THEN** the list shows it as `working`

#### Scenario: A titled conversation
- **WHEN** an agent has titled its conversation `Hello.txt file creation` and finished its turn
- **THEN** the list shows the session as `done` with the title `Hello.txt file creation`

#### Scenario: Untitled
- **WHEN** an agent session's agent has given no title
- **THEN** the list shows the session with no title

#### Scenario: When it changed
- **WHEN** an agent has sent `session_info_update` with `updatedAt` `2026-11-28T19:05:19.463Z`
- **THEN** the list carries that time for the session

### Requirement: Clients before protocol 4 never see agent sessions
A client on protocols 1–3 SHALL NOT find agent sessions in the session list, SHALL get an error naming the session when it asks to attach one, and SHALL NOT receive agent sessions on reconnect. A core that speaks holder protocols below 3 SHALL NOT be shown a holder's agent sessions; they keep running and come back when a core that speaks holder protocol 3 adopts the holder.

#### Scenario: Older client lists
- **WHEN** a client on protocol 3 lists the sessions of a server running one terminal and one agent session
- **THEN** it sees only the terminal session

#### Scenario: Older client attaches by id
- **WHEN** a client on protocol 3 asks to attach an agent session by its id
- **THEN** it gets an error saying the session needs protocol 4, and the session is unchanged

### Requirement: Agent sessions survive core restarts and upgrades
A core restart or an upgrade SHALL keep every agent session with its agent's pid, its log and its entry ids, its turn state, the agent's own turn, its queue slot (a waiting or held prompt), its pending permission requests and its waiting forms, including a turn in flight. Output the agent wrote while no core was running SHALL be applied when a core adopts the session.

#### Scenario: Core killed mid-turn
- **WHEN** the core is killed with SIGKILL while an agent session streams a turn, and the agent finishes the turn before a new core adopts the holder
- **THEN** after the client reconnects, its replay holds the whole turn with its end, and the agent has the same pid

#### Scenario: Pending permission across an upgrade
- **WHEN** the core is upgraded while an agent waits on a permission request, and the client then answers it
- **THEN** the agent receives the client's choice for the request id it sent

#### Scenario: Waiting form across an upgrade
- **WHEN** the core is upgraded while an agent waits on a form elicitation, and the client then submits it
- **THEN** the agent receives the action `accept` with the client's values for the request id it sent

#### Scenario: Waiting form across a core restart
- **WHEN** the core is killed with SIGKILL while an agent waits on a form elicitation, and a new core adopts the holder
- **THEN** a client attaching afterwards is shown the same waiting form, and the agent has received no answer for it

#### Scenario: The agent's own turn across a core restart
- **WHEN** the core is killed with SIGKILL while the agent runs a turn of its own, and the agent reports itself idle before a new core adopts the holder
- **THEN** after the client reconnects, the agent's own turn has ended, and a prompt that waited through it has been sent

#### Scenario: Queued prompt across a core restart
- **WHEN** the core is killed with SIGKILL while a turn runs with a prompt waiting, a new core adopts the holder, and the turn ends with `end_turn`
- **THEN** the agent receives the waiting prompt once, as the next turn

#### Scenario: Held prompt across an upgrade
- **WHEN** a prompt is held and the core is upgraded
- **THEN** a client attaching afterwards is shown the same held prompt, and can send it again

### Requirement: A faulty agent is confined to its session
Output from an agent SHALL NOT end the core, the holder or another session. A line that is not a JSON-RPC message SHALL be skipped and counted in a notice. A line over 8 MiB SHALL be dropped up to its end, with a notice. Control characters other than newline and tab SHALL be replaced in transcript text. A failure while handling one agent's output SHALL stop only that session's ACP handling, with its reason in the transcript. Nothing the failed handling asked to send SHALL reach the agent: the only messages the agent receives from then on are `cancelled` answers to its waiting permission requests and `cancel` answers to its waiting forms. After such a failure, the attached client's log and the server's stored state SHALL hold the same entries as the server's log.

#### Scenario: Not JSON
- **WHEN** an agent writes `hello world` on its own line, then a valid agent message chunk
- **THEN** the transcript holds a notice that a line was not an ACP message and the chunk's text, and the session carries on

#### Scenario: Escape sequences in text
- **WHEN** an agent's message text holds `ESC [ 2 J`
- **THEN** the transcript entry holds U+FFFD in place of the escape character

#### Scenario: Handling fault
- **WHEN** handling one agent session's output fails inside the core
- **THEN** that session's agent state says ACP handling failed and why, its prompts are refused from then on, its agent runs until the session is closed, and other sessions are unaffected

#### Scenario: A fault after part of a step was applied
- **WHEN** handling a prompt fails after the prompt's user entry was added to the log
- **THEN** the attached client receives a fresh replay that holds the user entry and the failed state, the agent never receives the prompt, and a core that adopts the session after a SIGKILL has the same log

#### Scenario: Events after a fault
- **WHEN** a session's handling failed after part of a step was applied, and its agent then exits
- **THEN** the attached client shows the agent's exit after the failure, with every entry the server's log holds

#### Scenario: A waiting form at a fault
- **WHEN** a form elicitation waits and handling the session's output then fails
- **THEN** the agent receives the action `cancel` for it, and the question is recorded as cancelled

### Requirement: The fake ACP agent is a test binary that is never shipped
The build SHALL produce `brindle-fake-acp-agent`, a program that plays an ACP agent from a script, in debug and release builds alike. No release archive, installer or package SHALL contain it.

#### Scenario: Built beside the helper
- **WHEN** the workspace is built with `cargo build --release`
- **THEN** `brindle-fake-acp-agent` is in the same directory as `brindle-remote`, and it plays a script's steps when run with it

#### Scenario: Not in the archives
- **WHEN** the Linux archive and the Windows zip are built
- **THEN** neither contains `brindle-fake-acp-agent`

### Requirement: The log is bounded
An agent session's log SHALL stay within 16 MiB in its stored form after every update. When it would pass that, the server SHALL drop the oldest entries whole until the log is within 12 MiB, record how many were dropped, and the session SHALL carry on. A message, thought or user entry SHALL hold at most 1 MiB of text: streamed text that would take it past that SHALL continue in a new entry of the same kind, so no text is cut and no single entry can hold the log over its bound. Entries that were dropped SHALL NOT be fetched again.

#### Scenario: Long conversation
- **WHEN** an agent session's log passes 16 MiB
- **THEN** its oldest entries are gone, the log is within 12 MiB, a replay starts with a notice saying how many were dropped, and the latest entries are intact

#### Scenario: Dropped entries can't be fetched
- **WHEN** a client fetches entries older than the oldest one the log still holds
- **THEN** it receives no entries and is told nothing earlier remains

#### Scenario: A reply past 1 MiB continues in a new entry
- **WHEN** the agent streams one 2.5 MiB reply in `agent_message_chunk`s while a client is attached
- **THEN** the log holds the reply as three consecutive agent message entries of at most 1 MiB each, whose texts joined are the reply, and the client's copy holds the same three

#### Scenario: One huge reply keeps the log bounded
- **WHEN** the agent streams one 20 MiB thought after a short conversation
- **THEN** the log is within 16 MiB after every chunk, its oldest entries are dropped whole, the newest 12 MiB or less of the thought is kept, and the session carries on and can be checkpointed

#### Scenario: A shown conversation load past 1 MiB
- **WHEN** the agent replays a loaded conversation, shown, whose first user message is 1.5 MiB
- **THEN** the log holds that message as two consecutive user entries

### Requirement: The transcript names the agent's conversation
Once the agent has given an ACP session, the transcript SHALL hold that session's id, the absolute directory it works in, whether the agent offered `session/load`, `session/resume`, both or neither, and the conversation's title once the agent has given one, and every replay SHALL carry them.

#### Scenario: Conversation named after session/new
- **WHEN** the fake ACP agent offers `loadSession` and `sessionCapabilities.resume` in `initialize` and answers `session/new` with session id `s1`
- **THEN** the client receives the conversation `s1` with the session's directory, marked as offering both load and resume and with no title, before the agent's ready state

#### Scenario: Conversation in a replay
- **WHEN** a client attaches an agent session whose agent answered `session/new` with session id `s1`
- **THEN** the replay holds the conversation `s1`

#### Scenario: Titled conversation in a replay
- **WHEN** a client attaches an agent session whose agent titled its conversation `Hello.txt file creation`
- **THEN** the replay holds the conversation with that title

### Requirement: A session whose agent ended is kept for its conversation
When an agent exits, or its holder ends, after it gave an ACP session and offered `session/load` or `session/resume`, the server SHALL keep the session with its log, queue slot, conversation and directory, listed with activity `error`, while its client has it attached or its owner may still return. A detach SHALL end such a session, and so SHALL its close, a `KILL` or a `STOP`.

#### Scenario: Kept while attached
- **WHEN** an attached agent that offered `session/resume` exits, and a minute passes
- **THEN** the session is still listed, with activity `error`, and its log holds the conversation and the exit

#### Scenario: Detached after the exit
- **WHEN** a client detaches an agent session whose agent has exited and that is kept for its conversation
- **THEN** the session is no longer listed

#### Scenario: Owner away when the agent exits
- **WHEN** an agent with a `kill` policy exits while its client's connection is gone and lingering, and the client reconnects with its token in time
- **THEN** the client gets the session back with its replay, which ends with the agent's exit, and no session exit

### Requirement: A lost holder leaves agent sessions that can continue
When the holder running an agent session ends while the core runs, a session whose conversation can be continued SHALL stay as an ended one does, its agent recorded as lost with its holder; waiting permission requests are recorded as cancelled and a turn in flight ends as failed. Other agent sessions SHALL be lost as before.

#### Scenario: Holder killed
- **WHEN** the holder of an attached agent session whose agent offered `session/load` is killed with SIGKILL
- **THEN** the client receives the agent's state as lost with its holder, receives no session exit, and the session is still listed

### Requirement: Continuing a conversation
The client that has an ended agent session attached SHALL be able to continue it, giving the agent's command, arguments and environment. The server SHALL start that command in the session's directory, keeping the session's id, log and slot, then send `initialize`, then `session/resume` for the conversation when offered, else `session/load`, with the directory and no MCP servers but Brindle's own. The session SHALL be ready once that succeeds; new entries' ids follow the log's last.

#### Scenario: Resumed
- **WHEN** an attached agent that offered `session/resume` exits, the client continues the session, and the agent started again offers `session/resume`
- **THEN** the agent receives `initialize`, then `session/resume` with the conversation's id and the session's directory, the client receives the agent as starting then ready, and the log holds every entry from before

#### Scenario: Ids continue
- **WHEN** a continued session's log ended at entry 12 and the client then sends a prompt
- **THEN** the prompt's user entry is entry 13

#### Scenario: Continue refused
- **WHEN** a client asks to continue an agent session whose agent is still running, or one it hasn't attached
- **THEN** it gets an error naming the session, and nothing is started

#### Scenario: A changed command
- **WHEN** a client continues an ended agent session with arguments other than those the session was started with
- **THEN** the agent is started with the new arguments, and the session is listed with the new command

#### Scenario: Client gone before the continue starts
- **WHEN** a client continues a `kill` agent session, and its connection ends before the new agent has started
- **THEN** no agent is started for it, the session is no longer listed, and a `STOP` sent afterwards is answered at once

#### Scenario: Detached client gone before the continue starts
- **WHEN** a client continues a `detach` agent session, and its connection ends before the new agent has started
- **THEN** the agent is started, the session is listed as detached, and a client that attaches it later sees the agent ready with the conversation

### Requirement: A conversation continued by loading keeps its log
When an ended session is continued with `session/load`, the server SHALL NOT add the conversation the agent replays before answering to the log, and SHALL add a notice saying the conversation continued and how many of the agent's replayed updates weren't shown.

#### Scenario: Copilot-like agent
- **WHEN** an ended session holding two turns is continued, and the agent started again offers only `session/load`, replays 7 updates and answers
- **THEN** the log holds the two turns once each, then a notice saying the conversation continued and that the agent's replay of 7 updates wasn't shown, and the agent is ready

### Requirement: A conversation the server no longer has can be continued
A client SHALL be able to start an agent session that continues a conversation by its id, in the directory it gave. The server SHALL send `session/load` and add the agent's replay to the new session's empty log as it comes. When the agent offers only `session/resume`, the server SHALL resume and add a notice saying the earlier messages aren't shown.

#### Scenario: Loaded into a new session
- **WHEN** a client starts an agent session continuing conversation `s1`, and the agent replays a user message `hi` and an agent message `hello`, then answers `session/load`
- **THEN** the new session's log holds a notice that it continues an earlier conversation, the user message `hi` and the agent message `hello`, and the agent is ready

#### Scenario: Resume only
- **WHEN** a client starts an agent session continuing conversation `s1`, and the agent offers `session/resume` but not `session/load`
- **THEN** the agent receives `session/resume` for `s1`, and the log holds a notice that the conversation continued without its earlier messages

### Requirement: An agent that can't continue the conversation
When the agent started to continue a conversation offers neither `session/load` nor `session/resume`, or answers either with an error other than an authentication error and no other requirement has it asked again, the server SHALL record the agent as failed with a message saying so, send nothing more and hang it up, and the session SHALL then end as after a version mismatch. An authentication error SHALL leave the agent needing a login, as for `session/new`.

#### Scenario: Neither offered after an update
- **WHEN** a client continues an ended session and the agent started again offers neither `session/load` nor `session/resume`
- **THEN** the client receives the agent's state as failed, saying the agent can't continue conversations, then the session's exit, and the agent received no `session/new`

#### Scenario: Unknown conversation
- **WHEN** the agent answers `session/resume` with an error whose message is `no such session`
- **THEN** the agent's state is failed with a message saying the conversation couldn't be continued and showing `no such session`, then the session ends

### Requirement: Nothing is sent again on its own after an exit
A turn running when its agent exits or is lost SHALL end as failed saying the agent exited, stay in the log, and never be sent to the agent again. A waiting prompt SHALL be held because the agent stopped; once the continued agent is ready, the client SHALL be able to send it again, and the server SHALL NOT send it on its own.

#### Scenario: Turn in flight
- **WHEN** an agent exits during a turn for the prompt `fix it`, and the client continues the session
- **THEN** the turn shows as failed saying the agent exited, and the agent started again never receives `fix it`

#### Scenario: Held prompt sent again after continuing
- **WHEN** `next` was waiting when the agent exited, the client continues the session, the agent is ready, and the client sends the held prompt again
- **THEN** the agent receives `next` as a new turn, and it had received nothing before that

#### Scenario: Pending permission at the exit
- **WHEN** an agent exits while a permission request waits, and the session is continued
- **THEN** the request's entry stays recorded as cancelled, and the continued agent has received no answer to it

### Requirement: What survives an ended agent session
A core restart or upgrade SHALL keep, for each running agent session, its conversation, so a later exit can still be continued. An agent session whose agent has ended SHALL be held only by the core: a core restart or upgrade SHALL end it, and its client SHALL find it gone on reconnecting.

#### Scenario: Conversation across a core restart
- **WHEN** the core is killed with SIGKILL while an agent that offered `session/resume` is ready, a new core adopts its holder, and the agent then exits
- **THEN** the session is kept for its conversation and can be continued

#### Scenario: Ended session across a core restart
- **WHEN** an attached agent session's agent has exited and is kept for its conversation, and the core is killed with SIGKILL
- **THEN** after the client reconnects, the session isn't returned to it and isn't listed

### Requirement: The agent's login methods are offered with a login demand
The server SHALL keep the login methods the agent advertised in `initialize` (`authMethods`), in the agent's order, and SHALL send them with every "login required" agent state, each with its id, name, optional description and kind. A method with no `type`, or type `agent`, SHALL be of kind `agent`. A method of any other type the server doesn't run SHALL be left out. Text from the agent SHALL be cleaned and bounded as other transcript text.

#### Scenario: Methods sent with the demand
- **WHEN** the agent advertises methods `oauth-personal` ("Log in with Google") and `api-key` ("API Key", described "Use an API key") and answers `session/new` with error `-32000` and message `log in first`
- **THEN** the client receives the agent state "login required" with `log in first` and both methods in that order, each of kind `agent`, with `api-key`'s description

#### Scenario: No methods advertised
- **WHEN** the agent advertises no methods and answers `session/new` with `-32000`
- **THEN** the agent state is "login required" with the agent's message and no methods, and nothing else changes

#### Scenario: A method of an unknown type
- **WHEN** the agent advertises a method of type `env_var` and one with no type, and needs a login
- **THEN** the login-required state carries only the method with no type

### Requirement: A client logs the agent in through the server
A client attached to an agent session whose agent needs a login SHALL be able to choose one of its `agent` methods (`AGENT_LOGIN`). The server SHALL send `authenticate` with that method's id, make the agent state "logging in" with the method's id and name, and wait for the answer however long it takes. A login request for a method the agent doesn't offer, while the agent doesn't need a login, or while a login runs SHALL be refused with an error saying why, and change nothing.

#### Scenario: Logging in
- **WHEN** the agent needs a login and the client chooses `oauth-personal`
- **THEN** the agent receives `authenticate` with `methodId` `oauth-personal`, the client receives the agent state "logging in" with that method, and the session's activity is `working`

#### Scenario: No answer for an hour
- **WHEN** the agent takes an hour to answer `authenticate`
- **THEN** the session stays "logging in" for that hour, and nothing is sent to the agent meanwhile

#### Scenario: Method not offered
- **WHEN** the client asks to log in with `no-such-method`
- **THEN** it gets an error naming the method, the agent receives nothing, and the agent still needs a login

#### Scenario: Not needed
- **WHEN** the client asks to log in while the agent is ready
- **THEN** it gets an error saying the agent isn't waiting for a login, and the agent receives nothing

### Requirement: A successful login carries the session on
When the agent answers `authenticate` successfully, the agent state SHALL become "starting". If the login was demanded by `session/new`, the server SHALL send `session/new` again, and the session SHALL become ready as at a start. If it was demanded by a prompt, the session SHALL become ready again with the same ACP session, the agent's name and its version, and nothing SHALL be sent to the agent on its own.

#### Scenario: Login at the start
- **WHEN** the agent answered `session/new` with `-32000`, the client logs in, and the agent answers `authenticate` with `{}` and the second `session/new` with a session id
- **THEN** the client receives the agent state "starting", then "ready" with the agent's name, and prompts are taken

#### Scenario: Login demanded by a prompt
- **WHEN** a ready agent answered a prompt with `-32000`, the client logs in, and the agent answers `authenticate` with `{}`
- **THEN** the agent state becomes "starting", then "ready", the agent receives no `session/new` and no prompt, and the next prompt goes to the same ACP session

#### Scenario: Still not logged in
- **WHEN** the agent answers the `session/new` sent after a successful login with `-32000` again
- **THEN** the agent state is "login required" with the agent's new message and its methods

### Requirement: A failed login offers the methods again
When the agent answers `authenticate` with an error, the agent state SHALL become "login required" again, with the agent's error message and its methods, and the client MAY choose a method again.

#### Scenario: Login refused
- **WHEN** the client logs in with `chat-gpt` and the agent answers `authenticate` with error message `browser login timed out`
- **THEN** the agent state is "login required" with `browser login timed out` and the same methods, and a second login request is accepted

### Requirement: A login can be cancelled
While the agent is logging in, a client's cancel SHALL send the agent `$/cancel_request` naming the `authenticate` request, and make the agent state "login required" again with the message it had before the login and its methods. The server SHALL ignore a later answer to the cancelled request.

#### Scenario: Cancelled login
- **WHEN** the client logs in with `oauth-personal` and cancels before the agent answers
- **THEN** the agent receives `$/cancel_request` with the `authenticate` request's id, and the agent state is "login required" with its earlier message and methods

#### Scenario: Late answer
- **WHEN** a login was cancelled, and the agent then answers the cancelled `authenticate` with `{}`
- **THEN** the agent state stays "login required", and the agent receives no `session/new`

### Requirement: Prompts while a login is needed
While the agent needs a login or is logging in, prompts and resends SHALL be refused with an error saying so. A prompt whose turn failed with `-32000` SHALL end its turn as failed and SHALL never be sent again by the server. A prompt waiting at a prompt's demand SHALL be held because a login is needed, and once the agent is ready again the client SHALL be able to send it again or discard it. A prompt waiting while the agent started SHALL stay waiting through its start's login.

#### Scenario: Held prompt after a login
- **WHEN** the agent answered a prompt with `-32000` while another prompt was waiting, and the client logs in successfully
- **THEN** the held prompt stays held, the agent has received neither prompt again, and a resend of the held prompt sends it as a new turn

#### Scenario: Prompt while a login is needed
- **WHEN** the agent answered `session/new` with `-32000` and message `run agent login`, and the client sends a prompt
- **THEN** it gets an error saying the agent needs a login, nothing is queued, and the session's activity is `error`

#### Scenario: Prompt while logging in
- **WHEN** the client sends a prompt while the agent is logging in
- **THEN** it gets an error saying the agent is logging in, and nothing is queued

#### Scenario: Waiting through a start's login
- **WHEN** a prompt is waiting while the agent starts, the agent answers `session/new` with `-32000`, the client logs in, and the agent answers the next `session/new`
- **THEN** the prompt stays waiting through the login, and the agent receives it once, after its answer to the second `session/new`

### Requirement: A login survives core restarts and upgrades
A core restart or an upgrade SHALL keep an agent session's login state: its methods, its login-required message, the ACP session a prompt's demand left, and a running login with its `authenticate` request id, so that the agent's answer is applied by the next core.

#### Scenario: Core killed while logging in
- **WHEN** the core is killed with SIGKILL while the agent is logging in, a new core adopts the holder, and the agent then answers `authenticate` with `{}`
- **THEN** the client, after reconnecting, sees the agent state go from "logging in" to "starting" and "ready"

### Requirement: Terminal login methods
The server SHALL advertise `clientCapabilities.auth.terminal: true` in `initialize`, and SHALL offer a method of type `terminal` with kind `terminal`, its arguments and its environment. It SHALL refuse a login request for a `terminal` method, saying the client runs it.

#### Scenario: Advertised
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `clientCapabilities.auth.terminal` `true`, and no `fs` and no `terminal` capability

#### Scenario: Terminal method offered
- **WHEN** the agent advertises a method `cli-login` of type `terminal` with args `["login"]` and env `{"LOGIN_MODE":"device"}`, and needs a login
- **THEN** the login-required state carries `cli-login` of kind `terminal` with those args and env

#### Scenario: Not run by the server
- **WHEN** the client asks the server to log in with the `terminal` method `cli-login`
- **THEN** it gets an error saying the client runs that method, and the agent receives no `authenticate`

### Requirement: An agent that needs a login can be restarted
A client's restart request while the agent needs a login SHALL hang up the running agent and start it again with the command, arguments and environment the request gives, keeping the log, the slot and any ACP session, then make the session ready as a recovery does: with `session/new` when no ACP session was made, else by taking up that session. The restart SHALL close what the old agent process left open: its waiting permission requests are recorded as cancelled, and a list request out to it is refused saying the agent is started again. Until the new agent has started, the restart SHALL follow the close policy as a continue does.

#### Scenario: Restarted after a terminal login
- **WHEN** a ready agent answered a prompt with `-32000`, and the client asks to restart it with its command, arguments and environment
- **THEN** the old agent is hung up, a new agent process is sent `initialize` with `auth.terminal`, the conversation and the held prompt are kept, and the session becomes ready in the same ACP session

#### Scenario: A permission waiting at the restart
- **WHEN** a permission request waits when a ready agent answers a prompt with `-32000`, and the client restarts the agent after a terminal login
- **THEN** the request is recorded as cancelled, and the client's answer to it afterwards gets an error naming the request, and the new agent receives nothing for it

### Requirement: The agent names the conversation
When the agent sends `session_info_update` with a string `title`, the server SHALL keep it as the conversation's title, its control characters dropped, each run of whitespace made one space, trimmed, and cut at 256 characters with `…`, and SHALL send the conversation with it to attached clients. A `null` or blank `title` SHALL clear the title; an update without `title`, or a title equal to the one kept, SHALL send nothing.

#### Scenario: A title
- **WHEN** the fake ACP agent sends `session_info_update` with title `Hello.txt file creation` during a turn
- **THEN** the client receives the conversation with title `Hello.txt file creation`

#### Scenario: No title in the update
- **WHEN** the agent sends `session_info_update` with only `_meta`
- **THEN** the client receives nothing for it, and the conversation keeps its title

#### Scenario: Cleared
- **WHEN** a titled conversation's agent sends `session_info_update` with title `null`
- **THEN** the client receives the conversation with no title

#### Scenario: A long title on several lines
- **WHEN** the agent sends a title of 400 characters with line breaks in it
- **THEN** the kept title is one line of at most 256 characters, ending `…`

#### Scenario: The same title again
- **WHEN** the agent sends `session_info_update` with the title already kept
- **THEN** the client receives nothing for it

### Requirement: A conversation keeps its title
The conversation's title SHALL survive a core restart and an upgrade, and an agent restart that continues the same ACP session, including a load whose replayed updates aren't shown. A new ACP session SHALL start with no title.

#### Scenario: Core killed after a title
- **WHEN** the agent has titled its conversation, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with its title

#### Scenario: Restarted after a login
- **WHEN** a titled conversation's agent asks for a login on a prompt, and the session is restarted and resumes the same ACP session
- **THEN** the conversation keeps its title

#### Scenario: A new session
- **WHEN** an agent session continues a conversation the server no longer has, in a new server session
- **THEN** its conversation has no title until the agent sends one

### Requirement: The agent's readable name
The agent's name in its ready state, and in the session list, SHALL be `initialize`'s `agentInfo.title` when it is given and not blank, else its `agentInfo.name`.

#### Scenario: A title is given
- **WHEN** the agent answers `initialize` with `agentInfo` name `@agentclientprotocol/codex-acp` and title `Codex`
- **THEN** the client receives the ready state with the name `Codex`

#### Scenario: No title
- **WHEN** the agent answers `initialize` with `agentInfo` name `Antigravity ACP Server` and no title
- **THEN** the client receives the ready state with the name `Antigravity ACP Server`

### Requirement: Older entries are fetched on demand
A client that has an agent session attached SHALL be able to ask for the entries before a given entry, with a byte budget up to the page budget. The server SHALL answer, whatever the agent's state, with the newest whole entries before it, up to the budget and at least one when any remains, each in its current state, and whether earlier ones remain. Only the attached client, once its replay has ended, SHALL be answered; any other request SHALL get an error naming the session.

#### Scenario: Fetching the page before
- **WHEN** a client whose replay started at entry 400 asks for the entries before entry 400 with a 256 KiB budget
- **THEN** it receives the newest whole entries before entry 400 up to 256 KiB, in order, and whether entries before them remain

#### Scenario: Fetching back to the start
- **WHEN** a client keeps fetching the entries before the oldest one it holds until it is told nothing earlier remains
- **THEN** its copy equals the server's whole log

#### Scenario: An ended agent's conversation
- **WHEN** an attached agent that offered `session/resume` exits with a long log, and the client fetches the entries before its page
- **THEN** it receives them, and the session is still kept for its conversation

#### Scenario: Not attached
- **WHEN** a client that doesn't have an agent session attached asks for its older entries
- **THEN** it gets an error naming the session

#### Scenario: A terminal session
- **WHEN** a client asks for older entries of a terminal session
- **THEN** it gets an error saying the session isn't an agent session

### Requirement: Entries a client hasn't fetched stay current
The server SHALL keep updating every entry of its log, whether or not the attached client has fetched it. A client SHALL ignore live changes to entries older than the oldest one it holds, tool call content included, and a later fetch SHALL return those entries with every change made to them.

#### Scenario: A tool call finishes outside the page
- **WHEN** a tool call entry older than the attached client's page is updated to `completed`, and the client then fetches the entries before its page
- **THEN** the fetched tool call entry has status `completed`

#### Scenario: Output outside the page
- **WHEN** a tool call entry older than the attached client's page gets more command output, and the client then fetches the entries before its page
- **THEN** the fetched entry's output item holds that output, and the client received nothing for it before the fetch

#### Scenario: Live after a fetch
- **WHEN** a client fetches an older page that holds a tool call still running, and the tool call is then updated
- **THEN** the client's copy of that entry shows the update

#### Scenario: A fetch after a trim took the page
- **WHEN** a client has fetched back to entries the server then drops past 16 MiB, and its next fetch is answered after the drop
- **THEN** it receives no entries and is told nothing earlier remains, and its copy keeps the entries the server still has

### Requirement: Checkpoints append what changed
The server SHALL store an agent session's checkpoint as a base and segments appended after it. Each segment SHALL hold only what changed since the previous checkpoint: the log's events, the bytes a partial line gained, and the session's other state only where it changed or is small. What one segment costs SHALL NOT grow with the length of the conversation or with the number of tool calls it holds. The server SHALL write the checkpoint whole again in these cases: the session moves to another core, entries were dropped, the segments would outgrow the base, its agent starts again in a new holder session, or the holder has nothing it can append to. A core restart or an upgrade SHALL rebuild the same session from the base and its segments. A checkpoint whose records are not in this form SHALL NOT be restored in part: its session SHALL be adopted as not restored, saying so in its conversation, with its agent left running.

#### Scenario: A message added to a long log
- **WHEN** an agent session whose log holds 8 MiB adds a 1 KiB agent message and is checkpointed
- **THEN** what the core writes to its holder for that checkpoint is about the size of the change, not of the log

#### Scenario: A tool-heavy conversation
- **WHEN** an agent session has made 5,000 tool calls, each asking a permission that is answered, and is checkpointed at each request and each answer
- **THEN** each segment the core writes is about the size of that step's events, the same at the 5,000th tool call as at the first
- **AND** over the conversation the bytes written stay within a small multiple of the bytes the session added, plus a fixed amount per checkpoint

#### Scenario: A long line arriving in pieces
- **WHEN** an agent writes one 8 MiB line that reaches the core in 64 KiB pieces, and the core checkpoints every 512 KiB of it
- **THEN** each segment carries only the line's bytes that came since the previous checkpoint, so its segments together hold the line about once

#### Scenario: Core killed while a long line arrives
- **WHEN** the core is killed with SIGKILL after it checkpointed part of an 8 MiB line as segments, and the agent finishes the line before a new core adopts the holder
- **THEN** the new core rebuilds the partial line from those segments, reads its rest from the tail, and applies the whole line once

#### Scenario: Core killed after appended checkpoints
- **WHEN** an agent session is checkpointed as a base and three segments, and the core is killed with SIGKILL
- **THEN** after the client reconnects, its copy, fetched back to the start, equals the log the killed core held, with the same entry ids

#### Scenario: Tool calls carried on after a core restart
- **WHEN** an agent session's checkpoint holds tool calls from an agent that was started again, and the new agent's tool calls, and the core is killed with SIGKILL
- **THEN** after the new core adopts it, an update for one of the new agent's tool calls changes that entry, and an update naming an earlier agent's call id adds a new entry, as before the restart

#### Scenario: Upgrade
- **WHEN** the core is upgraded while an agent session has appended segments
- **THEN** the old core writes the whole checkpoint before it steps down, and the new core carries the conversation on

#### Scenario: A checkpoint in another form
- **WHEN** a core adopts an agent session whose holder stores a checkpoint whose records carry the whole tool index and no tool epoch
- **THEN** the session's conversation says it could not be restored and why, its agent is left running, and no entry of the stored log is shown

#### Scenario: Continued in a new holder session
- **WHEN** an ended agent session is continued, and its new agent's first checkpoint is written
- **THEN** that checkpoint is whole, and a core killed afterwards rebuilds the session with its earlier entries and their ids

### Requirement: Tool calls keep their content
The server SHALL keep each tool call's content in its log entry, in the agent's order: text, file changes and command output. When the agent replaces a tool call's content the entry's content SHALL be replaced, and when it appends to it the entry's content SHALL grow. Content SHALL be in every replay and SHALL survive detaches, core restarts and upgrades.

#### Scenario: Text content
- **WHEN** the agent reports tool call `call_1` with a text content block `done`
- **THEN** the log's entry for `call_1` holds one text item `done`

#### Scenario: Content replaced
- **WHEN** the agent reports `call_1` with a text item `a`, then updates `call_1` with a content list holding only a text item `b`
- **THEN** the entry holds one text item, `b`

#### Scenario: Replayed after a restart
- **WHEN** a tool call's entry holds a file change, the core restarts, and a client attaches the session
- **THEN** the replay holds the tool call with the same file change

#### Scenario: Unchanged content sends nothing
- **WHEN** the agent updates a tool call with the content list it already has
- **THEN** attached clients receive no event for it

### Requirement: Tool content Brindle doesn't show is named
A text block in a tool call's content SHALL be kept as its text. A content block that isn't text, and content of a kind the server doesn't know, SHALL be kept as a short text saying what was left out, with none of its data.

#### Scenario: An image in tool content
- **WHEN** the agent reports a tool call whose content is an image block
- **THEN** the entry holds a text item naming an image, and no image data

#### Scenario: An unknown kind of content
- **WHEN** the agent reports a tool call whose content has the type `chart`
- **THEN** the entry holds a text item saying content of type `chart` isn't shown

### Requirement: File changes are kept as hunks
A file change SHALL be kept as its operation (add, delete, modify, move or copy, or the agent's own name for another), its path, the path it came from for a move or copy, and its changed lines as hunks: each hunk's starting line in the old and the new file, and its lines, each context, added or removed. A change with no changed lines to show SHALL be kept with no hunks.

#### Scenario: A change with no changed lines
- **WHEN** the agent reports a diff of `/p/a.rs` whose old and new text are the same
- **THEN** the entry holds one file change, `modify` `/p/a.rs`, with no hunks

### Requirement: Hunks are computed from file texts
When the agent gives a file's old and new text, the server SHALL compute the file change's hunks, with three lines of context, and SHALL NOT keep the texts. A file with no old text SHALL be an add. The work SHALL be bounded whatever the texts, and the hunks SHALL always turn the old text into the new one as far as they are kept.

#### Scenario: One line changed
- **WHEN** the agent reports a diff of `/p/main.rs` whose old text has 100 lines and whose new text differs in line 50 only
- **THEN** the entry holds one file change, `modify` `/p/main.rs`, with one hunk starting at line 47 that holds three context lines, the removed line, the added line and three context lines

#### Scenario: A new file
- **WHEN** the agent reports a diff of `/p/new.txt` with no old text and new text `hi\n`
- **THEN** the entry holds one file change, `add` `/p/new.txt`, with one hunk holding the added line `hi`

#### Scenario: A very large rewrite
- **WHEN** the agent reports a diff whose old and new text each hold 50,000 lines with nothing in common
- **THEN** the entry's file change removes old lines and adds new ones up to the item bound, with the rest counted as not kept, and the session carries on

### Requirement: Command output is kept as plain text
A command's output SHALL be kept as one item: its command line and directory when the agent gives them, its text, and its exit status or signal once the agent reports one. Output the agent sends in pieces SHALL be appended to the item's text as it arrives, and attached clients SHALL be sent each piece. Escape sequences SHALL be removed from the text, including one split across two pieces; of a line holding carriage returns, only what follows the last one SHALL be kept.

#### Scenario: Streamed output
- **WHEN** the agent reports a command's output as `com`, then `piling\n`, then an exit status of 0
- **THEN** the entry holds one output item with text `compiling\n` and exit status 0, and an attached client received the two pieces in order

#### Scenario: Colour sequences
- **WHEN** a command's output is `\x1b[31merror\x1b[0m: bad\n`
- **THEN** the kept text is `error: bad\n`

#### Scenario: A sequence split across pieces
- **WHEN** a command's output arrives as `\x1b[3` and then `1mred\n`
- **THEN** the kept text is `red\n`

#### Scenario: A progress line
- **WHEN** a command's output is `10%\r50%\r100%\n`
- **THEN** the kept text is `100%\n`

### Requirement: Tool call locations, raw input and raw result are kept
The server SHALL keep the file locations a tool call names, each a path and an optional line, and the tool call's raw input and raw result as text: a JSON string as its text, any other value as indented JSON. The server SHALL format a raw value only as far as its bound, so a raw value whose indented form is far larger than the message that carried it costs no more than its bound to keep.

#### Scenario: A location
- **WHEN** the agent reports a tool call with location `/p/main.rs` line 12
- **THEN** the entry holds that path and line

#### Scenario: Raw input that is text
- **WHEN** the agent reports a tool call whose raw input is the JSON string `*** Begin Patch\n+hi\n`
- **THEN** the entry's raw input is that text, with its line break

#### Scenario: Raw input that is an object
- **WHEN** the agent reports a tool call whose raw input is `{"command":"pwd"}`
- **THEN** the entry's raw input is that object as indented JSON

#### Scenario: Deeply nested raw input
- **WHEN** the agent reports a tool call whose raw input is 120 nested arrays around four million zeros, in one 8 MiB line
- **THEN** the entry's raw input is the start of its indented form, 16 KiB at most and ending with `…`, and the session and every other session carry on

### Requirement: Tool call content is bounded
One content item SHALL hold at most 64 KiB: a text item keeps its start, a file change its first lines, and command output its end, dropping whole lines from its start. A file change's size SHALL count each kept line with 4 bytes more for its sign and separators and each hunk with 64 bytes more, so a change of many short or empty lines is bounded like any other. A tool call SHALL hold at most 32 items and 256 KiB of items, where an item counts its text, its paths and, for command output, its command line, directory and exit signal, and command output counts as the full 64 KiB it may grow to, whatever it holds yet, so a call keeps at most three outputs and counts the rest as left out; 32 locations; and 16 KiB each of raw input and raw result. A path (a location's, a file change's or its source's, or a command's directory) SHALL be cut at 4 KiB. A terminal id longer than 1 KiB SHALL be ignored, its output not kept. What is left out SHALL be counted in the entry.

#### Scenario: Output past the bound
- **WHEN** a command prints 200 KiB of lines
- **THEN** the entry's output item holds the last lines, at most 64 KiB of them, and counts the bytes dropped before them

#### Scenario: A long text item
- **WHEN** the agent reports a text content block of 100 KiB
- **THEN** the entry holds its first 64 KiB, marked as cut

#### Scenario: Too many items
- **WHEN** the agent reports a tool call with 40 content items
- **THEN** the entry holds the first 32 and counts 8 more

#### Scenario: More command outputs than fit
- **WHEN** the agent reports a tool call with five terminals, each with a short command line
- **THEN** the entry holds the first three outputs, each able to grow to 64 KiB, and counts two more as left out

#### Scenario: The log's bound still holds
- **WHEN** an agent's tool calls fill the log past 16 MiB
- **THEN** the oldest entries are dropped whole, as before, and the log stays within its bound

#### Scenario: A file of empty lines
- **WHEN** the agent reports a diff that adds a file of 300,000 empty lines
- **THEN** the entry's file change holds its first 16,384 lines or fewer, within 64 KiB counted with each line's 4 bytes, and counts the rest as not kept

#### Scenario: Long location paths
- **WHEN** the agent reports a tool call with 40 locations, each a 64 KiB path
- **THEN** the entry holds 32 locations, each path cut at 4 KiB

### Requirement: Clients hold the same tool content as the server
A client that applies the server's transcript events SHALL hold the same tool call content as the server, bounds included. A client SHALL apply the tool content bounds itself to every event it applies: content past them SHALL be dropped and counted as the server counts it, so a client never holds more than the bounds whatever it is sent, and content within them SHALL be kept unchanged. Every kept text of a tool call SHALL have its control characters other than line breaks and tabs replaced, as message text has.

#### Scenario: Bounded output on both sides
- **WHEN** a command prints 200 KiB of lines while a client is attached
- **THEN** the client's copy of the output item equals the server's, text and dropped byte count alike

#### Scenario: Control characters in a path
- **WHEN** the agent reports a file change whose path holds an escape character
- **THEN** the kept path has that character replaced

#### Scenario: Content past the bounds from a server
- **WHEN** a client applies a tool call update carrying 40 content items and a 100 KiB raw input
- **THEN** its copy of the entry holds 32 items and counts at least 8 more, and its raw input is cut at 16 KiB ending with `…`

#### Scenario: A hunk numbered past the largest line number
- **WHEN** a client receives a file change whose hunk starts at line 4,294,967,295 and holds two lines
- **THEN** the event is refused as malformed, that zone shows its session broken with the reason, and Brindle and its other zones carry on

### Requirement: An unreadable content item loses only itself
A content item or a location the server can't read SHALL be left out, and the rest of the tool call's update SHALL be applied. A content or a list of locations that isn't a list SHALL count as one item. The tool call SHALL count what couldn't be read among the items left out, and the log SHALL get one notice for the tool call saying how many there were. The same update sent again SHALL NOT raise the count.

#### Scenario: One bad item
- **WHEN** the agent reports a tool call titled `Edit a.rs` with status `in_progress` and two content items, the first a diff with no path
- **THEN** the entry shows `in_progress`, holds the second item, and counts one left out, and a notice says one item of `Edit a.rs` couldn't be read

#### Scenario: Content that isn't a list
- **WHEN** the agent asks permission twice for tool call `call_1` with the content `"a diff"`
- **THEN** the call counts one item left out, and the log has one notice of it

### Requirement: A permission request's tool call is kept with the call
When a permission request describes the tool call it asks about, the server SHALL apply that description's content, locations and raw input to the tool call's entry before adding the permission request, adding the entry when the log has none for that call. The description's title SHALL stay the permission request's own and SHALL NOT change the tool call's title, kind or status.

#### Scenario: Content only in the request
- **WHEN** the agent reports tool call `call_1` with no content, then asks permission for `call_1` with a diff of `/p/a.txt` in the request
- **THEN** the entry for `call_1` holds that file change, and the permission request follows it in the log

#### Scenario: A request for a call the log doesn't have
- **WHEN** the agent asks permission for `call_9`, which it never reported, with a title and a raw input
- **THEN** the log gains a tool call entry for `call_9` with that raw input, then the permission request

#### Scenario: The request's title differs
- **WHEN** tool call `call_1` is titled `Write a.txt` and the agent asks permission for it with the title `Allow writing a.txt?`
- **THEN** the tool call's title is still `Write a.txt`, and the permission request's is `Allow writing a.txt?`

### Requirement: An agent session can start by choosing
A client SHALL be able to start an agent session that, once its agent has answered `initialize`, starts no conversation and waits for a choice, its state saying it is choosing. A client attached to it SHALL then be able to choose one of the agent's conversations by its id, which the server SHALL continue in the session's directory as it continues any conversation, or to choose a new one, which the server SHALL start. A choice made when the session isn't choosing SHALL be refused with an error.

#### Scenario: Waiting for a choice
- **WHEN** a client starts an agent session that is to choose, and its agent answers `initialize`
- **THEN** the agent receives no `session/new`, and attached clients are told the agent is choosing

#### Scenario: A conversation chosen
- **WHEN** a client then chooses the conversation `s7`, and the agent offers `session/resume`
- **THEN** the agent receives `session/resume` for `s7` in the session's directory, and the session becomes ready with that conversation

#### Scenario: Chosen with a replay
- **WHEN** the agent offers only `session/load` and a client chooses `s7`
- **THEN** the session's log holds the conversation as the agent replays it, after a notice that it continues an earlier conversation

#### Scenario: A new conversation chosen
- **WHEN** a client chooses a new conversation
- **THEN** the agent receives `session/new`, and the session becomes ready as a newly started one does

#### Scenario: A prompt before the choice
- **WHEN** a client sends a prompt to a session that is choosing, then chooses a new conversation
- **THEN** the client is told the prompt is waiting, and the agent receives `session/new`, then the prompt

#### Scenario: A choice out of turn
- **WHEN** a client chooses a conversation in a session whose agent is already ready
- **THEN** it gets an error saying the session isn't choosing

#### Scenario: Across a restart
- **WHEN** a session is choosing, the core restarts, and a client attaches the session
- **THEN** the replay says the agent is choosing, and a choice is carried out

### Requirement: Listing an agent's conversations
A client attached to an agent session whose agent is ready or choosing SHALL be able to ask for the agent's earlier conversations in the session's directory, a page at a time. The server SHALL answer with each conversation's id, its title and when it was last active, as the agent gives them, and with what to ask for the next page when there is one. Conversations of any other directory SHALL be left out, whether or not the agent leaves them out. The server SHALL keep no list.

#### Scenario: A page of conversations
- **WHEN** a client asks, and the agent answers `session/list` with two conversations of the session's directory, titled `Fix the upload test` and `Add paging`
- **THEN** the client receives both, each with its id, title and time

#### Scenario: Only this directory
- **WHEN** the agent's answer also holds a conversation whose directory is another
- **THEN** the client's reply leaves it out

#### Scenario: The next page
- **WHEN** the agent's answer has a cursor for more, and the client asks again with it
- **THEN** the agent receives `session/list` with that cursor, and the client receives the next conversations

#### Scenario: Listed by a choosing agent
- **WHEN** a client asks a session that is choosing
- **THEN** it receives the agent's conversations, and the session is still choosing

#### Scenario: None
- **WHEN** the agent has no conversation in the session's directory
- **THEN** the client receives an empty list, with nothing more to ask for

### Requirement: Refusing a list
A request for an agent's conversations SHALL be refused with an error saying why when the agent doesn't offer a list, when the agent is neither ready nor choosing, when an earlier list for the session hasn't been answered, and when the agent answers with an error, whose message SHALL be given. An agent that needs a login to list SHALL be shown as needing one, as for any request that does, and SHALL return to what it was doing after the login. A list out when the agent process it was sent to stops (it exits, is lost with its holder, is hung up to be started again, or its session's ACP handling fails) SHALL be refused at that moment saying why, and a later list request SHALL NOT be refused as one in progress.

#### Scenario: An agent without a list
- **WHEN** a client asks for the conversations of an agent that doesn't offer `session/list`
- **THEN** it gets an error saying the agent can't list conversations, and the agent receives nothing

#### Scenario: One list at a time
- **WHEN** a client asks for a list, and asks again before the agent has answered
- **THEN** the second request gets an error saying a list is in progress

#### Scenario: The agent's error
- **WHEN** the agent answers `session/list` with an error whose message is `index unavailable`
- **THEN** the client gets an error holding `index unavailable`

#### Scenario: A login to list
- **WHEN** a choosing agent answers `session/list` with the error that a login is needed, and the user logs in
- **THEN** the session says a login is needed, and is choosing again once the login succeeds

#### Scenario: A list out at a restart
- **WHEN** a list request is out to an agent that needs a login, and the client restarts the agent after a terminal login
- **THEN** the list request gets an error saying the agent is started again, and a list asked for once the new agent is ready goes to it

### Requirement: Listed conversations are bounded
A reply SHALL hold at most 256 conversations, with titles made one line and cut at 256 characters, and ids and times bounded as other agent text is. A conversation the server can't read SHALL be left out without losing the others.

#### Scenario: A long page
- **WHEN** the agent answers with 400 conversations and a cursor
- **THEN** the client receives the first 256 and can ask for more

#### Scenario: One unreadable conversation
- **WHEN** the agent's answer holds three conversations, the second with no id
- **THEN** the client receives the first and the third

#### Scenario: A title of several lines
- **WHEN** a conversation's title is a whole prompt of several lines
- **THEN** the client receives it as one line of at most 256 characters

### Requirement: The agent's commands are kept
The server SHALL keep the latest list of slash commands the agent offers: each command's name, description and input hint. A new list from the agent SHALL replace the old one. The list SHALL be sent to attached clients when it changes, SHALL be in every replay, and SHALL survive detaches, core restarts and upgrades.

#### Scenario: Commands offered
- **WHEN** the agent sends its available commands `compact` and `review`, the second with the input hint `optional review instructions`
- **THEN** an attached client receives both commands, the second with its hint

#### Scenario: Replaced
- **WHEN** the agent sends commands `a` and `b`, then a list holding only `c`
- **THEN** the session's commands are `c` alone

#### Scenario: Replayed
- **WHEN** a session whose agent offered two commands is detached and a client attaches it
- **THEN** the replay holds both commands

#### Scenario: The same list again
- **WHEN** the agent sends the command list it already sent
- **THEN** attached clients receive nothing for it

#### Scenario: A conversation longer than a page
- **WHEN** a client attaches a session whose conversation is longer than the page an attach sends, and whose agent offered commands and options
- **THEN** the replay holds the newest page of entries, and both lists whole

### Requirement: Only commands that can be typed are kept
A command whose name is empty, or holds whitespace, a control character or `/`, or starts with `brindle:`, SHALL be left out. At most 256 commands SHALL be kept, with texts bounded as tool call titles are. Typeable commands left out, past the count or for room, SHALL be said in a `normal` warning naming how many aren't listed and saying they can still be typed; commands that can't be typed or read SHALL be counted in one `detail` notice of how many were offered and kept.

#### Scenario: A name with a space
- **WHEN** the agent offers commands `review` and `do thing`
- **THEN** the session's commands are `review` alone

#### Scenario: A name in Brindle's own space
- **WHEN** the agent offers commands `review` and `brindle:model`
- **THEN** the session's commands are `review` alone, and a `detail` notice says 2 were offered and 1 is kept

#### Scenario: Too many commands
- **WHEN** the agent offers 300 commands that can be typed
- **THEN** the first 256 are kept, and a `normal` warning says the last 44 aren't listed and can still be typed

### Requirement: The agent's session options are kept
The server SHALL keep the latest list of session options the agent offers: each option's name, description, category (mode, model, model configuration, thinking level, or the agent's own name for another), and either its choices with the current one or an on/off value. Choices the agent groups SHALL keep their group's name. The list SHALL be sent to attached clients when it changes, SHALL be in every replay, and SHALL survive detaches, core restarts and upgrades.

#### Scenario: Options at the start
- **WHEN** the agent answers `session/new` with a `model` option whose current value is `opus` and a `mode` option whose current value is `auto`
- **THEN** an attached client receives both options with their choices and current values

#### Scenario: The agent changes an option
- **WHEN** the agent then reports its options with the model `sonnet`
- **THEN** attached clients receive the options with `sonnet` current

#### Scenario: A toggle
- **WHEN** the agent offers a boolean option `Fast mode` that is off
- **THEN** the session's options hold it as an on/off option that is off

#### Scenario: Kept across a restart
- **WHEN** a session has options, the core restarts, and a client attaches the session
- **THEN** the replay holds the same options

### Requirement: Session options are bounded
At most 32 options SHALL be kept, each with at most 256 choices of at most 16 efforts, each effort kept whole, texts bounded as tool call titles are. An option the server can't read, or of an unknown kind, SHALL be left out without losing the others, and counted in one `detail` notice. Options, choices, and efforts that can be set and are left out SHALL be said in a `normal` warning naming the counts. A select's current choice SHALL always be among its kept choices.

#### Scenario: One unreadable option
- **WHEN** the agent offers three options, the second with no name
- **THEN** the first and third are kept, and a notice says one option couldn't be read

#### Scenario: An option of an unknown kind
- **WHEN** the agent offers an option of type `slider`
- **THEN** it is left out, and the other options are kept

#### Scenario: Too many choices
- **WHEN** the agent offers a model option with 300 choices whose current choice is the 280th
- **THEN** the option keeps 256 choices, the current one among them, and a `normal` warning names the option and says the last 44 of its choices aren't listed

### Requirement: Session modes are an option
When an agent offers session modes and no option of category mode, the server SHALL present the modes as one option of category mode whose choices are the modes and whose current value is the current mode, and SHALL follow the agent's mode updates. When the agent offers an option of category mode, its session modes SHALL NOT add a second one.

#### Scenario: Modes only
- **WHEN** the agent answers `session/new` with modes `default` and `plan`, current `default`, and no config options
- **THEN** the session's options are one mode option with those two choices and `default` current

#### Scenario: The agent changes its mode
- **WHEN** that agent then reports its current mode as `plan`
- **THEN** attached clients receive the mode option with `plan` current

#### Scenario: Both offered
- **WHEN** the agent answers `session/new` with modes and with a config option of category mode
- **THEN** the session's options hold one mode option, the config option

### Requirement: An agent's model list is an option
When an agent offers a list of models and no option of category model, the server SHALL present the list as one option of category model whose choices are the models and whose current value is the current model. When the agent offers an option of category model, its model list SHALL NOT add a second one. A model list the server can't read SHALL be left out, and the session's other options kept.

#### Scenario: A model list only
- **WHEN** the agent answers `session/new` with models `default`, `sonnet` and `haiku`, current `default`, and no config options
- **THEN** the session's options hold one model option with those three choices and `default` current

#### Scenario: Set from the list
- **WHEN** a client sets that model option to `sonnet`
- **THEN** the agent receives `session/set_model` for `sonnet`, and attached clients receive the model option with `sonnet` current

#### Scenario: Both offered
- **WHEN** the agent answers `session/new` with a model list and with a config option of category model
- **THEN** the session's options hold one model option, the config option

### Requirement: A client sets a session option
A client attached to an agent session SHALL be able to ask for one option to be set to one value. The server SHALL ask the agent only when the agent is ready, the option is one the session holds, and the value is one of its choices or an on/off value for an on/off option; otherwise it SHALL refuse with an error saying why. The agent's answer SHALL become the session's options. A request naming the option's current value SHALL succeed and send nothing.

#### Scenario: Model changed
- **WHEN** a client sets the `model` option to `sonnet`, one of its choices, and the agent answers with its options, `sonnet` current
- **THEN** the agent received the request for `sonnet`, and every attached client receives the options with `sonnet` current

#### Scenario: A value that wasn't offered
- **WHEN** a client sets the `model` option to `gpt`, which isn't among its choices
- **THEN** it gets an error naming the option and the value, and the agent receives nothing

#### Scenario: Before the agent is ready
- **WHEN** a client sets an option before the agent has answered `session/new`
- **THEN** it gets an error saying the agent isn't ready

#### Scenario: A mode that came from session modes
- **WHEN** the session's mode option came from the agent's session modes and a client sets it to `plan`
- **THEN** the agent receives `session/set_mode` for `plan`, and attached clients receive the mode option with `plan` current

#### Scenario: During a turn
- **WHEN** a client sets the mode option while a turn is running
- **THEN** the agent receives the request, and the turn goes on

### Requirement: One option change at a time
While the agent hasn't answered a request to set an option, the server SHALL refuse another for that session with an error saying a change is in progress.

#### Scenario: A second change
- **WHEN** a client sets the model, and sets the thinking level before the agent has answered
- **THEN** the second request gets an error saying a change is in progress, and the agent receives only the first

### Requirement: An agent's refusal to change an option is shown
When the agent answers a request to set an option with an error, the session's options SHALL stay as they were, and the log SHALL get a notice naming the option, the value and the agent's message.

#### Scenario: Refused by the agent
- **WHEN** a client sets the model to `opus` and the agent answers with an error whose message is `not available on this plan`
- **THEN** the options are unchanged, and the conversation gets a notice saying the agent didn't change the model to `opus`: `not available on this plan`

### Requirement: Commands and options last one run of the agent
When a session's agent stops, by exiting, failing, being lost, or being hung up to start again, the server SHALL empty the session's commands and options and tell attached clients, and SHALL forget a change of option that was waiting for an answer. The agent that runs next in the session SHALL fill them again, from its answer to whichever request starts or continues its conversation and from its updates.

#### Scenario: The agent exits
- **WHEN** a session has commands and options and its agent exits
- **THEN** attached clients are told both lists are empty, and a later replay holds neither

#### Scenario: Continued
- **WHEN** that session's conversation is continued, and the new agent answers `session/resume` with a `mode` option and sends its commands
- **THEN** attached clients receive the options and the commands

#### Scenario: Continued by a load
- **WHEN** a conversation is continued by `session/load`, whose answer holds modes `default` and `plan`
- **THEN** the session's options are one mode option with those choices

#### Scenario: A change in flight
- **WHEN** a client sets the model, the agent exits before answering, and the conversation is continued
- **THEN** a client can set an option again, with no error about a change in progress

#### Scenario: Setting while stopped
- **WHEN** a client sets an option while the session's agent is stopped
- **THEN** it gets an error saying the agent isn't ready

### Requirement: A replayed conversation's commands and options
While an agent replays a conversation it was asked to load, the commands, options and modes it reports SHALL change the session's lists as at any other time, whether or not the replay is shown, and SHALL NOT be counted among the updates a hidden replay left out, and SHALL NOT add a mode notice. The options the agent's answer gives once the replay ends SHALL be the session's.

#### Scenario: Modes replayed
- **WHEN** a hidden replay of 7 updates also holds two mode updates, and the load's answer gives the mode `default`
- **THEN** the session's mode is `default`, the notice counts 7 updates, and no mode notice was added for the replayed ones

### Requirement: A change of mode is recorded
When an option of category mode gets a different current value, the server SHALL add a notice to the log naming the new mode, whether a client or the agent changed it. The first options a session's first agent gives SHALL add none, and other categories SHALL add none. When a later agent in the session starts in a mode other than the one the conversation last had, the server SHALL set the kept mode back without a notice, and SHALL add the notice only when the mode stays different. While a continued conversation's values are set back, the changes they make SHALL add no mode notice.

#### Scenario: The user changes the mode
- **WHEN** a client sets the mode option to the choice named `Plan` and the agent confirms it
- **THEN** the conversation gets a notice `Mode: Plan`

#### Scenario: The agent changes its own mode
- **WHEN** the agent reports its options with the mode `Accept edits` current, with no client having asked
- **THEN** the conversation gets a notice `Mode: Accept edits`

#### Scenario: The model changes
- **WHEN** the model option's current value changes
- **THEN** no notice is added

#### Scenario: Continued in another mode
- **WHEN** a session's mode was `Plan`, its agent exits, and the continued agent starts in the mode `Default` and accepts the mode `Plan` set back
- **THEN** no mode notice is added, and the mode is `Plan`

#### Scenario: Continued in another mode that stays
- **WHEN** a session's mode was `Plan`, its agent exits, and the continued agent starts in the mode `Default` and refuses the mode `Plan` set back
- **THEN** the conversation gets a notice `Mode: Default`

#### Scenario: Continued in the same mode
- **WHEN** a session's mode was `Plan`, its agent exits, and the continued agent starts in `Plan`
- **THEN** no mode notice is added

### Requirement: Every transcript event fits one message
Every transcript event the server sends, live, replayed or fetched, SHALL fit in one client protocol message, whatever the agent sends. The server SHALL bound every field an agent fills. An event still too large SHALL NOT be kept or sent: the session's handling SHALL fail with a message naming the event's kind, entry, size and the limit, shown in the zone and logged. An identifier the server sends back unchanged SHALL never be cut: one too long SHALL be left out or refused, saying why.

#### Scenario: A large file change reaches the client
- **WHEN** the agent reports a tool call that creates a file of 300,000 empty lines while a client is attached
- **THEN** the client receives the tool call with its file change, bounded and with the rest counted as not kept, and every later update of the turn

#### Scenario: An attach after a large tool call
- **WHEN** a client attaches a session whose newest entry is a tool call holding 32 command outputs, each with a 64 KiB command line
- **THEN** the replay holds that entry, its content and the session's state, and the client's copy equals the server's log from the page's first entry on

#### Scenario: A session id too long to keep
- **WHEN** the agent answers `session/new` with a session id of 2 KiB
- **THEN** the agent's start fails with a message saying its session id is longer than 1 KiB, and nothing is sent to the agent in that session's name

#### Scenario: A stop reason the server doesn't know
- **WHEN** the agent ends a turn with a stop reason of its own named with 100 KiB of text
- **THEN** the turn ends with that stop reason's name cut as a title is, and an attached client receives it

### Requirement: Prompts carry attachments
A client SHALL be able to send, with a prompt's text, a list of attachments of three kinds: a link to a file, by its path and name, text with a name, and an image with a name. The server SHALL send them to the agent after the prompt's text, in the client's order, except one with a place in the text (requirement "An attachment's place in a prompt"), and SHALL record them in the user message's log entry, where every attached client and every replay SHALL have them.

#### Scenario: A prompt with a link and a text
- **WHEN** a client sends the prompt `why does this fail?` with a text attachment named `cargo test` and a link to `src/main.rs`
- **THEN** the agent receives the prompt's text, then the attachment `cargo test`, then the link, and the log's user entry lists both attachments in that order

#### Scenario: Replayed
- **WHEN** that session is detached and a client attaches it
- **THEN** the replay holds the user message with its two attachments

#### Scenario: A prompt without attachments
- **WHEN** a client sends a prompt with no attachments
- **THEN** the agent receives the text alone, as before

#### Scenario: A prompt with an image
- **WHEN** a client sends the prompt `what is wrong here?` with a PNG image named `screenshot.png`
- **THEN** the agent receives the prompt's text, then the image, and the log's user entry lists the image by its name, type and size, with none of its bytes

### Requirement: Attached text is kept beside the log
The server SHALL keep a text attachment's text in a file of its own, in a directory private to the user on the agent's host, and SHALL NOT put the text in the log, the queue slot or a checkpoint: those SHALL hold its name, its size and the server's id for it. The file SHALL be named by that id alone, and SHALL NOT be writable once written.

#### Scenario: The log holds a reference
- **WHEN** a client sends a prompt with a 100 KiB text attachment
- **THEN** the log's user entry holds the attachment's name, size and id, and a replay of the session is no larger for the text

#### Scenario: A hostile name
- **WHEN** a client attaches text under the name `../../etc/passwd`
- **THEN** the text is kept in a file named by its id inside the session's attachment directory, and nothing is written elsewhere

#### Scenario: Private
- **WHEN** a text attachment has been kept on Linux
- **THEN** its directory is accessible to the user alone, and its file can't be written

### Requirement: Where attached text is kept
The directory that keeps attached text SHALL be the attachments directory the session was started with, when it was given one, else `attachments` under the user's cache directory on the agent's host: `$BRINDLE_CACHE_DIR` when set, else `$XDG_CACHE_HOME/brindle`, else `~/.cache/brindle`, and on Windows `%LOCALAPPDATA%\brindle\cache`. It SHALL NOT be the terminal server's own directory, so kept text is on disk and is still there after a reboot.

#### Scenario: The default place
- **WHEN** neither `BRINDLE_CACHE_DIR` nor `XDG_CACHE_HOME` is set and a text attachment is kept for a user whose home is `/home/u`
- **THEN** its file is under `/home/u/.cache/brindle/attachments/`

#### Scenario: Named by the environment
- **WHEN** the terminal server was started with `BRINDLE_CACHE_DIR=/tmp/case-7`
- **THEN** kept text is written under `/tmp/case-7/attachments/`, and nothing is written under the user's own cache directory

#### Scenario: Named when the session started
- **WHEN** a client starts an agent session with the attachments directory `/data/brindle` and attaches a text
- **THEN** its file is under `/data/brindle/`, whatever `BRINDLE_CACHE_DIR` says

### Requirement: An attachments directory must be private
The server SHALL make a missing attachments directory, accessible to the user alone, and SHALL check an existing one as it checks its own directory: not a link, the user's own, and writable by no one else. It SHALL NOT keep text in a directory that fails, or in a path that isn't absolute: each attach SHALL be refused with an error naming the path and what is wrong with it.

#### Scenario: Made when missing
- **WHEN** a session's attachments directory doesn't exist and a client attaches a text
- **THEN** the directory is made, accessible to the user alone, and the text is kept in it

#### Scenario: Open to others
- **WHEN** a session was started with an attachments directory that other users can write to, and a client attaches a text
- **THEN** it gets an error naming the directory and saying others can write to it, and nothing is written

### Requirement: A client can read an attachment's text
A client attached to an agent session SHALL be able to read a kept attachment, text or image, by its id, a piece at a time from a place in it that the client names, each answer saying how long the whole is. Read from its start to its end, the pieces SHALL be exactly the bytes that were sent. A request for an id the session doesn't hold, or whose file is no longer kept, SHALL be refused with an error saying so.

#### Scenario: Read back
- **WHEN** a client sent a text attachment holding `error: mismatched types`, and later asks for that attachment's text
- **THEN** it receives `error: mismatched types`

#### Scenario: After a reattach
- **WHEN** a client detaches, another attaches the session, and asks for the attachment listed in the replay
- **THEN** it receives the same text

#### Scenario: An unknown id
- **WHEN** a client asks for attachment 99 of a session that has kept three
- **THEN** it gets an error saying there is no such attachment

#### Scenario: An image in pieces
- **WHEN** a client reads a kept 3 MiB image from its start, asking for the next piece each time one arrives
- **THEN** the pieces together are the 3 MiB that were sent, and each answer said the whole is 3 MiB

### Requirement: Prompt attachments are bounded
The server SHALL refuse, with an error saying why, a prompt with more than 8 attachments or more than 8 MiB of images, an attachment over 5 MiB, and an attachment that would bring what the session keeps over 64 MiB; nothing of a refused prompt SHALL be added to the log, queued or kept. An attachment's name and a link's path SHALL have their control characters replaced as prompt text has; a kept text SHALL be kept exactly as it was sent.

#### Scenario: Too many
- **WHEN** a client sends a prompt with 9 attachments
- **THEN** it gets an error naming the limit of 8, and the agent receives nothing

#### Scenario: A text that is too long
- **WHEN** a client starts sending a text attachment of 6 MiB
- **THEN** it gets an error naming the 5 MiB limit before any of the text is sent

#### Scenario: The store is full
- **WHEN** a session keeps 64 MiB of attachments and a client attaches more
- **THEN** it gets an error saying how much the conversation's attachments hold

#### Scenario: A refused prompt keeps nothing
- **WHEN** a client attaches a text and its prompt is then refused because the agent needs a login
- **THEN** no file for that text remains

#### Scenario: Too many image bytes
- **WHEN** a client sends a prompt naming three images of 3 MiB each
- **THEN** it gets an error naming the 8 MiB limit for a prompt's images, and the agent receives nothing

#### Scenario: Kept as sent
- **WHEN** a client attaches a text holding a tab, a carriage return and an escape character, and reads it back
- **THEN** it receives those same bytes

### Requirement: A linked file is named by its place on the agent's host
The server SHALL send a link to the agent as a file URI for the path resolved on the agent's host: a relative path against the session's working directory, and `~` as the session's home. The log SHALL keep the path as the client gave it. The server SHALL NOT read the file or check that it exists.

#### Scenario: A relative path
- **WHEN** a session's working directory is `/home/u/proj` and a client attaches a link to `src/main.rs`
- **THEN** the agent receives a link to `file:///home/u/proj/src/main.rs`, and the log entry's link reads `src/main.rs`

#### Scenario: A path with a space
- **WHEN** a client attaches a link to `/home/u/my notes.md`
- **THEN** the agent receives a link to `file:///home/u/my%20notes.md`

#### Scenario: A file that isn't there
- **WHEN** a client attaches a link to a path that doesn't exist
- **THEN** the prompt is sent with the link, and the session carries on

### Requirement: Attached text reaches every agent
The server SHALL send a text attachment of at most 64 KiB as embedded context, named, to an agent that says it accepts embedded context. A larger one, and any text attachment for an agent that doesn't accept embedded context, SHALL be sent as a link to the file that keeps it. Either way the agent SHALL be given the whole text: the server SHALL NOT shorten an attachment.

#### Scenario: Embedded
- **WHEN** the agent accepts embedded context and a client sends a prompt with a text attachment `cargo test` holding `error: mismatched types`
- **THEN** the agent receives the prompt's text and a separate embedded text named `cargo test` holding `error: mismatched types`

#### Scenario: A large text
- **WHEN** that agent is sent a text attachment of 200 KiB
- **THEN** it receives a link to a file on its host that holds the 200 KiB, and the text isn't in the prompt

#### Scenario: An agent without embedded context
- **WHEN** the agent doesn't accept embedded context and a client sends a prompt with a 1 KiB text attachment
- **THEN** the agent receives a link to the file that keeps it

#### Scenario: Whole
- **WHEN** a client sends a text attachment of exactly 256 KiB
- **THEN** the file the agent is linked to holds all 256 KiB

### Requirement: Attachments stay with a queued or held prompt
A prompt that waits in the queue slot, or is held there, SHALL keep its attachments: in what attached clients are told, in every replay, across detaches, core restarts and upgrades, and when it is sent, by the queue or by a client sending it again.

#### Scenario: Queued with an attachment
- **WHEN** a client sends a prompt with a text attachment during a turn, and the turn ends with `end_turn`
- **THEN** the agent receives the queued prompt with its attachment

#### Scenario: Held across a restart
- **WHEN** a prompt with a text attachment is held, the core restarts, and a client attaches the session and sends the held prompt again
- **THEN** the agent receives the prompt with its attachment's text

### Requirement: Kept text is removed when nothing refers to it
While its session lives, the server SHALL remove a kept text when its queued or held prompt is discarded, when its log entry is dropped by the log's bound, and when a client that attached it detaches or disconnects before a prompt took it. A kept text that is missing when its prompt is sent SHALL be left out, with a notice naming it, and the prompt SHALL still be sent.

#### Scenario: Discarded
- **WHEN** a client discards a waiting prompt that has a text attachment
- **THEN** the slot is empty, the agent never receives the prompt, and the attachment's file is gone

#### Scenario: A client that never sent
- **WHEN** a client attaches a text and disconnects without sending a prompt
- **THEN** no file for that text remains

#### Scenario: A missing file
- **WHEN** a held prompt's kept text has been deleted from the directory, and a client sends the prompt again
- **THEN** the agent receives the prompt without that attachment, and the conversation gets a notice naming it

### Requirement: Kept text outlasts its session
When an agent session ends, the text kept for it SHALL stay for the number of days the session was started with, 14 when it was given none, so that a link the agent was given still leads to its file if the conversation is taken up again, and SHALL then be removed. A session started with 0 days SHALL have its kept text removed when it ends. The server SHALL NOT remove the directory of a session that is still live, however old its files.

#### Scenario: Still there after the session
- **WHEN** an agent session with a kept attachment is closed, and its directory is looked at an hour later
- **THEN** the attachment's file is still there

#### Scenario: Gone after its time
- **WHEN** a session started with no keep time ended 15 days ago, and the terminal server starts
- **THEN** that session's attachment directory is removed

#### Scenario: A shorter time
- **WHEN** a session started with a keep time of 2 days ended 3 days ago, and another session using the same attachments directory ends
- **THEN** the first session's attachment directory is removed

#### Scenario: Zero days
- **WHEN** a session started with a keep time of 0 days is closed
- **THEN** its attachment directory is gone at once

#### Scenario: A long-lived session
- **WHEN** a live session's kept text is 30 days old and another session ends
- **THEN** the live session's text is still there

#### Scenario: After a reboot
- **WHEN** the machine is restarted a day after a session kept an attachment
- **THEN** the attachment's file is still at the path the agent was given

#### Scenario: A stopped agent isn't the session's end
- **WHEN** a session started with a keep time of 0 days has a kept attachment, and its agent exits while its zone stays open
- **THEN** the attachment's file is still there, and a client can still read it

#### Scenario: Continued with a held prompt
- **WHEN** a session holds a prompt with a kept attachment, its agent exits, the conversation is continued, and a client sends the prompt again
- **THEN** the continued agent receives the prompt with the attachment

### Requirement: A new conversation starts with its starting values
A client starting an agent session SHALL be able to give starting values for its session options, each an option and a text or on/off value. When the agent answers `session/new`, the server SHALL set them one at a time before the agent is ready: model options first, then the rest in the order given. A value equal to the current one SHALL send nothing. Until the last is answered or skipped, option changes SHALL be refused as not ready, and prompts SHALL wait.

#### Scenario: Set before ready
- **WHEN** a client starts an agent session with the values `mode` `plan` and `model` `sonnet`, and the agent answers `session/new` with mode `default` and model `opus`
- **THEN** the agent receives a request setting the model to `sonnet`, then, once that is answered, one setting the mode to `plan`, and only after that answer does the client receive the agent's state as ready, with both values current

#### Scenario: A prompt while they are set
- **WHEN** a client sends a prompt before the agent has answered the last starting value
- **THEN** the client is told the prompt is waiting, and the agent receives it only after answering the last starting value

#### Scenario: Already current
- **WHEN** a starting value names the option's current value
- **THEN** the agent receives no request for it

#### Scenario: Each against the options as they are
- **WHEN** the agent's answer to the model's set drops its `fast` option, and a starting value names `fast`
- **THEN** the value for `fast` is said to be one the agent doesn't offer, and no request for it is sent

### Requirement: How a starting value names an option and a choice
A starting value's option SHALL be the first option of that category when it names a category (`mode`, `model`, `model_config`, `thought_level`, ignoring case), else the option with that id, else the option with that name ignoring case. A text SHALL match the choice with that value, else the choice with that name ignoring case, else with that value ignoring case. An on/off value SHALL match an on/off option, or a choice named or valued `on`/`off` or `true`/`false`.

#### Scenario: By category
- **WHEN** a starting value names `thought_level` with `high`, and the agent's option `effort` has category thinking level and a choice `high`
- **THEN** the agent is asked to set `effort` to `high`

#### Scenario: A choice by its name
- **WHEN** a starting value names `mode` with `plan`, and the agent's mode choices are valued by URL with the names `Agent`, `Plan` and `Autopilot`
- **THEN** the agent is asked to set its mode to the choice named `Plan`

#### Scenario: On for a two-choice option
- **WHEN** a starting value names `fast` with on, and the agent's `fast` option is a choice of `off` and `on`
- **THEN** the agent is asked to set `fast` to `on`

#### Scenario: A toggle
- **WHEN** a starting value names `Fast mode` with the text `on`, and the agent offers an on/off option named `Fast mode`
- **THEN** the agent is asked to turn it on

### Requirement: A starting value that can't be set is said
A starting value that names no option the agent offers, or a choice the option doesn't list, SHALL send nothing and add a warning notice to the log naming it. A set the agent refuses SHALL add the notice an option change the agent refuses adds. Neither SHALL stop the other values or keep the agent from becoming ready.

#### Scenario: No such option
- **WHEN** a starting value names `speed`, and the agent offers no option of that category, id or name
- **THEN** the log gets a notice saying the starting option `speed` isn't one the agent offers, and the agent becomes ready

#### Scenario: No such choice
- **WHEN** a starting value names `model` with `gpt`, which the model option doesn't list
- **THEN** the agent receives no request for the model, and the log gets a notice saying the starting value `gpt` for `Model` isn't one the agent offers

#### Scenario: The agent refuses one
- **WHEN** the agent answers the model's set with an error `not available on this plan`, and a mode value follows
- **THEN** the log gets a notice that the agent didn't change the model, the mode is still set, and the agent becomes ready

### Requirement: Starting values are for new conversations
Starting values SHALL be set only when the session's conversation is started by `session/new`, including a new conversation chosen in a choosing session and a `session/new` made again after a login. A conversation continued by `session/resume` or `session/load` SHALL NOT get them, and once any conversation of the session is ready they SHALL NOT be set again. A continued conversation gets its own kept values back instead (see "A continued conversation gets its option values back").

#### Scenario: After a login
- **WHEN** a session with starting values gets `-32000` from `session/new`, the client logs in, and the agent then answers `session/new`
- **THEN** the starting values are set before the agent is ready

#### Scenario: Continued
- **WHEN** a session with starting values continues a conversation by `session/resume`
- **THEN** the agent receives no request setting an option to a starting value, and becomes ready

#### Scenario: Not again on a continue
- **WHEN** a session's starting values were set, its agent exits, and its conversation is continued by an agent that answers with the values the conversation had
- **THEN** the agent receives no request to set an option

### Requirement: Starting values are bounded
A start SHALL be refused, with an error naming the limit and nothing started, when it gives more than 32 starting values, or a value whose option is empty, or an option name or text over 1 KiB or holding a control character.

#### Scenario: Too many
- **WHEN** a client starts an agent session with 33 starting values
- **THEN** it gets an error saying a session takes at most 32 starting values, and no session is listed

### Requirement: Starting values survive core restarts
The starting values not yet set, and a set of one awaiting the agent's answer, SHALL survive a core restart and an upgrade: the agent's answer after the restart SHALL be read as before it, and the rest set. When the answer is lost with the agent's output, the log SHALL get a notice naming the option, and the next value SHALL be set.

#### Scenario: Restart while one is set
- **WHEN** the core restarts after asking the agent to set the model, and the agent answers once the new core has adopted the session
- **THEN** the model is current, the mode value is then set, and the agent becomes ready

### Requirement: Attachments are sent to the server in pieces
A client SHALL send a text or image attachment as a start that names its kind and whole length, pieces of its bytes, and an end. The server SHALL refuse at the start what a bound rules out, SHALL accept one upload at a time on a connection, and SHALL keep the attachment only when exactly the stated length arrived. An upload that ends short, passes its stated length, or belongs to a connection that closes SHALL leave no file.

#### Scenario: In three pieces
- **WHEN** a client sends a 2.5 MiB attachment as a start, three pieces and an end
- **THEN** the server keeps a file of exactly those 2.5 MiB, and a prompt can name it

#### Scenario: Short
- **WHEN** a client states 2 MiB, sends 1 MiB and then the end
- **THEN** it gets an error saying the upload is incomplete, and no file remains

#### Scenario: Too many bytes
- **WHEN** a client states 1 MiB and sends pieces that pass it
- **THEN** it gets an error, and no file remains

#### Scenario: The connection closes
- **WHEN** a client's connection closes after two of five pieces
- **THEN** no file for that upload remains

#### Scenario: A second upload
- **WHEN** a client starts an upload while another on its connection hasn't ended
- **THEN** the second is refused with an error saying an upload is in progress

### Requirement: An image's type comes from its bytes
The server SHALL accept PNG, JPEG, GIF and WebP images, and SHALL decide an image's type from the first bytes of what was sent, never from its name. An upload stated as an image whose bytes are another type, or no image type the server knows, SHALL be refused with an error and leave no file. A text attachment whose bytes aren't UTF-8 SHALL be refused the same way.

#### Scenario: A PNG
- **WHEN** a client sends an upload stated as PNG whose bytes begin with the PNG signature
- **THEN** it is kept as a PNG image

#### Scenario: A wrong statement
- **WHEN** a client sends an upload stated as PNG whose bytes are a JPEG
- **THEN** it gets an error saying the bytes aren't a PNG, and no file remains

#### Scenario: Not an image
- **WHEN** a client sends an upload stated as PNG, named `photo.png`, whose bytes are a shell script
- **THEN** it is refused, and no file remains

#### Scenario: Not text
- **WHEN** a client sends an upload stated as text whose bytes aren't UTF-8
- **THEN** it gets an error saying it isn't text, and no file remains

### Requirement: An image reaches every agent
The server SHALL send an image attachment to an agent that says it accepts images as the image itself, with its type, its bytes unchanged. To an agent that doesn't, it SHALL send a link to the file that keeps the image. Image bytes SHALL NOT be put in the log, the queue slot or a checkpoint.

#### Scenario: An agent that accepts images
- **WHEN** the agent accepts images and a client sends a prompt with a 1 MiB PNG
- **THEN** the agent receives image content of type PNG whose bytes are the 1 MiB that were sent

#### Scenario: An agent that doesn't
- **WHEN** the agent doesn't accept images and a client sends a prompt with a PNG
- **THEN** the agent receives a link to a file on its host that holds the PNG

#### Scenario: Queued across a restart
- **WHEN** a prompt with an image waits in the queue, the core restarts, and the turn it waited for ends with `end_turn`
- **THEN** the agent receives the prompt with the image's bytes unchanged

### Requirement: A prompt with its images always reaches the agent whole
The server SHALL deliver a prompt and its images to the agent complete, however slowly the agent reads: what waits to be written to an agent session's input SHALL be allowed to hold the largest prompt the bounds permit.

#### Scenario: A slow reader
- **WHEN** a client sends a prompt with 8 MiB of images to an agent that reads its input slowly
- **THEN** the agent receives the whole prompt, and nothing is dropped

### Requirement: A client can search an agent session's files
A client attached to an agent session SHALL be able to ask for the files under the session's working directory whose paths match a query, and SHALL receive at most 50 paths, relative to that directory with `/` between names, best matches first, saying whether the search stopped at a bound before it saw the whole tree. The session's agent may be in any state.

#### Scenario: A search
- **WHEN** a client attached to an agent session whose directory holds `src/main.rs` and `README.md` asks for files matching `main`
- **THEN** it receives `src/main.rs`, and not `README.md`

#### Scenario: Every file for an empty query
- **WHEN** the client asks with an empty query
- **THEN** it receives the directory's files, the shortest paths first

#### Scenario: A stopped agent
- **WHEN** the session's agent has exited and the client asks for files matching `main`
- **THEN** it receives `src/main.rs`

### Requirement: A file search stays inside the session's directory
A file search SHALL read only the session's working directory and the directories below it, at most 16 levels deep, SHALL never follow a symbolic link, and SHALL be refused for a terminal session and to a client that hasn't attached the session. It SHALL be a client's request only: the agent SHALL still be unable to make the server read a file or a directory.

#### Scenario: A link out of the tree
- **WHEN** the session's directory holds a link `outside` to a directory elsewhere that holds `main.rs`, and a client searches for `main`
- **THEN** nothing under `outside` is listed

#### Scenario: Not attached
- **WHEN** a client that hasn't attached an agent session asks to search its files
- **THEN** it gets an error saying the session isn't attached to it

#### Scenario: A terminal session
- **WHEN** a client asks to search the files of a terminal session it has attached
- **THEN** it gets an error saying it is not an agent session

#### Scenario: The agent asks
- **WHEN** the agent sends `fs/read_text_file` after a client's search
- **THEN** it receives error `-32601`

### Requirement: File searches are bounded
A file search SHALL stop after 250 ms of walking or 50,000 directory entries, and answer with what it found, marked as stopped early. A query longer than 256 bytes SHALL be refused. At most 4 searches SHALL run at once in a server; one more SHALL be refused with an error saying so. A search SHALL NOT delay the server's other sessions.

#### Scenario: A large tree
- **WHEN** a session's directory holds more than 50,000 entries and a client searches it
- **THEN** it receives the matches the search found within its bounds, marked as stopped early

#### Scenario: Too many at once
- **WHEN** four searches are running and a client asks for a fifth
- **THEN** the fifth is refused with an error saying too many file searches are running

#### Scenario: Other sessions keep going
- **WHEN** a search walks a slow directory while another session's program prints output
- **THEN** that output reaches its client while the search runs

### Requirement: A search the server can't do is refused
A search of a working directory that can't be read SHALL be refused with an error naming the directory and why. A search in flight when the core restarts, is upgraded or loses its client SHALL be dropped with no answer, and nothing of it SHALL be kept.

#### Scenario: The directory is gone
- **WHEN** an agent session's working directory has been removed and a client searches it
- **THEN** it gets an error saying the session's directory can't be read

### Requirement: The server runs an agent's commands
When terminals are offered, the server SHALL run a `terminal/create`'s command and arguments on a terminal on the agent's host, as the agent's user, with the agent's environment plus the request's variables, in the request's absolute directory or else the session's, outside any sandbox the agent applies itself. It SHALL answer with a new terminal id once the command has started, or with an error giving why it could not.

#### Scenario: A command started
- **WHEN** an agent offered terminals sends `terminal/create` for `sh -c 'echo $GREETING'` with `GREETING=hi` in its `env`
- **THEN** it receives a terminal id, and the command runs in the session's directory and prints `hi`

#### Scenario: A command that can't start
- **WHEN** an agent offered terminals sends `terminal/create` for a program that doesn't exist
- **THEN** it receives an error whose message names the program, and no terminal id

#### Scenario: A relative directory
- **WHEN** an agent offered terminals sends `terminal/create` with `cwd` `src`
- **THEN** it receives error `-32602`, and nothing is run

### Requirement: The agent reads its command's output
The server SHALL answer `terminal/output` with the text the command has written so far, escape sequences removed and each line's carriage returns resolved, and with the exit status once the command has exited. It SHALL keep at most the request's output byte limit, and at most 1 MiB when the request names none or more; past it the oldest text is dropped at a character boundary and the answer says the output was truncated.

#### Scenario: Output and exit
- **WHEN** a command prints `one` and `two` on their own lines and exits with status 3, and the agent then sends `terminal/output`
- **THEN** the answer's output is `one\ntwo\n`, it is not truncated, and its exit status has exit code 3

#### Scenario: Output past the limit
- **WHEN** an agent creates a terminal with an output byte limit of 8 for a command that prints `aaaaéééé`, and sends `terminal/output`
- **THEN** the answer holds at most the last 8 bytes, starting at a character boundary, and says it was truncated

#### Scenario: A running command
- **WHEN** an agent sends `terminal/output` for a command still running
- **THEN** the answer holds the output so far and no exit status

### Requirement: The agent waits for, kills and releases its commands
`terminal/wait_for_exit` SHALL be answered with the command's exit status once it has exited, at once if it already has. `terminal/kill` SHALL end the command and be answered at once, its terminal kept for reading. `terminal/release` SHALL end the command if it runs, be answered at once, and forget the terminal: a request naming a released or unknown terminal SHALL get error `-32602`, and a wait still pending on a released terminal an error.

#### Scenario: Waiting for the exit
- **WHEN** an agent sends `terminal/wait_for_exit` for a command that exits with status 0 two seconds later
- **THEN** the answer comes once the command has exited, with exit code 0

#### Scenario: Killing a command
- **WHEN** an agent sends `terminal/kill` for `sleep 600`, then `terminal/wait_for_exit`
- **THEN** the kill is answered at once, the command ends, and the wait is answered with its exit status

#### Scenario: Releasing a command
- **WHEN** an agent releases a running command's terminal, then sends `terminal/output` for it
- **THEN** the command ends, and the output request gets error `-32602`

### Requirement: An agent's commands are bounded
An agent session SHALL hold at most 8 terminals, running or exited and not released; a `terminal/create` past them SHALL get an error naming the limit and run nothing. At most 16 of the agent's terminal requests SHALL wait for an answer at once; one past them SHALL get an error at once. While the session's attached client is too far behind, its commands SHALL be paused with it.

#### Scenario: A ninth terminal
- **WHEN** an agent holds 8 terminals and sends another `terminal/create`
- **THEN** it receives an error naming the limit of 8, and nothing more is run

#### Scenario: A released terminal frees its place
- **WHEN** an agent holds 8 terminals, releases one and sends `terminal/create`
- **THEN** it receives a new terminal id

### Requirement: An agent's commands end with its process
A command SHALL end when the agent that started it exits, is lost with its holder, is hung up to start again, or when its session ends or its ACP handling fails. Its pending terminal requests are then left unanswered, since no agent is left to read the answer, except after a failure of the session's ACP handling, which leaves the agent running: each is then answered once with an error. Closing or detaching a client SHALL NOT end the session's commands.

#### Scenario: The agent exits
- **WHEN** an agent runs `sleep 600` through `terminal/create` and then exits
- **THEN** the `sleep` process ends

#### Scenario: The client detaches
- **WHEN** an agent runs a command and its client detaches the session
- **THEN** the command keeps running, and its output reaches the agent's `terminal/output`

### Requirement: A core restart ends an agent's commands
When a new core adopts an agent session, after a crash or an upgrade, the commands the server ran for its agent SHALL be ended. Each of the agent's terminal requests still waiting SHALL be answered once with an error saying the terminal server restarted, those terminals SHALL be unknown from then on, and the log SHALL hold one warning notice saying how many commands were ended.

#### Scenario: Waiting across a core restart
- **WHEN** an agent waits on `terminal/wait_for_exit` for `sleep 600`, and the core is killed with SIGKILL
- **THEN** after a new core adopts the session, the agent has received exactly one answer for the wait, an error saying the terminal server restarted, the `sleep` process has ended, and the log holds the notice

### Requirement: An agent's commands are not sessions
A command the server runs for an agent SHALL NOT be listed, attached, killed or reported as a session of its own, by `LIST`, the management commands or any client message.

#### Scenario: Listing while a command runs
- **WHEN** an agent runs `sleep 600` through `terminal/create` and `brindle-remote list` runs
- **THEN** the list shows the agent session and no session for the command

### Requirement: The server keeps the context window's usage
When the agent sends `usage_update` with whole numbers `used` and `size` for the conversation's ACP session, the server SHALL keep them as the conversation's usage and send the conversation with it to attached clients. An update that changes nothing the server keeps, one before the conversation is known, one for another session, and one whose `used` or `size` isn't a whole number SHALL send nothing.

#### Scenario: Usage
- **WHEN** the fake ACP agent sends `usage_update` with `used` 14201 and `size` 258400 during a turn
- **THEN** the client receives the conversation with usage 14201 of 258400

#### Scenario: The same usage again
- **WHEN** the agent then sends `usage_update` with `used` 14201 and `size` 258400 and another `_meta`
- **THEN** the client receives nothing for it

#### Scenario: Unreadable
- **WHEN** the agent sends `usage_update` with `used` `"many"`
- **THEN** the client receives nothing for it, the conversation keeps its usage, and the session goes on

### Requirement: The server keeps the session's cost
A `usage_update`'s cost, `{amount, currency}`, SHALL be kept as the conversation's cost and sent with it. An update without a cost SHALL keep it, and one whose cost is `null` SHALL clear it.

#### Scenario: Cost
- **WHEN** the agent sends `usage_update` with `cost` `{"amount": 0.25, "currency": "USD"}`
- **THEN** the conversation the client receives holds the usage and the cost 0.25 USD

#### Scenario: An update without a cost
- **WHEN** the agent then sends `usage_update` with `used` 340000, `size` 400000 and no `cost`
- **THEN** the conversation holds the new usage and still the cost 0.25 USD

### Requirement: The server keeps everything the agent says of its session
The server SHALL keep every key of a `session_info_update` and a `usage_update` with the conversation, whether ACP defines it or not: the title, usage, `updatedAt` and cost typed, every other key, `_meta` included, as sent. A key an update leaves out SHALL keep its value. Each key SHALL replace its kept value, and each key of `_meta` its own, so a `_meta` naming one namespace keeps the others. It SHALL live as the usage does.

#### Scenario: Claude's metadata over a turn
- **WHEN** the agent sends `usage_update` with `_meta` `{"_claude/model": "m", "_claude/rateLimit": {"status": "allowed"}}`, then one with `_meta` `{"_claude/model": "n"}`
- **THEN** the conversation keeps the rate limit `{"status": "allowed"}` and the model `n`

#### Scenario: Codex's thread status
- **WHEN** a titled conversation's agent sends `session_info_update` with only `_meta` `{"codex": {"threadStatus": {"type": "active", "activeFlags": ["waitingOnApproval"]}}}`, then one with `{"codex": {"threadStatus": {"type": "idle"}}}`
- **THEN** the conversation keeps its title, and its thread status is `{"type": "idle"}` with no flags

#### Scenario: When it was updated
- **WHEN** the agent sends `session_info_update` with `updatedAt` `2026-11-28T19:05:19.463Z`, then one with only a title
- **THEN** the conversation keeps the time `2026-11-28T19:05:19.463Z`

#### Scenario: A key ACP doesn't define
- **WHEN** the agent sends `session_info_update` with `"pinned": true`
- **THEN** the conversation the client receives holds `"pinned": true`

### Requirement: What the server keeps of a session is bounded
A key, or a `_meta` key, that would take what is kept of one update kind past 16 KiB encoded SHALL be left out, the kept value staying, and counted with the conversation.

#### Scenario: Too much
- **WHEN** the agent sends a `usage_update` whose `_meta` holds a 20 KiB value under one key and a small value under another
- **THEN** the conversation keeps the small value, leaves the large one out, and counts one key left out

### Requirement: A conversation keeps its usage
The conversation's usage SHALL survive a core restart and an upgrade, the agent's exit, and an agent restart that continues the same ACP session, including a load whose replayed updates aren't shown, where a replayed usage SHALL apply. A new ACP session SHALL start with no usage.

#### Scenario: Core killed after a usage
- **WHEN** the agent has sent a usage, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with that usage

#### Scenario: After the agent exits
- **WHEN** an agent that offered `session/resume` sent a usage and then exited
- **THEN** a client attaching afterwards receives the conversation with that usage

#### Scenario: A new session
- **WHEN** an agent session continues a conversation the server no longer has, in a new server session
- **THEN** its conversation has no usage until the agent sends one

### Requirement: The agent's title capability is on the conversation
The conversation SHALL say whether its agent advertised `sessionCapabilities.title` in `initialize`. An object there SHALL count as advertised, and anything else as not.

#### Scenario: Advertised
- **WHEN** the agent answers `initialize` with `sessionCapabilities` `{"title": {}}` and starts a session
- **THEN** the client receives the conversation marked as taking a title

#### Scenario: Not advertised
- **WHEN** the agent answers `initialize` with `sessionCapabilities` `{"list": {}}`
- **THEN** the conversation isn't marked as taking a title

### Requirement: A client names the conversation through the server
On protocol 4, a client SHALL be able to ask the server to give a ready agent's conversation a title. The server SHALL clean the title as an agent's is cleaned, send it with `session/set_title`, and take the title in the agent's answer, else the title sent, as the conversation's. An agent's error SHALL leave the title and add a warning notice naming the title and the agent's message.

#### Scenario: Renamed
- **WHEN** a client asks for the title `Build` and the fake ACP agent answers `{"title": "Build"}`
- **THEN** the agent received `session/set_title` with the session's id and `Build`, and the client receives the conversation titled `Build`

#### Scenario: The agent stores another title
- **WHEN** the agent answers a request for `  Build  ` with `{"title": "build"}`
- **THEN** the agent received `Build`, and the conversation's title is `build`

#### Scenario: The agent refuses
- **WHEN** the agent answers `session/set_title` with an error `title too long`
- **THEN** the conversation keeps its title, and the log gets a warning notice naming the title and `title too long`

### Requirement: Naming a conversation that can't be named
The server SHALL refuse a request to name a conversation with an error naming the reason, sending nothing to the agent, when the agent isn't ready, didn't advertise the title capability, the title is blank once cleaned, or an earlier request to name it is unanswered. A title equal to the conversation's SHALL be accepted with nothing sent. Below protocol 4 the request SHALL be refused by name.

#### Scenario: Not advertised
- **WHEN** a client asks to name the conversation of an agent that didn't advertise the capability
- **THEN** it gets an error saying the agent can't take a title, and the agent receives nothing

#### Scenario: One at a time
- **WHEN** a client asks for a title, and asks for another before the agent answers
- **THEN** the second gets an error saying a rename is in progress, and the agent received only the first

#### Scenario: Stopped
- **WHEN** a client asks to name the conversation of an agent that exited
- **THEN** it gets an error saying the agent isn't ready

### Requirement: A continued conversation gets its option values back
When the agent answers `session/resume` or `session/load` of the session's own conversation, the server SHALL compare each option value the conversation kept with the agent's options, and SHALL set back each that differs, one at a time, before the agent is ready. A kept value that is current SHALL send nothing. Until the last is answered or skipped, option changes SHALL be refused as not ready, and prompts SHALL wait.

#### Scenario: A resume that forgets the model and the mode
- **WHEN** a conversation's model was `sonnet` and its mode `plan`, its agent exits, it is continued, and the new agent answers `session/resume` with the model `opus` and the mode `default`
- **THEN** the agent receives a request setting the model to `sonnet`, then, once that is answered, one setting the mode to `plan`, and only after that answer does the client receive the agent's state as ready, with both values current

#### Scenario: A load that keeps them
- **WHEN** a conversation's model was `sonnet` and its mode `plan`, and the agent continuing it answers `session/load` with both
- **THEN** the agent receives no request to set an option, and becomes ready

#### Scenario: Only what was lost
- **WHEN** the continued agent answers with the mode `plan` kept and the model `opus`
- **THEN** the agent receives one request, setting the model to `sonnet`

#### Scenario: A prompt while they are set back
- **WHEN** a client sends a prompt before the agent has answered the last value set back
- **THEN** the client is told the prompt is waiting, and the agent receives it only after answering the last value set back

### Requirement: The order a continued conversation's values are set back in
The values a continued conversation gets back SHALL be set model options first, then the rest in the order the conversation had them, each compared with the options as the previous answer left them.

#### Scenario: The model first
- **WHEN** a conversation's mode `plan` and model `sonnet` are both to be set back, and the mode comes first among its options
- **THEN** the agent receives the model's set first

#### Scenario: Set back by the model's answer
- **WHEN** the continued agent's answer to the model's set also moves the option `effort` back to the value the conversation had
- **THEN** the agent receives no request for `effort`

### Requirement: A value set back is said
Each value the server sets back on a continue SHALL add an info notice to the log once the agent's answer makes it current, naming the option and the value.

#### Scenario: The model set back
- **WHEN** the continued agent forgot the conversation's model `sonnet`, named `Sonnet`, and accepts it set back
- **THEN** the log gets a notice that the agent didn't keep the conversation's Model, which was set back to Sonnet

### Requirement: A conversation keeps its option values
A conversation SHALL keep each option's current value as last in effect while it was open: from the answer that opened it, a set's answer, and the agent's updates once it was ready. The kept values SHALL outlast the agent's stop.

#### Scenario: The agent's own change is kept
- **WHEN** the agent changes its own mode to `plan` during the conversation, exits, and the continued agent answers with the mode `default`
- **THEN** the agent receives a request setting the mode to `plan`

#### Scenario: A refused change isn't kept
- **WHEN** a client sets the model to `sonnet` and the agent refuses it, the agent exits, and the continued agent answers with the model `opus`
- **THEN** the agent receives no request to set the model

### Requirement: Values an agent reports in passing aren't kept
Values the agent reports before it has answered the request that starts or continues the conversation, a load's replay included, SHALL NOT be kept, and a choice option's current value that is none of its choices SHALL NOT replace a kept value.

#### Scenario: An empty value during a load
- **WHEN** a conversation's mode was `plan`, and the agent continuing it sends an update with the mode's current value empty during its `session/load` replay, then one with `plan`, and answers with `plan`
- **THEN** the agent receives no request to set an option, and the log gets no notice about the mode

#### Scenario: An empty value while ready
- **WHEN** the agent reports the mode's current value empty while the conversation is open, its agent then exits, and the continued agent answers with the mode `plan` the conversation had before
- **THEN** the agent receives no request to set the mode

### Requirement: A kept value the agent no longer offers is said
A kept value whose option the agent no longer offers, or whose choice the option no longer lists, SHALL send nothing and add a warning notice to the log naming the option and the value. A set the agent refuses SHALL add the notice an option change the agent refuses adds. Neither SHALL stop the other values or keep the agent from becoming ready. A mode option whose value differs from the kept one once the rest are set back SHALL add the mode notice.

#### Scenario: A choice no longer offered
- **WHEN** a conversation's model was `opus`, and the continued agent's model option lists only `sonnet` and `haiku`
- **THEN** the log gets a warning notice that the conversation's model was `Opus` but the agent no longer offers that choice, no request for the model is sent, and the agent becomes ready

#### Scenario: An option no longer offered
- **WHEN** a conversation had the option `Fast mode` on, and the continued agent offers no option with its id
- **THEN** the log gets a warning notice that the conversation's `Fast mode` was on but the agent no longer offers that option

#### Scenario: The agent refuses the mode
- **WHEN** the continued agent answers the mode's set with an error `plan mode is off`
- **THEN** the log gets a notice that the agent didn't change the mode to `Plan`, then the notice `Mode: Default`, and the agent becomes ready in the mode `default`

### Requirement: Kept values survive core restarts
A conversation's kept values, the values not yet set back, and a set awaiting the agent's answer SHALL survive a core restart and an upgrade: the agent's answer after the restart SHALL be read as before it, and the rest set back. When the answer is lost with the agent's output, the log SHALL get a notice naming the option, and the next value SHALL be set back. When the agent stops before all are set back, the next continue SHALL set them back again.

#### Scenario: A core restart before the agent exits
- **WHEN** a conversation's model was `sonnet`, the core restarts, its agent then exits, and the conversation is continued by an agent answering with the model `opus`
- **THEN** the agent receives a request setting the model to `sonnet`

#### Scenario: A core restart while one is set back
- **WHEN** the core restarts after asking the continued agent to set the model back, and the agent answers once the new core has adopted the session
- **THEN** the model is current, the mode is then set back, and the agent becomes ready

### Requirement: The agent's plans are kept
The server SHALL keep the plans the agent reports: each a checklist of items, every item with its text, its status (pending, in progress, completed or cancelled) and its priority, or else a Markdown text with an optional file path. A plan the agent sends again SHALL replace the plan it had with that id, whole. Plans SHALL be sent to attached clients when they change, SHALL be in every replay, and SHALL survive detaches, core restarts and upgrades.

#### Scenario: A plan arrives
- **WHEN** the agent reports a plan of three items, the first in progress and the others pending
- **THEN** an attached client receives the plan with those three items and their statuses

#### Scenario: The plan moves on
- **WHEN** the agent then reports the same plan with the first item completed and the second in progress
- **THEN** the session holds one plan, with those statuses

#### Scenario: Replayed
- **WHEN** a session whose agent reported a plan is detached and a client attaches it
- **THEN** the replay holds the plan as the agent last reported it

#### Scenario: The same plan again
- **WHEN** the agent reports the plan it already reported, unchanged
- **THEN** attached clients receive nothing for it

#### Scenario: Kept across a restart
- **WHEN** a session has a plan, the core restarts, and a client attaches the session
- **THEN** the replay holds the same plan

#### Scenario: A conversation longer than a page
- **WHEN** a client attaches a session whose conversation is longer than the page an attach sends, and whose agent reported a plan
- **THEN** the replay holds the newest page of entries, and the plan whole

### Requirement: Plans belong to the conversation
A session's plans, and what was dismissed, SHALL stay when its agent stops and when the same conversation is continued by a new agent. When the session starts a new conversation with its agent, the server SHALL remove them and tell attached clients. Plans an agent reports while replaying a conversation it was asked to load SHALL be kept as at any other time, whether or not the replay is shown, and SHALL NOT be counted among the updates a hidden replay left out.

#### Scenario: The agent exits
- **WHEN** a session has a plan and its agent exits
- **THEN** the session still holds the plan, and a client can dismiss it

#### Scenario: Continued
- **WHEN** that conversation is continued by a new agent that takes up the same ACP session
- **THEN** the session holds the plan as before, until the agent next reports it

#### Scenario: A new conversation
- **WHEN** a session with a plan can't continue its conversation and starts a new one
- **THEN** attached clients are told the plan is gone

#### Scenario: A dismissed plan replayed
- **WHEN** a client dismissed a plan, the agent exits, and the continued agent replays the conversation with that plan unchanged
- **THEN** the session still holds no plan

### Requirement: Both forms of a plan are read
The server SHALL read a plan the agent sends without an id as the session's one unnamed plan, and SHALL read plans the agent sends with ids, as checklists or as Markdown, each as a plan of its own, telling the agent at the start of the session that it accepts them. A plan sent again with its id as the other type SHALL replace the first. The agent removing a plan by its id, or sending the unnamed plan with no items, SHALL remove it; removing a plan the session doesn't hold SHALL change nothing.

#### Scenario: The unnamed plan
- **WHEN** the agent sends a `plan` update with two entries
- **THEN** the session holds one plan with those two items

#### Scenario: A named Markdown plan
- **WHEN** the agent sends a plan with the id `design` as Markdown text and the path `/p/PLAN.md`
- **THEN** the session holds a Markdown plan `design` with that text and path

#### Scenario: Two plans
- **WHEN** the agent sends plans with the ids `a` and `b`
- **THEN** the session holds both, in the order they arrived

#### Scenario: Removed
- **WHEN** the agent removes the plan `a`
- **THEN** the session holds `b` alone, and attached clients are told `a` is gone

#### Scenario: An empty unnamed plan
- **WHEN** the agent sends a `plan` update with no entries
- **THEN** the session's unnamed plan is removed

#### Scenario: Removing a plan that isn't there
- **WHEN** the agent removes a plan with an id the session doesn't hold
- **THEN** nothing changes, and the session carries on

### Requirement: Plans are bounded
A plan SHALL hold at most 256 items, and a Markdown plan at most 64 KiB of text, with texts cleaned and bounded as tool call titles are. The number of plans SHALL NOT be limited, but a plan that would bring the session's plans over 4 MiB together SHALL NOT be kept. An item, or a plan, the server can't read SHALL be left out without losing the others. What is left out SHALL be said in one notice.

#### Scenario: Too many items
- **WHEN** the agent reports a plan of 300 items
- **THEN** the first 256 are kept, and a notice says 300 were sent and 256 are kept

#### Scenario: One unreadable item
- **WHEN** the agent reports a plan of three items, the second with no text
- **THEN** the first and third are kept, and a notice says one item couldn't be read

#### Scenario: Many plans
- **WHEN** the agent sends 40 small plans with different ids
- **THEN** the session holds all 40

#### Scenario: Too much plan text together
- **WHEN** the session's plans hold 4 MiB together and the agent sends another
- **THEN** it isn't kept, and a notice says the session's plans are at their limit

### Requirement: The server never clears a plan on its own
A plan SHALL stay as the agent last reported it until the agent replaces or removes it, or a client dismisses it. A turn's end, every item being completed, and a new prompt SHALL NOT remove a plan.

#### Scenario: Finished and kept
- **WHEN** the agent's plan has every item completed, the turn ends, and the user sends another prompt
- **THEN** the session still holds the plan

#### Scenario: Stale and kept
- **WHEN** the agent's plan has an item in progress, the agent ends the turn without updating it, and a day passes
- **THEN** the session still holds the plan, with that item in progress

### Requirement: A client dismisses a plan
A client attached to an agent session SHALL be able to dismiss one plan, by its id, or every plan the session holds. The server SHALL remove it from the session and tell every attached client, and SHALL NOT tell the agent. Dismissing a plan the session doesn't hold SHALL be refused with an error.

#### Scenario: Dismissed
- **WHEN** a client dismisses the session's plan
- **THEN** every attached client is told the plan is gone, a later replay holds no plan, and the agent receives nothing

#### Scenario: Dismiss all
- **WHEN** the session holds two plans and a client dismisses every plan
- **THEN** both are removed

#### Scenario: Nothing to dismiss
- **WHEN** a client dismisses a plan with an id the session doesn't hold
- **THEN** it gets an error saying there is no such plan

### Requirement: A dismissed plan stays away until the agent changes it
After a plan is dismissed, the same plan sent again by the agent, unchanged, SHALL NOT bring it back. A plan the agent sends under that id that differs from the dismissed one SHALL be kept and shown again. This SHALL hold across detaches, core restarts and upgrades.

#### Scenario: The agent repeats itself
- **WHEN** a client dismisses a plan, and the agent then sends that plan again with the same items and statuses
- **THEN** the session still holds no plan

#### Scenario: The agent makes progress
- **WHEN** a client dismisses a plan, and the agent then sends it with another item completed
- **THEN** the session holds the plan again, as the agent now reports it

#### Scenario: Across a restart
- **WHEN** a client dismisses a plan, the core restarts, and the agent sends the same plan again
- **THEN** the session still holds no plan

### Requirement: A notice's weight
Every notice the terminal server adds to a session's log SHALL carry a weight: `detail` for its own bookkeeping (the count of commands or options that couldn't be typed or read, a permission's options left out or of an unknown kind, a tool call's unreadable content items), else `normal`. A notice SHALL be kept in the log and its checkpoint whatever its weight. A notice that gives no weight SHALL read as `normal`.

#### Scenario: Commands bounded
- **WHEN** the agent offers 112 commands, 12 of which can't be typed, and the server keeps 100
- **THEN** the log gets the notice `the agent offered 112 commands; 100 are kept` with weight `detail`

#### Scenario: Commands left out
- **WHEN** the agent offers commands that can be typed and the server can't keep them all
- **THEN** the log gets a warning that names how many aren't listed, with weight `normal`

#### Scenario: A lost line stays normal
- **WHEN** a line from the agent over the size limit is dropped
- **THEN** its notice has weight `normal`

#### Scenario: An older log
- **WHEN** Brindle reads a notice written by a core that gives no weight
- **THEN** it reads the notice as `normal`

### Requirement: A start whose directory is required
A client SHALL be able to start an agent session whose working directory is required. When that directory, with `~` as the session's home, isn't a directory on the server's host, the server SHALL refuse the start with an error naming the directory, and start nothing. A start that doesn't require its directory SHALL keep the home directory as its fallback.

#### Scenario: Required and gone
- **WHEN** a client starts an agent session in `/srv/gone`, required, and the host has no such directory
- **THEN** the server replies with an error saying `/srv/gone` isn't a directory, no agent runs, and no session is listed

#### Scenario: Required and there
- **WHEN** a client starts an agent session in `~/src`, required, with `HOME=/home/u`, and `/home/u/src` is a directory
- **THEN** the agent receives `session/new` with `cwd` `/home/u/src`

#### Scenario: Not required
- **WHEN** a client starts an agent session in `/srv/gone` without requiring it, and the host has no such directory
- **THEN** the agent receives `session/new` with the home directory, as before

### Requirement: The transcript says the start's stage
While its agent starts, the server SHALL tell attached clients the start's stage as part of the starting agent state: launching the agent, until it answers `initialize`; opening a new conversation, once `session/new` is sent; continuing one, once `session/resume` or `session/load` is sent; or setting option values before ready, once the first is sent. A launching state SHALL encode as it did before stages existed. The stage SHALL be in every replay and SHALL survive core restarts and upgrades.

#### Scenario: A new conversation's stages
- **WHEN** a client starts an agent session with the starting value `mode` `plan`, and the agent answers `initialize`, then `session/new` with mode `default`, then the request setting the mode
- **THEN** the client receives the agent's state as starting while launching, then starting while opening the conversation, then starting while setting option values, then ready, in that order

#### Scenario: A continue's stages
- **WHEN** a client continues an ended agent session, and the agent started again offers `session/resume`
- **THEN** the client receives the agent's state as starting while launching, then starting while continuing the conversation, then ready

#### Scenario: Encoded as before
- **WHEN** a protocol 4 client decodes the starting agent state while launching
- **THEN** its encoding is the same as before start stages existed

#### Scenario: Across a restart
- **WHEN** the core is killed with SIGKILL after sending `session/new`, and a client attaches the session once a new core has adopted it
- **THEN** the replay says the agent is starting while opening the conversation, and the agent's answer is then read as before the restart

### Requirement: Prompts while the agent starts
A prompt sent while the agent starts, from its spawn until it is ready (its conversation opened, the option values set, a restart after a login included), SHALL wait in the queue slot, and attached clients SHALL be told. The server SHALL send it as the first turn as soon as the agent is ready and no turn of the agent's own runs. While it waits, a further prompt SHALL be refused with an error saying a prompt is already queued.

#### Scenario: Prompt while launching
- **WHEN** a client sends a prompt before the agent has answered `initialize`, and the agent then answers `initialize` and `session/new`
- **THEN** the client is told the prompt is waiting, the agent receives `session/prompt` only after answering `session/new`, and the client is then told the slot is empty and sees it as a user message

#### Scenario: Second prompt while the agent starts
- **WHEN** a prompt is waiting while the agent starts, and a client sends another
- **THEN** it gets an error saying a prompt is already queued, and the waiting prompt is unchanged

#### Scenario: Waiting across a restart
- **WHEN** a prompt is waiting while the agent starts, the core is killed with SIGKILL before the agent answers `session/new`, a new core adopts the session, and the agent then answers
- **THEN** the agent receives the prompt once, after its answer to `session/new`

#### Scenario: The agent works by itself before it is ready
- **WHEN** a continued agent starts a turn of its own while its option values are set back, with a prompt waiting
- **THEN** the agent receives the prompt once that turn has ended, and the agent's own turn is idle after the prompt's turn

### Requirement: The server declares AIR and compaction
In every agent session's `initialize`, whatever its profile, agent or settings, the server SHALL declare AIR in `clientCapabilities._meta.jetbrains.air` at `version` 1 with exactly the capabilities `diffPatch`, `sessionFailure`, `recommendedValue`, `loadReplayEnd`, `planContentDelta`, `sessionIndex`, `sessionRewind`, `asyncTasks`, `nativeSubagentSessions` and `backgroundSubagents`, and `clientCapabilities.session` `compaction`, `promptSuggestions` and `cursors`, but not `clientCapabilities.subagents`. The rest of `initialize` SHALL be as without them.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `session.compaction`, `session.promptSuggestions`, `session.cursors` and `_meta.jetbrains.air` holding `version` 1 and the capabilities `diffPatch`, `sessionFailure`, `recommendedValue`, `loadReplayEnd`, `planContentDelta`, `sessionIndex`, `sessionRewind`, `asyncTasks`, `nativeSubagentSessions` and `backgroundSubagents`, beside the capabilities it had before, and no `clientCapabilities.subagents`

#### Scenario: Every profile declares AIR
- **WHEN** two agent sessions start with different profiles and agents
- **THEN** each agent receives the same AIR declaration in its `initialize`

### Requirement: Keys the server reads aren't kept twice
Of a `session_info_update`, the keys the server reads into the log (a predicted prompt, a failure record, the end of a load's replay and the goal) SHALL NOT also be kept with the conversation's other keys. Within the AIR namespace, each key SHALL replace only its own kept value, so an update naming one AIR key keeps the others, and a namespace left with nothing but its version SHALL NOT be kept.

#### Scenario: A read key isn't kept twice
- **WHEN** the agent sends `session_info_update` with only `_meta.promptSuggestions` `{"suggestions": [{"text": "Run the tests"}]}`, and no `prompt_suggestions_update` came before it
- **THEN** the log holds the predicted prompt `Run the tests`, and the conversation's kept keys are unchanged

#### Scenario: The goal isn't kept twice
- **WHEN** the agent sends `session_info_update` with `_meta.jetbrains.air` `{"version": 1, "goal": {"objective": "Ship", "status": "active"}}`
- **THEN** the session's goal is `Ship`, active, and the conversation's kept keys hold no `goal`

#### Scenario: AIR keys merge one by one
- **WHEN** the agent sends `session_info_update` with `_meta.jetbrains.air` `{"version": 1, "badge": "beta"}`, then one with `_meta.jetbrains.air` `{"version": 1, "loadReplayEnd": true}`
- **THEN** the conversation still keeps `badge`, and keeps no `loadReplayEnd`

### Requirement: AIR records fall back to the standard fields
The server SHALL read an AIR record only when the namespace's `version` is 1 and, for a record with its own `version`, that is 1 too. A record of another version, or one it can't read, SHALL be ignored, and the message SHALL be read from its standard ACP fields as if the record were absent. Unknown keys SHALL be ignored. No record SHALL fail the message that carries it or the session.

#### Scenario: A newer version
- **WHEN** the agent asks permission with `_meta.jetbrains.air` `{"version": 2, "permission": {"version": 2, "title": "Run it?"}}` for tool call `npm test`
- **THEN** the permission request's title is `npm test`, and it has no description

#### Scenario: A malformed record
- **WHEN** the agent asks permission with a `permission` record whose `title` is a number
- **THEN** the request is added with the tool call's title, as without the record

#### Scenario: Unknown keys
- **WHEN** a config option's AIR namespace holds `recommendedValue` `sonnet` and an unknown key `badge`
- **THEN** the option keeps `sonnet` as its recommendation, and nothing else changes

### Requirement: Declaring AIR loses no tool content
Where an agent sends an AIR client less than a plain client (a permission request's tool call without its content, locations or full raw input; a tool call update without the `_meta` keys that didn't change; a raw input sent only once complete), the server SHALL keep what the tool call's entry already holds, so the entry holds the same content as it would without AIR.

#### Scenario: A trimmed permission request
- **WHEN** tool call `call_1` `Edit a.rs` carries a diff of `a.rs`, and the agent asks permission for `call_1` with only its id, title and a raw input without `old_string` and `new_string`
- **THEN** the entry for `call_1` keeps its diff, and its raw input is the request's

#### Scenario: A hint left out of an update
- **WHEN** a command's tool call carries a description hint, and a later update of it has a `_meta` without that hint
- **THEN** the entry keeps the hint

### Requirement: Hunks are read from a Git patch
When a `diff` item carries an AIR `diffPatch` record, the server SHALL read the file change from its Git patch and SHALL NOT read the item's old and new text fields. A patch whose old side is `/dev/null` SHALL be an add. The hunks SHALL be the patch's own, bounded as computed hunks are, and the change SHALL be shown at the item's path.

#### Scenario: One line changed
- **WHEN** the agent reports a diff of `/p/a.rs` with `oldText` null, `newText` empty and a patch whose hunk `@@ -3,3 +3,3 @@` replaces `old();` with `new();` between context lines
- **THEN** the entry holds one file change, `modify` `/p/a.rs`, with one hunk at old line 3 and new line 3 holding those lines

#### Scenario: A new file
- **WHEN** the agent reports a patch with `new file mode 100644`, old side `/dev/null` and two added lines
- **THEN** the entry holds one file change, `add`, with one hunk of the two added lines

#### Scenario: No final newline
- **WHEN** a patch's last added line is followed by `\ No newline at end of file`
- **THEN** that marker is not kept as a line

### Requirement: A patch that can't be read is never an empty file
When a `diffPatch` record can't be read, is of another version, or holds a patch the server refuses (no file, several files, no hunk, a hunk whose line counts disagree with its header, a rename or a binary patch), the item SHALL be kept as a text saying the change to its path couldn't be shown, and SHALL NOT be kept as a file change from its placeholder texts.

#### Scenario: Counts that disagree
- **WHEN** a patch's hunk header says `@@ -1,3 +1,3 @@` and the hunk holds two lines
- **THEN** the entry holds a text item saying the change to the file couldn't be shown, and no file change

#### Scenario: An unknown format
- **WHEN** a `diffPatch` record has `format` `svn`
- **THEN** the entry holds the same text item, and no empty file change

### Requirement: The permission record's title and description
When a permission request carries an AIR `permission` record, the server SHALL use the record's title as the request's title, and SHALL keep its description with the request. The request's options, its tool call and the answer SHALL be read as without the record.

#### Scenario: A plan approval
- **WHEN** the agent asks permission for ExitPlanMode's call `Approve Plan` with a `permission` record titled `Ready to code?`
- **THEN** the permission request's title is `Ready to code?`, and the tool call's title is still `Approve Plan`

#### Scenario: A reason
- **WHEN** the record's description is `Reason: Needed to verify the change.`
- **THEN** the request keeps that description

### Requirement: Failure records are kept as entries
An AIR `sessionFailure` record SHALL be kept as a failure entry in the log at the stream position where it arrived, with its severity (warning or error), category, title, details, reason and the actions it offers that the server knows (retry, login, new session), in the agent's order, without repeats. An unknown category SHALL be kept as unknown. A record the server can't read SHALL add a warning notice saying the agent reported a failure that couldn't be read.

#### Scenario: A spend limit
- **WHEN** the agent sends `session_info_update` with a `sessionFailure` record, id `p1:error`, revision 1, category `limit`, severity `error`, a title and no actions
- **THEN** the log gains a failure entry with that title, category `limit`, severity `error` and no actions

#### Scenario: Unknown actions
- **WHEN** a record's actions are `retry`, `reconnect` and `retry`
- **THEN** the entry's actions are `retry` alone

### Requirement: A failure record's revisions update its entry
A record whose id an entry in the log already holds SHALL replace that entry's record in place when its revision is higher, and SHALL be ignored when its revision is the same or lower. A record with a new id SHALL add a new entry, even when its title and category equal an earlier one's.

#### Scenario: A retry that then fails
- **WHEN** the agent sends a warning record `t1:error` revision 1 `Retrying Claude, attempt 1 of 10.`, then an error record `t1:error` revision 2
- **THEN** the log holds one failure entry, now the error with revision 2's title, at the first record's place

#### Scenario: A stale revision
- **WHEN** after revision 2 the agent sends `t1:error` revision 1 again
- **THEN** the entry is unchanged

### Requirement: A turn ended by an error record fails
When the agent answers a prompt with a `sessionFailure` record of severity error, the server SHALL add or update the failure entry and SHALL end the turn as failed with the record's title, whatever the stop reason, so a waiting prompt is held because the turn failed. A warning record SHALL end the turn by its stop reason. A record on the answer that can't be read SHALL fail the turn.

#### Scenario: A rate limit with a prompt waiting
- **WHEN** a prompt is waiting and the agent answers the running prompt with `stopReason` `end_turn` and an error record `rate_limit`
- **THEN** the log gains the failure entry, the turn is failed with its title, and the waiting prompt is held because the turn failed

#### Scenario: An unreadable record on the answer
- **WHEN** the agent answers with `end_turn` and a `sessionFailure` record missing its `severity`
- **THEN** the turn fails saying the agent reported a failure that couldn't be read, and a waiting prompt is held

### Requirement: A client retries a turn's prompt
A client SHALL be able to ask the server to send a user entry's text and attachments again as a new prompt. The server SHALL add a new user entry with them and send it as a turn. It SHALL refuse with an error saying why when the entry isn't a user entry the log holds, a turn runs, a prompt waits, or the agent isn't ready.

#### Scenario: Retry after a limit
- **WHEN** the turn of user entry 4 failed with an error record and a client retries entry 4
- **THEN** the log gains a user entry with entry 4's text and attachments, and the agent receives it as a new `session/prompt`

#### Scenario: During a turn
- **WHEN** a client retries entry 4 while a turn runs
- **THEN** it gets an error saying a turn is running, and nothing is sent

### Requirement: Compactions are kept as entries
A `compaction_update` or `compaction_summary_chunk` with an id the log doesn't hold SHALL add a compaction entry at the stream position. Later updates of that id SHALL update it in place: its status (in progress, completed, failed, cancelled, or the agent's own), its error, its summary (appended by chunks, replaced by an update's summary), and the facts of its AIR `contextCompaction` record (trigger, tokens before and after, duration). The summary SHALL be bounded as a text entry is.

#### Scenario: An automatic compaction
- **WHEN** the agent sends `compaction_update` `c1` `in_progress`, two summary chunks, then `c1` `completed` with a `contextCompaction` record of trigger `automatic`, 180000 tokens before and 42000 after
- **THEN** the log holds one compaction entry `completed`, trigger `automatic`, 180000 and 42000 tokens, with both chunks' text as its summary

#### Scenario: A failed compaction
- **WHEN** the agent sends `compaction_update` `c2` `failed` with error `context too large`
- **THEN** the entry is failed with that error

### Requirement: The predicted next prompt is kept
The server SHALL keep the session's predicted next prompt, cut at 4 KiB: from a `prompt_suggestions_update`, the first suggestion whose text, joined from its prompt's text blocks, isn't blank; from a `session_info_update`'s `_meta.promptSuggestions`, the first non-blank `text`. An empty list SHALL clear it. Sending a prompt SHALL clear it, and a prediction that arrives while a turn the server sent runs SHALL be ignored. Clients SHALL receive it live and in every replay.

#### Scenario: After a turn
- **WHEN** a turn ends and the agent sends `prompt_suggestions_update` with the suggestions `[{"prompt": [{"type": "text", "text": " "}]}, {"prompt": [{"type": "text", "text": "Run the tests"}]}]`
- **THEN** the session's predicted prompt is `Run the tests`, and a client attaching later receives it

#### Scenario: Spent by the next prompt
- **WHEN** the client then sends a prompt
- **THEN** the predicted prompt is cleared

#### Scenario: The AIR form alone
- **WHEN** a turn ends and an agent that never sent `prompt_suggestions_update` sends `_meta.promptSuggestions` `{"suggestions": [{"text": "Run the tests"}]}`
- **THEN** the session's predicted prompt is `Run the tests`

#### Scenario: An update it can't read
- **WHEN** the agent sends `prompt_suggestions_update` whose `suggestions` is a string
- **THEN** the predicted prompt is unchanged, and the session goes on

### Requirement: One predicted prompt from the two forms
Once a session has received a `prompt_suggestions_update`, the server SHALL ignore the `_meta.promptSuggestions` form of a prediction for the rest of that session, so the same prediction sent in both forms is one prediction, and the standard form's wins where they differ.

#### Scenario: Both forms
- **WHEN** after a turn the agent sends `_meta.promptSuggestions` with `Run the tests` and `prompt_suggestions_update` with `Run the tests`
- **THEN** the session's predicted prompt changes once, to `Run the tests`

#### Scenario: The forms differ
- **WHEN** a session has received a `prompt_suggestions_update`, and after the next turn the agent sends `prompt_suggestions_update` with `Commit it` and then `_meta.promptSuggestions` with `Push it`
- **THEN** the session's predicted prompt is `Commit it`

### Requirement: Predicted prompts can be turned off
When the client starts or continues a session with predicted prompts off, the server SHALL ask the agent not to predict, on `session/new`, `session/load` and `session/resume`. It SHALL keep no prediction the agent sends anyway, in either form. A client that doesn't say SHALL get predictions on.

#### Scenario: Off
- **WHEN** a client starts a Claude session with predicted prompts off
- **THEN** the server's `session/new` carries `_meta.claudeCode.options.promptSuggestions: false`, and a `prompt_suggestions_update` or `_meta.promptSuggestions` the agent still sends leaves the session's predicted prompt empty

#### Scenario: Not said
- **WHEN** a client that predates the setting starts a session
- **THEN** `session/new` carries no such option, and predictions are kept

### Requirement: The end of a load's replay
While a conversation is being continued by `session/load`, a `session_info_update` with AIR's `loadReplayEnd` SHALL end the replay: updates after it, until the load is answered, SHALL be applied as live updates, and a muted replay's count SHALL stop there. The load's answer SHALL still decide whether the continue succeeded. Outside a load the key SHALL be ignored.

#### Scenario: Options after the replay
- **WHEN** a kept log is continued by `session/load`, the agent replays 40 updates, sends `loadReplayEnd`, then `available_commands_update`, then answers the load
- **THEN** the log says 40 updates were replayed, and holds the agent's commands

#### Scenario: A load that fails after the replay
- **WHEN** the agent sends `loadReplayEnd` and then answers the load with an error
- **THEN** the continue fails as a refused load does

### Requirement: Recommended values and efforts are kept with options
The server SHALL keep an option's AIR `recommendedValue` when it names one of the option's choices, and each choice's AIR `reasoningEfforts` (its effort values and the recommended one) when the recommended one is among its values. When a thought-level option still lists a choice `default` and the current model choice's recommended effort is one of the option's choices, the server SHALL record that `default` resolves to it.

#### Scenario: No default rows
- **WHEN** the agent offers the model option `opus`, `sonnet` and `haiku`, current `sonnet`, with `recommendedValue` `sonnet`
- **THEN** the option the client receives lists those three choices, current `sonnet`, recommendation `sonnet`

#### Scenario: A recommendation that isn't a choice
- **WHEN** an option's `recommendedValue` is `gpt-9`, which it doesn't list
- **THEN** the option has no recommendation

#### Scenario: An effort default that resolves
- **WHEN** the effort option lists `default`, `low`, `medium` and `high`, current `default`, and the current model choice's efforts recommend `medium`
- **THEN** the option records that `default` resolves to `medium`

### Requirement: A starting or kept value of default the agent replaced
When an option has a recommendation and no choice `default`, a starting value or a kept value `default` for it SHALL count as already set: the server SHALL send nothing for it and SHALL NOT say it can't be set.

#### Scenario: A profile's default model
- **WHEN** a profile's starting values set `model = "default"`, and the agent's model option, with a recommendation, lists no `default`
- **THEN** no model is set, no notice says the value can't be set, and the first prompt goes as soon as the other values are set

### Requirement: Tool hints, mode kinds and skills are kept
The server SHALL keep a tool call's AIR hint (a command's description, an MCP tool's server and tool, or a skill's name and path), each session mode's kind (standard, plan, auto review or full access) from its AIR `kind`, and which slash commands are skills from their AIR `kind` and `skillPath`. A tool call update without the hint SHALL keep it. An unknown mode kind SHALL be left out.

#### Scenario: An MCP call
- **WHEN** the agent reports tool call `mcp__github__create_issue` with `_meta.jetbrains.air.mcp` `{"server": "github", "tool": "create_issue"}`
- **THEN** its entry holds an MCP hint naming `github` and `create_issue`

#### Scenario: A full access mode
- **WHEN** the agent's mode option lists `bypassPermissions` with AIR `kind` `full_access`
- **THEN** that choice is kept as a full access mode

#### Scenario: A skill command
- **WHEN** the agent offers the command `review` with AIR `kind` `skill` and a `skillPath`
- **THEN** the command is kept as a skill with that path

### Requirement: A client clears an agent session's conversation
On protocol 4, the client that has an agent session attached SHALL be able to ask the server to clear its conversation when the server's welcome says it can. The server SHALL send `session/new` to the running agent in the conversation's directory, set the old session's option values on the new session, and then take the new session as the agent session's conversation, without starting the agent again.

#### Scenario: Cleared
- **WHEN** a client clears the conversation of a ready fake ACP agent after one exchange
- **THEN** the same agent process receives a second `session/new` with the conversation's directory, and the client receives the new conversation, whose id is the new session's

#### Scenario: Options set again
- **WHEN** the old session's mode is `plan`, and a client clears the conversation
- **THEN** the agent receives the set of mode `plan` on the new session before the client sees it ready

#### Scenario: A prompt during the clear
- **WHEN** a client sends a prompt after asking for a clear and before the new session is ready
- **THEN** the agent receives the prompt in the new session

### Requirement: A cleared conversation is cut from the log
When the new session is ready, the server SHALL cut every entry, plan, queued and held prompt, the usage, every subagent conversation and its record, every background task and the goal of the old conversation from the log with one cleared event, followed by the new conversation, so a later attach or page shows only the new conversation. Kept attachment text only the cut entries named SHALL be removed as trimmed entries' is. A subagent conversation's number SHALL NOT be given again after a clear. Every permission request and question still open in the cut entries SHALL be answered as its kind is cancelled, once, and so SHALL one the agent makes of the old conversation after the clear's `session/new` was sent, which is never shown. Apart from cancelling a running turn, the clear SHALL NOT answer an open request before the cut, so one whose new session never comes leaves it open.

#### Scenario: Requests that outlived their turn
- **WHEN** a permission request and a question are still open after their turn ended, and the conversation is cleared
- **THEN** the agent receives the `cancelled` outcome for the one and `cancel` for the other, each once, and the new conversation shows neither

#### Scenario: A request while the new conversation opens
- **WHEN** the agent asks a permission of the old conversation after receiving the clear's `session/new` and before answering it
- **THEN** the agent receives the `cancelled` outcome once it has answered, and no client is shown the request

#### Scenario: Reattached
- **WHEN** a conversation was cleared and a client attaches
- **THEN** the replay holds only the new conversation's entries

#### Scenario: Nothing cut before the new session
- **WHEN** a clear's `session/new` is sent and not yet answered
- **THEN** the log still holds the old conversation

#### Scenario: Subagents and tasks go with it
- **WHEN** the old conversation had a subagent and a running background task, and its clear's new session is ready
- **THEN** the session holds no subagent, no task and no goal, and the next subagent the agent starts gets a number the cleared one didn't have

### Requirement: The old session is closed when the agent can
After a clear, the server SHALL send `session/close` for the old ACP session when the agent advertised `sessionCapabilities.close`, and otherwise leave it. An error answer SHALL change nothing.

#### Scenario: Advertised
- **WHEN** the agent advertised `sessionCapabilities.close` and a clear's new session is ready
- **THEN** the agent receives `session/close` with the old session's id

#### Scenario: Not advertised
- **WHEN** the agent didn't advertise it
- **THEN** the agent receives no `session/close`

### Requirement: An agent that refuses a second session is restarted for a clear
When the agent answers a clear's `session/new` with an error other than a login demand, the server SHALL add a notice that the agent couldn't start a second conversation, with its message, and that it was restarted; end the agent; and start it again with the same command, environment, host and directory, in a new conversation with the old session's option values, which then replaces the old one in the log as a clear does.

#### Scenario: Restarted
- **WHEN** a fake ACP agent answers a clear's `session/new` with an error
- **THEN** the log gets the notice with the agent's message, a new agent process receives `initialize`, `session/new` in the same directory and the carried mode, and the client then receives the cleared event and the new conversation

#### Scenario: The old conversation stays listable
- **WHEN** a clear restarted the agent, and a client lists the agent's conversations
- **THEN** the old conversation is listed

### Requirement: A failed restart for a clear keeps the old conversation
When the agent started again for a clear fails to start or to give a new session, the server SHALL leave the log holding the old conversation, end the session as a failed start does, and keep the old conversation continuable.

#### Scenario: The restart fails
- **WHEN** the agent started again for a clear refuses `initialize`
- **THEN** the log still holds the old conversation, the session is in the failed state with the start's notice, and a client's restart continues the old conversation

### Requirement: A clear during a turn cancels it first
A clear asked for while a turn runs or a permission request waits SHALL cancel the turn as a client's cancel does, and send `session/new` once the agent has answered the prompt.

#### Scenario: Waiting for permission
- **WHEN** a turn waits on a permission request and a client clears the conversation
- **THEN** the agent receives `session/cancel` and the `cancelled` outcome, and the second `session/new` only after the turn ends

### Requirement: A clear that can't be made is refused
The server SHALL refuse a clear with an error naming the reason, sending nothing to the agent, when the agent's session isn't ready (a running turn doesn't count against it), a clear is already under way, or the client isn't the one attached. Below protocol 4 the request SHALL be refused by name.

#### Scenario: Twice
- **WHEN** a client asks for a clear and asks again before the new session is ready
- **THEN** the second gets an error saying a clear is under way, and the agent received one `session/new`

#### Scenario: Stopped
- **WHEN** a client asks to clear the conversation of an agent that exited
- **THEN** it gets an error saying the agent isn't ready

### Requirement: A clear survives core restarts
A clear under way SHALL be kept in the checkpoint. A core that restarts before the new session is ready SHALL keep the old conversation in the log and add a notice that the clear didn't finish; one that restarts after SHALL show the new conversation. A checkpoint written by an earlier version, which still awaits permission requests or questions that a clear or a rewind had cut from the log, SHALL be restored without them: the server SHALL answer each as its kind is cancelled, once, and SHALL say so in its own log.

#### Scenario: Cleared by an earlier version with requests open
- **WHEN** the core adopts a session whose checkpoint holds the new conversation and still awaits a permission request and a question of the cleared one
- **THEN** a client that attaches sees the new conversation, the agent receives the cancelled answer to each, and the next prompt is answered in that conversation

#### Scenario: Killed mid-clear
- **WHEN** the core is killed after sending a clear's `session/new` and before its answer
- **THEN** after adoption the client sees the old conversation and a notice that the clear didn't finish, and can clear again

### Requirement: The cleared event's form
The cleared event SHALL be a protocol 4 transcript event carrying the last entry cut, which a protocol 4 client SHALL fold by dropping every entry up to it, and the server's welcome SHALL say whether it takes a clear.

#### Scenario: Pinned
- **WHEN** a protocol 4 client decodes the cleared event and a welcome with and without the clear flag
- **THEN** each decodes as its transcript fixture says, and a welcome without the flag encodes as before

### Requirement: An agent's directory is written one way
The server SHALL give an agent its working directory written in one form for the server's host, whatever form the client sent: in `session/new`, `session/load`, `session/resume` and `session/list`. On Windows that form SHALL use `\`, an upper-case drive letter, `.` and `..` resolved, and no trailing separator but a drive root's. On Linux it SHALL drop `.` parts and repeated or trailing separators, keep `..`, and keep case.

#### Scenario: Forward slashes on Windows
- **WHEN** a client starts an agent session on a Windows host in `c:/tmp/air7/proj/`
- **THEN** the agent receives `session/new` with `cwd` `C:\tmp\air7\proj`

#### Scenario: Dots resolved on Windows
- **WHEN** a client starts an agent session on a Windows host in `C:\src\api\..\web\.`
- **THEN** the agent receives `session/new` with `cwd` `C:\src\web`

#### Scenario: A Linux directory
- **WHEN** a client starts an agent session on a Linux host in `/home/u//src/./api/`
- **THEN** the agent receives `session/new` with `cwd` `/home/u/src/api`

#### Scenario: A link's parent kept on Linux
- **WHEN** a client starts an agent session on a Linux host in `/home/u/link/..`, and that is a directory
- **THEN** the agent receives `session/new` with `cwd` `/home/u/link/..`

#### Scenario: A continued conversation
- **WHEN** a client of an older build continues, on a Windows host, a conversation whose directory it sends as `C:/tmp/proj`
- **THEN** the agent receives `session/load` or `session/resume` with `cwd` `C:\tmp\proj`

#### Scenario: A list
- **WHEN** a client asks that session's agent for its conversations
- **THEN** the agent receives `session/list` with `cwd` `C:\tmp\proj`

### Requirement: A listing's directories match however the agent writes them
A conversation an agent lists SHALL be kept when its directory is the session's in the host's form, however the agent wrote it. On Windows, `/` and `\`, case, a trailing separator and the `/C:/…` form SHALL NOT matter. On Linux, case and `..` SHALL matter. A UNC path and a drive letter SHALL NOT match, even when they name one place.

#### Scenario: Another spelling on Windows
- **WHEN** a session on a Windows host works in `C:\tmp\proj`, and the agent lists conversations under `c:\TMP\proj\`, `C:/tmp/proj` and `/C:/tmp/proj`
- **THEN** the client receives all three

#### Scenario: Case on Linux
- **WHEN** a session on a Linux host works in `/home/u/src`, and the agent lists a conversation under `/home/u/SRC`
- **THEN** the client's reply leaves it out

#### Scenario: A share and a drive
- **WHEN** a session on a Windows host works in `Z:\proj`, and the agent lists a conversation under `\\server\share\proj`
- **THEN** the client's reply leaves it out

#### Scenario: A conversation from before
- **WHEN** a conversation was started in `C:/tmp/proj` by an earlier build, and a session on the same Windows host lists in `C:\tmp\proj`
- **THEN** the client receives that conversation

### Requirement: A file search's ignore files are bounded
A file search SHALL read an ignore file only when it is a regular file, never through a symbolic link. It SHALL pass over, as if it weren't there, an ignore file larger than 256 KiB, holding more than 4,096 patterns, with a line longer than 1,024 bytes, or that can't be read. It SHALL hold at most 16,384 patterns in force for one path, passing over a deeper ignore file that would take it past that.

#### Scenario: A huge ignore file
- **WHEN** the session's directory is a git repository holding a `.gitignore` of 300 KiB that says `*.log`, and a file `main.log`, and a client searches for `main`
- **THEN** `main.log` is listed

#### Scenario: A linked ignore file
- **WHEN** the session's directory is a git repository whose `.gitignore` is a symbolic link to a file saying `*.rs`, and a client searches for `main`
- **THEN** `src/main.rs` is listed

### Requirement: A file search's ignore files are bounded across the search
Across one whole search, a file search SHALL keep at most 2 MiB and 65,536 patterns of ignore files, every directory's together. It SHALL pass over an ignore file that would take it past either, and once either is spent it SHALL read no more ignore files. An answer SHALL NOT be `partial` for a file passed over.

#### Scenario: Many large ignore files
- **WHEN** the session's directory is a git repository with twelve sibling directories, each holding `x.log` and a `.gitignore` of 256 KiB that says `x.log`, and a client searches with an empty query
- **THEN** the first eight directories' `.gitignore` files are read and their `x.log` left out, the last four's are never read and their `x.log` listed, and the answer is not `partial`

### Requirement: One path's ignore matching is bounded
Matching one path against the ignore patterns in force SHALL cost a bounded amount of work, counted rather than timed, and a path whose matching would cost more SHALL be listed as if no pattern matched it.

#### Scenario: Patterns too costly to match
- **WHEN** the session's directory is a git repository whose `.gitignore` says `*.log` on its first line and then holds lines of `*a*a*a…b` as long and as many as its bounds allow, it holds a file whose name is 200 `a`s and `.log`, and a client searches with an empty query
- **THEN** the answer lists that file, and it is not `partial`

### Requirement: Where a file search reads ignore files
To find the repository the session's directory is in, a file search SHALL look at most 32 directories above it. Above the session's directory it SHALL read only the `.gitignore` and `.ignore` files of the directories up to the repository's root and that repository's `.git/info/exclude`. Reading ignore files and looking above SHALL count against the search's 250 ms, and SHALL stop when it is spent, and its answer SHALL still hold only paths inside the session's directory.

#### Scenario: The repository above the session's directory
- **WHEN** the session's directory is `crates/core` in a repository whose root `.gitignore` says `*.gen.rs`, and a client searches for `lib`
- **THEN** the answer holds `lib.rs`, not `lib.gen.rs`, and no path outside `crates/core`

### Requirement: An agent message keeps its phase
The server SHALL keep the phase the agent gives an agent message chunk in its AIR record, `commentary` or `final_answer`, with the message. A chunk with no phase, a phase of another value, or a record the server can't read SHALL give a message with no phase. The phase SHALL be sent to attached clients with the message and kept in every replay.

#### Scenario: Codex's commentary
- **WHEN** the agent streams `I'll run the tests.` in chunks whose AIR record holds `phase` `commentary`
- **THEN** the log holds one agent message `I'll run the tests.` whose phase is commentary

#### Scenario: No phase
- **WHEN** the agent streams `Done.` in chunks with no AIR record
- **THEN** the log holds the agent message `Done.` with no phase, as before

#### Scenario: An unknown phase
- **WHEN** a chunk's AIR record holds `phase` `summary`
- **THEN** its text is kept as an agent message with no phase, and the session carries on

### Requirement: A change of phase starts a new message
An agent message chunk whose phase differs from the phase of the agent message it would continue SHALL start a new agent message. Chunks of the same phase SHALL continue the message as chunks with no phase do.

#### Scenario: Commentary, then the answer
- **WHEN** the agent streams `Checking.` as commentary and, with nothing between, `It works.` as its final answer
- **THEN** the log holds two agent messages, `Checking.` with the commentary phase and `It works.` with the final answer phase

#### Scenario: One phase throughout
- **WHEN** the agent streams `It ` and `works.` both as its final answer
- **THEN** the log holds one agent message `It works.`

### Requirement: A Markdown plan grows by appended text
When a Markdown plan update's AIR record holds `contentDelta`, the server SHALL append that text to the Markdown plan it holds with the update's id, ignoring the update's own text, and SHALL send attached clients only the appended text. The plan SHALL stay within its bounds, its end dropped past them as when it is sent whole. A later whole plan SHALL replace it as before.

#### Scenario: Streamed
- **WHEN** the agent sends a Markdown plan `p1` holding `1. Read it.`, then an update of `p1` with empty text and `contentDelta` `\n2. Fix it.`
- **THEN** the session holds plan `p1` with the text `1. Read it.\n2. Fix it.`, and attached clients were sent the appended text alone

#### Scenario: Whole again
- **WHEN** the agent then sends `p1` whole as `1. Read it.\n2. Fix it well.`
- **THEN** the session holds that text

### Requirement: Appended plan text with nowhere to go
Appended text for a plan the session doesn't hold, or for a checklist plan, SHALL NOT be kept, and SHALL add one warning notice that the agent sent plan text Brindle couldn't place. The session SHALL carry on, and the agent's next whole plan SHALL be kept as any plan is. Appended text for a plan a client dismissed SHALL count as a change to it.

#### Scenario: No such plan
- **WHEN** the agent sends `contentDelta` for plan `p9`, which the session doesn't hold
- **THEN** no plan is added, and a warning notice says the agent sent plan text Brindle couldn't place

#### Scenario: A dismissed plan grows
- **WHEN** a client dismissed Markdown plan `p1`, and the agent appends text to it
- **THEN** the plan comes back holding its text with the appended text after it

### Requirement: A command that sets an option is kept with it
When an available command's AIR record holds a `commandAction` of kind `setConfigOption` with a config id and a value, and optionally a reset value, the server SHALL keep the option id, the value and the reset value with the command, and send them with the command list. Another kind of action, or one it can't read, SHALL leave the command as it would be without the record.

#### Scenario: Codex's plan command
- **WHEN** the agent offers the command `plan` whose action sets `collaboration_mode` to `plan` with the reset value `default`
- **THEN** attached clients receive the command `plan` with the option `collaboration_mode`, the value `plan` and the reset value `default`

#### Scenario: A prompt prefix
- **WHEN** the agent offers the command `goal` whose action's kind is `prefixPrompt`
- **THEN** attached clients receive `goal` as a command that sets no option

### Requirement: The server reads Codex's limits beside the agent
For an agent session whose agent names itself `codex-acp` in `initialize`, the server SHALL read the `rate_limits` of the newest `token_count` record in that session's rollout file, under `sessions` in Codex's home (the agent's `CODEX_HOME`, else `.codex` in the agent's home), when the session becomes ready and when a turn ends. It SHALL keep them with the conversation, under `codex`, with the record's time, and send the conversation to attached clients when they change.

#### Scenario: A turn ends
- **WHEN** a fake ACP agent named `@agentclientprotocol/codex-acp` answers a prompt, and its rollout file ends with a `token_count` record whose `rate_limits` has `primary` at `used_percent` 42 and `secondary` at 12
- **THEN** the client receives the conversation holding those `rate_limits` under `codex`

#### Scenario: A newer record
- **WHEN** a later turn ends and the file's newest `token_count` record has `primary` at 57
- **THEN** the client receives the conversation holding `primary` at 57

#### Scenario: Nothing new
- **WHEN** a turn ends and the newest record's `rate_limits` are the ones the conversation holds
- **THEN** the client receives nothing for it

#### Scenario: A continued conversation
- **WHEN** an agent session continues a Codex conversation whose rollout file already holds a `token_count` record with `rate_limits`
- **THEN** the conversation holds them once the session is ready, before any prompt

#### Scenario: Another agent
- **WHEN** an agent named `Fake Agent` answers a prompt, and a rollout file named by its session id holds `rate_limits` in its Codex home
- **THEN** the conversation holds nothing under `codex`

#### Scenario: A relative Codex home
- **WHEN** a Codex agent's `CODEX_HOME` is a relative path, and a turn ends
- **THEN** no folder is read, neither one relative to the server nor `.codex` in a home, and the conversation holds nothing under `codex`

### Requirement: The server reads only what it needs of a rollout
The server SHALL read only the rollout file named by the session's own ACP session id, only from its end (at most 1 MiB), and keep only a `token_count` record's `rate_limits` and time. It SHALL never send, log or keep any other part of the file.

#### Scenario: Another session's rollout
- **WHEN** Codex's home holds a rollout file for another session id with `rate_limits`, and none for this session
- **THEN** the conversation holds nothing under `codex`

#### Scenario: Only the limits
- **WHEN** the rollout's newest `token_count` record follows agent messages and tool output
- **THEN** the conversation holds the `rate_limits` and the record's time, and nothing of the messages or output

### Requirement: An unreadable rollout changes nothing else
A rollout file that is missing, can't be read or isn't found within the read's time bound, or whose end holds no `token_count` record with `rate_limits` the server can read, SHALL leave the conversation's kept limits as they are, and the session SHALL go on. The server SHALL try again at the next turn's end, never remembering the failure.

#### Scenario: No file
- **WHEN** a Codex session's turn ends and its Codex home has no rollout file for it
- **THEN** the client receives nothing for it, and the session takes its next prompt

#### Scenario: A record cut short
- **WHEN** the rollout's last line is a `token_count` record still being written, without its line end, and an earlier complete one has `rate_limits`
- **THEN** the conversation holds the earlier record's `rate_limits`

#### Scenario: No limits in the record
- **WHEN** the conversation holds `primary` at 42, and the newest `token_count` record's `rate_limits` is `null`
- **THEN** the conversation keeps `primary` at 42

#### Scenario: The file appears later
- **WHEN** the first turn's end finds no rollout file, and the second turn's end finds one with `rate_limits`
- **THEN** the conversation holds them after the second turn

### Requirement: What the server reads beside the agent is bounded
A `rate_limits` value that encodes to more than 4 KiB SHALL be left out, the kept value staying, and counted with the conversation as a key left out.

#### Scenario: Too large
- **WHEN** the newest `token_count` record's `rate_limits` holds a 5 KiB string
- **THEN** the conversation keeps what it held under `codex` and counts one key left out

#### Scenario: Too large, read again
- **WHEN** the next turn ends and the newest record is the same one, still past 4 KiB
- **THEN** the client receives nothing for it, and the count stays at one

### Requirement: A conversation keeps Codex's limits
What the server read of a conversation SHALL survive a core restart and an upgrade, the agent's exit, and an agent restart that continues the same ACP session, as the usage does. A new ACP session SHALL start with nothing read.

#### Scenario: Core killed after a read
- **WHEN** the conversation holds Codex's `rate_limits`, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with those `rate_limits`, and the next turn's end reads the same rollout file

#### Scenario: After the agent exits
- **WHEN** a Codex agent that offered `session/resume` exited after its conversation held `rate_limits`
- **THEN** a client attaching afterwards receives the conversation with them

### Requirement: The server sums Copilot's usage records beside the agent
For an agent named `Copilot` in `initialize`, the server SHALL sum the `session.usage_record` events of the session's `events.jsonl`, under `session-state/<session id>` in Copilot's home, when the session becomes ready and when a turn ends. It SHALL keep under `copilot` the summed AI credits (`totalNanoAiu`) and `cost`, the record count, and the newest record's `aiCreditsStatus` and time, and send the conversation when they change.

#### Scenario: A turn ends
- **WHEN** a fake ACP agent named `Copilot` answers a prompt, and its `events.jsonl` holds two `session.usage_record` events with `totalNanoAiu` 500000000 and 750000000 and `cost` 1 and 0.33
- **THEN** the client receives the conversation holding, under `copilot`, credits 1250000000, cost 1.33 and 2 records

#### Scenario: A later turn
- **WHEN** a later turn ends and the file has gained one record with `totalNanoAiu` 250000000
- **THEN** the client receives the conversation holding credits 1500000000 and 3 records

#### Scenario: Nothing new
- **WHEN** a turn ends and the file has gained no usage record since the last read
- **THEN** the client receives nothing for it

#### Scenario: A continued conversation
- **WHEN** an agent session continues a Copilot conversation whose `events.jsonl` already holds usage records
- **THEN** the conversation holds their sums once the session is ready, before any prompt

#### Scenario: Another agent
- **WHEN** an agent named `Fake Agent` answers a prompt, and a `session-state` folder named by its session id holds usage records in its Copilot home
- **THEN** the conversation holds nothing under `copilot`

### Requirement: The server reads only what it needs of Copilot's event log
The server SHALL read only the `events.jsonl` of the folder named by the session's own ACP session id, and only a session id that is a single file name. It SHALL keep only the sums, the count, and the newest record's `aiCreditsStatus` and time, never sending, logging or keeping any other part of the file. Each read SHALL start where the last one stopped while the file has not shrunk.

#### Scenario: Only the sums
- **WHEN** the file's usage records follow user messages, agent messages and tool output
- **THEN** the conversation holds the sums, and nothing of the messages or output

#### Scenario: An id that names another folder
- **WHEN** a `Copilot` agent's session id is `../other`
- **THEN** no file is read and the conversation holds nothing under `copilot`

#### Scenario: The file starts again
- **WHEN** the conversation holds credits 1250000000, and the file is replaced by a shorter one holding one record with `totalNanoAiu` 100000000
- **THEN** at the next turn's end the conversation holds credits 100000000 and 1 record

### Requirement: An unreadable event log changes nothing else
An event log that is missing or can't be read SHALL leave the conversation's kept sums as they are, the session going on, and the server SHALL try again at the next turn's end. A usage record whose credits or cost the server can't read SHALL add nothing for that field, and a line still being written SHALL be summed only once it is complete.

#### Scenario: No file
- **WHEN** a Copilot session's turn ends and its Copilot home has no `events.jsonl` for it
- **THEN** the client receives nothing for it, and the session takes its next prompt

#### Scenario: A record cut short
- **WHEN** the file ends with a usage record still being written, without its line end, and the next read finds it complete
- **THEN** the record is counted once, at the next read

#### Scenario: A record of another shape
- **WHEN** a usage record's `totalNanoAiu` is `"many"` and its `cost` is 1
- **THEN** the conversation's credits are unchanged by it and its cost is added

#### Scenario: The file appears later
- **WHEN** the first turn's end finds no file, and the second turn's end finds one with usage records
- **THEN** the conversation holds their sums after the second turn

### Requirement: A large event log is read in parts
A read SHALL take at most 64 MiB of the file, and a line longer than 64 KiB SHALL be passed over without being decoded. While a read leaves the file's end unread, the server SHALL read on at once and send the sums only when the read reaches the end it saw.

#### Scenario: A long session
- **WHEN** a Copilot session's `events.jsonl` is 100 MiB with usage records throughout
- **THEN** the conversation holds the sums of every record once, and never a sum of part of the file

#### Scenario: A long tool output
- **WHEN** a 200 KiB line of tool output that mentions `session.usage_record` lies between two usage records
- **THEN** both records are summed and the long line adds nothing

### Requirement: A conversation keeps Copilot's sums
Copilot's sums SHALL survive a core restart and an upgrade, the agent's exit, and an agent restart that continues the same ACP session, as Codex's limits do. A core that adopts a session SHALL read the file again from its start and SHALL NOT count a record twice.

#### Scenario: Core killed after a read
- **WHEN** the conversation holds credits 1250000000 from 2 records, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with credits 1250000000, and after the next turn adds a record with `totalNanoAiu` 250000000 it holds credits 1500000000 and 3 records

### Requirement: The server offers form elicitation
In every agent session's `initialize` the server SHALL declare `clientCapabilities.elicitation` with `form` set to an empty object and no `url`. The rest of `initialize` SHALL be as without it.

#### Scenario: Initialize declares forms
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `clientCapabilities.elicitation` equal to `{"form":{}}`

### Requirement: Form elicitations wait for the person's answer
A form elicitation for the agent's session SHALL be added to the log as a question and mark the turn blocked. The server SHALL answer it only with what an attached client sent (`accept` with the values for a submit, `decline` for a skip), or `cancel` as "A waiting form is cancelled when no one can answer it" says, never on its own or by a timeout. With no client attached it SHALL wait, however long.

#### Scenario: Submitted by the client
- **WHEN** the agent asks a form with a required text field `name`, and the attached client submits `name` = `Ada`
- **THEN** the agent receives the action `accept` with content `{"name":"Ada"}`, the question records it, and the turn is working again

#### Scenario: Skipped by the client
- **WHEN** the agent asks a form and the attached client skips it
- **THEN** the agent receives the action `decline` with no content, the question is recorded as skipped, and the turn is working again

#### Scenario: No client attached
- **WHEN** the agent asks a form in a detached session and no client attaches for a minute
- **THEN** the agent has received no answer, and the session is listed as blocked

#### Scenario: The same form twice
- **WHEN** the agent sends two identical form elicitations, as request ids 4 and 5
- **THEN** the log holds two questions, and answering one leaves the other waiting

### Requirement: A waiting form blocks the session
While a form waits, the session list SHALL show the session's activity as `blocked`, as for a pending permission request, and a turn running SHALL be blocked. Once no permission request or form waits, the turn SHALL work again, or be idle with no prompt out. When the agent answers the prompt while a form still waits, the turn SHALL end by the answer's stop reason and the form SHALL keep waiting.

#### Scenario: Blocked on a form
- **WHEN** an agent session waits on a form elicitation
- **THEN** the list shows it as `blocked`

#### Scenario: Answered, then working
- **WHEN** a form and a permission request wait, and the client answers the form
- **THEN** the session is still `blocked`, and it is `working` once the permission request is answered too

#### Scenario: Answered after attaching
- **WHEN** a client attaches a session whose agent waits on a form, and submits it
- **THEN** the replay showed the waiting form, and the agent receives the client's values

#### Scenario: A form that outlives its turn
- **WHEN** a form waits and the agent answers the prompt with `end_turn`
- **THEN** the turn has ended, the form still waits, the session is listed as `blocked`, and a prompt the client sends then goes to the agent at once

### Requirement: What a form can ask
A form SHALL be shown when each of its properties is one of ACP's known kinds: a text field (with an optional format of `email`, `uri`, `date` or `date-time`, and length bounds), a number or an integer (with bounds), a boolean, a single-select (`enum` or `oneOf`) or a multi-select (an array of `enum` or `anyOf` items, with item-count bounds). A property listed in `required` SHALL need an answer.

#### Scenario: Every kind
- **WHEN** the agent asks a form with a text field of format `email`, an integer between 1 and 10, a boolean, a single-select of `oneOf` options and a multi-select of `anyOf` items
- **THEN** the question records the five fields with their kinds, bounds, titles and options, and the client is shown the form

#### Scenario: A default
- **WHEN** a single-select field offers `small` and `large` with default `large`
- **THEN** the question records `large` as the field's starting value

#### Scenario: A default not among the options
- **WHEN** a single-select field offers `small` and `large` with default `huge`
- **THEN** the field records no starting value

### Requirement: A form Brindle can't show is declined whole
When a form holds a property of a kind Brindle doesn't know, or one whose bounds contradict each other (a minimum past its maximum), or two options of one field with the same value, the server SHALL answer `decline` at once and add a notice naming the field and why, and SHALL NOT add a question. No part of such a form SHALL be shown.

#### Scenario: An unknown property kind
- **WHEN** the agent asks a form with a text field `name` and a property `colour` of type `color`
- **THEN** the agent receives the action `decline`, the log holds a notice that the question couldn't be shown because field `colour` is of a kind Brindle doesn't know, and no question

#### Scenario: Contradictory bounds
- **WHEN** the agent asks a form with an integer field whose minimum is 10 and maximum 1
- **THEN** the agent receives the action `decline`, and the log holds a notice naming the field

### Requirement: Form elicitations are bounded
A form SHALL be declined whole, with a notice saying which bound it passed, when it has more than 32 fields, a field with more than 32 options, a property key or option value that is empty, longer than 1 KiB (256 bytes for a key) or holds a control character, a message over 16 KiB, a title or pattern over 1 KiB, a description or default text over 4 KiB, a preview over 16 KiB, or more than 192 KiB encoded in all.

#### Scenario: Too many fields
- **WHEN** the agent asks a form with 33 boolean fields
- **THEN** the agent receives the action `decline`, and the log holds a notice saying the form had more than 32 fields

#### Scenario: An option value too long to send back
- **WHEN** the agent asks a form whose single-select has an option whose value is 2 KiB long
- **THEN** the agent receives the action `decline`, and no question is added

### Requirement: A form answer is checked
The server SHALL check a client's submit against the form: every required field answered, each value of its field's kind and within its bounds, formats, patterns, and options, a text value at most 4 KiB, and no key the form doesn't hold. A submit that fails SHALL be refused with an error naming the first failing field, and the form SHALL stay waiting. An answer to a question already answered SHALL be refused with an error.

#### Scenario: A missing required field
- **WHEN** a client submits a form whose required field `name` it left out
- **THEN** the client gets an error naming `name`, the agent receives nothing, and the question still waits

#### Scenario: An integer out of bounds
- **WHEN** a client submits 11 for an integer field between 1 and 10
- **THEN** the client gets an error naming the field, and the question still waits

#### Scenario: An invalid date
- **WHEN** a client submits `2026-02-30` for a text field of format `date`
- **THEN** the client gets an error naming the field

#### Scenario: A text value that doesn't match the pattern
- **WHEN** a client submits `9lives` for a text field whose pattern is `^[a-z_][a-z0-9_]*$`
- **THEN** the client gets an error naming the field, and the question still waits

#### Scenario: A pattern Brindle can't compile
- **WHEN** the agent asks a form whose text field `name` has the pattern `^(?!admin).*$`
- **THEN** the form is shown, the log holds a notice that the pattern for `name` can't be checked, and any text within the field's other bounds is accepted

#### Scenario: Answered twice
- **WHEN** a client answers a question that was already answered
- **THEN** it gets an error naming the question, and the agent receives nothing more

### Requirement: A waiting form is cancelled when no one can answer it
The server SHALL answer a waiting form `cancel` and record it as cancelled when the turn is cancelled, when it would pass the cap of 16 requests waiting (permission requests and forms together), when its entry is trimmed, or when the session's ACP handling fails. When the agent withdraws it with `$/cancel_request`, it SHALL be recorded as withdrawn and answered `cancel`. When the agent process ends or is hung up to be started again, it SHALL be recorded as cancelled and answered to no one.

#### Scenario: Cancel while a form waits
- **WHEN** a turn is waiting on a form elicitation and the client cancels
- **THEN** the agent receives `session/cancel` and the action `cancel` for that request, the question is recorded as cancelled, and the turn ends with stop reason `cancelled` once the agent answers

#### Scenario: Withdrawn by the agent
- **WHEN** a form waits as request id 9 and the agent sends `$/cancel_request` for id 9
- **THEN** the question is recorded as withdrawn, the agent receives the action `cancel` for id 9, and the turn is working again

#### Scenario: Withdrawn after a cancel
- **WHEN** a form waits as request id 9, the client cancels the turn, and the agent then sends `$/cancel_request` for id 9
- **THEN** the agent receives the action `cancel` for id 9 once, and the question stays recorded as cancelled

#### Scenario: Past the cap
- **WHEN** 10 permission requests and 6 forms wait, and the agent asks another form
- **THEN** the new form is answered `cancel` at once and recorded as cancelled, and the log holds a notice saying more than 16 requests were waiting

#### Scenario: The agent exits
- **WHEN** a form waits and the agent process exits
- **THEN** the question is recorded as cancelled in the same step, and nothing is written to the agent

### Requirement: Unoffered elicitations are refused
An elicitation in URL mode or in a mode Brindle doesn't know SHALL get JSON-RPC error `-32602` with a message saying Brindle offers form elicitation only. An elicitation scoped to a request rather than a session SHALL get error `-32601`, as before forms were offered. An elicitation whose params don't read SHALL get error `-32602`, with a notice. None of them SHALL add a question.

#### Scenario: URL mode
- **WHEN** the agent sends `elicitation/create` with mode `url` for its session
- **THEN** it receives error `-32602` saying Brindle offers form elicitation only, and the log holds no question

#### Scenario: Request-scoped
- **WHEN** the agent sends `elicitation/create` in form mode scoped to a request id
- **THEN** it receives error `-32601`, and the log holds no question

### Requirement: The question record
A question entry SHALL hold the form's message, its fields with their kinds, bounds, options, option descriptions and previews, the tool call it names when the log holds that call, and once answered its outcome: answered with every value sent in full, skipped, cancelled or withdrawn. A replay and a page SHALL carry the entry as it stands, so a client attaching later sees the waiting form or its outcome.

#### Scenario: Another client sees the answer
- **WHEN** a client submits a form with a typed text answer, and another client attaches the session afterwards
- **THEN** the second client's replay holds the question with the typed text in full

#### Scenario: A tool call the log doesn't hold
- **WHEN** the agent asks a form naming tool call `call_9`, which the log doesn't hold
- **THEN** the question names no tool call

### Requirement: Custom answer fields
A text field that carries AIR's custom-answer mark (`_meta.jetbrains.air.customAnswer`, or the root `_askUserQuestionCustomAnswer`) naming a single-select or multi-select field of the same form SHALL be recorded as that select's "Other" answer, keeping its own key and title. A mark naming no select of the form SHALL leave the field an ordinary text field, unless the rule of an unmarked "Other" field takes it.

#### Scenario: A mark naming nothing
- **WHEN** a text field is marked as the custom answer of `question_5`, which the form doesn't hold
- **THEN** the question records it as an ordinary text field

### Requirement: An "Other" answer is sent under its own key
A submit SHALL send a select's "Other" answer as its typed text under the custom field's own key.

#### Scenario: Claude's "Other"
- **WHEN** the agent asks a form with single-select `question_0` and text field `question_0_custom` marked as `question_0`'s custom answer, and the client submits `Redis` as the "Other" answer
- **THEN** the agent receives content `{"question_0_custom":"Redis"}` with no `question_0`

### Requirement: A note beside a single-select's pick
A single-select's pick submitted with custom text SHALL be accepted, the text then a note beside the pick, and SHALL be sent under both keys.

#### Scenario: A note beside a pick
- **WHEN** the agent asks a form with single-select `question_0` offering `Postgres`, with `question_0_custom` marked as its custom answer, and the client submits `{"question_0":"Postgres","question_0_custom":"only for tests"}`
- **THEN** the submit is accepted, the agent receives that content, and the summary reads `Postgres (note: only for tests)`

### Requirement: Custom answer marks in either shape
A custom-answer mark that is an object SHALL name its select by its `questionId`. A mark that is `true` SHALL name the select given by the same field's `_meta.codex.questionId`. A `true` with no `_meta.codex.questionId`, and a mark of any other shape, SHALL name nothing.

#### Scenario: Codex's note
- **WHEN** the agent asks a form with single-select `question_0` and text field `question_0_note` titled `Additional answer or note`, marked `true` with `_meta.codex.questionId` `question_0`, and the client submits `Quinces` as the "Other" answer
- **THEN** the question records `question_0_note` as `question_0`'s "Other" answer with its title, and the agent receives content `{"question_0_note":"Quinces"}`

#### Scenario: A bare `true`
- **WHEN** a text field's mark is `true` and it carries no `_meta.codex.questionId`
- **THEN** the question records it as an ordinary text field

### Requirement: Option previews are kept
An option's preview, sent as `_meta["_claude/askUserQuestionOption"].preview` on a single-select or multi-select option, SHALL be kept with the option as text. A preview that isn't a string SHALL be left out.

#### Scenario: A preview
- **WHEN** the agent asks a single-select whose option `Grid` carries a preview holding a fenced code block
- **THEN** the question records the preview's text with option `Grid`

### Requirement: The agent's own turn
The server SHALL keep whether the agent runs a turn of its own: running, stopping or idle. A `session_info_update` whose `_meta.codex.threadStatus` has type `active`, while no prompt of Brindle's is out and the agent's own turn is idle, SHALL start it. A `threadStatus` of any other type SHALL end it. A `threadStatus` while a prompt of Brindle's is out SHALL change nothing. A replay and a page SHALL carry it.

#### Scenario: A late answer
- **WHEN** a form outlived its turn, the client then submits it, and the agent reports `threadStatus` `active`, then streams text, then reports `idle`
- **THEN** the agent's own turn runs from `active` to `idle`, the text is in the log, and the turn's state is unchanged

#### Scenario: Two late answers
- **WHEN** two forms outlived their turn and the client answers each, the agent reporting `active` and then `idle` after each answer
- **THEN** the agent's own turn runs twice

#### Scenario: During a prompt
- **WHEN** a prompt is out and the agent reports `threadStatus` `active` and then `idle` before answering it
- **THEN** the agent's own turn stays idle

### Requirement: The agent's own turn ends with its agent
The agent process ending or being hung up to start again, a handling fault, and a clear SHALL end the agent's own turn, in the same step as they record the waiting requests' outcomes.

#### Scenario: The agent exits
- **WHEN** the agent's own turn runs and the agent process exits
- **THEN** the agent's own turn ends in the same step

### Requirement: Cancelling the agent's own turn
A cancel while the agent's own turn runs SHALL hold a waiting prompt, send `session/cancel` with no prompt out, answer each pending permission request `cancelled` and each waiting form `cancel` and record those outcomes, and make the agent's own turn stopping until the agent reports itself idle or the client cancels again. A clear while it runs SHALL cancel it so, then send `session/new` without waiting.

#### Scenario: Cancel during the agent's own turn
- **WHEN** the agent runs a turn of its own, with no prompt out, and the client cancels
- **THEN** the agent receives `session/cancel`, the agent's own turn is stopping, and it ends when the agent reports itself idle, with no stop reason

### Requirement: A prompt during the agent's own turn
A prompt sent while the agent's own turn runs or stops SHALL wait in the session's queue slot, as during a turn, and SHALL be sent when the agent's own turn ends with the agent ready and no clear waiting, or, if a permission request or form with no prompt out still waits then, once it is answered. A cancel during the agent's own turn SHALL hold it, as a cancel during a turn does.

#### Scenario: Waits for the agent
- **WHEN** the agent runs a turn of its own and the client sends `what is 2 + 2?`
- **THEN** the client is told the prompt is waiting, and the agent receives it only after it reports itself idle

### Requirement: The server reads Claude's usage beside the agent
For an agent named `@agentclientprotocol/claude-agent-acp` in `initialize`, the server SHALL read the session's own transcript in Claude's projects folder when the session becomes ready and when a turn ends, and keep under `claude` the number of API requests and, per model, the tokens of each kind, counting a request repeated across lines once. It SHALL send the conversation when they change.

#### Scenario: A turn ends
- **WHEN** a fake ACP agent named `@agentclientprotocol/claude-agent-acp` answers a prompt, and its transcript holds two responses of model `claude-sonnet-5-5`, one written on three lines with the same request id
- **THEN** the client receives the conversation holding, under `claude`, 2 requests and the two responses' tokens for that model

#### Scenario: Another agent
- **WHEN** an agent named `Fake Agent` answers a prompt, and Claude's projects folder holds a transcript named by its session id
- **THEN** the conversation holds nothing under `claude`

### Requirement: The server reads only what it needs of Claude's transcript
The server SHALL read only the transcript named by the session's own ACP session id, and only an id that is a single file name. It SHALL keep only counts and token sums, never sending, logging or keeping any message, tool output or path from the file. Each read SHALL start where the last one stopped while the file has not shrunk, and a large file SHALL be read in parts, as Copilot's log is.

#### Scenario: Only the sums
- **WHEN** the transcript's responses follow user messages and tool output
- **THEN** the conversation holds the sums, and nothing of the messages or output

#### Scenario: An id that names another folder
- **WHEN** a Claude agent's session id is `../other`
- **THEN** no file is read and the conversation holds nothing under `claude`

### Requirement: Claude's sums survive and change nothing else
Claude's sums SHALL survive a core restart, an upgrade and a continue of the same ACP session, without counting a request twice. A transcript that is missing or can't be read SHALL leave the kept sums as they are and the session going on, tried again at the next turn's end; a line still being written SHALL count only once complete.

#### Scenario: No file
- **WHEN** a Claude session's turn ends and no transcript of it is found
- **THEN** the client receives nothing for it, and the session takes its next prompt

#### Scenario: Core killed after a read
- **WHEN** the conversation holds 2 requests under `claude`, the core is killed and a new core adopts the session
- **THEN** a client attaching afterwards receives 2 requests, and after a turn with one more response, 3

### Requirement: The server reads what the agent offers for its conversations
The server SHALL read from the agent's `initialize` answer whether it serves the session index, archive, rename and rewind (AIR capabilities `sessionIndex`, `sessionArchive`, `sessionRename`, `sessionRewind`, at AIR version 1), and whether it forks (`sessionCapabilities.fork`). Archive and rename SHALL count only with the index. A missing, malformed or other-version declaration SHALL read as none, without failing the session. Clients SHALL learn whether the conversation can be forked.

#### Scenario: An agent with the index
- **WHEN** the fake agent answers `initialize` with AIR capabilities `sessionIndex`, `sessionArchive`, `sessionRename` and `sessionRewind`, and `sessionCapabilities.fork`
- **THEN** the session's conversation says it can be forked, and the server sends archive, rename and rewind requests to it when asked

#### Scenario: A malformed declaration
- **WHEN** the agent's AIR capabilities are the string `all` instead of a list
- **THEN** the session starts as usual, and a request to archive or rewind is refused saying the agent can't

### Requirement: Cursors before user messages become points
The server SHALL place each session cursor the agent announces that sits right before a user message on that message, as a point allowing rewind, fork or both: anchored before that message, or after the last agent entity the log identifies before it with none identified between. A cursor SHALL be placed when first announced or never; one that can't be read or placed, or allows nothing, SHALL be ignored. Points SHALL be kept with the log, sent to clients and kept across a core restart.

#### Scenario: A live prompt's cursor
- **WHEN** the agent's message `m1` is in the log, the client sends a prompt, and the agent announces cursor `c2` anchored after `m1` allowing fork and rewind
- **THEN** the prompt's user message has a point `c2` allowing fork and rewind

#### Scenario: An end cursor
- **WHEN** the agent's turn ends with message `m1` and the agent announces cursor `e1` anchored after `m1` allowing fork, before any later prompt
- **THEN** no user message gets a point from `e1`, and the next prompt's cursor anchored after `m1` is placed on that prompt

#### Scenario: A cursor after a compaction
- **WHEN** the agent compacts the conversation, the client sends a prompt, and the agent announces a cursor anchored after that compaction allowing fork and rewind
- **THEN** the prompt's user message has that point

#### Scenario: A replayed cursor
- **WHEN** a load replays user message `u1` into a fresh log and the agent announces cursor `c1` anchored before `u1` allowing fork
- **THEN** that user message has a point allowing fork

#### Scenario: A cursor that can't be placed
- **WHEN** the agent announces a cursor anchored after a tool call that is followed by another agent message before the next user message
- **THEN** no user message gets a point, and the session goes on

#### Scenario: A notice between
- **WHEN** the agent's message `m1` is followed in the log by a notice, the client sends a prompt, and the agent announces a cursor anchored after `m1`
- **THEN** the prompt's user message has that point

### Requirement: A replay into a kept log keeps its points
When a load replays a conversation into a log the server kept, the replay's cursors SHALL leave the log's points as they are.

#### Scenario: A muted replay
- **WHEN** a kept log's user message `two` has point `c2`, and a load replays the conversation with cursor `c2` anchored before the replayed `two`
- **THEN** `two` still has point `c2`, and no other user message gains a point

### Requirement: A point follows its cursor's updates
A later update of a placed cursor SHALL change only what its point allows; an update allowing neither rewind nor fork SHALL remove the point. A newer cursor placed on the same user message SHALL replace the older point.

#### Scenario: Capabilities cleared
- **WHEN** a user message has point `c2`, and the agent updates `c2` with capabilities `null`
- **THEN** the user message has no point

#### Scenario: A newer cursor
- **WHEN** a user message has point `c2`, and the agent places cursor `c3` on the same message
- **THEN** the user message's point is `c3`

### Requirement: A client rewinds a conversation to before a user message
A client SHALL be able to ask to rewind the conversation to before a user message whose point allows it. The server SHALL send `_session/rewind` with that cursor and answer once the agent has. When the agent rewinds, the server SHALL cut the log from that message on, keeping the conversation, options, commands and plans, and SHALL add a notice that the conversation was rewound and files weren't changed back. Every permission request and question still open in the cut entries SHALL be answered as its kind is cancelled, and a turn that waited only on them SHALL be idle again. Prompts sent meanwhile SHALL wait for the answer.

#### Scenario: A request made during the rewind
- **WHEN** the agent asks a permission after receiving the rewind request, a client sends a prompt, and the agent answers `{"rewound": true}`
- **THEN** the agent receives the `cancelled` outcome for the request, which the cut takes from the log, and then the prompt

#### Scenario: Rewound
- **WHEN** the log holds prompts `one`, `two` and `three` with their answers, the client asks to rewind to before `two`, and the agent answers `{"rewound": true}`
- **THEN** the log holds `one` and its answer followed by the rewind notice, and the client's request succeeds

#### Scenario: A prompt during the rewind
- **WHEN** a client sends a prompt after the rewind request and before the agent's answer
- **THEN** the agent receives the prompt after its rewind answer, and it follows the cut

#### Scenario: A page after the cut
- **WHEN** a client attaches after a rewind
- **THEN** its page holds no entry that was cut

#### Scenario: The next prompt after a rewind
- **WHEN** the log was rewound to before `two`, the client sends prompt `four`, and the agent announces a cursor anchored after `one`'s answer allowing fork and rewind
- **THEN** `four` has that point

### Requirement: Refusing a rewind before sending it
A rewind request SHALL be refused with an error saying why, and the agent SHALL receive nothing, when the agent isn't ready, a turn runs, a prompt waits, a rewind, clear or fork is out, the agent didn't declare rewind, or the user message has no point allowing it. The server SHALL never cancel a turn to rewind.

#### Scenario: While a turn runs
- **WHEN** a turn is running and the client asks to rewind
- **THEN** the request is refused saying to stop the agent's turn first, and the agent receives nothing

### Requirement: The agent declines a rewind
When the agent answers that it didn't rewind, the server SHALL cut nothing and refuse the request in plain words for each of the agent's reasons: it is busy, background work would stop, the message is before a compaction, it refused, or it couldn't save the rewind; any other reason SHALL be named. When the agent answers with an error, the server SHALL cut nothing, add a notice with its message and refuse with it; an unknown-cursor error SHALL also remove the point.

#### Scenario: Background work
- **WHEN** the agent answers `{"rewound": false, "reason": "backgroundWork"}`
- **THEN** the log is unchanged, and the request is refused saying background work is running and rewinding would stop it

#### Scenario: An unknown reason
- **WHEN** the agent answers `{"rewound": false, "reason": "quotaHold"}`
- **THEN** the request is refused saying the agent didn't rewind, naming `quotaHold`

#### Scenario: An unknown cursor
- **WHEN** the agent answers the rewind with error `-32602`
- **THEN** the log is unchanged except for a notice with the agent's message, and that user message no longer has a point

### Requirement: A rewind survives a core restart
A rewind out when the terminal server's core restarts SHALL still cut the log when the agent's answer arrives, and the cut SHALL reach clients that attach again. The client's request SHALL fail with the connection's error.

#### Scenario: Killed mid-rewind
- **WHEN** a rewind is out, the core is killed and restarted, and the agent then answers `{"rewound": true}`
- **THEN** a client attaching again sees the log cut and the rewind notice

### Requirement: A client forks a conversation
A client SHALL be able to ask to fork the conversation, whole or before a user message whose point allows forking. The server SHALL send `session/fork` with that cursor or none, then close the new conversation on that agent, and answer with the new conversation's id and directory. The source SHALL be unchanged. The request SHALL be refused saying why when the conversation can't be forked, the agent isn't ready, or a turn, rewind, clear or fork is out, and with the agent's message on its error.

#### Scenario: Fork before a message
- **WHEN** the client asks to fork before a user message with point `c2`, and the agent answers `session/fork` with session `f1`
- **THEN** the agent receives `session/fork` with cursor `c2` and then `session/close` of `f1`, and the client receives conversation `f1` in the session's directory

#### Scenario: Fork of the whole conversation
- **WHEN** the client asks to fork without naming a message
- **THEN** the agent receives `session/fork` with no cursor

#### Scenario: An agent that can't fork
- **WHEN** the agent's `initialize` offered no fork, and the client asks to fork
- **THEN** the request is refused saying the agent can't fork conversations, and the agent receives nothing

### Requirement: Listing with the agent's index
When the agent serves the session index, a list request SHALL ask for up to 100 conversations a page: those not archived, or, when the client asks, the archived ones only. The reply SHALL say the agent serves the index and give each conversation's archived flag, state (running, idle, needs input, reviewing or failed; unknown ones left out) and last prompt time, when the agent says. An archived list from an agent without the index SHALL be refused saying it can't list them.

#### Scenario: Index facts
- **WHEN** the agent serves the index and lists a conversation whose AIR row holds `state` `requires_action` and `lastPromptAt` `2026-12-10T09:00:00Z`
- **THEN** the client receives it as needing input, prompted at that time, and the reply says the agent serves the index

#### Scenario: Archived only
- **WHEN** the client asks for the archived conversations
- **THEN** the agent receives `session/list` whose AIR list record asks for `archived` conversations, and the client receives them marked archived

#### Scenario: Without the index
- **WHEN** the agent doesn't serve the index and the client asks for the archived conversations
- **THEN** the request is refused saying the agent can't list archived conversations

#### Scenario: Rows without a state
- **WHEN** the agent serves the index and its AIR rows hold `archived` and `lastPromptAt` but no `state`
- **THEN** the client receives each conversation with its last prompt time and no state

#### Scenario: The last page
- **WHEN** the agent answers a list with `"nextCursor": null`
- **THEN** the client's reply offers no next page

### Requirement: Archiving and renaming a listed conversation
A client of a ready or choosing agent session SHALL be able to ask its agent to archive, unarchive or rename one of its conversations by id, when the agent serves archive or rename. The server SHALL send `_session/archive`, `_session/unarchive` or `_session/rename`, answer once the agent has, and give the agent's errors in its words. The server SHALL never send `session/delete`.

#### Scenario: Archive
- **WHEN** a choosing session's agent serves archive, and the client asks to archive conversation `c7`
- **THEN** the agent receives `_session/archive` for `c7`, and the client's request succeeds when it answers

#### Scenario: Rename an archived Codex thread
- **WHEN** the client asks to rename `c7`, and the agent answers with error `-32600` whose reason is `archived`
- **THEN** the request is refused saying an archived conversation can't be renamed

#### Scenario: Rename an archived conversation the agent allows
- **WHEN** `c7` is archived, the client asks to rename it, and the agent answers `{}`
- **THEN** the client's request succeeds

### Requirement: An agent's error gives its details
Where the server says an agent's error in its words (a refused rewind, fork, archive, rename or continue), it SHALL give the error's message followed by the error's `data.details` when that is non-empty text.

#### Scenario: An archived Codex thread continued
- **WHEN** a client continues conversation `c7`, and the agent answers `session/load` with error `-32603` `Internal error` whose `data.details` is `session c7 is archived`
- **THEN** the session's refusal says the agent couldn't continue the conversation, with `Internal error: session c7 is archived`

### Requirement: Refusing an archive or rename
An archive or rename request SHALL be refused saying why, sending the agent nothing, when the agent doesn't serve it, when it names the session's own conversation (an archive saying to close its zone first, a rename saying to rename it in its zone), when another archive or rename is out on the session, or when a title cleans to nothing.

#### Scenario: The session's own conversation
- **WHEN** the client asks to archive the conversation the session shows
- **THEN** the request is refused saying to close its zone first, and the agent receives nothing

#### Scenario: An empty title
- **WHEN** the client asks to rename a listed conversation to three spaces
- **THEN** the request is refused saying the title is empty, and the agent receives nothing

### Requirement: A subagent is a conversation of its own
When the agent announces a subagent with `subagent_spawned` on the session's conversation or on one of its subagents, the server SHALL keep a record of it (its number, parent, name, task and state) and a log of its own, whose first entry SHALL be the subagent's prompt as relayed text when the announcement carries one. Every later update and permission request carrying the subagent's session id SHALL go into its log, not the main one. An update from a session no one announced SHALL be dropped.

#### Scenario: A subagent's text
- **WHEN** the agent sends `subagent_spawned` for `child-1` named `Explore` with prompt `List the files`, then an `agent_message_chunk` `Found 3 files` on session `child-1`
- **THEN** the session holds a subagent `Explore`, running, whose log holds the relayed text `List the files` and then the agent message `Found 3 files`, and the main log holds neither

#### Scenario: No prompt
- **WHEN** the agent sends `subagent_spawned` for `child-1` named `List files` with task `Delegated task for List files` and no prompt
- **THEN** the session holds a subagent `List files` with that task, and its log holds no entry

#### Scenario: A nested subagent
- **WHEN** subagent `child-1` is announced, then `subagent_spawned` for `child-2` arrives on session `child-1`
- **THEN** `child-2`'s parent is `child-1`'s conversation

#### Scenario: An unannounced session
- **WHEN** the agent sends an `agent_message_chunk` on session `other` that no `subagent_spawned` announced
- **THEN** neither the main log nor any subagent's log changes

### Requirement: A subagent's session state is the root's to say
A subagent session's options, commands, usage, session details and predicted prompts SHALL be ignored.

#### Scenario: A subagent's options
- **WHEN** the agent sends `config_option_update` on subagent session `child-1`
- **THEN** the session's options are unchanged

### Requirement: A subagent's state
A subagent SHALL be running from its announcement (again when resumed), blocked while its log holds an unanswered permission request, and ended once the agent sends its `subagent_state_update`, or one for the generation that resumed it: completed, failed, cancelled, disconnected, or ended under the name of a state the server doesn't know. Its log's turn SHALL follow its state. When the agent stops, every subagent still running or blocked SHALL end disconnected.

#### Scenario: Completed
- **WHEN** subagent `child-1` runs and the agent sends `subagent_state_update` for it with `completed`
- **THEN** the subagent is ended, completed, and its log's turn has ended

#### Scenario: Blocked on a request
- **WHEN** the agent asks permission on session `child-1`
- **THEN** the request is in `child-1`'s log, the subagent is blocked, the main turn's state is unchanged, and once the request is answered the subagent is running again

#### Scenario: The agent exits
- **WHEN** the agent process exits while subagent `child-1` runs
- **THEN** `child-1` is ended, disconnected

#### Scenario: A resumed generation ends
- **WHEN** subagent `child-1` completed, was resumed as `child-1:generation:2`, and the agent sends `subagent_state_update` for `child-1:generation:2` with `completed`
- **THEN** `child-1` is ended, completed, and its log's turn has ended

### Requirement: A subagent's permission requests are answered in its conversation
A client SHALL answer a subagent's permission request by naming the subagent's conversation with the entry, and the server SHALL send the answer to the agent for that request. A cancel of the session SHALL answer every pending request in every subagent's log cancelled.

#### Scenario: Answered
- **WHEN** subagent `child-1`'s log holds a permission request and a client answers it with option `allow`
- **THEN** the agent receives the answer `allow` for that request

### Requirement: A subagent is linked to the call that started it
The server SHALL link a subagent to the tool call that started it, in its parent's log, only from what the agent sent: the first of the subagent's updates naming as its parent tool use a call its parent's log holds. When none does, the subagent SHALL stay unlinked, reachable from its subagent entry's line, the conversation menu and Next Subagent.

#### Scenario: Linked by its parent tool use
- **WHEN** the main log holds tool calls `call_a` and `call_b`, and subagent `child-1`'s first tool call carries `_meta.claudeCode.parentToolUseId` `call_b`
- **THEN** `child-1` is linked to `call_b`

#### Scenario: A call the log doesn't hold
- **WHEN** subagent `child-1`'s tool calls carry `_meta.claudeCode.parentToolUseId` `toolu_9`, a call the agent never reported
- **THEN** the subagent is unlinked

### Requirement: Older entries of a subagent conversation
A client SHALL be able to fetch a subagent conversation's older entries as it fetches the main log's.

#### Scenario: Fetched
- **WHEN** a client watching `child-1` holds its newest page and fetches the entries before it
- **THEN** it receives `child-1`'s older entries, and none of the main log's

### Requirement: A turn ends while subagents work
A prompt's turn SHALL end when the agent answers the prompt, also while a subagent it started still runs. The subagent's updates and requests, and the agent's own updates after the answer, SHALL be applied as they arrive.

#### Scenario: A background subagent
- **WHEN** the agent starts a subagent, answers the prompt `end_turn`, and then sends the subagent's text
- **THEN** the turn has ended, a waiting prompt is sent, and the subagent's text is in its log

### Requirement: Background tasks are kept with the session
The server SHALL keep each background task the agent announces with `async_task_spawned`, on the conversation or a subagent: its id, conversation, name, kind (an unknown one by its name), description, summary, output file, tool call once known, whether it can be stopped, and state, changed only by the fields `async_task_progress` and `async_task_state_update` carry; an unknown state SHALL change nothing. When the agent stops, every running or paused task SHALL be lost.

#### Scenario: A background command
- **WHEN** the agent sends `async_task_spawned` for task `t1` of kind `shell` with tool call `call_1`, then `async_task_state_update` `completed`
- **THEN** the session holds task `t1`, from `call_1`, completed

#### Scenario: A late tool call
- **WHEN** task `t1` was announced without a tool call, and an `async_task_progress` for it names `call_1`
- **THEN** task `t1` is from `call_1`, and its other fields are unchanged

#### Scenario: The agent exits
- **WHEN** the agent exits while task `t1` runs
- **THEN** task `t1` is lost

### Requirement: Background tasks are bounded
At most 32 tasks SHALL be kept: another SHALL remove the task that ended first, and when none has ended the new task SHALL be dropped with a notice.

#### Scenario: A thirty-third task
- **WHEN** the session holds 32 tasks, the oldest of them completed, and the agent announces another
- **THEN** the completed task is removed and the new one kept

### Requirement: A backgrounded tool call
A tool call whose update carries `_meta.jetbrains.air.asyncTasks.backgrounded: true` SHALL be marked backgrounded, and the mark SHALL stay through later updates without it.

#### Scenario: Backgrounded
- **WHEN** tool call `call_1` ends `completed` with the backgrounded mark
- **THEN** its entry is completed and backgrounded

### Requirement: Stopping a background task
On protocol 4, a client SHALL be able to ask the server to stop a background task, when the server's welcome says it can. The server SHALL send `_session/async_task/stop` to the agent for the task's own session and answer once the agent does: success when the agent says it stopped, else an error saying the agent didn't stop it. The server SHALL refuse without asking the agent when the task is unknown, has ended, can't be stopped, or the agent isn't ready, saying which.

#### Scenario: Stopped
- **WHEN** task `t1` runs and a client asks to stop it, and the agent answers `{"stopped": true}` and sends `async_task_state_update` `stopped`
- **THEN** the client's request succeeds and task `t1` is stopped

#### Scenario: Not stopped
- **WHEN** task `t1` runs, a client asks to stop it, and the agent answers `{"stopped": false}`
- **THEN** the client's request fails saying the agent didn't stop `t1`

#### Scenario: Already ended
- **WHEN** a client asks to stop task `t1`, which has completed
- **THEN** the agent receives nothing, and the client's request fails saying `t1` had already ended

### Requirement: The agent's goal
The server SHALL keep the goal the agent reports in `session_info_update._meta.jetbrains.air.goal`: its objective, its status (active, paused, blocked, limited or complete), the tokens it has used, its token budget and the seconds it has run when given, and which of pause, resume and clear the agent's `initialize` advertised for `_session/goal`. A `null` goal SHALL clear it. A goal with an unknown status or no objective SHALL change nothing. A cancelled turn SHALL NOT clear the goal.

#### Scenario: Set and cleared
- **WHEN** the agent reports goal `Ship` active with 6149 tokens used in 17 seconds, then `goal: null`
- **THEN** the session holds goal `Ship`, active, 6149 tokens, 17 seconds, and then no goal

#### Scenario: An unknown status
- **WHEN** the session holds goal `Ship` active and the agent reports it with status `dreaming`
- **THEN** the session still holds goal `Ship`, active

### Requirement: An older goal snapshot changes nothing
A goal whose `updatedAt` is earlier than the kept goal's SHALL change nothing. A goal without `updatedAt` SHALL always apply.

#### Scenario: An older snapshot
- **WHEN** the session holds goal `Ship` complete with `updatedAt` 1797033889000, and the agent reports it active with `updatedAt` 1797033871000
- **THEN** the session still holds goal `Ship`, complete

### Requirement: Pausing, resuming and clearing the goal
On protocol 4, when the server's welcome says it can, a client SHALL be able to ask the server to pause, resume or clear the goal. The server SHALL send `_session/goal` with that action and answer as the agent does. It SHALL refuse without asking the agent when the session holds no goal or the agent didn't advertise the action.

#### Scenario: Cleared
- **WHEN** the session holds a goal, the agent advertised `clear`, and a client asks to clear it
- **THEN** the agent receives `_session/goal` with action `clear`

#### Scenario: Not advertised
- **WHEN** the agent advertised only `set` and `clear`, and a client asks to pause the goal
- **THEN** the agent receives nothing, and the request fails saying the agent can't pause its goal

### Requirement: An approved plan names its file
When ExitPlanMode's tool call carries `rawInput.planFilePath`, an absolute path, and the agent then sends a Markdown plan whose id is `plan-mode:` followed by that call's id and which names no file, the plan SHALL name that path as its file. The server SHALL NOT read the file.

#### Scenario: A plan's file
- **WHEN** tool call `toolu_1` carries `rawInput.planFilePath` `/home/u/.claude/plans/tidy.md`, and the agent sends a Markdown plan `plan-mode:toolu_1`
- **THEN** the plan's file is `/home/u/.claude/plans/tidy.md`

### Requirement: A client brings a conversation's values to a new session
A client starting an agent session that continues a conversation, or choosing one in a choosing session, SHALL be able to give the values that conversation last had, each an option id, its name, an exact value and that value's name. When the agent answers the continue, the server SHALL set back each that differs, as for a continue in the conversation's own session (see "A continued conversation gets its option values back").

#### Scenario: Continued in a new session
- **WHEN** a client starts an agent session continuing conversation `s1` with the values model `sonnet` and mode `plan`, and the agent answers `session/resume` with model `opus` and mode `default`
- **THEN** the agent receives a request setting the model to `sonnet`, then one setting the mode to `plan`, and only then does the client receive the agent's state as ready

#### Scenario: Chosen in a choosing session
- **WHEN** a client chooses conversation `s1` in a choosing session with the value model `sonnet`, and the agent answers `session/load` with model `opus`
- **THEN** the agent receives a request setting the model to `sonnet` before the agent is ready

#### Scenario: Kept by the agent
- **WHEN** a client brings the mode `plan` for `s1`, and the agent answers `session/load` with mode `plan`
- **THEN** the agent receives no request to set an option

#### Scenario: A new conversation
- **WHEN** a client in a choosing session chooses a new conversation and gives values
- **THEN** the choice is refused with an error saying values belong to a continued conversation, and the session keeps choosing

### Requirement: A value brought back is said
Each value a client brought that the server sets back SHALL add an info notice once the agent's answer makes it current, naming the option and the value and saying it is the value the client last had. A brought value the agent no longer offers, or refuses, SHALL be said as a kept value's is.

#### Scenario: The model brought back
- **WHEN** a client brought the model `sonnet`, named `Sonnet`, and the continuing agent accepts it set back
- **THEN** the log gets a notice that the conversation's Model was set back to Sonnet, as Brindle last had it

### Requirement: Brought values are bounded
A start or a choice SHALL be refused, with an error naming the limit and nothing started or chosen, when it brings more than 32 values, an empty option id, an id or value over 1 KiB, a name over 256 bytes, or text holding a control character.

#### Scenario: Too many
- **WHEN** a client starts an agent session continuing `s1` with 33 brought values
- **THEN** it gets an error saying a conversation brings at most 32 values, and no session is listed

### Requirement: Brought values survive core restarts
Values a client brought and not yet set back SHALL survive a core restart and an upgrade, as a continued conversation's kept values do: the agent's answer after the restart SHALL be read as before it, and the rest set back.

#### Scenario: Restart before the answer
- **WHEN** a client starts a session continuing `s1` with the model `sonnet`, the core restarts before the agent answers `session/load`, and the agent answers with `opus` once the new core has adopted the session
- **THEN** the agent receives a request setting the model to `sonnet`

### Requirement: Asking for more gives the rest of a long page
When the agent's answer to a list holds more conversations than one reply keeps, the reply SHALL let the client ask for more, and asking SHALL give the rest of that answer before the agent's next page, so that no conversation the agent listed is passed over. The server SHALL still keep no list. A list whose cursor isn't one a reply gave SHALL be refused with an error saying so.

#### Scenario: The rest of a long page
- **WHEN** the agent answers with 400 conversations and a cursor, and the client asks for more
- **THEN** the client receives the other 144 conversations of that answer, and can ask for more again; asking then sends the agent `session/list` with the agent's cursor

#### Scenario: A long page with nothing after it
- **WHEN** the agent answers with 400 conversations and no cursor, and the client asks for more
- **THEN** the client receives the other 144, with nothing more to ask for

#### Scenario: A cursor the server didn't give
- **WHEN** a client asks for a list with a cursor that isn't one a reply gave
- **THEN** it gets an error saying the cursor isn't one the session gave, and the agent receives nothing

### Requirement: An over-long request from the agent is answered
When a dropped line over 8 MiB holds a JSON-RPC request whose id and method the server can find at its top level, wherever they sit in it, the server SHALL answer it as it answers a request of that method it can't read, its warning notice naming the size: a permission request `cancelled`, a form elicitation declined, a terminal request refused with an error, and a method it doesn't offer with method not found.

#### Scenario: A permission request too long
- **WHEN** during a turn the agent writes a 9 MiB `session/request_permission` line with id 7
- **THEN** the agent receives the outcome `cancelled` for id 7, the log gets a warning that a permission request of that size was answered cancelled, and the turn goes on

#### Scenario: The id after the params
- **WHEN** the agent writes a 9 MiB `session/request_permission` line whose `id` comes after its `params`
- **THEN** the agent receives the outcome `cancelled` for that id

#### Scenario: A form too long
- **WHEN** the agent writes a 9 MiB `elicitation/create` line
- **THEN** the agent receives the action `decline` for it, and the log gets a warning naming the size

#### Scenario: Across a core restart
- **WHEN** the core is killed with SIGKILL while the agent is writing a 9 MiB permission request, and a new core adopts the session before the line ends
- **THEN** the agent receives the outcome `cancelled` for that request once its line ends

### Requirement: An answer the server can't take settles its request
When the agent answers one of the server's own requests in a line over 8 MiB, or in a message whose id the server is waiting on but whose result or error it can't read, that request SHALL settle as one whose answer couldn't be read, saying why: a prompt's turn SHALL end failed, a start SHALL fail, a client's request SHALL get an error, and a set SHALL add a warning. A rewind's SHALL leave the log as it is and say the rewind's outcome is unknown.

#### Scenario: A prompt's answer too long
- **WHEN** the agent answers `session/prompt` in a 9 MiB line
- **THEN** the turn ends failed with a message that the agent's answer was over the 8 MiB limit, and a waiting prompt is held

#### Scenario: An answer that doesn't read
- **WHEN** the agent answers `session/prompt` with its id and both `result` and `error`
- **THEN** the turn ends failed with a message that the agent's answer couldn't be read

#### Scenario: A list's answer too long
- **WHEN** a client asks for the agent's conversations and the agent answers in a 9 MiB line
- **THEN** the client's request gets an error saying the agent's answer was over the 8 MiB limit

#### Scenario: A rewind's answer too long
- **WHEN** a client rewinds the conversation and the agent answers `_session/rewind` in a 9 MiB line
- **THEN** the log keeps its entries, a warning says the rewind's outcome isn't known, and the client's request gets that error

### Requirement: A truncated tail cancels the turn it failed
When a core adopts an agent session whose stored output was truncated while a prompt was out, the server SHALL send `session/cancel` for the conversation after ending the turn failed, and SHALL answer every request waiting on a person as Stop does, so that a request the agent asked in the lost output can't leave it waiting.

#### Scenario: A permission request lost with the tail
- **WHEN** an agent asks for a permission in output that a truncated tail lost during a turn, and a new core adopts the session
- **THEN** the turn ends failed, and the agent receives `session/cancel` for the conversation

#### Scenario: A permission request kept
- **WHEN** a permission request was pending before the lost output, and a new core adopts the session with a truncated tail during the turn
- **THEN** the agent receives `cancelled` for that request, and it is recorded as cancelled

### Requirement: Long lists are sent in pages
The server SHALL send a list of commands, or of options, that doesn't fit one event as several page events, each within 64 KiB and each saying its place and how many pages the list has, in order with nothing between them; an option whose choices don't fit one page SHALL continue on the next. The size of one event SHALL NOT leave out a command, an option, or a choice. A replay SHALL send a long list in the same pages. A list of one page SHALL be sent as before.

#### Scenario: Many commands with long descriptions
- **WHEN** the agent offers 200 commands, each with a 1 KiB description
- **THEN** an attached client receives all 200 commands with their whole descriptions, in several pages, and no notice is added

#### Scenario: A long model list
- **WHEN** the agent offers a model option of 200 choices, each with a 1 KiB description
- **THEN** an attached client receives the option with all 200 choices and their whole descriptions, its choices continuing over several pages

#### Scenario: A long list replayed
- **WHEN** a session whose agent offered 200 commands with 1 KiB descriptions is detached and a client attaches it
- **THEN** the replay holds all 200 commands in the same pages

#### Scenario: Across a core restart
- **WHEN** a session holds a paged list of commands, the core restarts, and a client attaches the session
- **THEN** the replay holds the same commands

### Requirement: A client takes a paged list whole
A client SHALL take a paged list of commands or options once its last page arrives, replacing the list it held in one step, and SHALL show the list it held until then. Pages out of order, or a continued option that doesn't follow the option it continues, SHALL NOT change the list a client shows.

#### Scenario: Before the last page
- **WHEN** a client holds a list of commands and receives the first page of a new one
- **THEN** it still shows the list it held, and shows the new list whole once the last page arrives

#### Scenario: A page out of order
- **WHEN** a client receives the second page of a list without its first
- **THEN** the list it shows is unchanged

### Requirement: Descriptions are shortened before a command or option is left out
The server SHALL keep each list of commands, and of options, within 512 KiB as its pages encode. When the commands, or the options, the agent offers don't fit, the server SHALL shorten their descriptions first, the longest first, each to a character boundary ending in `…`, and SHALL leave a command, an option, or a choice out only when the list still doesn't fit with every description empty. Shortening alone SHALL add no notice.

#### Scenario: Long descriptions in a full list
- **WHEN** the agent offers 256 commands, each with a 1 KiB description of characters that escape to twice their bytes, which don't fit whole
- **THEN** all 256 commands are kept, their descriptions shortened, and no notice is added

#### Scenario: Short descriptions kept whole
- **WHEN** the agent offers 255 commands with 1 KiB descriptions and one with a 20-byte description, and they don't fit whole
- **THEN** the short description is kept whole and the long ones are shortened

#### Scenario: Names alone too long
- **WHEN** the agent offers commands whose names, hints, and skill paths alone don't fit
- **THEN** the last commands are left out, and a `normal` warning says how many aren't listed and that they can still be typed

### Requirement: Agent sessions of one profile share an agent process
An agent session SHALL join a running agent process of the same terminal server when both were started with the same profile name, command, arguments, environment and terminal allowance, the session wasn't started alone, and that process still takes sessions. Otherwise it SHALL start a new agent process. Each session on a process SHALL be its own ACP session over that process's connection.

#### Scenario: Two sessions of one profile
- **WHEN** a client starts two agent sessions of profile `Agent` with the same command, arguments and environment
- **THEN** both sessions are listed with the same agent pid, and the agent has two ACP sessions

#### Scenario: Different profiles
- **WHEN** a client starts an agent session of profile `Claude` and one of profile `Work` with the same command
- **THEN** the two sessions are listed with different agent pids

#### Scenario: Different arguments
- **WHEN** a client starts an agent session, then another of the same profile with one more argument
- **THEN** the second session runs in a new agent process

#### Scenario: Started alone
- **WHEN** a client starts two agent sessions of one profile, the second asking to run alone
- **THEN** the second session runs in a new agent process, and a third session of that profile not asking to run alone joins the first's

#### Scenario: Different directories
- **WHEN** a client starts two agent sessions of one profile in directories `/a` and `/b`
- **THEN** both run in one agent process, whose ACP sessions were created with `cwd` `/a` and `/b`

### Requirement: A shared agent process is initialized once
The server SHALL send `initialize` once for each agent process, and SHALL start each session that joins it with that answer, sending that session only its own `session/new`, `session/resume` or `session/load`. A session joining before the answer SHALL wait for it. A failed `initialize` SHALL fail the start of every session waiting on it with the reason today's start gives.

#### Scenario: A second session
- **WHEN** a session of profile `Agent` is ready and a client starts another of `Agent`
- **THEN** the agent receives one more `session/new` and no second `initialize`

#### Scenario: Joining before the answer
- **WHEN** a client starts two sessions of one profile before the agent answers `initialize`
- **THEN** the agent receives one `initialize`, then one `session/new` for each session

#### Scenario: Initialize refused
- **WHEN** two sessions wait on one agent process and the agent answers `initialize` with `-32022`
- **THEN** both sessions' agent states are failed naming the agent's versions, and the agent process ends

### Requirement: Each session keeps its own conversation on a shared process
On a shared agent process each session SHALL keep its own log, turn, queue slot, permission requests, forms, options and title, and SHALL receive only the agent's messages for its own ACP session and its subagents. A request from the agent SHALL go to the session it names, and a client's answer SHALL reach the agent for that request. Cancelling one session's turn SHALL NOT end another's.

#### Scenario: Overlapping turns
- **WHEN** two sessions on one agent process each send a prompt and the agent streams both answers interleaved
- **THEN** each session's log holds only its own answer, and each turn ends with its own stop reason

#### Scenario: A permission in one session
- **WHEN** the agent asks permission in session A while session B streams
- **THEN** only A's client is shown the request, B's turn carries on, and A's client's choice reaches the agent for that request id

#### Scenario: Cancel in one session
- **WHEN** two sessions on one agent process each run a turn and the client cancels A's
- **THEN** the agent receives `session/cancel` for A only, and B's turn ends normally

#### Scenario: A subagent's updates
- **WHEN** the agent announces a subagent in session A and sends updates under the subagent's session id
- **THEN** they reach A's subagent thread and nothing of B's

### Requirement: Closing a session on a shared process ends only that session
Closing, killing or losing the client of a session on a shared agent process SHALL end that session and its ACP session only, never the agent process while other sessions are on it: the agent SHALL receive `session/close` for it when it offers `close`, and the other sessions SHALL keep running with their conversations and turns.

#### Scenario: One of two closed
- **WHEN** two sessions share an agent process and the client closes one
- **THEN** the agent receives `session/close` for that session's ACP session, the other session keeps running with the same pid, and the closed one is no longer listed

#### Scenario: An agent without close
- **WHEN** the agent offered no `close` and the client closes one of two sessions on it
- **THEN** the agent receives nothing for it, and the other session keeps running

### Requirement: A shared process stays warm after its last session
When the last session on a shared agent process that still takes sessions ends, the server SHALL keep the process running for about 60 seconds, and a session that would join it, a fork's included, SHALL join it in that time. The process SHALL then be hung up. A process sessions can't join, or whose last session left with a turn running or a cancel unanswered, SHALL be hung up at once. A warm process SHALL NOT keep the server running, and a core restart or an upgrade SHALL end it.

#### Scenario: The last closed
- **WHEN** the client closes the only session left on a shared agent process with no turn running
- **THEN** the agent keeps running, and about 60 seconds later it and the processes it started are gone

#### Scenario: A session opened while warm
- **WHEN** the client closes the only session on a shared agent process and starts another of its profile 10 seconds later
- **THEN** the new session runs in that process, with no second `initialize`

#### Scenario: A process run alone
- **WHEN** the client closes the only session on an agent process it started alone
- **THEN** within a few seconds the agent and the processes it started are gone

#### Scenario: Closed mid-turn
- **WHEN** the client closes the only session on a shared agent process while its turn runs
- **THEN** within a few seconds the agent and the processes it started are gone

#### Scenario: A core restart while warm
- **WHEN** the core is killed with SIGKILL while a shared agent process is warm, and a new core adopts its holder
- **THEN** the new core hangs the process up, and a session started afterwards runs in a new agent process

#### Scenario: An upgrade while warm
- **WHEN** the core is upgraded while a shared agent process is warm
- **THEN** the process is hung up, and a session started afterwards runs in a new agent process

#### Scenario: No client and no session
- **WHEN** the last client disconnects with no session left and a shared agent process warm
- **THEN** the server hangs the process up and exits as an unused server does

### Requirement: A shared process's exit reaches every session on it
When a shared agent process exits or is lost with its holder, every session on it SHALL be told as one agent's exit is today, each with the same exit status and the same end of standard error, and each SHALL be kept or ended for its own conversation. When the process crashed or was killed, not hung up by the server, the exit's notice SHALL say how many other sessions used the process and stopped with it. Nothing SHALL say a process is shared while it runs.

#### Scenario: A crash under two sessions
- **WHEN** an agent process that offered `session/resume` serves two ready sessions and exits with status 1
- **THEN** both sessions' logs hold the exit with status 1 and the same standard error, a notice says one other session used the process and stopped with it, and both are still listed

#### Scenario: Killed from outside
- **WHEN** three sessions share an agent process and the user kills the process with SIGKILL
- **THEN** each session's log holds the agent's exit and a notice that two other sessions used the process and stopped with it

#### Scenario: Continue after a crash
- **WHEN** both sessions of a crashed process can continue, and the client continues one and then the other
- **THEN** the first continue starts a new agent process, and the second joins it

### Requirement: A continue joins a running process
A continued agent session (a continue after an exit, or a new session continuing a conversation) SHALL join a running agent process of its profile as a new session does, and SHALL continue its conversation there with `session/resume` or `session/load` over that process's connection.

#### Scenario: Continuing beside a running session
- **WHEN** session A of profile `Agent` is ready, and session B of `Agent` whose agent exited is continued
- **THEN** B's conversation is continued in A's agent process, and the agent receives no second `initialize`

### Requirement: A fork continues in its source's process
A session that continues a conversation the server forked, and doesn't ask to run alone, SHALL join the agent process the fork was made in while that process runs or is warm, and SHALL load the fork there. A session continuing a fork that asks to run alone SHALL start its own agent process, as today; when the agent refuses the load there, the session SHALL fail its start with the agent's words, as a refused continue does today.

#### Scenario: Fork continued in the same process
- **WHEN** a client forks session A's conversation to `f1` and starts a session continuing `f1`
- **THEN** the new session runs in A's agent process and the agent receives `session/load` of `f1` over that connection

#### Scenario: An agent that keeps a fork's writer
- **WHEN** the agent refuses to load a conversation that another of its processes holds, and a client forks and continues the fork
- **THEN** the fork's session is ready, since it loaded the fork in the process that made it

#### Scenario: Fork with sharing off
- **WHEN** session A was started alone, and the client forks its conversation and continues the fork asking to run alone
- **THEN** the fork's session runs in a new agent process of its own

#### Scenario: Codex refuses a fork run alone
- **WHEN** session A runs alone, the client forks its conversation and continues the fork alone, and the agent answers the fork's `session/load` with `-32600`, reason `thread_active_writer` and message "This Codex session is in use by another Codex client"
- **THEN** the fork's session's agent state is failed with "the agent couldn't continue the conversation: Invalid request: This Codex session is in use by another Codex client", and A keeps running

#### Scenario: The source closed before the fork opens
- **WHEN** a client forks shared session A's conversation, closes A, and starts a session continuing the fork 10 seconds later
- **THEN** the new session runs in the warm process A used

### Requirement: A session the agent refuses on a shared process runs alone
When an agent refuses to start a session's conversation with anything but a login demand while other sessions are on its process, the server SHALL start that session again in a new agent process of its own, once, with a notice saying the agent couldn't start another conversation in its shared process. A refusal there SHALL fail the start as today.

#### Scenario: A second session refused
- **WHEN** session A is ready, and the agent answers session B's `session/new` with error `-32603`
- **THEN** B runs in a new agent process with the notice, and A keeps its process

### Requirement: A login on a shared process
A login demand SHALL belong to the session whose request the agent answered with it. A successful login in one session SHALL carry on every other session on the process that waits for a login. When other sessions share the process, a restart for a terminal login SHALL NOT hang the agent up: it SHALL move the restarting session, and those waiting for a login, to a new agent process, and the process left SHALL keep its other sessions and take no new ones.

#### Scenario: One login for two sessions
- **WHEN** two sessions on one agent process wait for a login, and the client logs one in with a method the agent runs itself
- **THEN** both sessions become ready

#### Scenario: A terminal login's restart beside a working session
- **WHEN** session A works on an agent process, session B on it waits for a login, and the client restarts B after a terminal login
- **THEN** B continues in a new agent process, A keeps its process and its turn, and a new session of the profile joins B's process

### Requirement: A slow client of one session doesn't lose another's output
While any attached session's client on a shared agent process is behind past its high mark, the server SHALL stop reading that process's output, and SHALL read it again once every attached client is under its low mark. No output SHALL be lost, and memory SHALL stay bounded.

#### Scenario: One slow client
- **WHEN** two sessions share an agent process and one session's client stops reading while the agent streams to both
- **THEN** the agent blocks on its output, and once the client reads again both logs hold every message in order

### Requirement: Input to a shared process is bounded
The server SHALL NOT write more to a shared agent process than the holder takes for it. A prompt that would pass that SHALL wait in its session's queue slot until the agent has read enough of what was written before it, and SHALL then be sent whole.

#### Scenario: Two large prompts at once
- **WHEN** two sessions on one agent process each send a prompt with images of 12 MiB at the same moment
- **THEN** the agent receives both prompts whole, the second only after it has answered or updated the first's session

### Requirement: A fault in one session on a shared process is confined
A failure while handling one session's messages SHALL stop only that session's ACP handling, as for an agent of its own, and the agent process SHALL keep serving its other sessions. A failure while handling the process's output as a whole SHALL stop the ACP handling of every session on it, each with the reason, and leave the agent running until its last session ends.

#### Scenario: One session faults
- **WHEN** handling session A's output fails in the core, and session B shares A's agent process
- **THEN** A's agent state says ACP handling failed, B's next prompt is answered, and the agent keeps its pid

### Requirement: Shared processes survive core restarts and upgrades
A core restart or an upgrade SHALL keep every session on a shared agent process as an agent session is kept today, with its log, turn, slot, permission requests and forms, and SHALL apply to each session exactly once the output the agent wrote while no core ran. A process a new core adopted SHALL take no new sessions but SHALL still take forks of its sessions; after an upgrade, new sessions SHALL start in a new process.

#### Scenario: Core killed mid-turn in two sessions
- **WHEN** the core is killed with SIGKILL while two sessions on one agent process stream turns, and both turns end before a new core adopts the holder
- **THEN** after the client reconnects, each session's replay holds its whole turn once, and both have the same pid as before

#### Scenario: A new session after an upgrade
- **WHEN** the core is upgraded while a session runs, and the client then starts a session of the same profile
- **THEN** the new session runs in a new agent process, and the first keeps its process

#### Scenario: A fork after an upgrade
- **WHEN** the core is upgraded while session A runs, and the client forks A's conversation and continues the fork
- **THEN** the fork's session runs in A's agent process

#### Scenario: An agent session from before shared processes
- **WHEN** a core adopts a holder whose agent session was started by a build before shared processes
- **THEN** the session is hung up with a line in the core's log, and its client's zone offers to continue its conversation in a new session

### Requirement: A line still arriving is checkpointed once
While one line from an agent arrives, the checkpoints the server writes to its holder SHALL carry each byte of that line once, plus at most one more copy of the bytes so far for each adoption, agent restart, step-down, trim, or holder error during the line. The line's stored bytes SHALL NOT make a checkpoint whole while the line arrives, and SHALL count as growth once the line ends, passes its bound, or its agent process is replaced.

#### Scenario: A long line in a new session
- **WHEN** an agent session whose stored checkpoint is a base of a few KiB, written before the agent's first answer, receives one 8 MiB line in 64 KiB pieces
- **THEN** no checkpoint written while the line arrives is whole
- **AND** the bytes the core writes to the holder while the line arrives are under the line's length plus 1 MiB

#### Scenario: The line ends
- **WHEN** a long line that the segments hold as it arrived ends, and later checkpoints are appended
- **THEN** the line's stored bytes count toward the segments outgrowing the base, so a later checkpoint is written whole once they and the rest outgrow it, and that whole checkpoint no longer holds the line's raw bytes

#### Scenario: The line passes its bound
- **WHEN** a line that the segments hold as it arrived passes 8 MiB
- **THEN** the next checkpoints hold only what the server keeps of an over-long line, and the line's stored bytes count toward the segments outgrowing the base

#### Scenario: Core killed while a long line arrives in a new session
- **WHEN** an agent session with a base of a few KiB has checkpointed at least four 512 KiB parts of an 8 MiB line, the core is killed with SIGKILL, and the agent finishes the line before a new core adopts the holder
- **THEN** the holder stores the one base written before the line and segments that together hold the line's first bytes once, in order
- **AND** the new core applies the whole line once, and its first checkpoint after the adoption is the only whole one written while the rest of the line arrives

#### Scenario: A whole checkpoint for another reason
- **WHEN** an entry is trimmed from the log while a long line arrives
- **THEN** that checkpoint is whole and holds the line's bytes so far once, and the checkpoints after it while the line arrives are appended

### Requirement: Holders of another build are appended to
The server SHALL append an agent session's checkpoints to its holder whatever the holder's build, as it does to a holder of its own build. The first checkpoint after the core adopts the holder SHALL still be whole.

#### Scenario: A holder of another build
- **WHEN** an agent session runs on a holder of another build after an upgrade, and its turns are checkpointed
- **THEN** after the new core's first whole checkpoint, its checkpoints are appended as segments, and a core killed afterwards rebuilds the session from them

#### Scenario: Upgrade while a long line arrives
- **WHEN** the core is upgraded part-way through an agent's 8 MiB line, the agent's holder is of the old build and drains, and the agent finishes the line under the new core
- **THEN** the old core's step-down checkpoint and the new core's first checkpoint are whole, and every later one while the line arrives is appended to that holder
- **AND** the bytes the new core writes to the holder while the rest of the line arrives are under that first checkpoint's length plus the rest of the line plus 1 MiB
- **AND** the line is applied once

### Requirement: The server keeps the agent's quota
When an agent that offers `quota` in `initialize` sends `quota/status_update`, or answers `quota/status`, the server SHALL keep the snapshot as its agent process's quota, replacing the last one whole, with the time it was received, and send the conversation of every session the process serves with it. Each pool and meter SHALL keep every key the agent sent, `_meta` and keys ACP doesn't define included.

#### Scenario: Claude pushes its quota
- **WHEN** a fake ACP agent offering `quota` sends `quota/status_update` with pool `plan` holding meter `five_hour` at `usedPercent` 10.6 over `PT5H` resetting at `2026-12-18T07:10:00Z`
- **THEN** the client receives the conversation holding that pool and meter, with the time the server received it

#### Scenario: A shared agent process
- **WHEN** one agent process serves two sessions and sends `quota/status_update`
- **THEN** the clients of both sessions receive their conversation holding the same snapshot

#### Scenario: A newer snapshot
- **WHEN** the agent then sends `quota/status_update` holding only pool `codex`
- **THEN** the conversation holds only pool `codex`

#### Scenario: Shares in decimals
- **WHEN** the agent pushes pool `seven_day_fable` with meter `seven_day` at `usedPercent` 2.7 while the conversation's model is `haiku`
- **THEN** the conversation's snapshot holds that pool with a share of 2.7%

#### Scenario: A key ACP doesn't define
- **WHEN** a meter carries `"_meta": {"x": 1}` and `"tier": "pro"`
- **THEN** the conversation's meter holds both as sent

### Requirement: A quota read is passed on for what it says
A snapshot that says what the conversation holds SHALL be sent with its new time once the held one is 30 minutes old, and SHALL NOT be sent before. A snapshot with no pools SHALL be read as nothing yet: it SHALL NOT replace the kept one.

#### Scenario: The same quota read again
- **WHEN** the conversation holds a snapshot received 10 minutes ago, and the agent answers `quota/status` with the same pools and meters
- **THEN** the conversation keeps the snapshot with its first time, and no conversation is sent for it

#### Scenario: The same quota read half an hour later
- **WHEN** the conversation holds a snapshot received 30 minutes ago, and the agent answers `quota/status` with the same pools and meters
- **THEN** the client receives the conversation holding that snapshot with the time of the answer

#### Scenario: Nothing yet
- **WHEN** a Claude agent answers the greeting's `quota/status` with `{"pools": []}`, then pushes `quota/status_update` with pool `plan`, and a later answer is again `{"pools": []}`
- **THEN** the conversation holds pool `plan` from the push throughout

### Requirement: An unreadable quota changes nothing else
A quota snapshot the server can't read SHALL leave the kept one as it is, and a pool or meter in it the server can't read SHALL be left out while the rest are kept. A failed or unanswered `quota/status` SHALL keep the last snapshot. The session SHALL go on unchanged.

#### Scenario: Not an object
- **WHEN** the conversation holds a snapshot and the agent sends `quota/status_update` with params `"busy"`
- **THEN** the conversation keeps its snapshot, and the session takes its next prompt

#### Scenario: One bad meter
- **WHEN** a pool holds meter `five_hour` with `usedPercent` `"high"` and meter `seven_day` at 40
- **THEN** the conversation's pool holds `seven_day` alone, and counts one meter left out

#### Scenario: An error answer
- **WHEN** the agent answers `quota/status` with an error
- **THEN** the conversation keeps its snapshot

### Requirement: The server asks the agent for its quota
The server SHALL send `quota/status` to an agent process that offers `quota` once its `initialize` is answered, after a turn of one of its sessions ends with no quota update received since the turn began, and when a client asks for fresh limits. It SHALL have at most one in flight per process, ask after a turn at most once a minute, a turn end inside that minute asking when it is out, and SHALL NOT ask an agent that doesn't offer `quota`.

#### Scenario: Codex never pushes
- **WHEN** an agent offering `quota` answers a prompt without sending `quota/status_update` during the turn
- **THEN** the server sends `quota/status` and keeps the answer as the conversation's snapshot

#### Scenario: Claude pushed during the turn
- **WHEN** an agent offering `quota` sends `quota/status_update` during a turn and the turn ends
- **THEN** the server sends no `quota/status` for that turn

#### Scenario: Two turns in a minute
- **WHEN** the server asked after a turn that ended 20 seconds ago, and another turn ends with no update
- **THEN** the server asks once more 40 seconds later, not at once

#### Scenario: No quota offered
- **WHEN** an agent that doesn't offer `quota` answers a prompt
- **THEN** the server sends it no `quota/status`

### Requirement: The server reads limits only from running agents
The server SHALL NOT start an agent process to read its quota, and SHALL NOT send an agent a prompt or a slash command to learn its limits.

#### Scenario: No agent running
- **WHEN** a client asks a host with no running agent process for fresh limits
- **THEN** no agent process is started, and the answer holds the limits the host last kept

### Requirement: A conversation keeps the agent's quota
The conversation's quota SHALL survive a core restart and an upgrade, the agent's exit, and a new agent process that continues the conversation, until a new snapshot replaces it. A new session of a process that has a snapshot SHALL hold it from its start.

#### Scenario: Core killed after a snapshot
- **WHEN** the conversation holds a snapshot, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with that snapshot

#### Scenario: A second session joins
- **WHEN** an agent process holds a snapshot and a second session of it starts
- **THEN** the second session's conversation holds the snapshot before the agent sends another

#### Scenario: An answer before the conversation opens
- **WHEN** a Codex agent answers the greeting's `quota/status` before it answers `session/new`
- **THEN** the conversation opens holding the snapshot

#### Scenario: A new agent process continues the conversation
- **WHEN** the conversation holds a snapshot, the agent exits, and a new agent process continues the conversation (after a core restart too)
- **THEN** the conversation holds the snapshot until the new process's first snapshot replaces it

### Requirement: What the server keeps of a quota is bounded
A snapshot SHALL keep at most 16 pools of at most 16 meters, each text at most 256 bytes, and at most 16 KiB encoded; what would pass a bound SHALL be left out and counted with the conversation as keys left out.

#### Scenario: Too many pools
- **WHEN** the agent sends a snapshot of 20 pools
- **THEN** the conversation holds the first 16 and counts 4 left out

### Requirement: The server reads Antigravity's limits with its own CLI
For an agent profile whose program is `agy`, the server SHALL read the account's limits by running that program as `agy usage --json` on the profile's host with the profile's environment, and keep them as the quota of the profile's conversations there. It SHALL read at most once a minute per profile, answering a request inside the minute with the last read, and SHALL NOT start the agent's ACP process for it.

#### Scenario: A read
- **WHEN** a client asks for fresh limits naming profile `Antigravity`, whose program is `agy`, and `agy usage --json` prints group `Gemini Models` with bucket `gemini-5h` at `remaining_fraction` 0.7 over `5h` resetting at `2026-12-18T12:00:00Z`
- **THEN** the conversations of that profile hold a pool `Gemini Models` with a `5h` window 30% used resetting at that time

#### Scenario: Asked again inside a minute
- **WHEN** the profile was read 20 seconds ago and a client asks again
- **THEN** the server answers with that read and runs nothing

#### Scenario: Another program
- **WHEN** a client asks for fresh limits naming a profile whose program is `codex-acp`
- **THEN** the server runs nothing for it

### Requirement: Antigravity's limits are read as used shares
Each group of `agy usage` SHALL be a pool named by the group, and each bucket a window of that pool named by its length (`5h`, a week for `weekly`) with the share used as 100% less its remaining fraction, and the reset it gives. A bucket without a reset SHALL have none. A bucket the server can't read SHALL be left out and the rest kept.

#### Scenario: Remaining to used
- **WHEN** bucket `3p-weekly` of group `Claude and GPT models` has `remaining_fraction` 0.25 over `weekly`
- **THEN** pool `Claude and GPT models` holds a week window 75% used

#### Scenario: A full bucket
- **WHEN** a bucket has `remaining_fraction` 1 and no `reset_time`
- **THEN** its window is 0% used with no reset

### Requirement: An older agy is read in its text form
When `agy usage --json` exits with 2, the server SHALL run `agy usage` once more and read its tab-separated rows (group, bucket name, remaining percent, reset or empty) the same way.

#### Scenario: No json flag
- **WHEN** `agy usage --json` exits with 2 saying the flag isn't defined, and `agy usage` prints `Gemini Models\tFive Hour Limit Remaining\t70%\t2026-12-18T12:00:00Z`
- **THEN** the profile's conversations hold a `5h` window 30% used in pool `Gemini Models`

### Requirement: A failed read of Antigravity's limits says why
A read SHALL end as read, the program not found, an exit with Antigravity's own error line, too slow, or output it can't read, and the last good read SHALL stay kept. A failure SHALL be answered with its reason and time, never retried before the minute is out.

#### Scenario: Offline
- **WHEN** `agy usage --json` exits with 1 and stderr `Error: retrieving quota summary: failed to retrieve user quota summary`
- **THEN** the answer says the read failed with `retrieving quota summary: failed to retrieve user quota summary`, and the conversations keep their last read

#### Scenario: Not installed
- **WHEN** the profile's program can't be found on the host
- **THEN** the answer says `agy` wasn't found on the host

### Requirement: Reading Antigravity's limits is bounded
A read SHALL run at most 10 seconds per run, read at most 256 KiB of output and 16 KiB of errors, and SHALL be stopped and reaped past its bound, with every process it started. Reads SHALL run on the server's places for workers that start a program, apart from the file searches' places, at most one of them at once, and a read in flight when the core stops, restarts or is upgraded SHALL be dropped, its program stopped with every process it started.

#### Scenario: Too slow
- **WHEN** `agy usage --json` prints nothing for 10 seconds
- **THEN** it is stopped, and the answer says the read took too long

#### Scenario: The server stops mid-read
- **WHEN** the server stops while `agy usage --json` runs, with a process it started
- **THEN** both are stopped

### Requirement: The server keeps how the agent's login is paid for
When an agent sends `auth/status_update` or `_auth/status_update`, the server SHALL keep for its agent process the active login's kind (a subscription account, an API key, an external cloud, a gateway, or none), its plan and its label, and send it with the conversation of every agent session the process serves. An update it can't read SHALL change nothing, and a later one SHALL replace it.

#### Scenario: A subscription
- **WHEN** a fake ACP agent sends `_auth/status_update` with `authStatus` kind `account`, label `Claude Max` and account plan `max`
- **THEN** the client receives the conversation holding a subscription login with plan `max` and label `Claude Max`

#### Scenario: The stable message
- **WHEN** the agent sends `auth/status_update` with one active account labelled `Anthropic API key` whose `_meta.claudeCode.kind` is `api_key`
- **THEN** the conversation holds an API key login labelled `Anthropic API key`

#### Scenario: Unreadable
- **WHEN** the conversation holds a subscription login and the agent sends `auth/status_update` with params `"busy"`
- **THEN** the conversation keeps the subscription login, and the session goes on

### Requirement: A login is its agent process's
An update that names no kind, and no label but the kept login's, SHALL leave that login as it is. A new agent process SHALL start with no login known, whatever an earlier process of the conversation reported.

#### Scenario: A login said again without its kind
- **WHEN** a Codex agent sends `_auth/status_update` with kind `account`, label `ChatGPT Free` and plan `free`, then `auth/status_update` with one active account labelled `ChatGPT Free` that names no kind
- **THEN** the conversation still holds a subscription login with plan `free` and label `ChatGPT Free`

#### Scenario: Continued by a process that reports none
- **WHEN** a conversation whose agent process reported a subscription login is continued in a new process that reports no login
- **THEN** the conversation holds no login

### Requirement: The server never keeps a login's email or organization
Of an auth status the server SHALL keep only the login's kind, plan and label. It SHALL drop everything else as it reads it, the email, the organization and the user's name among it, SHALL drop a kind, plan or label that holds one of them, however it is spaced or punctuated, or that holds the email's login name, a word of it or a word of the user's name, and SHALL NOT log, keep, count or send what it drops.

#### Scenario: An account with an email
- **WHEN** the agent sends `_auth/status_update` whose account has plan `max`, email `a@example.com` and organization `Acme`
- **THEN** the conversation holds the plan, and nothing the client receives, the checkpoint or the ledger holds the email or the organization

#### Scenario: A label that names the user
- **WHEN** the agent sends `auth/status_update` with one active account labelled `a@example.com`, with email `a@example.com` and `_meta.claudeCode.kind` `account`
- **THEN** the conversation holds a subscription login with no label

#### Scenario: A label that names the user in part
- **WHEN** the agent sends `_auth/status_update` with kind `account` and label `jdoe (Max)`, whose account has `emailAddress` `jdoe@example.com`
- **THEN** the conversation holds a subscription login with no label

#### Scenario: A label that names part of a dotted login
- **WHEN** the agent sends `_auth/status_update` with kind `account` and label `Jane's Max`, whose account has `emailAddress` `jane.doe@example.com` and no name
- **THEN** the conversation holds a subscription login with no label

#### Scenario: A plan under a plan key
- **WHEN** the agent sends `_auth/status_update` with label `Claude Max`, whose account has `planName` `Claude Max` and `emailAddress` `a@example.com`
- **THEN** the conversation holds the label `Claude Max`

#### Scenario: An ordinary label
- **WHEN** the agent sends `_auth/status_update` with kind `account` and label `Claude Max`, whose account has email `jdoe@example.com`, name `Jane Doe` and organization `Acme`
- **THEN** the conversation holds a subscription login labelled `Claude Max`

### Requirement: The server sends the conversation's total cost
The server SHALL send with each conversation its cost as its host's ledger counts it, every agent process of the conversation included, per currency and by how it was paid for, and send it again when the ledger's count of it changes.

#### Scenario: A continued conversation
- **WHEN** a conversation's first agent process reported 0.30 USD billed, and the conversation is continued in a new process that reports 0.12 USD billed
- **THEN** the client receives the conversation holding a total of 0.42 USD billed

#### Scenario: A host without a ledger
- **WHEN** the host keeps no ledger
- **THEN** the conversation holds no total

### Requirement: A waiting prompt can be sent now
On protocol 4, when the server's welcome says it can, a client SHALL be able to ask that the waiting prompt be sent now, with its attachments: into the running turn when the agent advertises `_session/steering`, else after stopping the turn. The slot SHALL then say the prompt is being sent and refuse a further prompt as already queued. The request SHALL be refused, saying why, with no waiting prompt or while the agent isn't ready.

#### Scenario: Nothing waits
- **WHEN** a client asks to send now and the slot is empty or holds a held prompt
- **THEN** it gets an error saying nothing is queued, and the agent receives nothing

#### Scenario: The turn ended meanwhile
- **WHEN** the turn ends normally as the request travels, and the waiting prompt was sent
- **THEN** the request is refused, and the agent receives the prompt once

### Requirement: Sent into the running turn
The server SHALL steer with `_session/steering`, holding the prompt's content blocks and `idleBehavior` `promptRequired`. On the outcome `injected` it SHALL add the prompt to the log as a user message marked as given to a running turn, and empty the slot; no other user message SHALL be marked so.

#### Scenario: Injected
- **WHEN** Claude's turn runs, `next` waits with an attached image, the client asks to send it now, and the agent answers `injected`
- **THEN** the agent received `next` and the image in one `_session/steering`, the log holds the user message `next` with the image, the slot is empty, and the turn is still working

#### Scenario: A permission request is open
- **WHEN** the turn waits on a permission request and the waiting prompt is steered
- **THEN** the request stays pending and can still be answered

#### Scenario: The turn is stopped meanwhile
- **WHEN** a client cancels the turn while a steer is unanswered, and the agent then answers `injected`
- **THEN** the log holds the user message once, and the slot is empty

### Requirement: A steered prompt the agent didn't take
On the outcome `promptRequired` the server SHALL send the prompt as a new turn when nothing runs, else let it wait again. On an error, the prompt SHALL wait again, or be held when no turn runs, and the log SHALL say why. Once a client has cancelled the turn, a prompt the agent then says it didn't take SHALL be held as cancelled, not sent, whether or not that turn has ended.

#### Scenario: No turn to join
- **WHEN** the agent answers `promptRequired` and the turn has ended
- **THEN** the agent receives the prompt once as `session/prompt`, and the log holds one user message for it

#### Scenario: Refused
- **WHEN** the agent answers the steer with the error `The current model does not support image input` while the turn runs
- **THEN** the prompt waits again, and the log holds a notice with those words

#### Scenario: Stopped, and not taken
- **WHEN** a client cancels the turn while a steer is unanswered, the turn ends, and the agent then answers `promptRequired`
- **THEN** the prompt is held as cancelled, and the agent receives nothing more

### Requirement: A steered prompt the agent may have
When the server can't know whether the agent has a steered prompt, it SHALL hold the prompt with that as the reason, whether or not a turn runs, and SHALL NOT send it again on its own: after an answer it can't read, an outcome it doesn't know, the agent's end, or output lost with the answer. The log SHALL say first that the agent may have received it, then why that isn't known. While a steer is unanswered, a clear SHALL be refused.

#### Scenario: An unknown outcome
- **WHEN** the agent answers the steer with an outcome Brindle doesn't know while the turn runs, and the turn then ends normally
- **THEN** the prompt is held because the agent may have received it, the log says so, and the agent receives nothing more

#### Scenario: The agent exits mid-steer
- **WHEN** the agent exits before answering a steer, and the conversation is then continued
- **THEN** the prompt is held because the agent may have received it, the log says so and that the agent stopped, and the new agent isn't sent it

### Requirement: Sent after stopping the turn
With an agent that doesn't advertise steering, sending a waiting prompt now SHALL cancel the running turn as a client's cancel does, pending permission requests answered `cancelled`, but keep the prompt to be sent, and once that turn ends in any way with the agent ready, SHALL send it as a new turn. Discarding it before then SHALL empty the slot and leave the turn stopping.

#### Scenario: Stopped, then sent
- **WHEN** a turn runs with `next` waiting, the agent doesn't advertise steering, the client asks to send now, and the turn ends with stop reason `cancelled`
- **THEN** the agent received `session/cancel` and then `session/prompt` with `next`, and `next` was never held

#### Scenario: Already stopping
- **WHEN** the turn is already being cancelled and the client asks to send the waiting prompt now
- **THEN** the agent receives no second `session/cancel`, and receives the prompt once the turn ends

### Requirement: A prompt being sent survives a restart
A prompt being sent SHALL survive detaches, core restarts, and upgrades, the agent's later answer or the turn's end then deciding it as without the restart. The server SHALL NOT send it a second time on its own. When the agent stops, or its output was lost, a steered prompt SHALL be held as one the agent may have, and a prompt its turn is being stopped for SHALL be held with that reason.

#### Scenario: A restart mid-steer
- **WHEN** the core restarts after writing the steer, and the agent then answers `injected`
- **THEN** the log holds the user message once, and the slot is empty

#### Scenario: The answer lost
- **WHEN** the core restarts after writing the steer and the agent's output meanwhile was lost
- **THEN** the prompt is held because the agent may have received it, the log says so and that the answer was lost, and the agent receives nothing more

### Requirement: Discarding a steered prompt
A client SHALL be able to discard a steered prompt once no turn runs, not before, and a later answer to it SHALL change nothing.

#### Scenario: Discarded while its turn runs
- **WHEN** a client discards a steered prompt whose turn still runs
- **THEN** the request is refused, saying the message is with the agent, and the slot is unchanged

#### Scenario: The agent never answers
- **WHEN** the turn has ended, the steer is still unanswered, and the client discards it
- **THEN** the slot is empty, the log says the agent may have received it, and a new prompt is sent

### Requirement: Cancelling with a prompt being sent
A cancel SHALL NOT hold a prompt being sent now. When the turn is already being stopped for the prompt, a cancel SHALL change nothing, and the prompt is still sent; discarding it is what keeps it back. When the prompt was steered, the cancel SHALL stop the turn, also counting when no turn runs any more, and the agent's answer SHALL settle the prompt (see "A steered prompt the agent didn't take").

#### Scenario: While the turn stops for it
- **WHEN** a client asked to send `next` now, the turn is being stopped for it, and the client cancels
- **THEN** the agent receives no second `session/cancel`, and receives `next` once the turn ends

### Requirement: Cursors pass over a message given to a turn
A cursor anchored after an entity SHALL be placed as though a user message given to a running turn weren't in the log, since it begins no turn (see "Cursors before user messages become points").

#### Scenario: Taken in the middle of a message
- **WHEN** the running turn takes `next` in the middle of the agent's message `m1`, the turn ends, the client sends `two`, and the agent announces a cursor anchored after `m1`
- **THEN** `two` has that point, and `next` has none

### Requirement: A permission request keeps what it asked
The log SHALL keep a permission request's own raw input with the request, else the one its tool call held when it was asked, bounded as a tool call's is. Later updates of the call SHALL NOT change it.

#### Scenario: Updated while it waits
- **WHEN** the agent asks permission for `call_1` with the raw input `{"command": "npm test", "force": true}`, then updates `call_1` with `{"command": "npm test"}`
- **THEN** the request still holds the first raw input, and the call the second

### Requirement: A permission request keeps its command
When the agent gives the command a permission request asks to run in a structured field, the log SHALL keep it with the request: the request's own, else the one its tool call already holds. It SHALL keep the directory the agent gives, saying whether it is the session's. A command longer than 64 KiB SHALL be cut and marked as cut. A command SHALL NOT be read from prose or joined from a list of arguments.

#### Scenario: Codex's command
- **WHEN** Codex asks permission titled `Run command?` for a tool call whose raw input is `{"command": "npm publish", "cwd": "/w/pkg"}`, in a session in `/w`
- **THEN** the log's request is titled `Run command?` and holds the command `npm publish` and the directory `/w/pkg`

#### Scenario: The session's own directory
- **WHEN** the raw input's `cwd` is the session's directory
- **THEN** the request holds the command and that directory, marked as the session's

#### Scenario: Only the tool call names the command
- **WHEN** the agent reports tool call `call_1` with the raw input `{"command": "npm publish"}`, then asks permission for `call_1` with only its id and the title `Run command?`
- **THEN** the request holds the command `npm publish`

#### Scenario: Prose only
- **WHEN** the agent asks permission titled `Run npm publish?` for a tool call with no raw input
- **THEN** the request holds no command, and, when its call runs one, says that the agent didn't give it

### Requirement: A permission request's own directory is its command's
A directory that a permission request's own raw input names SHALL be its command's, also when only its tool call or a terminal names the command, and however long the raw input is. When the raw input names one that can't be read, the command SHALL have no directory, never an older one.

#### Scenario: A new directory
- **WHEN** a tool call holds the raw input `{"command": "npm test", "cwd": "/a"}`, and the agent asks permission for it with the raw input `{"cwd": "/b"}`
- **THEN** the request's command is `npm test` in `/b`

#### Scenario: A long raw input
- **WHEN** that request's raw input also holds a text of 32 KiB, so the log cuts it
- **THEN** the request's command is still `npm test` in `/b`

### Requirement: A permission request says when its command isn't known
The log SHALL say of a permission request that it names a command that can't be read, or that its call runs a command and the agent gave none. When either the request or its call names one that can't be read, no other command SHALL stand for it. When the request's tool call itself can't be read, the log SHALL keep it as the agent sent it, bounded as a raw input is, and say so.

#### Scenario: A command that can't be read
- **WHEN** tool call `call_1` holds the raw input `{"command": "echo old"}`, and the agent asks permission for it with the raw input `{"command": ["rm", "-rf", "x"]}`
- **THEN** the request holds its own raw input and no command, and says that it can't be read

#### Scenario: Two commands
- **WHEN** the agent asks permission with the raw input `{"command": "ls", "cmd": "rm -rf x"}`
- **THEN** the request holds no command, and says that it can't be read

#### Scenario: A tool call with no id
- **WHEN** the agent asks permission with the tool call `{"rawInput": {"command": "rm -rf x"}}`
- **THEN** the request holds that tool call as it was sent, and says that it can't be read

#### Scenario: Across a core restart
- **WHEN** a request holding a command waits, and the core is upgraded
- **THEN** a client attaching afterwards is sent the request with its command

### Requirement: The main conversation is told of subagents' requests
On protocol 4 the server SHALL send the attached client, with the main log's events, each permission request pending in a subagent's log: the subagent, the request's entry, the request, and its tool call when that log holds it, again when that call changes. A replay SHALL hold those still pending, oldest first. The main log SHALL NOT hold them.

#### Scenario: Not watching
- **WHEN** a client that watches no subagent is attached and subagent `child-1` asks permission for a call that edits `src/a.rs`
- **THEN** the client receives the request, naming `child-1`, with the call and its change

#### Scenario: Attached later
- **WHEN** the request is pending, the core restarts, and a client attaches
- **THEN** its replay holds the request once, and it can answer it

### Requirement: A subagent's request is settled once
The client SHALL answer a subagent's request by naming the subagent's conversation, and only the first answer SHALL count; a later one SHALL be refused as already answered. The server SHALL tell the attached client when a request it was told of is settled: by an answer, a cancel, a trim, or the subagent's end, each of the last three answering the agent cancelled. A request that comes after its subagent ended SHALL be answered cancelled at once, and told of to nobody.

#### Scenario: Settled
- **WHEN** a client answers that request naming `child-1`'s conversation
- **THEN** the agent receives the answer, and the client is told the request is settled

#### Scenario: The subagent ends first
- **WHEN** `child-1` ends while its request is pending
- **THEN** the agent is answered cancelled, and the client is told the request is settled

#### Scenario: Asked after the end
- **WHEN** `child-1` has ended and then asks permission
- **THEN** the agent is answered cancelled, `child-1`'s log says why, and the session isn't blocked

#### Scenario: Answered twice
- **WHEN** a client answers that request `allow`, and then answers it `reject`
- **THEN** the agent receives `allow` alone, and the second answer is refused as already answered

### Requirement: Every subagent keeps a log
A session SHALL hold at most 64 subagents; a later one's traffic SHALL be dropped and the main log SHALL say so once. Each held subagent SHALL keep a log, at most 4 of them full and the rest short, through its end, a rewind, a continue into another conversation, and a restart of the terminal server.

#### Scenario: Kept across a restart
- **WHEN** 64 subagents have ended and the terminal server restarts
- **THEN** each one's log still holds its last entries

#### Scenario: After a rewind
- **WHEN** subagent `child-1` ran and the user rewinds the conversation
- **THEN** `child-1` is ended, and a client that watches it still gets its entries

### Requirement: Which subagent logs are full
A new subagent SHALL get a full log, the full log of the subagent that ended first being made short when there are 4; when all of those still run, it SHALL get a short one.

#### Scenario: A fifth subagent
- **WHEN** four subagents have full logs, the first of them has ended, and a fifth is announced
- **THEN** the fifth has a full log, and the first keeps the end of its log as a short one

#### Scenario: Every full log's subagent still runs
- **WHEN** four subagents have full logs and still run, and a fifth is announced and sends text
- **THEN** the fifth's log holds the text, and the four keep theirs

### Requirement: Subagent logs are trimmed to their end
A full subagent log SHALL be trimmed as the main log is, within 624 KiB, its text entries holding at most 128 KiB each; a short one within 64 KiB, down to 48 KiB, its text entries holding at most 16 KiB each. Streamed text past an entry's bound SHALL continue in a new entry. A request in entries trimmed away SHALL be answered cancelled.

#### Scenario: A long subagent conversation
- **WHEN** subagent `child-1`'s full log passes 624 KiB
- **THEN** its oldest entries are dropped until it is within its trim mark, and its newest entry is kept

#### Scenario: Long streamed text
- **WHEN** subagent `child-1`, with a full log, streams 200 KiB of text in one message
- **THEN** its log holds the text in two entries

### Requirement: A subagent log's newest entry is cut, not dropped
The newest entry of a subagent's log SHALL always be kept, and when it alone passes the trim's mark SHALL be cut to it: a text to its end; a tool call to its title, kind, state, and the end of its output, saying that content was left out; a permission request to its options and the start of its title and description, pending as it was.

#### Scenario: Made short
- **WHEN** ended subagent `child-1`'s full log of 500 KiB is made short, and its last entry is a 100 KiB message
- **THEN** the log holds that message's end, within 48 KiB, and nothing older

#### Scenario: A large last call
- **WHEN** a short log's newest entry is a tool call whose content alone is 200 KiB
- **THEN** the log keeps the call with its title, its state, and the end of its output, and the call says content was left out

### Requirement: Watching one subagent's conversation
On protocol 4, when the server's welcome says it can, a client SHALL be able to watch one subagent conversation of an attached session at a time: the server SHALL answer with its newest page, then send its events, until a later watch replaces it, a watch of none ends it, or the client detaches. A subagent's log's events SHALL go only to a client watching it; its record and its pending requests, with the main log, to the attached client. A watch of a subagent not held SHALL be refused.

#### Scenario: Watching
- **WHEN** subagent `child-1` has five entries and a client watches it, and then the agent sends a sixth
- **THEN** the client receives a page holding the five entries, then the sixth

#### Scenario: Not watching
- **WHEN** a client attached to the session watches nothing, and the agent sends an entry on `child-1`, then ends it
- **THEN** the client receives the change to `child-1`'s record and not the entry; once it watches `child-1`, its page holds the entry

#### Scenario: An unknown subagent
- **WHEN** a client watches subagent 9 of a session that holds two
- **THEN** the server answers with an error, and the watch the client had goes on

### Requirement: A blocked subagent blocks its session
While the agent is ready and a subagent is blocked on a permission request, the session list SHALL show the session's activity as `blocked`, whatever the main conversation's turn is doing.

#### Scenario: After the main turn
- **WHEN** an agent session's turn has ended with `end_turn` and its subagent waits on a permission request
- **THEN** the list shows it as `blocked`, and as `done` once the request is answered

#### Scenario: Announced again while it waits
- **WHEN** a subagent waits on a permission request and the agent announces it again
- **THEN** the list still shows the session as `blocked` until the request is answered

#### Scenario: The agent exited
- **WHEN** the agent exits while its subagent waits on a permission request
- **THEN** the session's activity is `error`

### Requirement: Antigravity's steps are its plan
The server SHALL read an Antigravity tool call whose own `name` is `update_steps`, and whose `rawInput.steps` is a list of items that each have a non-empty string `title` and a `status` of `pending`, `in_progress` or `done`, as the session's plan `antigravity-steps`. Each newer list SHALL replace it whole, and an empty one SHALL remove it. The call SHALL be recognised by structure, never by its title, and the plan SHALL be kept as any plan is.

#### Scenario: The steps become the plan
- **WHEN** Antigravity calls `update_steps` with three steps, the first in progress, and then with the first done and the second in progress
- **THEN** the session holds one plan of three items with those statuses

#### Scenario: The call comes twice
- **WHEN** the same list arrives as the `tool_call` and again as its `tool_call_update`
- **THEN** the second sends no event

#### Scenario: An empty list
- **WHEN** Antigravity calls `update_steps` with no steps
- **THEN** the session's steps plan is removed

#### Scenario: A subagent's steps
- **WHEN** a subagent calls `update_steps`
- **THEN** its own log holds the plan, as its ACP plan would be, and the main log's plans are unchanged

#### Scenario: A replayed conversation
- **WHEN** a `session/load` replays several `update_steps` calls
- **THEN** the session holds the last list as its plan

### Requirement: A call the plan took has no row
The server SHALL leave out the tool row of an `update_steps` call only when the plan took the call. A call that differs in any way (a status it doesn't know, a missing or empty title, no list, another name, a failed call) or comes from another agent SHALL stay an ordinary tool row, and the plan SHALL stay as it was. A call that already has a row, made by a permission request for it, SHALL keep it, and the request SHALL show as usual.

#### Scenario: No row
- **WHEN** Antigravity calls `update_steps` with a well-formed list
- **THEN** the conversation has no tool row for the call

#### Scenario: A call that differs
- **WHEN** a call named `update_steps` has a step with status `blocked` or an empty title, has no list, or fails
- **THEN** it is an ordinary tool row and the plan is as it was

#### Scenario: Another agent
- **WHEN** an agent other than Antigravity makes the same call
- **THEN** it is an ordinary tool row and the session holds no plan for it

#### Scenario: A permission request for it
- **WHEN** a permission request names an `update_steps` call, and its list follows
- **THEN** the request shows as usual, the plan is set, and the call's row is updated as any call's

#### Scenario: A replay has no rows
- **WHEN** a muted `session/load` replays `update_steps` calls
- **THEN** the replay shows no row for them

### Requirement: An ACP plan wins over the steps
While a log holds, or the session has dismissed, a plan the agent sent as an ACP plan, the server SHALL read its `update_steps` calls as ordinary tool rows. An ACP plan that arrives while the steps plan is held SHALL remove the steps plan.

#### Scenario: An ACP plan arrives
- **WHEN** the agent sends an ACP plan while the steps plan is held
- **THEN** the steps plan is removed, and later `update_steps` calls are ordinary rows

### Requirement: An unmarked "Other" field
A text field with no mark, directly after a select with no "Other" answer yet, whose key is the select's key and `_other`, SHALL be recorded as that select's "Other" answer, titled `Other`, when it is a plain optional text: no choices, format, length bound, pattern, default or secret mark, and not required. A mark always wins. Structure alone SHALL decide, except as the next requirement says.

#### Scenario: Antigravity's Other
- **WHEN** the agent asks a form with single-select `q1` titled `What is your favourite color?`, then text field `q1_other` titled `Other` and described `Optional free-form answer to: What is your favourite color?`, then multi-select `q2` and text field `q2_other` the same way, with no mark and no `required`
- **THEN** the question has the fields `q1` and `q2`, `q1`'s "Other" answer being `q1_other` titled `Other` and `q2`'s being `q2_other`

#### Scenario: A look-alike
- **WHEN** a text field `q1_other` follows `q1` but is required, or has a pattern, a length bound, a format, a default, or a secret mark, or is not directly after `q1`, or `q1` already has a marked custom answer
- **THEN** the question records it as an ordinary text field

#### Scenario: A mark wins
- **WHEN** `q1` is followed by `q1_other`, which carries no mark, and `q1_custom`, marked as `q1`'s custom answer
- **THEN** `q1`'s "Other" answer is `q1_custom`, and `q1_other` is an ordinary text field

### Requirement: An unmarked field that says more stays whole
A field the rule of an unmarked "Other" field would take SHALL stay an ordinary text field, shown whole so that what it asks is seen, when its title is neither absent nor `Other` in any case, or its description is neither absent nor ending with the select's title, which is all a repeat of the question is. A select with no title has no question to repeat.

#### Scenario: A field that says more
- **WHEN** a text field `q1_other` that follows `q1` is titled `Which citrus, exactly?`, or is described `Name a fruit we don't stock` where `q1` is titled `Fruit`
- **THEN** the question records it as an ordinary text field

#### Scenario: The question repeated
- **WHEN** `q1_other` is described `Optional free-form answer to: Fruit` where `q1` is titled `Fruit`
- **THEN** the question records it as `q1`'s "Other" answer

### Requirement: An unmarked "Other" is sent as a marked one is
A submit for an "Other" answer found without a mark SHALL be sent as for a marked one: a pick alone under the select's key, "Other" alone under the text field's key with no value for the select, and a single-select's pick with its note, or a multi-select's picks with its "Other" text, under both keys. An empty "Other" SHALL be left out.

#### Scenario: Picks alone
- **WHEN** the agent asks Antigravity's form with `q1` and `q2`, and the client submits `{"q1":"1","q2":["1","2"]}`
- **THEN** the agent receives that content, with no `q1_other` or `q2_other`

#### Scenario: Other alone
- **WHEN** the client submits "Other" text `teal` for `q1` with no pick, and `1` and `otter` for `q2`
- **THEN** the agent receives `{"q1_other":"teal","q2":["1"],"q2_other":"otter"}`

#### Scenario: A pick with Other
- **WHEN** the client submits the pick `1` of `q1` with the note `teal`, and `1` for `q2`
- **THEN** the agent receives `{"q1":"1","q1_other":"teal","q2":["1"]}`

### Requirement: Brindle's MCP server
For a session started with Brindle's tools, the server SHALL name one MCP server of its own, run over stdio on the agent's host, in each `session/new`, `session/resume`, and `session/load`. It SHALL name none in `session/fork`, whose conversation gets its own when it is opened. When the program for it isn't there, the session SHALL start without it, and the server's log SHALL say so.

#### Scenario: A new session
- **WHEN** a client starts an agent session with Brindle's tools
- **THEN** the agent's `session/new` names one stdio MCP server, whose command is an absolute path on the agent's host

#### Scenario: Continued
- **WHEN** that session's agent exits and the conversation is continued
- **THEN** the `session/resume` or `session/load` names a server of the same name

#### Scenario: On a remote
- **WHEN** a client starts an agent session with Brindle's tools on a remote
- **THEN** the server named runs on the remote, and needs no connection back to the user's computer

#### Scenario: The program is gone
- **WHEN** the terminal server's program was removed since it started, and a client starts an agent session
- **THEN** the session becomes ready with no MCP server

### Requirement: An agent that doesn't start Brindle's MCP server
A session SHALL become ready and work as usual when its agent doesn't start the MCP server it was given. When the first turn after a start that ends by itself has ended and that server hasn't reported to the core, the log SHALL get one notice of weight `detail` saying that the agent didn't start Brindle's file tool, so it can't show files. A turn that was stopped or that failed SHALL add none.

#### Scenario: MCP turned off
- **WHEN** an agent whose user has turned MCP servers off ends its first turn
- **THEN** the turn ended as usual, and the log holds one `detail` notice saying the agent can't show files

#### Scenario: Said once
- **WHEN** that agent then ends a second turn
- **THEN** no further notice is added

#### Scenario: Stopped before the server was there
- **WHEN** the user stops the first turn before the agent's MCP server reported, and the server reports afterwards
- **THEN** no notice is added, then or when the next turn ends

#### Scenario: Started
- **WHEN** an agent started the server and ends its first turn without sending a file
- **THEN** no notice is added

### Requirement: The send_files tool
Brindle's MCP server SHALL offer one tool, `send_files`, taking 1 to 20 paths and an optional caption, and SHALL ask to have it loaded from the start. A call SHALL add the files to the calling conversation as one sent-files entry when at least one of them can be shown, and nothing otherwise. The files SHALL be in the conversation of a subagent when that subagent's conversation alone has a running call of the tool, else in the main one.

#### Scenario: Two images
- **WHEN** an agent calls `send_files` with `/p/a.png` and `/p/b.png` and the caption `Before and after`
- **THEN** the conversation gets one sent-files entry with both files and the caption, and the agent is told that both are shown

#### Scenario: From a subagent
- **WHEN** one subagent of a session has a running `send_files` call, and no other conversation of the session has one
- **THEN** the files are in that subagent's conversation

#### Scenario: Twice
- **WHEN** an agent sends `/p/a.png`, and later sends it again
- **THEN** the conversation has two entries, each where it was sent

#### Scenario: Nothing to show
- **WHEN** an agent calls `send_files` with one path, which doesn't exist
- **THEN** the call ends as a tool error, and no entry is added

### Requirement: The tool beside an agent's own
The description of `send_files` SHALL ask an agent that also has a `SendUserFile` tool to call both. The server SHALL NOT read files out of a `SendUserFile` call, and SHALL NOT answer a permission request for one.

#### Scenario: SendUserFile
- **WHEN** Claude's `SendUserFile` call for `/p/a.png` completes
- **THEN** the log holds that tool call and no sent-files entry

### Requirement: What send_files answers
The tool's result SHALL say for each file whether it is shown, and why not when it isn't. It SHALL hold no file contents and no path that the agent didn't give. A missing file, an unreadable one, and one that isn't a regular file SHALL get the same answer.

#### Scenario: One is missing
- **WHEN** an agent calls `send_files` with `/p/a.png`, which exists, and `/p/gone.png`, which doesn't
- **THEN** `a.png` is shown, and the result says `gone.png` was not found or isn't a readable file

#### Scenario: Hidden from the agent
- **WHEN** an agent calls `send_files` with a path that exists and that the user can't read, and with one that doesn't exist
- **THEN** the result says the same of both

#### Scenario: A hidden character
- **WHEN** an agent calls `send_files` with a path that holds a zero-width space
- **THEN** the result says that the path has a hidden or control character, whether or not the file exists

#### Scenario: Wrong arguments
- **WHEN** an agent calls `send_files` with no files, or with 21
- **THEN** it gets a tool error saying that 1 to 20 paths are taken, and nothing is added

### Requirement: What a sent-files entry holds
A sent-files entry SHALL hold the caption and, for each file in the order given, its name, its path as the agent gave it, and either its size, real path, and modification time when it was sent, or why it can't be shown. The entry SHALL NOT name the tool that sent the files, and no file's bytes SHALL be in the log or a checkpoint. In the name, the path, and the caption, control characters and the characters that turn or hide text SHALL be replaced by U+FFFD.

#### Scenario: Replayed
- **WHEN** a client attaches a session with such an entry
- **THEN** the replay holds the entry as it was

#### Scenario: Across a core restart
- **WHEN** a file was sent, and the core restarts
- **THEN** a client attaching afterwards is shown the entry once

#### Scenario: A name that imitates another
- **WHEN** an agent sends `/p/a.png` and `/p/invoice<U+202E>fdp.sh`, which both exist
- **THEN** the second file's name reads `invoice<U+FFFD>fdp.sh`, it isn't opened, and the entry says that its path has a hidden character

### Requirement: Paths that are refused unopened
The server SHALL refuse a path by its text alone, without looking at the file, when it is over 4 KiB or holds a character the entry would replace; on Linux when it is under `/proc` or `/sys`; and on Windows when it names a device, an alternate data stream, or a name that ends in a dot or a space. What a link leads to SHALL be judged the same way before it is followed.

#### Scenario: The server's own process
- **WHEN** an agent on Linux sends `/proc/self/environ`
- **THEN** the file isn't opened, and the agent is told that it was not found or isn't a readable file

#### Scenario: A device name on Windows
- **WHEN** an agent on Windows sends `C:\p\NUL.txt`, or `C:\p\a.txt:hidden`
- **THEN** neither is opened, and the agent is told the same of both

#### Scenario: A link swapped while it is followed
- **WHEN** a directory in the path is replaced by a link to `/proc/self` after it was checked and before the file in it is opened
- **THEN** the file opened is the one in the directory that was checked, or none

### Requirement: Places that would connect when looked at
A Windows drive that stands for a network share SHALL be refused as a network path is. A Linux automount that isn't mounted SHALL be left unmounted, and a file under it told as not found.

#### Scenario: A mapped drive
- **WHEN** drive `Z:` stands for `\\host\share`, and an agent sends `Z:\a.png`
- **THEN** no connection to `host` is made, and the agent is told that a path on another computer can't be sent

### Requirement: Which files can be sent
The server SHALL take only regular files that it can open, following links to the file they lead to, and SHALL resolve `~` as the agent's home and a relative path against the conversation's directory. It SHALL NOT open a network path or a device path, given or led to by a link, and SHALL NOT wait on a pipe.

#### Scenario: A pipe
- **WHEN** an agent sends the path of a FIFO
- **THEN** the file isn't shown, and the call ends without waiting

#### Scenario: A network path on Windows
- **WHEN** an agent on Windows sends `\\host\share\a.png`
- **THEN** no connection to `host` is made, and the agent is told that a path on another computer can't be sent

#### Scenario: A link to a network path
- **WHEN** an agent on Windows sends `C:\p\a.png`, a link to `\\host\share\a.png`
- **THEN** no connection to `host` is made, and the file isn't shown

#### Scenario: Outside the project
- **WHEN** an agent working in `/p` sends `/tmp/shot.png`, which the user can read
- **THEN** the file is shown

### Requirement: Sent files in a conversation loaded again
While a conversation is loaded into a log that has none of it, each replayed call of Brindle's own `send_files` that completed SHALL add a sent-files entry in its place, with the files as they are then. A replay that isn't added to the log SHALL add none.

#### Scenario: One file is still there
- **WHEN** a conversation is continued by loading into a new session, its replay holds a completed `send_files` call for two files, and one of them is still there
- **THEN** the entry holds that file as it is now, and the other as missing, before the messages that followed the call

#### Scenario: A core restart during the look
- **WHEN** the core restarts after such an entry was added and before its files were looked at
- **THEN** they are looked at afterwards, and the conversation has the entry once

#### Scenario: A fork
- **WHEN** a conversation in which an agent sent a file is forked, and the fork is opened
- **THEN** the fork shows the file where it was sent

#### Scenario: A kept log
- **WHEN** an ended session with a sent file is continued by loading, and the agent replays the conversation
- **THEN** the log has the entry once, as it was

### Requirement: A tool call reaches its own session
Each `session/new`, `session/load`, and `session/resume` the server sends with Brindle's tools SHALL carry a token of its own, made at random, by which the server knows which conversation a call belongs to. A call with a token that names no current conversation SHALL be refused and add nothing. Brindle SHALL NOT put the token on a command line, in a log, or in the transcript, or write it to disk.

#### Scenario: Two zones on one agent process
- **WHEN** two sessions share one agent process and the second's agent calls `send_files`
- **THEN** the files are in the second session's conversation, and the first's is unchanged

#### Scenario: Left over from an earlier start
- **WHEN** a session's agent was restarted, and the MCP server of the earlier start sends a file
- **THEN** the call is refused, and nothing is added

#### Scenario: Left over from a cleared conversation
- **WHEN** a conversation was cleared on an agent without `session/close`, and a background task of the old conversation then calls `send_files`
- **THEN** the call is refused, and the new conversation is unchanged

#### Scenario: A closed zone
- **WHEN** an agent zone is closed, and a file is sent with its session's token before its agent has exited
- **THEN** the call is refused

#### Scenario: Not a client
- **WHEN** a program connects with a session's token and asks to attach or list sessions
- **THEN** it is refused

#### Scenario: Not in the logs
- **WHEN** a session with Brindle's tools runs and sends a file
- **THEN** its token is in no log, dump, or session listing

### Requirement: Brindle's tool across restarts
A core restart or upgrade SHALL NOT end a session's MCP server or change its token. A call made while the core is away SHALL wait up to 15 seconds for it, then end as a tool error. A call whose answer was lost SHALL add its files once. The MCP server SHALL end when its agent does, and SHALL NOT keep an otherwise unused terminal server running.

#### Scenario: An upgrade between two calls
- **WHEN** an agent sends a file, the core is upgraded, and the agent sends another
- **THEN** both files are in the conversation, with the agent not restarted

#### Scenario: A restart during a call
- **WHEN** the core restarts after it took a call and before it answered
- **THEN** the files are in the conversation once, and the agent is told they are shown

#### Scenario: The core doesn't come back
- **WHEN** an agent calls `send_files` and no core can be reached for 15 seconds
- **THEN** the call ends with a tool error, and the agent's turn goes on

#### Scenario: The agent ends
- **WHEN** a session's agent process exits
- **THEN** its MCP server exits too

### Requirement: Brindle's tool is bounded
Brindle's MCP server SHALL take calls made at once in turn. The server SHALL take at most 30 calls in 10 minutes from a session, and SHALL refuse more with a tool error that says to try later. Looking at one call's files SHALL take at most 10 seconds. A message to the MCP server that is longer than 1 MiB or can't be read SHALL be answered with an error or ignored, and SHALL NOT end it.

#### Scenario: Too many calls
- **WHEN** an agent calls `send_files` 31 times within a minute
- **THEN** the 31st call gets a tool error saying to try later, and adds nothing

#### Scenario: Two at once
- **WHEN** an agent makes two `send_files` calls without waiting for the first's answer
- **THEN** both are answered, and the conversation has both entries

#### Scenario: A file server that is gone
- **WHEN** an agent sends a file that is there and one on a mounted file server that no longer answers, and another session's agent sends a file meanwhile
- **THEN** the first call ends within 10 seconds, showing the first file and saying that looking at the second took too long, and the other session's file is shown without waiting for it

#### Scenario: Cancelled
- **WHEN** an agent cancels a call that waits for another one
- **THEN** its files aren't looked at, and it gets no answer

#### Scenario: A broken line
- **WHEN** the MCP server is sent a line that isn't JSON, then a `tools/list`
- **THEN** it answers the first with a parse error and the second with its tool

### Requirement: A conversation loaded again holds up no call
A call's files SHALL be looked at before those of any conversation loaded again. At most 256 entries of a session SHALL wait to be looked at, and the files of more SHALL be shown as having taken too long to look at.

#### Scenario: A reload of very many sends
- **WHEN** an agent replays 5,000 completed `send_files` calls in one conversation, and another session's agent sends a file
- **THEN** the other session's file is the next to be looked at, and all but 256 of the replayed entries that wait say at once that looking took too long

### Requirement: MCP versions Brindle's server speaks
Brindle's MCP server SHALL serve clients that begin with `initialize`, up to revision `2025-11-25`, and clients that name revision `2026-07-28` in each request, `server/discover` included. A request naming a revision it doesn't know SHALL be refused with the revisions it supports.

#### Scenario: An initializing client
- **WHEN** an agent sends `initialize` with `2025-06-18`, then `tools/list`
- **THEN** it is answered in that revision, with `send_files`

#### Scenario: A discovering client
- **WHEN** an agent sends `server/discover` naming `2026-07-28`
- **THEN** it is answered with the revisions and capabilities, and needs no `initialize`

#### Scenario: An unknown revision
- **WHEN** a request names the revision `2099-01-01`
- **THEN** it is refused with error `-32022` naming the supported revisions

### Requirement: Permission for Brindle's own tool
The server SHALL itself answer a permission request that is certainly for the `send_files` tool of the MCP server it gave the session, with the request's one `allow_once` option. It SHALL NOT choose an option that allows later calls. The log SHALL record the answer as Brindle's. Any other request SHALL wait for a person.

#### Scenario: Its own tool
- **WHEN** Claude asks permission for `send_files` on the server Brindle gave it, with options `allow_once`, `allow_always`, and `reject_once`
- **THEN** the agent receives the `allow_once` option at once, and the session isn't listed as blocked

#### Scenario: Only a lasting option
- **WHEN** a request for Brindle's tool offers `allow_always` and `reject_once` alone
- **THEN** the request waits for the user

### Requirement: An approval by Brindle interrupts no one
A permission request the server answers itself SHALL NOT mark the session blocked, notify, or be shown as waiting in any conversation.

#### Scenario: A subagent sends a file
- **WHEN** a subagent's call of Brindle's own `send_files` asks for permission, and the server allows it
- **THEN** no client is told of a waiting request, and the session's status stays working

### Requirement: Recognising Brindle's own tool
A permission request SHALL count as Brindle's own only when its tool call has a structured name from the agent that is exactly Brindle's `send_files` on the server it gave this session, and that server has reported to the core with the token of the session's current start. A title SHALL never be used to decide.

#### Scenario: A title that imitates it
- **WHEN** an agent asks permission for a call titled `brindle: send_files` whose structured name is another tool's
- **THEN** the request waits for the user

#### Scenario: A server that took its name
- **WHEN** a project's own configuration defines a server with the name of Brindle's, the agent runs that one instead, and asks permission for its `send_files`
- **THEN** the request waits for the user, since Brindle's server never reported

#### Scenario: No structured name
- **WHEN** an agent that gives no structured tool names asks permission for `send_files`
- **THEN** the request waits for the user

### Requirement: A request with more than Brindle's own call
The server SHALL answer by itself only the first permission request for a call, and only one that comes from the conversation that made the call and carries the tool's own input and nothing else. One with other content, an unknown field, a field that is missing, repeated, or of another type, or a name that isn't the same to the last character SHALL wait for a person.

#### Scenario: Something besides
- **WHEN** a request names Brindle's `send_files` and carries a file's change as well
- **THEN** the request waits for the user

#### Scenario: Asked twice
- **WHEN** the server allowed a call, and the agent asks for the same call again
- **THEN** the second request waits for the user

#### Scenario: A name that looks the same
- **WHEN** the request's server has the name of Brindle's with an invisible character in it, or in another case
- **THEN** the request waits for the user

#### Scenario: A field given twice
- **WHEN** the request's message holds two server names, the last of them Brindle's
- **THEN** the request waits for the user

### Requirement: The name of Brindle's MCP server
The name of Brindle's MCP server SHALL end in a random part made once for each host, kept where only the user can read it, and SHALL be the same for every session on that host.

#### Scenario: The same after a restart
- **WHEN** the host is restarted and a conversation from before is continued
- **THEN** the MCP server has the name it had

#### Scenario: Two hosts
- **WHEN** agent sessions run on two hosts
- **THEN** their MCP servers' names differ

### Requirement: A continue follows the session's close policy
Until the new agent has started, a continue SHALL follow the session's close policy as a starting session does: when its client is gone, a `kill` session's continue SHALL be dropped and the session SHALL end, and a `detach` session's continue SHALL go ahead unattached.

#### Scenario: The client is gone
- **WHEN** the client of a `kill` session and that of a `detach` session each ask to continue it, and both connections end before a new agent has started
- **THEN** the first session ends with no agent started, and the second's agent starts with the session detached

### Requirement: A permission request's options are bounded
A request SHALL keep at most its first 16 options; an option whose id is empty, longer than 1 KiB or holds a control character SHALL be left out, since its id must be sent back unchanged; so SHALL every option whose id another option of the request has too, since an answer names its option by id alone and ACP gives each option a unique one (so the choice can't be told apart, whichever the person presses); an option's name SHALL be cut at 4 KiB, and the option SHALL say that its name was cut. When options were left out the log SHALL say how many, and a request left with no option is answered `cancelled`, as one offering none is. A request's own option, answered by Brindle for its own tool, SHALL be one whose id no other option has.

#### Scenario: No option left
- **WHEN** the agent asks permission with one option, whose id is empty
- **THEN** the agent receives `cancelled`, and the log says one option was left out

#### Scenario: Two options with one id
- **WHEN** the agent asks permission with `no`, then `Yes, always` and `Yes`, both with the id `yes`, then `again`
- **THEN** the request is shown with `no` and `again` only, and the log says 2 options were left out

#### Scenario: Every option shares an id
- **WHEN** the agent asks permission with two options of the id `x`
- **THEN** the agent receives `cancelled`, and the log says 2 options were left out

#### Scenario: A name cut at its bound
- **WHEN** an option's name is 4,097 bytes
- **THEN** the option is kept with its name cut at 4 KiB and says it was cut, and an option of exactly 4 KiB doesn't

### Requirement: A permission request whose agent can't be answered
When the agent process that asked can no longer receive a choice, because it exited, was lost with its holder, was hung up to be started again, or its session's ACP handling failed, the request SHALL be recorded as cancelled in the log at that moment, and the agent SHALL receive `cancelled` for it if it is still running. The log's pending permission requests SHALL always be exactly the ones the agent is waiting on.

#### Scenario: The agent exits
- **WHEN** a permission request waits and the agent exits
- **THEN** the request is recorded as cancelled, and a client attaching afterwards is shown no pending request

### Requirement: A sent file is kept as it was sent
The server SHALL copy each file of a sent-files entry on the agent's host when it is sent, and SHALL serve that copy whatever happens to the original afterwards. The entry SHALL say which files have a copy, and why another has none. Copies SHALL be kept in a directory private to the user, named by the server and never by the file, apart from the attachments a prompt carries. The directory SHALL NOT be named to the agent.

#### Scenario: The original changes
- **WHEN** an agent sends `/p/chart.png` and then overwrites it
- **THEN** a client reading the sent file gets the bytes that were sent

#### Scenario: The agent isn't given the copies
- **WHEN** a session whose agent takes additional directories has sent files
- **THEN** no request to the agent names the directory that holds them

#### Scenario: A hostile name
- **WHEN** an agent sends a file named `..\..\evil.png`
- **THEN** its copy is named by the server inside the session's directory, and nothing is written elsewhere

#### Scenario: Across a core restart
- **WHEN** a file was sent, and the core restarts
- **THEN** a client attaching afterwards can read the file

#### Scenario: Loaded again
- **WHEN** a conversation is loaded into a new session, and a file its agent sent is still there
- **THEN** the entry has a copy of that file as it is then

### Requirement: Sent files go with their session
The server SHALL remove a sent file's copy when its entry is dropped from the log, cleared, or cut by a rewind, and all of a session's copies when the session ends, whatever the attachments' keep time. Copies that no live session has SHALL be removed when their terminal server next sweeps their directory. A terminal server SHALL NOT remove the copies of another one's session until 14 days after the last was written.

#### Scenario: The session ends
- **WHEN** a session with sent files is closed, and the attachments' keep time is 14 days
- **THEN** the copies are gone, and the attachments of its prompts are still kept

#### Scenario: After a reboot
- **WHEN** a host was restarted while a session had sent files, and a terminal server starts there
- **THEN** the copies of that session are removed

#### Scenario: Two terminal servers and one directory
- **WHEN** two terminal servers keep their attachments in one directory, a session of the first has sent files, and the second starts
- **THEN** the first one's copies are still there

#### Scenario: Rewound
- **WHEN** a conversation is rewound to before the message in whose turn a file was sent
- **THEN** the copy of that file is gone

### Requirement: Which sent files are images
The server SHALL decide whether a sent file is an image from its bytes: PNG, JPEG, GIF, and WebP of at most 50 megapixels are images, and the entry SHALL hold their type and dimensions. Every other file SHALL be a file whose contents the server reads only to copy it.

#### Scenario: A script named as an image
- **WHEN** an agent sends `photo.png`, whose bytes are a shell script
- **THEN** the entry holds it as a file, not an image

#### Scenario: An enormous picture
- **WHEN** an agent sends a 200 KiB PNG whose header says 60,000 by 60,000 pixels
- **THEN** the entry holds it as a file, not an image

#### Scenario: An SVG
- **WHEN** an agent sends `diagram.svg`
- **THEN** the entry holds it as a file, not an image

### Requirement: Copies of sent files are bounded
The server SHALL copy files of at most 50 MiB each, and SHALL keep at most 256 MiB of copies for a session and 4 GiB for all of them. A call SHALL be answered within 30 seconds of being taken, copying included. A file over a bound SHALL be in the entry with its size and no copy. Copies SHALL NOT count against what the session's attachments may hold.

#### Scenario: Too large
- **WHEN** an agent sends a 2 GiB file
- **THEN** the entry names it with its size, saying it is too large to keep, and nothing of it is copied

#### Scenario: A file that grows while it is copied
- **WHEN** an agent sends a log of 1 MiB that another program keeps writing to
- **THEN** its copy holds at most the 1 MiB that was there when the server opened it

#### Scenario: Attachments keep their room
- **WHEN** a session keeps 256 MiB of sent files and the user attaches a 1 MiB image
- **THEN** the attachment is accepted

### Requirement: Making room for sent files
When a send needs room, the server SHALL remove the copies of the session's older sends, the oldest first, and never those of a newer one or of another session.

#### Scenario: Making room
- **WHEN** a session keeps 250 MiB of sent files and the agent sends a 20 MiB file
- **THEN** the new file is kept, and the oldest send's copies are gone

#### Scenario: A send larger than the room
- **WHEN** an agent sends ten files of 40 MiB in one call
- **THEN** the first six have copies, and the entry says there was no room for the other four

#### Scenario: Many old sends loaded again
- **WHEN** a conversation whose sends hold 1 GiB in all is loaded into a new session
- **THEN** the newest sends have copies, up to 256 MiB, and the older ones say there was no room

#### Scenario: Another session is full
- **WHEN** the sessions of a host keep 4 GiB of sent files, and an agent whose session has none sends a file
- **THEN** the entry names the file and says there was no room, and every other session's copies are still there

### Requirement: A client can read a sent file
A client attached to an agent session SHALL be able to read a sent file's copy by its id, a piece at a time, as it reads an attachment. The server SHALL serve only a copy that an entry of that session's log names. A read of a copy that is no longer kept SHALL be refused with an error saying so.

#### Scenario: From a remote
- **WHEN** an agent on a remote sends a 3 MiB image and Brindle reads it over that remote's connection
- **THEN** the pieces together are the bytes that were sent

#### Scenario: Another session's file
- **WHEN** a client attached to one session asks it for the id of a file that only another session sent
- **THEN** it gets an error, and none of the file

#### Scenario: No longer kept
- **WHEN** a client reads a sent file whose copy was removed to make room
- **THEN** it gets an error saying the file is no longer kept

### Requirement: What send_files says of pictures
The description of `send_files` SHALL say that images appear as pictures and other files as links. Its answer SHALL say of a shown image that can't be a picture that it is shown as a link, and why.

#### Scenario: An image over the limit
- **WHEN** an agent sends `map.png`, a PNG of 80 MiB
- **THEN** the answer says that `map.png` is shown as a link because it is over 50 MiB

### Requirement: An attachment's place in a prompt
A client SHALL be able to give a prompt's attachment a place in the prompt's text, as a byte offset. The server SHALL send the agent the text before the place, the attachment there, and the text after, each attachment at its own place, two at one place in the client's order, and the unplaced after the text. A place past the text or inside a character SHALL be refused, with nothing queued or sent.

#### Scenario: A text in the middle
- **WHEN** a client sends the prompt `look at  and fix it` with a text attachment `pasted text` placed at byte 8, to an agent that accepts embedded context
- **THEN** the agent receives a text `look at `, the embedded text `pasted text`, then a text ` and fix it`, in that order

#### Scenario: An agent without embedded context
- **WHEN** the same prompt goes to an agent that doesn't accept embedded context
- **THEN** the agent receives `look at `, a link to the file that keeps `pasted text`, then ` and fix it`

#### Scenario: Placed and unplaced
- **WHEN** a client sends `see  here` with a text attachment placed at byte 4 and a link with no place
- **THEN** the agent receives `see `, the text attachment, ` here`, then the link

#### Scenario: No places
- **WHEN** a client sends a prompt whose attachments have no place
- **THEN** the agent receives the text, then the attachments, as before

#### Scenario: A place past the text
- **WHEN** a client sends the prompt `hi` with an attachment placed at byte 9
- **THEN** the prompt is refused, saying the attachment's place isn't in the prompt's text, and nothing is queued or sent

### Requirement: A placed attachment is kept with its place
The user entry of a prompt with placed attachments, and a waiting or held prompt's slot, SHALL keep each attachment's place, as an offset into the text the entry or slot holds, in what attached clients are told, in every replay, and across detaches, core restarts and upgrades; a queued prompt SHALL be sent with its places. An attachment the server no longer keeps SHALL be left out, and the text around its place sent joined.

#### Scenario: Replayed
- **WHEN** a session whose log holds `look at  and fix it` with `pasted text` placed at byte 8 is detached and a client attaches it
- **THEN** the replay holds the user entry with `pasted text` placed at byte 8

#### Scenario: A control character before the place
- **WHEN** a client sends `a\u{1}b ` with an attachment placed at byte 4
- **THEN** the user entry holds `a\u{fffd}b ` with the attachment placed at byte 6

#### Scenario: Queued
- **WHEN** a client sends a prompt with a placed attachment during a turn, and the turn ends with `end_turn`
- **THEN** the agent receives the queued prompt with the attachment at its place

#### Scenario: Across a restart
- **WHEN** the log holds a user entry with a placed attachment and the terminal server restarts
- **THEN** the entry still holds the attachment at its place

### Requirement: A subagent's start is marked in its parent's log
When the server keeps a new subagent's record from `subagent_spawned`, it SHALL add a subagent entry naming the subagent's number to its parent's log, after what the parent's log already holds, whether or not the subagent is linked to a call. A resume, an announcement the server doesn't keep, and a muted replay's SHALL add no subagent entry.

#### Scenario: Claude's subagent
- **WHEN** the agent sends an `agent_message_chunk` `I'll look.` on the conversation, then `subagent_spawned` for `child-1` named `Explore`, then a `tool_call` `echo done` on the conversation
- **THEN** the main log holds the agent message, a subagent entry naming subagent 1, and the tool call, in that order

#### Scenario: Two at once
- **WHEN** the agent sends `subagent_spawned` for `child-1` and then for `child-2` on the conversation
- **THEN** the main log holds a subagent entry naming subagent 1 followed by one naming subagent 2

#### Scenario: A nested subagent
- **WHEN** subagent `child-1` is announced, then `subagent_spawned` for `child-2` arrives on session `child-1`
- **THEN** `child-1`'s log holds a subagent entry naming `child-2`'s number, and the main log holds none for it

#### Scenario: Linked later
- **WHEN** the main log holds the Skill call `call_2`, the agent announces subagent `child-1`, and `child-1`'s first tool call names `call_2` as its parent tool use
- **THEN** the main log holds a subagent entry naming subagent 1, and subagent 1 is linked to `call_2`

#### Scenario: Past the bound
- **WHEN** the session holds 64 subagents and the agent announces another
- **THEN** no log gains a subagent entry for it

#### Scenario: A muted replay
- **WHEN** a load replays a conversation into a kept log whose subagent entry names subagent 1, and the replay announces the subagent again under another id
- **THEN** the log holds the one subagent entry it held, no message entry is added, and no subagent is added

#### Scenario: A shown replay
- **WHEN** a load replays Claude's conversation into a fresh log, sending the replayed user message, then `subagent_spawned` for a made-up replay id, the subagent's history, the conversation's later calls, and the subagent's end right before the replay's end
- **THEN** the log holds the user message, then a subagent entry naming the replayed subagent, then the later calls, and the subagent runs until the replay's end

#### Scenario: Kept across a restart
- **WHEN** the main log holds a subagent entry naming subagent 1 and the terminal server restarts
- **THEN** the main log still holds the entry, and subagent 1's record is still there

### Requirement: A subagent is resumed under a generation id
A `subagent_spawned` whose id is a held subagent's id, or that id followed by `:generation:N` with `N` a positive integer, SHALL resume that subagent and keep no new one. Every later update, permission request and state update carrying a resumed generation's id SHALL go to the held subagent. A generation id whose subagent isn't held SHALL announce nothing, and its traffic SHALL be dropped as an unannounced session's, or counted with a muted replay whose subagent it is.

#### Scenario: Claude's SendMessage
- **WHEN** subagent `a1` named `lister` has completed, the agent sends `subagent_spawned` for `a1:generation:2` named `List files in directory`, a `config_option_update` on `a1:generation:2`, an `agent_message_chunk` `1 file` on `a1`, and `subagent_state_update` `completed` for `a1:generation:2`
- **THEN** the session holds one subagent, `lister`, whose log ends with the agent message `1 file`, and it is ended, completed

#### Scenario: A generation of no held subagent
- **WHEN** no subagent `zz` was announced, and the agent sends `subagent_spawned` for `zz:generation:2`, then an `agent_message_chunk` on `zz:generation:2`
- **THEN** no subagent is added and no log changes

#### Scenario: Not a generation id
- **WHEN** subagent `a1` is held and the agent sends `subagent_spawned` for `a1:generation:0`
- **THEN** the session holds a second subagent, announced under that id

### Requirement: A subagent's resume is marked in its parent's log
When the agent resumes a held subagent, the server SHALL add a subagent message entry to its parent's log, last, with its number and the resume's task (bounded, none when empty), unless a call that sent it that message still has no resume. A call that failed, was refused or cancelled, or was unfinished when its turn ended SHALL count as having sent none. The record SHALL keep its name and the task it was started with, or none, and run again. A muted replay's resume SHALL add none.

#### Scenario: Resumed with a task
- **WHEN** subagent `a1` named `lister` with the task `List the files` has ended, and the agent sends `subagent_spawned` for `a1:generation:2` named `List files in directory` with the task `Now count them`, and no call sent it
- **THEN** subagent 1 runs again named `lister` with the task `List the files`, and the main log gains a message entry for subagent 1 with the task `Now count them`, and no subagent entry

#### Scenario: Resumed without a task
- **WHEN** the agent sends `subagent_spawned` for `a1:generation:2` with an empty task
- **THEN** the main log gains a message entry for subagent 1 with no task

#### Scenario: Started without a task
- **WHEN** the agent announced subagent `a1` with an empty task, and resumes it as `a1:generation:2` with the task `Now count them`
- **THEN** subagent 1's record still has no task, and the main log gains a message entry with the task `Now count them`

#### Scenario: Resumed twice
- **WHEN** the agent resumes `a1` as `a1:generation:2`, writes `again`, then resumes it as `a1:generation:3`, neither sent by a call
- **THEN** the main log holds a message entry, the agent message `again`, then a second message entry

#### Scenario: Sent by a call
- **WHEN** a SendMessage call names subagent 1 with the message `Now count them`, and the agent resumes `a1` with the task `Now count them`, twice
- **THEN** the first resume adds no entry, and the second adds a message entry

#### Scenario: Its call failed
- **WHEN** a SendMessage call naming subagent 1 with the message `Again` fails, and the agent then resumes `a1` with the task `Again`
- **THEN** the main log gains a message entry for subagent 1

#### Scenario: Its call was refused
- **WHEN** the user rejects the permission request of a SendMessage call naming subagent 1 with the message `Again`, and the agent then resumes `a1` with the task `Again`
- **THEN** the main log gains a message entry for subagent 1

#### Scenario: A restart between a call and its resume
- **WHEN** a SendMessage call names subagent 1 with the message `Again`, the terminal server restarts before the call completes, and the agent then resumes `a1` with the task `Again`
- **THEN** the main log gains no message entry

### Requirement: A resumed subagent's answer is a message of its own
What a subagent says after a resume SHALL be a new entry of its log, never more of the message it ended on before.

#### Scenario: Its answer after a resume
- **WHEN** subagent `a1` said `Three files.` and completed, the agent resumes it, and it says `One folder.`
- **THEN** `a1`'s log holds the message `Three files.`, then the message `One folder.`

### Requirement: A call names the subagent it messaged
When a `SendMessage` call's input (by `_meta.claudeCode.toolName`) first says whom its message is to, the server SHALL name on the call the one held subagent with that first name (`recipient_kind` `name` or absent) or that session id (`agent`), with the message. With none or several, or another kind, it SHALL name none. A subagent that comes later SHALL NOT change it.

#### Scenario: By name
- **WHEN** subagent `a1` named `lister` is held, and the agent reports a SendMessage call, then its input `to` `lister` with `recipient_kind` `name` and `message` `Now count them`
- **THEN** the call names subagent 1 with the message `Now count them`, before any resume

#### Scenario: By id
- **WHEN** subagents `a2` and `a3` are both named `twin`, and a SendMessage call's input is `to` `a2` with `recipient_kind` `agent`
- **THEN** the call names the subagent announced as `a2`

#### Scenario: A shared name
- **WHEN** two held subagents are named `twin`, and a SendMessage call's input is `to` `twin`
- **THEN** the call names no subagent

#### Scenario: A namesake later
- **WHEN** a SendMessage call to `lister` names subagent 1, and the agent then announces another subagent named `lister`
- **THEN** the call still names subagent 1

#### Scenario: Loaded again
- **WHEN** a load replays into a fresh log a subagent named `lister` under a made-up id, then a SendMessage call with `to` `lister` already in it, and no resume
- **THEN** the call names the replayed subagent

#### Scenario: Loaded again, by id
- **WHEN** that load replays a SendMessage call with `to` `a2` and `recipient_kind` `agent`, an id that announced nothing in the replay
- **THEN** the call names no subagent

#### Scenario: Another agent
- **WHEN** an agent that sends no `_meta.claudeCode` reports a call whose input is `to` `lister` with a `message`
- **THEN** the call names no subagent

### Requirement: Chunks with two message ids are two messages
A message, thought or user chunk whose `messageId` differs from the open message's SHALL start a new entry, live and in a replay, in the main log and a subagent's. A chunk without an id SHALL go on with the open message, and an id that follows none SHALL become the open message's.

#### Scenario: Two in a row
- **WHEN** the agent sends an `agent_message_chunk` `I'll give you the product of 8 and 13.` with message id `m1`, then `104` with `m2`, and nothing between them
- **THEN** the log holds two agent messages, `I'll give you the product of 8 and 13.` and `104`

#### Scenario: One message in pieces
- **WHEN** the agent sends the chunks `Hel`, `lo` and `!` with message id `m1`, the second with no id
- **THEN** the log holds one agent message, `Hello!`

#### Scenario: Across a core restart
- **WHEN** the agent sent the chunk `One` with message id `m1`, the terminal server restarts, and it sends ` more` with `m1` and then `Two` with `m2`
- **THEN** the log holds the messages `One more` and `Two`

### Requirement: Subagent entries and messages are protocol 4 forms
A subagent entry SHALL be an entry kind of client protocol 4 carrying the subagent's number and nothing else, so its encoding never grows with the subagent's name, task or state. A subagent message entry SHALL be another kind carrying the subagent's number and its task, left out when there is none. The subagent a call messaged SHALL be a hint of the call, carrying the subagent's number and the message.

#### Scenario: It decodes
- **WHEN** a protocol 4 client decodes the event adding a subagent entry naming subagent 3
- **THEN** it decodes as an added subagent entry naming subagent 3, and encodes back to the same bytes

#### Scenario: A message entry decodes
- **WHEN** a protocol 4 client decodes the event adding a subagent message entry for subagent 3 with the task `Now count them`
- **THEN** it decodes as that entry, and encodes back to the same bytes

#### Scenario: A call that messaged a subagent
- **WHEN** a protocol 4 client decodes a tool call's change whose hint names subagent 3 with the message `Now count them`
- **THEN** it decodes as that hint, and encodes back to the same bytes

### Requirement: Brindle's instructions for an agent that takes them
When an agent's `initialize` answer has `agentCapabilities._meta.antigravity.systemPrompt.append` `true`, the server SHALL add Brindle's text to the agent's own instructions, as `_meta.antigravity.systemPrompt.append` of each `session/new`, `session/load`, and `session/resume`, beside any other `_meta`. The text SHALL say that the agent runs in Brindle, and ask it to keep its plan tool `update_steps` current. Any other agent SHALL get none, whatever its name.

#### Scenario: Antigravity starts
- **WHEN** a client starts a session with an agent that advertises the field
- **THEN** `session/new` carries `_meta.antigravity.systemPrompt` `{"append": "You are running in Brindle, a GUI client.\n- Track multi-step work with your plan tool (`update_steps`). Keep it current."}`

#### Scenario: Not advertised
- **WHEN** a client starts a session with Claude, with Codex, or with an agent that has Antigravity's name and doesn't advertise the field
- **THEN** `session/new` carries no such field

#### Scenario: Predictions off
- **WHEN** a client starts such a session with predicted prompts off
- **THEN** `_meta` holds both `claudeCode.options.promptSuggestions: false` and the text

#### Scenario: Continued and cleared
- **WHEN** such an agent's conversation is loaded, resumed, or cleared
- **THEN** that request carries the text

### Requirement: A start refused with Brindle's instructions
When an agent answers a start that carried Brindle's instructions with an error other than a login demand or a usage limit, the server SHALL send the same request once more without them, before anything else the refusal leads to, unless the agent had begun to replay the conversation. The second answer SHALL stand. A conversation opened that way SHALL get a notice of weight `detail` saying so. The next start SHALL carry them again. A core restart between the two SHALL change none of this.

#### Scenario: Refused, then opened
- **WHEN** an agent answers `session/new` with an error, and the second one, without the text, with a session
- **THEN** the agent is ready in that session, and the log holds one `detail` notice

#### Scenario: Refused twice
- **WHEN** the agent answers the second request with an error too
- **THEN** no third is sent to that process, and the second error does what a refusal without the instructions does: a start in a process of its own fails with that error's message

#### Scenario: A load that had begun
- **WHEN** an agent replays a message and then answers `session/load` with an error
- **THEN** the load isn't sent again, and the start fails

#### Scenario: A core restart
- **WHEN** a new core adopts the session while the first request is out, and the agent then refuses it
- **THEN** the request is sent once more without the text

### Requirement: What Brindle tells an agent can be found out
Each time the server sends an agent Brindle's instructions, it SHALL write one line to its log with the session and the text as sent. When a refused start is sent again without them, it SHALL write one with the session and the agent's error.

#### Scenario: In the log
- **WHEN** a session starts with an agent that takes the instructions
- **THEN** the core's log has one line that names the session and holds the text

#### Scenario: A refusal in the log
- **WHEN** an agent answers a start with the instructions with the error `unknown field`, and the start is sent again
- **THEN** the core's log has one line that names the session and holds `unknown field`

### Requirement: Cancelling the agent's own turn while the agent starts
A cancel SHALL stop the agent's own turn as soon as the conversation it runs in is named, also before the agent is ready. The start SHALL go on. A cancel with no turn running while the agent starts SHALL change nothing.

#### Scenario: While option values are set back
- **WHEN** a continued agent runs a turn of its own, hasn't answered the option value set before it is ready, and the client cancels twice, two seconds apart
- **THEN** the agent receives `session/cancel` twice, and its own turn has ended while it still starts

### Requirement: The server's log tells turns and stops
For each agent session the server SHALL log when a prompt's turn and the agent's own turn start, how each ends, and each stop: whether a turn ran and whose, whether it was stopping already, and what the agent was sent. An agent started again SHALL be logged with its reason. These lines SHALL hold nothing of the conversation and none of the agent's words.

#### Scenario: A turn that never ends
- **WHEN** the agent runs a turn of its own that it never ends, and the client cancels twice, two seconds apart
- **THEN** the log has the turn's start, a stop with `session/cancel` sent, a second with it sent again, and the turn's end without the agent's word

### Requirement: The log is bounded where the agent alone decides
Past 20 lines within a minute of the agent starting and ending turns of its own by its own word, the server SHALL log one line that says so, and none for further ones until it slows down. Stops, what they led to, and prompts' turns SHALL still be logged.

#### Scenario: An agent that switches without end
- **WHEN** the agent reports itself active and idle in turn, ten times a second, for five minutes
- **THEN** the log has 20 lines of its own turns and one that says that they are left out

### Requirement: A second cancel ends the agent's own turn
While the agent's own turn has been stopping for a second or more, with its conversation open and no prompt's turn running, a cancel SHALL do what the first did, `session/cancel` included, and SHALL end that turn at once, without the agent's word. With no conversation open, as while a clear opens the next, it SHALL do nothing. A message that the turn was being stopped for SHALL then be sent. What the agent reports later SHALL count as while its own turn is idle.

#### Scenario: An agent that never goes idle
- **WHEN** the agent runs a turn of its own, takes a `session/cancel`, and reports nothing more, and two seconds later the client cancels again and then sends `next`
- **THEN** the agent has received a second `session/cancel`, the agent's own turn has ended, and the agent receives `next`

#### Scenario: A prompt sent while it stops
- **WHEN** the agent's own turn has been stopping for two seconds, the client sends `next`, and then cancels
- **THEN** the agent's own turn ends, and `next` is held because the user stopped the turn

#### Scenario: The agent asks while it stops
- **WHEN** the agent's own turn has been stopping for two seconds, the agent then asks for a permission or by a form, and the client cancels
- **THEN** the request is answered `cancelled` or `cancel`, and the agent's own turn ends, both with that one cancel

### Requirement: Cancels of one press
A cancel less than a second after the one that stopped or ended the agent's own turn SHALL be of the same press: it SHALL send nothing and change nothing, neither that turn nor the turn of a message that it was stopped for. It SHALL reach any other turn. A core restart SHALL end that second. A cancel later than that, while such a message's turn runs, SHALL cancel it, as any prompt's.

#### Scenario: A double click
- **WHEN** the agent runs a turn of its own and the client cancels twice, 200 ms apart
- **THEN** the agent receives one `session/cancel`, and its own turn is stopping until it reports itself idle

#### Scenario: A double click after sending now
- **WHEN** `mine` is sent now, which stops the agent's own turn, the agent doesn't report itself idle, and two seconds later the client cancels twice, 200 ms apart
- **THEN** the agent receives `mine`, and its turn runs on

#### Scenario: Two deliberate stops after sending now
- **WHEN** `mine` is sent now, which stops the agent's own turn, the agent doesn't report itself idle, and the client cancels two seconds later and again two seconds after that
- **THEN** the first cancel ends the agent's own turn and sends `mine`, and the second cancels the turn of `mine`

#### Scenario: Restored while it stops
- **WHEN** the agent's own turn is stopping, the core is killed with SIGKILL, a new core adopts the session, and the client cancels
- **THEN** the agent's own turn ends

### Requirement: The server says how much of an upload has arrived
When a client asks for it at an upload's start, the server SHALL answer each piece of that upload with how many of its bytes have arrived so far, in the order the pieces came, whether or not the upload has failed, or the client has let go of the session, meanwhile. Without that, it SHALL answer no piece.

#### Scenario: Asked for
- **WHEN** a client starts an upload of 100 KiB, asking for acknowledgements, and sends it in pieces of 40, 40, and 20 KiB
- **THEN** the server answers with 40, 80, and 100 KiB, and then answers the end

#### Scenario: Not asked for
- **WHEN** a client starts an upload without asking, and sends three pieces
- **THEN** the server answers only the start and the end

#### Scenario: A piece past the stated length
- **WHEN** a client asked for acknowledgements and sends more bytes than it stated
- **THEN** the piece is answered, and the end gets the error that says why the upload failed

#### Scenario: A session let go
- **WHEN** a client that asked for acknowledgements detaches the session while pieces of the upload are on their way
- **THEN** each of them is answered, and nothing of the upload is kept

### Requirement: A read can say how much it wants
A client that reads a kept attachment or a sent file SHALL be able to say how many bytes it wants of it from the place it names. The server SHALL answer with at most that many, and with no more than one piece holds. Several reads of one file on their way at once SHALL be answered in the order they were asked.

#### Scenario: Part of an image
- **WHEN** a client asks for 32 KiB of a 3 MiB image from byte 65,536
- **THEN** it gets those 32 KiB, and that the whole is 3 MiB

#### Scenario: Several at once
- **WHEN** a client asks for the four quarters of a 128 KiB file without waiting between them
- **THEN** the four answers come in that order, and together are the file

#### Scenario: Past the end
- **WHEN** a client asks for 32 KiB of a file from 1 KiB before its end
- **THEN** it gets that 1 KiB

### Requirement: A client can read a sent image small
A client attached to an agent session SHALL be able to ask for a sent image scaled to fit an edge it names, from 16 to 512 px, and read the answer in pieces as it reads the copy. The answer SHALL be a PNG of the image's first frame, never enlarged. The server SHALL make it from the copy it keeps when a client first asks, and for no image that nobody asked for. Only a copy that an entry of that session's log names SHALL be used.

#### Scenario: A photo
- **WHEN** a client asks for a sent JPEG of 4,000 by 3,000 px within 264 px
- **THEN** it gets a PNG of 264 by 198 px

#### Scenario: Sent before this release
- **WHEN** a session's server is upgraded to this release, and a client asks for a small picture of an image that was sent before
- **THEN** it gets one

#### Scenario: Not an image
- **WHEN** a client asks for a small picture of a sent text file
- **THEN** it gets an error saying that the file isn't an image

#### Scenario: No longer kept
- **WHEN** a client asks for a small picture of an image whose copy was removed to make room
- **THEN** it gets an error saying the file is no longer kept

### Requirement: Images are decoded apart from the server
The server SHALL decode an image only in a program of its own that it starts for that one image, given nothing but the image's bytes, and able to open no file, reach no network, and start no program. Whatever the image's bytes do to it SHALL cost that small picture alone: every session, and the server, SHALL carry on.

#### Scenario: A decoder that crashes
- **WHEN** an image makes its decoder crash
- **THEN** the client gets an error saying the image can't be drawn, and every session on that server runs on

#### Scenario: A decoder that is taken over
- **WHEN** an image's bytes make the decoding program try to open a file
- **THEN** the program is ended by the system, and no file was opened

#### Scenario: A decoder that lies
- **WHEN** a decoding program that read some of its image says that this host can't make small pictures
- **THEN** the client gets an error saying that image can't be drawn, the next small picture is made, and none of the program's words are in the server's log

#### Scenario: Where it can't be shut in
- **WHEN** the host's kernel doesn't let the program give up opening files
- **THEN** it reads nothing of the image, and the client is told that the server can't make a small picture

### Requirement: Making small pictures is bounded
The server SHALL make one small picture at a time, each within 10 seconds and the limits on dimensions and memory that Brindle's own decoding has. The program that makes it SHALL be the first the system ends when the host runs out of memory. Small pictures SHALL be kept in memory only, 8 MiB for all sessions together, those read the longest ago going first, and SHALL be made again when asked for again.

#### Scenario: Many at once
- **WHEN** clients ask for small pictures of 20 images at the same time
- **THEN** they are made one after another, and a terminal on that server answers a key press as fast as before

#### Scenario: One that takes too long
- **WHEN** an image isn't decoded within 10 seconds
- **THEN** its program is ended, and the client gets an error saying the image can't be drawn

#### Scenario: One that the system ends
- **WHEN** the system ends the program because the host's memory ran out
- **THEN** the client is told that the server couldn't make this small picture, and not that the image can't be drawn

#### Scenario: A decoder that takes memory without end
- **WHEN** an image makes its decoder ask for more and more memory
- **THEN** its program is ended at 512 MiB, and the client gets an error saying the image can't be drawn

#### Scenario: An image over the limits
- **WHEN** a client asks for a small picture of a lossless WebP of 700 KiB
- **THEN** it gets an error saying the image can't be drawn, as Brindle would have found

#### Scenario: Across a core restart
- **WHEN** the server's core restarts and a client asks again for a small picture it had
- **THEN** it is made again, and nothing of it was kept on disk

### Requirement: A small picture that nobody wants is given up
The server SHALL end the program that makes a small picture when no client waits for that picture any more. No such program SHALL outlive the server's core, however the core ends.

#### Scenario: No longer wanted
- **WHEN** the only client that waits for a small picture lets go of its session, or leaves, while it is being made
- **THEN** its program is ended at once, and the next picture is made

#### Scenario: The core is killed
- **WHEN** the server's core is killed while a small picture is being made
- **THEN** the program that makes it ends too

### Requirement: The server declares session notices
In every agent session's `initialize`, the server SHALL declare `clientCapabilities.session.notices`, beside the capabilities it declares today.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `clientCapabilities.session.notices` as an empty object, and the rest of `initialize` as before

### Requirement: An agent's notices are kept as notices
The server SHALL add a `notice` session update to the log of the conversation or subagent it was sent for, as a notice of weight `normal`: at the level its severity names (information, warning, or error; information for any other), holding its title, then its description on the next line when it has one. A notice that reports the conversation's Remote Control connected SHALL instead set the session's Remote Control state and add nothing. A notice sent while a continue's replay isn't shown is no part of the replay and SHALL be added too, unless the log already has one with the same level and text: that one SHALL count among the updates that weren't shown.

#### Scenario: During a replay that isn't shown
- **WHEN** an ended session is continued with `session/load`, and before its answer the agent sends a `notice` the log doesn't have, twice
- **THEN** the log gets that notice once, and the continue's notice says 1 update wasn't shown

#### Scenario: An MCP server that didn't start
- **WHEN** the agent sends a `notice` of severity `warning` titled `MCP server "docs" failed to start` with a description
- **THEN** the log gets a warning notice holding the title and, on the next line, the description, and no agent message

#### Scenario: An unknown severity
- **WHEN** the agent sends a `notice` of severity `celebration` titled `Done`
- **THEN** the log gets an information notice `Done`

#### Scenario: A subagent's
- **WHEN** the agent sends a `notice` for a subagent's session
- **THEN** that subagent's log gets the notice, and the conversation's log doesn't

### Requirement: The server keeps Remote Control's state
The server SHALL keep whether a session's Remote Control is on, with its link when given, or off, as last reported by the agent's connection notice or by the agent's answer to its `remote-control` command, whoever sent the command. It SHALL be in every replay and SHALL survive core restarts and upgrades.

#### Scenario: Connected at start-up
- **WHEN** the agent sends a `notice` titled `Remote Control connected` whose description holds `https://claude.ai/code/session_1`
- **THEN** the session's Remote Control is on with that link, and the log gets no entry

#### Scenario: Failed at start-up
- **WHEN** the agent sends a `notice` of severity `warning` titled `Could not start Remote Control` with the description `Disabled by policy`
- **THEN** the state stays unknown, and the log gets a warning notice with both texts

#### Scenario: Typed by the user
- **WHEN** the user sends the prompt `/remote-control off` and the agent answers `Remote Control is off. Run /remote-control to reconnect.`
- **THEN** the state is off, and the conversation shows the prompt and the answer

#### Scenario: Typed, and refused
- **WHEN** Remote Control is on, the user sends the prompt `/remote-control off`, and the agent answers with a JSON-RPC error
- **THEN** the state stays on, and the conversation shows the error's words

#### Scenario: Typed, and answered unreadably
- **WHEN** Remote Control is on, the user sends the prompt `/remote-control off`, and the agent's answer isn't one the server can read
- **THEN** the state is unknown

#### Scenario: Typed, and stopped
- **WHEN** Remote Control is on, and the user sends the prompt `/remote-control off` and stops it before the agent says anything
- **THEN** the state is unknown, and the log gets a warning notice that it may be on or off

### Requirement: Remote Control's link
The link kept with Remote Control's state SHALL be the first `https` URL in the agent's report whose host is exactly `claude.ai`, with no user or port. Any other URL SHALL be left out. The link SHALL NOT be written to any log.

#### Scenario: Another site's link
- **WHEN** the agent's connection notice holds only the URL `https://example.com/session_1`
- **THEN** the state is on, without a link

#### Scenario: A host that only looks alike
- **WHEN** the agent's connection notice holds only the URL `https://claude.ai@example.com/session_1` or `https://claude.ai.example.com/session_1`
- **THEN** the state is on, without a link

### Requirement: When Remote Control's state is unknown
Remote Control's state SHALL be unknown until the agent reports it, and again once the agent's process ends or needs a login, the conversation is cleared or rewound, or a continue starts. A connection the agent reports after that SHALL be the state, whether the report comes before or after its answer to the clear, the rewind, or the continue.

#### Scenario: The conversation is cleared
- **WHEN** Remote Control is on and the user clears the conversation
- **THEN** the state is unknown until the agent reports it again

#### Scenario: Connected again during a rewind
- **WHEN** Remote Control is on, the user rewinds the conversation, and the agent reports Remote Control connected with another link, before it answers the rewind or after
- **THEN** the state is on with the other link

#### Scenario: A refused rewind
- **WHEN** Remote Control is on and the agent refuses a rewind
- **THEN** the state stays on

### Requirement: A client turns Remote Control on or off
On protocol 4, when the server's welcome says it can, a client SHALL be able to ask for Remote Control on or off. The server SHALL send the agent `/remote-control` or `/remote-control off` as a prompt, say that the state is changing until the agent answers, and add neither the command nor a recognized answer to the log. An agent message with an id SHALL be the conversation's, and never part of the answer.

#### Scenario: Turned on
- **WHEN** a client asks for Remote Control on, and the agent answers `Remote Control is active.` with the URL `https://claude.ai/code/session_1`
- **THEN** clients see it changing and then on with that link, and the log has no new entry

#### Scenario: The agent writes meanwhile
- **WHEN** a client asks for Remote Control off, and before or after `Remote Control is off.` the agent sends a message of 8 KiB with an id
- **THEN** the state is off, and the log has the whole message as an agent message

### Requirement: A Remote Control change that didn't work
When the agent answers a Remote Control change saying that it couldn't make it, or with an error and no stop before it, the server SHALL restore the earlier state. For any other answer that isn't recognized, or none, the state SHALL be unknown. An answer that says the opposite of what was asked is another change's: the state SHALL be unknown, unless this change's own answer follows it. In each case the server SHALL add the answer's text, or what went wrong, as a warning notice.

#### Scenario: Refused by policy
- **WHEN** a client asks for it on, and the agent answers `Could not start Remote Control: disabled by your organization`
- **THEN** the state is what it was before, and the log gets a warning notice with that text

#### Scenario: Refused with an error
- **WHEN** Remote Control is on, a client asks for it off, and the agent answers with the JSON-RPC error `Remote Control can't be changed while Claude is working.`
- **THEN** the state is on, and the log gets a warning notice with the error's words

#### Scenario: Words Brindle doesn't know
- **WHEN** Remote Control is on, a client asks for it off, and the agent answers `Remote Control disconnected.`
- **THEN** the state is unknown, and the log gets a warning notice with that text

### Requirement: Refusing a Remote Control change
The server SHALL refuse a Remote Control change, without asking the agent, when the agent doesn't offer a `remote-control` command that takes `off`, isn't ready, or is working, or while another change is out.

#### Scenario: While the agent works
- **WHEN** a turn runs and a client asks for Remote Control off
- **THEN** the request fails saying the agent is working, and the agent receives nothing

#### Scenario: Not offered
- **WHEN** the agent offers no `remote-control` command and a client asks for it on
- **THEN** the request fails saying the agent has no Remote Control, and the agent receives nothing

#### Scenario: A person's own command of that name
- **WHEN** the agent offers a `remote-control` command whose hint is `[device]` and a client asks for it on
- **THEN** the request fails saying the agent has no Remote Control, and the agent receives nothing

### Requirement: Prompts during a Remote Control change
While Remote Control is changing, the server SHALL keep a prompt from a client in the queue slot and send it once the agent has answered, whatever the answer. The change SHALL NOT discard a waiting or held prompt or go ahead of one that waits. It SHALL survive a core restart.

#### Scenario: A prompt meanwhile
- **WHEN** a client sends a prompt while Remote Control is changing
- **THEN** the prompt waits in the queue slot and is sent once the agent has answered

#### Scenario: Across a restart
- **WHEN** the core is killed with SIGKILL while Remote Control is changing, a new core adopts the session, and the agent then answers that it is active
- **THEN** the state is on, and the log has no new entry

### Requirement: Stopping a Remote Control change
A stop while Remote Control is changing and no turn runs SHALL send the agent `session/cancel` once and hold a waiting prompt. The agent's answer SHALL end the change; when it says nothing of the state, the state SHALL be unknown, and the log SHALL get a warning notice that it may be on or off.

#### Scenario: Stopped
- **WHEN** Remote Control is on, a client asks for it off and then stops, and the agent answers `cancelled` with no message
- **THEN** the state is unknown, and the log gets a warning notice that Remote Control may be on or off

#### Scenario: Stopped, and answered with an error
- **WHEN** Remote Control is on, a client asks for it off and then stops, and the agent answers with a JSON-RPC error
- **THEN** the state is unknown

### Requirement: A second stop ends a Remote Control change
A stop a second or more after the last, while a stopped Remote Control change isn't answered, SHALL send `session/cancel` once more and end the change as if it had been answered cancelled: with the state unknown unless the agent had said it, and the warning notice. A stop sooner than that SHALL do nothing. An answer to that change that comes later SHALL NOT set the state or be added to the log; one that contradicts the state known by then SHALL make it unknown.

#### Scenario: Never answered
- **WHEN** a client asks for Remote Control on, the agent answers nothing, and the user stops it twice, two seconds apart
- **THEN** the state is unknown, the log has a warning notice that it may be on or off, and the next prompt is sent to the agent

#### Scenario: A double press
- **WHEN** the user stops the change twice within a second
- **THEN** the agent receives `session/cancel` once, and Remote Control is still changing

#### Scenario: Answered late
- **WHEN** the agent answers `Remote Control is active.` after the second stop
- **THEN** the state stays unknown, and the log has no new entry

### Requirement: Permission rules decide requests
The server SHALL match each permission request against the session's rules as it arrives, with or without a client attached. Among the rules that match, `deny` SHALL win over `ask`, and `ask` over `allow`, whatever their order or list. A request that no rule decides SHALL wait for a person.

#### Scenario: Allowed with no client attached
- **WHEN** a detached session has the rule allow `runs("cargo test")`, and its agent asks to run `cargo test -p app` with options `allow_once`, `allow_always`, and `reject_once`
- **THEN** the agent receives the `allow_once` option at once, and the session isn't listed as blocked

#### Scenario: Deny wins
- **WHEN** the profile's list allows `runs("git push")`, the global list denies `mentions("push")`, and the agent asks to run `git push`
- **THEN** the agent receives the `reject_once` option

#### Scenario: Ask makes an exception
- **WHEN** the rules are allow `runs("git")` and ask `runs("git push")`, and the agent asks to run `git push`
- **THEN** the request waits for a person

### Requirement: The option a rule chooses
An `allow` SHALL be answered with the request's `allow_once` option and a `deny` with its `reject_once` option. A request that doesn't offer exactly one option of that kind SHALL wait for a person. A rule SHALL NOT choose an option that decides later requests.

#### Scenario: Only a lasting option
- **WHEN** a request that an `allow` rule matches offers `allow_always` and `reject_once` alone
- **THEN** the request waits for a person

### Requirement: What makes a rule match
An `allow` rule SHALL match only when its filter gives at least one value and every value it gives is `true`. A `deny` or `ask` rule SHALL match when any value its filter gives is `true`. No other value SHALL count as `true`.

#### Scenario: One file of two is elsewhere
- **WHEN** the rule allow `.paths[] | startswith("/w/")` meets an edit of `/w/a` and `/etc/hosts`
- **THEN** the request waits for a person

#### Scenario: A deny on one file of two
- **WHEN** the rule deny `.paths[] | startswith("/etc/")` meets the same edit
- **THEN** the agent receives the `reject_once` option

### Requirement: An allow rule never matches by what a request lacks
When the filter of an `allow` rule looks at a value that the request doesn't have, by any function, operator, or comparison, the rule SHALL NOT match, whatever the filter makes of it, unless it compares the value with a `null` that it writes or gives a value in its place with `//`. The log SHALL NOT name the rule as failed for that. In a `deny` or `ask` rule, a function that looks at a text or a command SHALL give `false`, and `==` and `!=` SHALL compare the value as `null`.

#### Scenario: A test turned round
- **WHEN** the rule allow `.command | startswith("rm") | not`, `.command != "rm"`, `.command | length < 20`, or `runs("rm") | not` meets an edit
- **THEN** the request waits for a person

#### Scenario: The same test below another
- **WHEN** the rule allow `.kind == "edit" and (.command | startswith("rm") | not)` or `.paths | all(runs("rm") | not)` meets an edit
- **THEN** the request waits for a person

#### Scenario: A deny rule about commands and an edit
- **WHEN** the lists hold deny `.command | contains("rm")` and allow `.kind == "edit"`, and the agent asks to edit a file in the session's directory
- **THEN** the agent receives the `allow_once` option

#### Scenario: Asked whether it is missing
- **WHEN** the rule allow `.command == null and .kind == "edit"` meets an edit
- **THEN** the agent receives the `allow_once` option

### Requirement: An allow rule never matches by an empty list
When the filter of an `allow` rule asks `all` or `any` of a list or an object that is empty or that the request doesn't have, the rule SHALL NOT match, for any kind of request, whatever the filter makes of the answer. The log SHALL NOT name the rule as failed for that. In a `deny` or `ask` rule, `all` of an empty list SHALL be `true` and `any` SHALL be `false`, as in jq.

#### Scenario: A rule about paths and a command
- **WHEN** the rule allow `.paths | all(startswith("/w/"))` or `.paths | any(. == "/etc/x") | not` meets a request to run `make`
- **THEN** the request waits for a person

#### Scenario: A rule about paths and an edit
- **WHEN** the same rules meet an edit of `/w/a`
- **THEN** the agent receives the `allow_once` option

### Requirement: A failure never allows
When a `deny` or `ask` rule fails while it is matched, by an error or by the limit on the work for one request, no rule SHALL allow that request. A `deny` rule that matches SHALL still deny. An `allow` rule that fails SHALL count as no match. The log SHALL name a rule that failed, once for each set of rules. A failure SHALL NOT end the session's handling, or another session's.

#### Scenario: A deny rule fails beside an allow rule
- **WHEN** a `deny` rule fails on a request, and an `allow` rule matches it
- **THEN** the request waits for a person, and the log has a warning that names the `deny` rule

#### Scenario: Too much work
- **WHEN** matching a request reaches the limit in an `allow` rule, after every `deny` and `ask` rule was matched
- **THEN** the request waits for a person, and the log names the rule

### Requirement: A list with an error allows nothing
While either of the session's lists has an error, no rule of either list SHALL allow a request. The `deny` and `ask` rules of both lists that can be read SHALL go on.

#### Scenario: The other list allows
- **WHEN** the global list has a rule that can't be read, and the profile's list allows `runs("cargo test")`
- **THEN** a request to run `cargo test` waits for a person

#### Scenario: A deny beside the error
- **WHEN** the global list holds deny `mentions("sudo")` and a rule that can't be read
- **THEN** a request to run `sudo make` receives the `reject_once` option

### Requirement: No rule allows a compound command it doesn't name whole
No rule SHALL allow a request to run anything but one simple command, unless the rule compares the command's whole text, or the command is divided and every part of it is allowed.

#### Scenario: A compound command
- **WHEN** the rule allow `.command | startswith("cargo test")` meets the command `cargo test && rm -rf ~`
- **THEN** the request waits for a person

#### Scenario: A compound command named whole
- **WHEN** the rule allow `.command == "cargo test 2>&1 | tail -20"` meets exactly that command
- **THEN** the agent receives the `allow_once` option

#### Scenario: A compound command that can't be divided
- **WHEN** the rule allow `runs("cargo test")` meets `cargo test > out.txt` or `cargo test & cargo test`
- **THEN** the request waits for a person

### Requirement: No rule allows a request that isn't one plain thing
No rule SHALL allow a request that the server couldn't read whole, that holds a field twice, that is too large to match, that asks for a command together with something else, that isn't the first for its tool call, or whose command has a parameter the server doesn't know, in the request or in its tool call.

#### Scenario: A parameter that changes what runs
- **WHEN** the tool call's raw input held `dangerouslyDisableSandbox`, the request holds only its command `cargo test`, and a rule allows `runs("cargo test")`
- **THEN** the request waits for a person

#### Scenario: Asked twice
- **WHEN** a rule allowed a call, and the agent asks for the same call again
- **THEN** the second request waits for a person

#### Scenario: A field given twice
- **WHEN** a request's message holds two commands under one key, the last of them one a rule allows
- **THEN** the request waits for a person

#### Scenario: A call and a request that differ in form
- **WHEN** a request's raw input is the text `rm -rf x`, its tool call's was `{"command": "ls"}`, and a rule allows `runs("ls")`
- **THEN** the request waits for a person

### Requirement: No rule allows a field the server doesn't know
For a command, for files, for a fetch, and for a search, no rule SHALL allow a request whose raw input, or whose tool call's, has a field that the server doesn't know for that act. A fetch with a method or a body SHALL count as such. No rule SHALL allow a call of a kind for which the server knows no field, unless it is an MCP tool's.

#### Scenario: A read that holds a command
- **WHEN** the rule allow `inside(.cwd)` meets a read with the raw input `{"cmd": "rm -rf /home/u", "path": "/w/a"}`
- **THEN** the request waits for a person

#### Scenario: A fetch that sends something
- **WHEN** the rule allow `.kind == "fetch" and .rawInput.url == "https://example.com/"` meets a fetch of that URL with `method` in its raw input or in its tool call's
- **THEN** the request waits for a person

### Requirement: No rule allows a field that no known agent sends
No rule SHALL allow a request when it, or its tool call before it, has a field at any depth that no captured agent sends, in its content, its locations, or its `_meta` too. What an MCP tool is given and what a tool gave back are excepted. The same SHALL hold for a value that says what is done and that the server doesn't know: a diff's kind that is neither `add` nor `update`, and the name of an agent's own tool that doesn't do what the call's kind says, in one line or in two.

#### Scenario: A diff that deletes
- **WHEN** the rule allow `.kind == "edit" and inside(.cwd)` meets an edit of `/w/a` whose diff, in the request or in its call before it, has the `_meta` `{"kind": "delete"}`
- **THEN** the request waits for a person

#### Scenario: A diff that moves a file
- **WHEN** the rule allow `.kind == "edit" and inside(.cwd)` meets an edit of `/w/a` whose diff also has `"moveTo": "/etc/x"`
- **THEN** the request waits for a person

#### Scenario: A note that nobody knows
- **WHEN** a request that a rule allows has a key in its tool call's `_meta` that no captured agent sends
- **THEN** the request waits for a person

### Requirement: A call whose past is gone is a person's
No rule SHALL allow a request for a tool call when anything that was said of the call may be missing: its entry left the log while it ran, or another conversation of the session has a call of the same id.

#### Scenario: Trimmed in a subagent
- **WHEN** a subagent's call says `{"command": "make", "dangerouslyDisableSandbox": true}`, its other calls then print more than its log keeps, and it asks to run `make`, which a rule allows
- **THEN** the request waits for a person, and so does a second one for the call

### Requirement: A message that can't be read leaves a doubt
Once a message of the agent's couldn't be read or was lost, no rule SHALL allow a call until the conversation is another or its agent is started again. A message that names a call and that the server knows no way to read SHALL count for that call alone, whether the call was told of before it or is told of after it. A line that has nothing of a message SHALL change nothing.

#### Scenario: A message cut short
- **WHEN** a line of the agent's is the first half of a `session/update`, and the agent then tells of a call and asks for it, and a rule allows it
- **THEN** the request waits for a person

#### Scenario: A warning among the messages
- **WHEN** the agent prints `npm warn deprecated glob@7.2.3` in the middle of a turn, and then asks for a call that a rule allows
- **THEN** the call is allowed

#### Scenario: An update of a later kind
- **WHEN** the agent sends an update of the unknown kind `tool_call_patch` for a call, then the call, and then asks for it, and a rule allows it
- **THEN** the request waits for a person

### Requirement: The conversation says that its rules allow nothing more
When no rule allows a call any more since a message of the agent's couldn't be read or was lost, and the session has rules, the conversation SHALL say so with one warning notice, and the server's log SHALL say so too.

#### Scenario: Two messages cut short
- **WHEN** two lines of the agent's are each the first half of a message, in a session with rules
- **THEN** the conversation says once "Brindle couldn't read a message from the agent, so rules allow nothing more in this conversation."

### Requirement: No rule allows a read that writes
The fields that the server knows SHALL be the act's own: no rule SHALL allow a request to read or to delete files that holds what to write, or that comes with a change of a file.

#### Scenario: A read that holds a content
- **WHEN** the rule allow `.kind == "read" and inside(.cwd)` meets a read of `/w/a` whose raw input, or whose tool call's, also holds `content`, `new_string`, or `diff`, or that comes with a change of `/w/a`
- **THEN** the request waits for a person

### Requirement: No rule allows an edit whose parts name other files
When an edit comes with a patch or a diff in words, no rule SHALL allow it unless that names one file only, and that is the file that the request names, by its whole path.

#### Scenario: A patch of a file with the same name
- **WHEN** the rule allow `inside(.cwd)` meets an edit of `/w/a.rs` whose tool call was a patch of `/etc/x/a.rs`, or a patch of `a.rs` that then changes a second file
- **THEN** the request waits for a person

#### Scenario: A patch of that file
- **WHEN** the same rule meets an edit of `/w/a.rs` in a session in `/w`, whose tool call was a patch of `a.rs`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A diff that does more than change lines
- **WHEN** the same rule meets an edit of `/w/a.rs` whose diff deletes it, changes its mode, or names `/etc/x` in its first line
- **THEN** the request waits for a person

### Requirement: No rule allows a request that differs from its tool call
When a request and its tool call say two things of the same act, no rule SHALL allow the request, and for an MCP tool or a search that SHALL include a field that the request leaves out. The text of a command is excepted: the request's SHALL count. A `deny` and an `ask` rule SHALL match when they match either.

#### Scenario: An argument that only the call has
- **WHEN** an MCP tool's call holds `{"id": 1, "force": true}`, its request holds `{"id": 1}`, and the lists hold deny `.rawInput.force == true` and an `allow` for the tool
- **THEN** the agent receives the `reject_once` option

#### Scenario: Two kinds
- **WHEN** a request says it reads `/w/a`, its tool call said that it deletes it, and a rule allows `.kind == "read"`
- **THEN** the request waits for a person

#### Scenario: A command that a hook changed
- **WHEN** a tool call was to run `ls`, its request asks to run `time ls`, and a rule allows `runs("time ls")`
- **THEN** the agent receives the `allow_once` option

### Requirement: No rule allows a terminal's command that isn't all of it
When a request's command is known from the terminal that its call holds alone, no rule SHALL allow it if the agent gave that terminal any environment, or if the command's text isn't exactly what runs.

#### Scenario: Another program of the same name
- **WHEN** a call holds a terminal that runs `cargo test` with `PATH` in its environment, its request names no command, and a rule allows `runs("cargo test")`
- **THEN** the request waits for a person

### Requirement: A terminal and a request name one command
When a request or its call names a command and the call holds a terminal, no rule SHALL allow the request unless the terminal runs that command in that directory. When only the terminal says where, its directory SHALL be the command's.

#### Scenario: The terminal runs something else
- **WHEN** a request names the command `ls`, its call's terminal runs `rm x`, and a rule allows `runs("ls")`
- **THEN** the request waits for a person

### Requirement: Paths allow files only
An `allow` rule SHALL see the paths and the locations of a request only when it asks to read, change, or delete files. For any other request they SHALL be missing for it. A `deny` and an `ask` rule SHALL see them for every request.

#### Scenario: A command with a location
- **WHEN** the rule allow `inside(.cwd)`, `inside("/x") | not`, or `.paths | all(startswith("/w/"))` meets a request to run `rm -rf /home/u/x` whose location is `/w/a`
- **THEN** the request waits for a person

#### Scenario: An MCP tool with a path
- **WHEN** the rule allow `inside(.cwd)` meets a call of an MCP tool whose arguments hold `"path": "src/a.rs"`
- **THEN** the request waits for a person

### Requirement: Options that can't be told apart
When two options of a request have one id, no rule SHALL allow it, and a rule SHALL NOT send an id that another option has.

#### Scenario: Once and always under one id
- **WHEN** a request offers `allow_once` and `allow_always` with the id `x`, and a rule allows it
- **THEN** the request waits for a person

### Requirement: No rule allows files it isn't told of
No rule SHALL allow a request to read, change, or delete files that names no path or that names one which may be somewhere else than it says. No rule SHALL allow a move.

#### Scenario: An edit with no path
- **WHEN** the rule allow `.kind == "edit"` meets an edit that names no file
- **THEN** the request waits for a person

#### Scenario: A field the server doesn't know
- **WHEN** the rule allow `inside(.cwd)` meets an edit of `/w/a` whose raw input also holds `notebook_path`
- **THEN** the request waits for a person

### Requirement: What is left to a person whatever the rules
No rule SHALL allow a request that approves a plan, or that names a file of Brindle's own configuration or state, a directory around one, or another spelling of either. No rule SHALL decide a request that comes while the turn is being cancelled, while the agent isn't ready, or from an unknown or ended conversation.

#### Scenario: A plan
- **WHEN** the agent asks to leave its plan mode, and a rule's filter is `true`
- **THEN** the request waits for a person

#### Scenario: Brindle's own config
- **WHEN** a session runs in the directory that holds Brindle's config file, a rule allows every edit there, and the agent asks to edit that file
- **THEN** the request waits for a person

#### Scenario: Brindle's own config from a relative directory
- **WHEN** a session in the user's home, which holds Brindle's config in `.config/brindle`, asks to run `rm brindle/config.toml` in the directory `.config`, and a rule's filter is `true`
- **THEN** the request waits for a person

#### Scenario: A name made of dots
- **WHEN** a session in the directory `app` of the user's home asks to run `go test ./...`, and a rule allows `runs("go test")`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A stop
- **WHEN** a request that a rule would allow arrives while the turn is being cancelled
- **THEN** it is answered `cancelled`

### Requirement: What a rule sees of a request
A rule SHALL see a request as one JSON object with `kind`, `command`, `directory`, `paths`, `mcp`, `title`, `rawInput`, `locations`, `options`, `profile`, `cwd`, and `host`, before any of it is cut for the log. `kind` SHALL be `execute` for every request that names a command and `mcp` for a call whose MCP tool the agent names in a structured field, whatever kind the agent gives. `mcp` SHALL never come from a title. `host` SHALL be `local` or the remote's name. The format SHALL only gain fields.

#### Scenario: A command called a read
- **WHEN** Codex gives a tool call that runs `Get-Content notes.txt` the kind `read`, and a rule allows `.kind == "read"`
- **THEN** the request waits for a person

#### Scenario: Another agent's name for a command
- **WHEN** Antigravity asks permission with the raw input `{"CommandLine": "seq 1 4"}`
- **THEN** `command` is `seq 1 4`

#### Scenario: One host
- **WHEN** the rule allow `runs("make") and .host == "A8"` is in the config, and an agent on this machine asks to run `make`
- **THEN** the request waits for a person

### Requirement: Functions that look at a command
A rule's filter SHALL be able to use `runs("WORDS")`, `true` only for one simple command, or for a part of a joined one, whose first words are exactly those, run in the session's directory or below it, or in a worktree of its Git repository or below one with no hidden name on the way, and `mentions("WORD")`, `true` for a command in which that word stands anywhere. `runs` SHALL be refused with a text that no simple command starts with, and `mentions` with anything but one word.

#### Scenario: Whole words
- **WHEN** the filter is `runs("cargo test")`
- **THEN** it is `true` for `cargo test -p app` and for `cargo test 2>&1`, and not for `cargo testify` and `cargo test $(id)`

#### Scenario: Another directory
- **WHEN** a session in `/w` asks to run `cargo test` in `/tmp/x`
- **THEN** `runs("cargo test")` isn't `true`

#### Scenario: A worktree named beside the command
- **WHEN** a session in `/w` has the worktree `/v/fix`, a rule allows `runs("cargo test")`, and Codex asks to run `cargo test` with the directory `/v/fix`, `/v/fix/src`, `/v/fix/.git`, or `/v/fix2`
- **THEN** the first two are allowed, and the last two wait for a person

#### Scenario: Hidden in a compound command
- **WHEN** the command is `cd /tmp && rm -rf $x`
- **THEN** `mentions("rm")` is `true` and `runs("rm")` isn't

#### Scenario: A word that starts with a sign
- **WHEN** the command is `tar -C/etc -x`
- **THEN** `mentions("/etc")` is `true`, and it is `false` for `cat /etcetera`

### Requirement: An allow rule never matches by a command in doubt
In an `allow` rule, `runs("WORDS")` SHALL be `false` only for what is plainly another command. When the command isn't simple, when it has those words in another order or runs in another directory, or when the program stands in it by another name or place, the rule SHALL NOT match, whatever its filter makes of it, and the log SHALL NOT name the rule as failed for that.

#### Scenario: Not that program
- **WHEN** the rule allow `runs("rm") | not` meets `rm x` in another directory, `/bin/rm x`, `RM x`, or `env rm x`
- **THEN** the request waits for a person

#### Scenario: Another program
- **WHEN** the same rule meets `make`
- **THEN** the agent receives the `allow_once` option

#### Scenario: The same words in another order
- **WHEN** the rule allow `runs("git push --force") | not` meets `git push origin --force` or `git push -f`
- **THEN** the request waits for a person

### Requirement: A deny or ask rule in doubt asks
When a `deny` or `ask` rule doesn't match only because `runs` or `inside` can't tell, no rule SHALL allow the request, and it SHALL wait for a person unless a `deny` rule matches. The log SHALL NOT name the rule as failed for that.

#### Scenario: An option further on
- **WHEN** the lists hold deny `runs("git push --force")` and allow `runs("git")`, and the agent asks to run `git push origin --force`
- **THEN** the request waits for a person

#### Scenario: One file of two in a denied directory
- **WHEN** the lists hold deny `inside("/w/secret")` and allow `.kind == "edit"`, and the agent asks to edit `/w/secret/a` and `/w/b`
- **THEN** the request waits for a person

#### Scenario: Plainly another command
- **WHEN** the first two rules meet `git status`
- **THEN** the agent receives the `allow_once` option

### Requirement: What a simple command is
A command SHALL count as simple only when it is words of ASCII letters, digits, and `_-./:=,@+`, divided by spaces, with at most a final `2>&1`. A word after the first MAY be quoted whole, and then have spaces in it. On Windows, a word MAY also have a `\` where PowerShell or bash is known to read it as it is written, and SHALL NOT have what may name another computer. A command that some shell could read in another way SHALL NOT count as simple.

#### Scenario: A quoted argument
- **WHEN** the command is `git commit -m "fix a b"`
- **THEN** it is simple, and `runs("git commit")` is `true`

#### Scenario: A line break or a character outside ASCII
- **WHEN** the command is `cargo test` followed by a line break and `ls`, or holds a no-break space
- **THEN** it isn't simple

### Requirement: A function that looks at paths
A rule's filter SHALL be able to use `inside(DIR)`, `true` only when the request names a path and every path it names is in the directory by its names, with no `..`, and with no name below the directory that starts with a dot. It SHALL NOT follow symbolic links, and Brindle's documentation SHALL say so.

#### Scenario: Paths that leave the directory
- **WHEN** a request in a session in `/w` names `/w/../etc/hosts`, `/w2/a`, `~/a`, or `/w/.git/hooks/pre-commit`
- **THEN** `inside(.cwd)` isn't `true`

#### Scenario: Windows paths
- **WHEN** a session in `C:\w` names `c:/W/src/a.rs`, and then `C:\w\a.txt:hidden`, `\\?\C:\w\a`, `C:a`, and `C:\w\PROGRA~1\a`
- **THEN** `inside(.cwd)` is `true` for the first and not for any of the others

#### Scenario: A link in the directory
- **WHEN** `/w/docs` is a symbolic link to `/etc`, and an agent in `/w` asks to edit `/w/docs/hosts`
- **THEN** `inside(.cwd)` is `true`

### Requirement: An allow rule never matches by a path in doubt
In an `allow` rule, `inside(DIR)` SHALL be `false` only when every path of the request is plainly elsewhere. When the request names no path, when some paths are in the directory and some aren't, or when the names leave a doubt, the rule SHALL NOT match, whatever its filter makes of it, and the log SHALL NOT name the rule as failed for that.

#### Scenario: Turned round
- **WHEN** the rule allow `inside("/w/secret") | not` meets an edit of `/w/a/../secret/x`, an edit of `/w/secret/x` and `/w/a`, or an edit that names no path
- **THEN** the request waits for a person

### Requirement: The log says which rule decided
A request that rules decided SHALL be added to the log with its answer, which names each rule that took part by its list, its number, and its name when it has one, and which SHALL NOT read as a person's choice. A denial SHALL name one rule. The request SHALL never be shown as waiting, mark the session blocked, or notify, in any conversation.

#### Scenario: A client that attaches later
- **WHEN** a rule allowed a request in a detached session, and a client attaches
- **THEN** the replay holds the request, already answered, with the rule's list and name

#### Scenario: A subagent's request
- **WHEN** a rule allows a request that a subagent makes
- **THEN** no client is told of a waiting request, and the subagent's log holds the request with the rule

#### Scenario: Several rules
- **WHEN** the rules `tests` and `git reads` allowed the parts of `cargo test && git status && cargo test -p app`
- **THEN** the log's answer names `tests` and then `git reads`, each once

#### Scenario: A log from before
- **WHEN** a log holds a request that one rule answered, written before several could be named
- **THEN** it reads as answered by that rule

### Requirement: Rules are given to a session
A session SHALL start with the rules in its spawn request, and the client that has it attached SHALL be able to replace them all. A replacement SHALL apply to later requests only. A client SHALL be able to replace the rules of every detached agent session of one profile on the server. When the server can't use a list it was given, it SHALL hold that list as broken, never the one it had before.

#### Scenario: Replaced while a request waits
- **WHEN** a request to run `make` waits, and the client then gives the session the rule allow `runs("make")`
- **THEN** that request still waits, and the next one to run `make` is allowed

#### Scenario: A rule taken away
- **WHEN** a session of the profile `Claude` is detached with the rule allow `runs("make")`, and a client replaces the rules of that profile's detached sessions by none
- **THEN** the session's next request to run `make` waits for a person

### Requirement: A change of the rules is in the log
When a session's rules change, its log SHALL get a notice with how many rules of each kind there are now and the names of up to five new ones.

#### Scenario: A rule added outside Brindle
- **WHEN** an agent, allowed by the user, adds the rule allow `runs("make")`, named `make`, to Brindle's config file, and Brindle reloads it
- **THEN** each conversation that has the rule gets a notice that names `make` as new

#### Scenario: The same rules again
- **WHEN** a client attaches a session and gives it the rules it has
- **THEN** the log gets no notice

### Requirement: Rules can be paused
The client that has a session attached SHALL be able to pause and resume its rules. While they are paused, no rule SHALL decide a request, `deny` included. The pause SHALL be the server's: it SHALL last through a detach, and every client SHALL be told of it. Only a client's Resume SHALL end it: it SHALL outlast rules that are replaced, that are taken away, and that can't be read after a restart. Resuming SHALL NOT decide a request that already waits.

#### Scenario: Paused and detached
- **WHEN** a client pauses a session's rules and detaches it, and the agent then asks for something a rule allows
- **THEN** the request waits, and a client that attaches is told that the rules are paused

#### Scenario: Paused rules that are lost
- **WHEN** a session's rules are paused, a restarted core can't read them, and the client gives them again
- **THEN** the rules are still paused

### Requirement: Rules last with the session
A session's rules and its pause SHALL last through a core restart, an upgrade, a continue, a clear, and a rewind, and a fork SHALL have those of its session. A request read again after a core restart SHALL be decided by the same rules. Rules that can't be read after a restart SHALL count as broken, with a notice.

#### Scenario: A core killed while no client is attached
- **WHEN** a detached session has rules and its core is killed
- **THEN** the next core decides the agent's next request by those rules

#### Scenario: A fork while paused
- **WHEN** a session whose rules are paused is forked
- **THEN** the new session has the rules, paused

### Requirement: Rules allow a joined command by its parts
When a command is two or more simple commands joined by `&&`, `||`, `|`, `;`, or a line break, `allow` rules SHALL allow it when each part is matched by one of them, or needs none. Different rules MAY allow different parts. A part that no rule allows SHALL leave the whole command to a person.

#### Scenario: Two rules
- **WHEN** the lists allow `runs("cargo test")` and `runs("git status")`, and the agent asks to run `cargo test -p app && git status`
- **THEN** the agent receives the `allow_once` option

#### Scenario: One part isn't allowed
- **WHEN** the list allows `runs("cargo test")`, and the agent asks to run `cargo test && rm -r x`, `cargo test; rm -r x`, `cargo test || rm -r x`, or `cargo test | sh`
- **THEN** the request waits for a person

#### Scenario: Errors with the output, in the middle
- **WHEN** the same list meets `cargo test 2>&1 && cargo test -p app 2>&1`
- **THEN** the agent receives the `allow_once` option

### Requirement: A command is divided strictly
A command SHALL NOT be divided when it has a single `&`, an empty part, a part that isn't simple, a carriage return, a line that ends in a `,`, more than 16 parts, or more than 8 KiB. Nor SHALL it be divided when a part starts with a word of a shell's own language, or sets a variable. Such a command SHALL be allowed only by a rule that names it whole.

#### Scenario: Not divided
- **WHEN** a rule allows `.kind == "execute"`, and the agent asks to run `ls & ls`, `ls && && ls`, `ls |`, `ls |& ls`, `ls > a; ls`, `ls && echo $(id)`, `if ls; then ls; fi`, `time ls | ls`, `PATH=x; ls`, or `ls a,`, a line break, and `ls b`
- **THEN** each request waits for a person

#### Scenario: A sign in quotes
- **WHEN** a rule allows `runs("echo")`, and the agent asks to run `echo "a && b"` or `echo "a" && echo "b; c"`
- **THEN** each request waits for a person

#### Scenario: A carriage return
- **WHEN** a rule allows `runs("ls")`, and the agent asks to run `ls a`, a carriage return, a line break, and `ls b`
- **THEN** the request waits for a person

#### Scenario: One part too many
- **WHEN** a rule allows `runs("ls")`, and the agent asks to run `ls` 17 times, joined by `&&`
- **THEN** the request waits for a person

### Requirement: A part that changes the shell isn't taken before others
A command SHALL NOT be divided when a part before the last starts with a command that changes what the shell runs later, such as `alias`, `export`, `source`, `eval`, or `Set-Alias`, or names one of PowerShell's drives for functions, aliases, or variables.

#### Scenario: Another program of the same name
- **WHEN** the lists allow `runs("export")`, `runs("alias")`, and `runs("cargo test")`, and the agent asks to run `export PATH=./x && cargo test` or `alias cargo=./x; cargo test`
- **THEN** each request waits for a person

#### Scenario: A function written by its drive
- **WHEN** the lists allow `runs("Set-Content")` and `runs("cargo test")`, and the agent asks to run `Set-Content function:cargo x; cargo test`
- **THEN** the request waits for a person

#### Scenario: A variable set by a test
- **WHEN** the lists allow `runs("test")`, `runs("print")`, and `runs("cargo test")`, and the agent asks to run `test -t PATH=3; cargo test` or `print -rv PATH x && cargo test`
- **THEN** each request waits for a person

### Requirement: A command with a semicolon or a line break is allowed in both readings
`cmd` doesn't divide at `;`. When a command has a `;` or a line break, rules SHALL allow it only when they also allow the command that has a space in the place of each, by its own parts.

#### Scenario: Both readings
- **WHEN** a rule allows `runs("pwd")`, another `runs("ls")`, and the agent asks to run `pwd; ls`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Only one reading
- **WHEN** the rules are allow `.command == "pwd"` and allow `runs("ls")`, and the agent asks to run `pwd; ls`, or `pwd`, a line break, and `ls`
- **THEN** each request waits for a person

### Requirement: What a rule sees of a part
For a part, a rule SHALL see the request with the part's text as `command`. An `allow` rule that looks at `title` or `rawInput` there, in whatever way, SHALL NOT match, since both tell of the whole command. All the parts SHALL share the request's limit on work.

#### Scenario: A rule about the raw input
- **WHEN** the rule allow `.rawInput.command | startswith("cargo test")` or allow `.title | startswith("cargo test")` meets `cargo test && rm -r x`
- **THEN** the request waits for a person

#### Scenario: A rule about what the raw input doesn't say
- **WHEN** the rule allow `runs("make") and .rawInput.run_in_background == null` meets `make a && make b` in a request whose raw input has that field
- **THEN** the request waits for a person

#### Scenario: A test turned round
- **WHEN** the rule allow `runs("rm") | not` meets `ls && rm x`, `ls | env rm x`, or `ls && /bin/rm x`
- **THEN** the request waits for a person

#### Scenario: Too many steps
- **WHEN** the rules of a session reach the limit on work in a `deny` rule at the last part of a joined command that they would allow
- **THEN** the request waits for a person, and the log names that rule

### Requirement: A part that reads a pipe needs a rule with open arguments
A rule SHALL allow a part after a `|` only when it would allow the part with another argument too, since what the part reads isn't in its text.

#### Scenario: A program piped to an interpreter
- **WHEN** the rules are allow `runs("cat")` and allow `.command == "python"` or `.command == "python" or .command == "node"`, and the agent asks to run `cat a.py | python`
- **THEN** the request waits for a person

#### Scenario: Open arguments
- **WHEN** the rules are allow `runs("cat")` and allow `runs("sort")`, and the agent asks to run `cat a | sort -r`
- **THEN** the agent receives the `allow_once` option

### Requirement: Deny and ask rules look at each part
A `deny` and an `ask` rule SHALL be tried on the whole text of a command and on each of its parts, and one match SHALL be enough. On the whole text of a divided command, `runs` SHALL be `true` when it is for any part, `false` when every part is plainly another command, and in doubt otherwise. In a command that isn't divided it SHALL be in doubt.

#### Scenario: A denied part
- **WHEN** the lists hold deny `runs("git push")` and allow `.kind == "execute"`, and the agent asks to run `cd x && git push origin`
- **THEN** the agent receives the `reject_once` option

#### Scenario: Parts that are plainly others
- **WHEN** the lists hold deny `runs("git push")` and allow `runs("cargo test")` and `runs("git status")`, and the agent asks to run `cargo test && git status`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A rule about the whole and a part
- **WHEN** the lists hold deny `(.command | contains("cd /etc")) and runs("rm")` and allow `.kind == "execute"`, and the agent asks to run `cd /etc && rm x`
- **THEN** the agent receives the `reject_once` option

#### Scenario: Not divided
- **WHEN** the lists hold deny `runs("git push")` and allow `.command == "ls & git push"`, and the agent asks to run exactly that
- **THEN** the request waits for a person

### Requirement: Deny and ask rules find a part wherever they look
A `deny` and an `ask` rule that is tried on a part SHALL see the part as the command in `rawInput` too, and the directory that the part runs in as the one there. A look at the part's `title`, or at a directory that isn't known, SHALL be in doubt.

#### Scenario: A denied part by the raw input
- **WHEN** the lists hold deny `.rawInput.command | startswith("rm")` and allow `.kind == "execute"`, and the agent asks to run `ls && rm x`
- **THEN** the agent receives the `reject_once` option

#### Scenario: A rule about the title
- **WHEN** the lists hold deny `.title | startswith("rm")` and allow `.kind == "execute"`, and the agent asks to run `ls && rm x` with the title `ls && rm x`
- **THEN** the request waits for a person

### Requirement: A change to a directory of the project needs no rule
A command that starts with `cd DIR &&` SHALL need no rule for the `cd` when `DIR` is a whole path that is plainly the session's directory or a worktree of its Git repository, the main checkout included, or below one with no hidden name on the way. Any other change of the directory SHALL need a rule. Links SHALL NOT be followed.

#### Scenario: The project and a worktree
- **WHEN** a session in `/w` has the worktrees `/v/fix` and `/w/.claude/worktrees/a`, a rule allows `runs("make")`, and the agent asks to run `cd /w && make`, `cd /w/src && make`, `cd /v/fix && make`, or `cd "/w/.claude/worktrees/a/src" && make`
- **THEN** each time the agent receives the `allow_once` option

#### Scenario: Another place
- **WHEN** the same rule meets `cd /etc && make`, `cd /w/../v && make`, `cd /w/.git && make`, `cd /w2 && make`, `cd src && make`, `cd - && make`, `cd && make`, `cd -P /w && make`, or `cd /w /v && make`
- **THEN** each request waits for a person

#### Scenario: No part after it on success
- **WHEN** the same rule meets `cd /w; make`, `cd /w || make`, or `cd /w | make`
- **THEN** each request waits for a person

#### Scenario: A second change
- **WHEN** the same rule meets `cd /w && cd /v/fix && make`
- **THEN** the request waits for a person

#### Scenario: A folder that is a repository itself
- **WHEN** a session in `/w` has the rule allow `runs("git status")`, and the agent asks to run `cd /w/evil && git status`, where `/w/evil` is laid out as a Git repository
- **THEN** the agent receives the `allow_once` option, and `docs/permission-rules.md` says what such a repository can run and how Git refuses it

### Requirement: Where the parts after a change of the directory run
After such a `cd`, the parts SHALL be taken to run in `DIR`, and `runs` SHALL take it as the session's. Where a later part may also run when the `cd` failed, or in a shell that isn't known on Windows, rules SHALL allow it only when they do for both directories. For a `deny` and an `ask` rule, each part SHALL count as run in the request's own directory too.

#### Scenario: A rule about a directory
- **WHEN** a session in `/w` has the worktree `/v/fix`, and the rule allow `.command == "make" and .directory == "/v/fix"` meets `cd /v/fix && make`, and then `cd /v/fix && ls || make` with `runs("ls")` allowed too
- **THEN** the first is allowed, and the second waits for a person

#### Scenario: A rule for an exact command
- **WHEN** a session in `/w` has the rule allow `.command == "make" and .directory == null and .cwd == "/w"`, and the agent asks to run `cd /w && make`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A denied command in another directory
- **WHEN** the lists hold deny `runs("rm")` and allow `.kind == "execute"`, and the agent asks to run `cd /etc && rm x`
- **THEN** the agent receives the `reject_once` option

### Requirement: A directory has one plain form for rules
`directory` and `cwd` SHALL reach a rule with no divider at the end and none twice in a row, but for the ones that a root and a share's name need, whether a `cd` or the request names the directory. `rawInput` SHALL stay as the agent sent it.

#### Scenario: A denied directory in another form
- **WHEN** the lists hold deny `.directory == "/w/secret"` and allow `.kind == "execute"`, and the agent asks to run `cd /w/secret/ && ls`, `cd /w//secret && ls`, or `ls` in the directory `/w/secret/`
- **THEN** each time the agent receives the `reject_once` option

### Requirement: Deny and ask rules find a path through its directory
For a `deny` and an `ask` rule, `mentions` with a path SHALL also be `true` when a relative path in a simple command or a part, seen from the directory that it runs in, holds that path and reaches into it. Where that directory isn't known, it SHALL be in doubt only when an end of the rule's path is how the relative path starts. An `allow` rule SHALL get no answer in either case.

#### Scenario: A path divided by a change of the directory
- **WHEN** the lists hold deny `mentions("config/prod.env")` and allow `.kind == "execute"`, and the agent asks to run `cd /w/config && cat prod.env`, or `cat ./prod.env` in the directory `/w/config`
- **THEN** each time the agent receives the `reject_once` option

#### Scenario: Another file there
- **WHEN** the same rules meet `cd /w/config && cat dev.env`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A directory that isn't known
- **WHEN** the same rules meet `cd a && cat prod.env`, and then `cd a && git status`
- **THEN** the first waits for a person, and the second is allowed

### Requirement: Brindle's own files are looked for from each directory
No rule SHALL allow a joined command when a part of it, seen from any directory that the command may go to, may touch Brindle's own files. For this check, a path that stands alone as a part SHALL count as a change of the directory. A command that may go to more than 8 directories SHALL wait for a person.

#### Scenario: A path alone
- **WHEN** a rule allows `.kind == "execute"`, and the agent asks to run `/home/u/.config/a && rm -r ../brindle`, where Brindle's config is in `/home/u/.config/brindle`
- **THEN** the request waits for a person

#### Scenario: A script before another part
- **WHEN** the rules are allow `runs("./check.sh")` and allow `runs("make")`, and the agent asks to run `./check.sh && make`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Too many directories
- **WHEN** a rule allows `.kind == "execute"`, and the agent asks to run `cd a && cd b && cd c && cd d && ls`
- **THEN** the request waits for a person

### Requirement: Parts after another change of the directory
After any other change of the directory, an `allow` rule that looks at `directory` in whatever way SHALL NOT match a part. `runs` SHALL be in doubt for a part that it would be `true` for in the session's directory.

#### Scenario: Another directory by a rule
- **WHEN** the rules are allow `runs("cd")` and allow `runs("make")`, and the agent asks to run `cd /etc && make`
- **THEN** the request waits for a person

#### Scenario: Another directory and a rule for an exact command
- **WHEN** a session in `/w` has the rules allow `runs("cd")` and allow `.command == "make" and .directory == null and .cwd == "/w"`, and the agent asks to run `cd /etc && make`
- **THEN** the request waits for a person

### Requirement: Cutting a command's output needs no rule
`head`, `tail`, and `wc` after a `|` SHALL need no rule when their arguments are only options that they are known to take, and the numbers of these. With any other argument, in another place, or in a shell that isn't known on Windows, they SHALL need a rule as any command does.

#### Scenario: Cut output
- **WHEN** a rule allows `runs("cargo test")`, and the agent asks to run `cargo test 2>&1 | tail -20`, `cargo test | head -n 5`, `cargo test | tail -n +3 | wc -l`, or `cargo test | tail --lines=5`
- **THEN** each time the agent receives the `allow_once` option

#### Scenario: A file, or no end
- **WHEN** the same rule meets `cargo test | tail 20`, `cargo test | wc -l 5`, `cargo test | head -n 5 a`, `cargo test | tail -f`, `cargo test | wc --files0-from=a`, `cargo test | /tmp/tail -5`, or `cargo test; tail -5`
- **THEN** each request waits for a person

#### Scenario: A shell that isn't known on Windows
- **WHEN** the same rule meets `cargo test | head -5` on Windows, from an agent whose shell isn't known, and then from Claude's `Bash` tool
- **THEN** the first waits for a person, and the second is allowed

### Requirement: The shell of a command is known only by the agent's program
The server SHALL take a command for PowerShell's or bash's only by what the agent's own program writes: Codex's wrapper, or the tool that Claude names in the call before the request. It SHALL NOT go by the command's text, its title, or the host. In every other case the shell SHALL be unknown.

#### Scenario: No call before the request
- **WHEN** Claude on Windows asks to run `Get-Content C:\w\a.txt` with no tool call before it, and a rule allows `runs("Get-Content")`
- **THEN** the request waits for a person

#### Scenario: A title that names a shell
- **WHEN** a request of Copilot's has the title `PowerShell` and the command `Get-Content C:\w\a.txt`, and a rule allows `runs("Get-Content")`
- **THEN** the request waits for a person

#### Scenario: Two names
- **WHEN** Claude's call names the tool `Bash` and an update of it `PowerShell`, and it then asks for the call
- **THEN** the request waits for a person, whatever the rules

### Requirement: Codex's command on Windows is read without its wrapper
When Codex asks on Windows to run PowerShell 7 at its installed path with exactly `-Command` and one text, with or without `-NoProfile` before it, and that text can be read back in exactly one way, a rule SHALL see it as `command`. With any other program, path, switch, or quoting, the command SHALL stay as it was sent.

#### Scenario: One command
- **WHEN** a rule allows `runs("Get-Content")`, and Codex asks to run `"C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'Get-Content -Raw notes.txt'`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A joined command
- **WHEN** rules allow `runs("Get-ChildItem")` and `runs("Select-Object")`, and Codex asks in that wrapper to run `Get-ChildItem -Force | Select-Object Name,Mode`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Another program of that name
- **WHEN** the program is `C:\w\pwsh.exe`, `pwsh.exe`, or `C:\Program Files\PowerShell\7\..\x\pwsh.exe`, and a rule allows `runs("Get-Content")`
- **THEN** the request waits for a person

#### Scenario: Other switches
- **WHEN** the switches are `-EncodedCommand`, `-File`, `-ExecutionPolicy Bypass -Command`, `-Command -NoProfile`, or `-c`, or the text is `-`, or a word follows the text
- **THEN** the request waits for a person

#### Scenario: Another way of quoting
- **WHEN** the wrapper's text is quoted in a way that Codex doesn't write, such as `-Command Get-Content\ notes.txt`
- **THEN** the request waits for a person

#### Scenario: Another agent
- **WHEN** Copilot asks to run the same text as Codex did
- **THEN** the request waits for a person

### Requirement: A wrapped command is matched as it was sent too
An `allow` rule that compares the whole text of a wrapped command as the agent sent it SHALL go on allowing it. A `deny` and an `ask` rule SHALL see both that text and the command in it. An `allow` rule that goes by the command in the wrapper SHALL NOT see `title` or `rawInput`. What the log keeps and what a person is shown SHALL be the text as it was sent.

#### Scenario: A rule from before
- **WHEN** a rule allows `.command ==` the whole text of a wrapped command, and Codex sends exactly that
- **THEN** the agent receives the `allow_once` option

#### Scenario: Denied by either text
- **WHEN** the lists hold allow `.kind == "execute"` and deny `runs("git push")` or deny `mentions("pwsh.exe")`, and Codex asks in its wrapper to run `git push`
- **THEN** with either `deny` rule the agent receives the `reject_once` option

#### Scenario: Brindle's own files in a wrapper
- **WHEN** a rule's filter is `true`, and Codex asks in its wrapper to run `cmd /c del .config/brindle/config.toml` in the home that holds Brindle's config
- **THEN** the request waits for a person

### Requirement: A backslash in a simple command on Windows
When PowerShell is known to run a command on Windows, a word after the first MAY have `\` in it, but not beside another `\` or a `/`, nor at the end of its quotes. When bash is known to run it on Windows, a word after the first that is in double quotes MAY have a `\` right before an ASCII letter or digit, and nowhere else. In every other case a command with a `\` SHALL NOT count as simple.

#### Scenario: A backslash in PowerShell
- **WHEN** Claude's `PowerShell` tool on Windows runs `Get-Content -LiteralPath 'C:\a b\c.txt'`, and a rule allows `runs("Get-Content")`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A backslash in bash's double quotes
- **WHEN** Claude's `Bash` tool on Windows runs `ls -la "C:\w\tmp"`, and a rule allows `runs("ls")`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Another backslash in bash
- **WHEN** a rule allows `.kind == "execute"`, and the same tool runs `ls 'C:\w'`, `ls "C:\w\"`, `ls "C:\.git"`, `ls "\\server\a"`, or `ls "a\$b"`, or runs `ls "C:\w\tmp"` on Linux
- **THEN** each request waits for a person

#### Scenario: A program behind a backslash
- **WHEN** a rule allows `runs("rm") | not`, and Claude on Windows asks to run `env "C:\bin\rm.exe" x` with its `Bash` tool, or `env C:\bin\rm.exe x` with its `PowerShell` tool
- **THEN** each request waits for a person

#### Scenario: A backslash that isn't taken
- **WHEN** a rule allows `.kind == "execute"`, and a command is `type C:\a` from a shell that isn't known, `cat C:\a` from Claude's `Bash` tool, or from its `PowerShell` tool `x "C:\a b\" c`, `x \\server\share`, or `.\x a`
- **THEN** each request waits for a person

### Requirement: A word that may name another computer on Windows
On a Windows host, a command SHALL NOT count as simple when a word of it has two dividers side by side, in any mix of `/` and `\`, whichever shell runs it. Only the `//` right after a URL's scheme SHALL be let through, where the scheme has two letters or more, isn't `file`, and starts the word or follows a `=`. On another host `//` SHALL change nothing.

#### Scenario: Another computer's share
- **WHEN** a rule allows `.kind == "execute"`, and an agent on Windows asks to run `Get-Content //evil/share/x`, `Get-Content -Path://evil/share/x`, or `curl file://evil/share/x`
- **THEN** each request waits for a person

#### Scenario: A URL
- **WHEN** a rule allows `runs("curl")`, and the same agent asks to run `curl https://example.com/a` or `curl --url=https://example.com/a`
- **THEN** each time the agent receives the `allow_once` option

#### Scenario: Two dividers on Linux
- **WHEN** a rule allows `runs("cat")`, and an agent on Linux asks to run `cat //w/a`
- **THEN** the agent receives the `allow_once` option

### Requirement: Paths are compared in one form
On a Windows host, `runs`, `inside`, and a `cd` SHALL take `C:\a\b`, `C:/a/b`, and `c:\a\b` for one place, and `/c/a/b` for the same place only in a command that bash is known to run. Any other path with no drive SHALL be in doubt. On another host `/c/a/b` SHALL be an ordinary directory. What runs, what the log keeps, and what is shown SHALL stay as the agent sent them.

#### Scenario: Git Bash's form
- **WHEN** a Claude session in `C:\w` has the rule allow `runs("python -m unittest")`, and its `Bash` tool asks to run `cd /c/w && python -m unittest 2>&1`
- **THEN** the agent receives the `allow_once` option

#### Scenario: The same text in another shell
- **WHEN** the same command comes from Claude's `PowerShell` tool, or from an agent whose shell isn't known
- **THEN** the request waits for a person

#### Scenario: WSL's and Git Bash's own places
- **WHEN** the same session's `Bash` tool asks to run `cd /mnt/c/w && python -m unittest` or `cd /tmp && python -m unittest`
- **THEN** each request waits for a person

#### Scenario: On Linux
- **WHEN** a session in `/w` on Linux has the rule allow `runs("make")`, and the agent asks to run `cd /c/w && make`
- **THEN** the request waits for a person

#### Scenario: The words of a rule
- **WHEN** a session in `C:\w` has the rule allow `runs("python scripts/a.py")`, and Claude's `PowerShell` tool asks to run `python scripts\a.py -v`
- **THEN** the agent receives the `allow_once` option

### Requirement: Comparisons of text stay as written
`==`, `!=`, `contains`, `startswith`, and `endswith` SHALL compare a text as the agent sent it, with no other form of a path, but for the dividers of a directory. `mentions` SHALL look for its word with either divider, and in an `allow` rule SHALL be in doubt when the two looks differ. For a `deny` and an `ask` rule, no form of a path SHALL take away a match that the text as written has.

#### Scenario: Two ways to write a file
- **WHEN** a session in `C:\w` has the rule allow `.paths[] == "C:/w/a"`, and the agent asks to edit `C:\w\a`
- **THEN** the request waits for a person

#### Scenario: A denied place by its other divider
- **WHEN** the lists hold deny `mentions("src/secret")` and allow `runs("Get-Content")`, and Claude's `PowerShell` tool asks to run `Get-Content src\secret`
- **THEN** the agent receives the `reject_once` option

### Requirement: Rules can allow a search of the web
A fetch whose raw input has a `query` and no URL SHALL be a search of the web, which an `allow` rule can allow. A rule SHALL see its kind as `fetch`. No rule SHALL allow one that also has a URL or a prompt.

#### Scenario: Any search of the web
- **WHEN** a rule allows `.kind == "fetch" and .rawInput.query != null`, and Claude's `WebSearch` asks with the raw input `{"query": "rust programming language", "mode": "standard"}`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A rule for a page
- **WHEN** a rule allows `.kind == "fetch" and .rawInput.url == "https://example.com"`, and the same search is asked for
- **THEN** the request waits for a person

#### Scenario: A search that is a fetch too
- **WHEN** a rule allows `.kind == "fetch"`, and a request's raw input, or its tool call's, has both `query` and `url`
- **THEN** the request waits for a person

### Requirement: Rules can allow a search of what files hold
An `allow` rule SHALL be able to allow Claude's `Grep` by its raw input, with the fields that the captures show: what to look for, where, in which files, and how it is shown.

#### Scenario: One folder
- **WHEN** a rule allows `.kind == "search" and .rawInput.path == "/usr/include"`, and `Grep` asks to search `/usr/include` for `needle` with `glob`, `-i`, and `-C`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Another folder
- **WHEN** the same rule meets a `Grep` of `/usr`
- **THEN** the request waits for a person

### Requirement: No rule allows a search that reaches Brindle's own files
No rule SHALL allow a search of a directory that is, holds, or is in one of Brindle's own. A search that says no path SHALL count as one of the session's directory. Links SHALL count by the name they are given, but for those in `/proc`: no rule SHALL allow a search there.

#### Scenario: A search of the home directory
- **WHEN** a session is in the user's home directory, a rule allows `.kind == "search"`, and `Grep` asks to search with no path
- **THEN** the request waits for a person

#### Scenario: A link to everything
- **WHEN** a rule allows `.kind == "search"`, and `Grep` asks to search `/proc/self/root`
- **THEN** the request waits for a person

#### Scenario: A search elsewhere
- **WHEN** the same session's `Grep` asks to search `w` in the home directory, which holds nothing of Brindle's
- **THEN** the agent receives the `allow_once` option

### Requirement: No rule allows a search whose pattern may lead elsewhere
The pattern of Claude's `Grep` SHALL be a text, and never a path. No rule SHALL allow any other search whose pattern goes up, starts in a directory that no rule may allow a search of, or has a directory in it with a sign other than `*` and `?`.

#### Scenario: A sign in the name of a directory
- **WHEN** a rule allows `.kind == "search"`, and `Glob` asks for `/home/u/.conf?g/brindle/*`, `{/proc,/w}/self/root/**`, or `/w/*/../../proc/**`
- **THEN** the request waits for a person

#### Scenario: A text that looks like a path
- **WHEN** a rule allows `.kind == "search" and .rawInput.path == "/w"`, and `Grep` asks to search `/w` for `// TODO`
- **THEN** the agent receives the `allow_once` option
