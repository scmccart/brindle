# Spec Delta

## MODIFIED Requirements

### Requirement: An agent that exits
When an agent exits, its zone SHALL stay open and say that the agent exited, with its exit status and the end of its standard error, and the prompt input SHALL be unavailable, unless the agent had already failed for its ACP version (see "An agent that doesn't speak ACP version 1"). When the session can be continued the zone SHALL offer to continue it (see "Continuing a conversation"). The zone SHALL close only when the user closes it, and SHALL NOT be recorded for session restore.

#### Scenario: Agent crashes
- **WHEN** an agent writes `fatal: no model` to its standard error and exits with status 1
- **THEN** its zone stays open, saying the agent exited with status 1 and showing `fatal: no model`

#### Scenario: Agent crashes with a conversation to continue
- **WHEN** an agent that offered `session/resume` and had a ready ACP session exits with status 1
- **THEN** its zone says the agent exited with status 1, and shows a Continue session button where the prompt input's reason is

#### Scenario: Agent lost with its holder
- **WHEN** the holder running an agent that offered `session/load` is killed
- **THEN** the zone says the agent was lost with its terminal server's holder, and offers to continue the session

### Requirement: Continuing a conversation
A zone whose agent exited or was lost with a session it can continue SHALL show a Continue session button, and the `agent_continue` action (Continue This Session) SHALL do the same. Either SHALL start the zone's agent profile's command again with its current arguments and environment on the same session, or in a new session when the server lost it, and the zone SHALL say the agent is starting until it is ready. Nothing SHALL be continued without the user asking.

#### Scenario: Continue after a crash
- **WHEN** an agent zone's agent exited after one turn, and the user presses Continue session
- **THEN** the zone says the agent is starting, then shows the earlier turn, and the prompt input takes a prompt that reaches the agent

#### Scenario: From the palette
- **WHEN** an agent zone's agent exited and the user runs Continue This Session from the palette
- **THEN** the session is continued as from the button

#### Scenario: Never on its own
- **WHEN** an agent zone's agent exits and a minute passes
- **THEN** the agent hasn't been started again

#### Scenario: Replay not shown
- **WHEN** a zone is continued with an agent that offers only `session/load`
- **THEN** the chat shows the earlier turns once, then a notice that the session continued and the agent's replay wasn't shown

#### Scenario: Continued in a new session
- **WHEN** a zone says its session was lost, and the user continues the session
- **THEN** the zone shows the session in a new agent session, as the agent replayed it, after a notice that it continues an earlier session

### Requirement: A conversation that can't be continued
A zone whose agent ended SHALL NOT offer to continue when the agent offered neither `session/load` nor `session/resume`, when it never gave an ACP session, or when the zone's agent profile no longer exists; the prompt input's reason SHALL say which. A continue that the agent refuses SHALL leave the zone showing that the agent can't be used, with the agent's message.

#### Scenario: Agent without load or resume
- **WHEN** an agent that offered neither `session/load` nor `session/resume` exits
- **THEN** the zone has no Continue session button, and the reason says the agent can't continue sessions

#### Scenario: Profile deleted
- **WHEN** an agent zone's agent exited and its profile has since been removed from the config
- **THEN** the zone has no Continue session button, and the reason names the missing profile

#### Scenario: Agent refuses
- **WHEN** the user continues a zone and the agent answers `session/resume` with an error `no such session`
- **THEN** the zone says the agent can't be used, shows `no such session`, and keeps the earlier session

### Requirement: An agent started again gets a new start's environment
An agent started again in its session, after a terminal login or by Continue session, SHALL run with the environment that a new zone's start of the same profile on the same endpoint gets, as `remote-connections` and this capability define it.

#### Scenario: Remote restart after a terminal login
- **WHEN** an agent profile on SSH host `A8` offers a `terminal` login, the user runs it in the login zone, and it exits with status 0
- **THEN** the agent started again has the same `HOME`, `PATH` and login variables as the first agent had, and the zone takes prompts

#### Scenario: Local continue
- **WHEN** a local agent profile sets `env = { MODEL = "small" }`, its agent exited, and the user presses Continue session
- **THEN** the agent started again runs with `MODEL=small` and Brindle's own environment without the variables Brindle sets only for terminals, as a new zone's agent does

### Requirement: Opening a tool call row
A pointer press on the line of a tool call that has a detail SHALL open its sheet, and a press on another call's line while it is open SHALL show that call instead. A sheet SHALL stay on its call while the call changes. The line SHALL add no keyboard stop. A zone that starts a new session (a continue in a new session, New session, or a listed session taken in a stopped zone) SHALL close a tool call's sheet it shows.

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
- **WHEN** a tool call's sheet is open in a stopped zone and the user starts a new session in it
- **THEN** the sheet closes

### Requirement: The conversations palette
`Agent Sessions…`, in an agent zone, SHALL open a palette listing the earlier sessions of that zone's agent profile in that zone's directory. `Continue Agent Session…`, in any pane, SHALL do the same for an agent profile: the config's one agent profile, or one chosen first from a list when it has several. The palette's title SHALL name the profile and the directory.

#### Scenario: Listed from an agent zone
- **WHEN** an agent zone of profile `Claude` in `~/src/brindle` runs Agent Sessions…, and the agent lists `Fix the upload test` and `Add paging`
- **THEN** the palette is titled with `Claude` and `~/src/brindle`, and lists both

#### Scenario: From a shell
- **WHEN** a shell in `~/src/brindle` has focus, the config has one agent profile `Claude`, and the user runs Continue Agent Session…
- **THEN** the palette lists `Claude`'s sessions in `~/src/brindle`

#### Scenario: Several agent profiles
- **WHEN** the config has agent profiles `Claude` and `Codex` and the user runs Continue Agent Session… from a shell
- **THEN** a list asks which, and choosing `Codex` lists `Codex`'s sessions

### Requirement: Conversation rows
Each row of the sessions palette SHALL show the session's title, or that it is untitled with the start of its id, and when it was last active when the agent says, in the order the agent lists them. When the agent has more than it listed, a last row SHALL ask for more, and SHALL add them below those shown. When it has none, the palette SHALL say that there is no earlier session in the directory.

#### Scenario: Title and time
- **WHEN** the agent lists `Fix the upload test`, last active two hours ago
- **THEN** its row shows that title and `2 hours ago`

#### Scenario: Untitled
- **WHEN** the agent lists a session with no title
- **THEN** its row reads `Untitled` followed by the start of its id

#### Scenario: More conversations
- **WHEN** the agent has more sessions than one page, and the user chooses the last row, `More…`
- **THEN** the next page's sessions are added below those shown

#### Scenario: None
- **WHEN** the agent has no session in that directory
- **THEN** the palette says there is no earlier session in that directory

### Requirement: Which agent lists
A list for a profile SHALL be answered by a zone of that profile on that host whose agent is ready in the directory wanted, when the window has one. Otherwise Brindle SHALL start that profile's agent to list, the palette saying that it is starting, and SHALL end it when the palette closes without a choice. An agent that can't be started, needs a login, or can't list SHALL be said in the palette, with nothing listed.

#### Scenario: A running agent answers
- **WHEN** an agent zone's agent is ready and the user runs Agent Sessions… there
- **THEN** the list comes from that agent, and no other agent is started

#### Scenario: Started to list
- **WHEN** no agent of profile `Claude` runs and the user runs Continue Agent Session… from a shell
- **THEN** the palette says `Claude` is starting, and then lists its sessions

#### Scenario: Closed without a choice
- **WHEN** that palette is closed with escape
- **THEN** the agent started to list is ended, and no agent session is left for it

#### Scenario: An agent that can't list
- **WHEN** the profile's agent doesn't offer a list of sessions
- **THEN** the palette says the agent can't list sessions

#### Scenario: A login is needed
- **WHEN** the agent started to list needs a login
- **THEN** the palette says so and that opening the profile lets the user log in, and lists nothing

### Requirement: The choosing screen
An agent zone whose agent is choosing SHALL show, in the chat's place, an empty state: an icon, `Choose a session`, the reason it holds (that a session is to be chosen or a new one started, or why not), and Sessions…, which opens the list for the zone, and New session, which starts one in the zone. An agent that can't list SHALL be offered New session alone, with that reason. The buttons SHALL be the zone's stops right after the prompt input.

#### Scenario: Choose from the screen
- **WHEN** a zone is choosing and the user presses Sessions… and chooses a session
- **THEN** the zone shows that session, and its prompt input takes a prompt once the agent is ready

#### Scenario: A new conversation
- **WHEN** a zone is choosing and the user presses New session
- **THEN** the agent starts a new session in the zone, as a newly opened agent zone has

#### Scenario: The list dismissed
- **WHEN** a choosing zone's list is closed with escape
- **THEN** the zone is still choosing, with both buttons

#### Scenario: Keyboard
- **WHEN** a zone is choosing and the user presses tab from its prompt input
- **THEN** focus reaches Sessions… and then New session

### Requirement: A stopped zone's choices
A zone whose agent exited or was lost SHALL offer, beside Continue session where it can continue, Sessions…, which lists its profile's sessions in its directory, and New session, which starts a new session in the zone in place of the stopped one. A zone whose agent profile no longer exists SHALL offer neither.

#### Scenario: Another conversation
- **WHEN** an agent zone's agent exited, and the user presses Sessions… and chooses a session
- **THEN** the zone shows the chosen session

#### Scenario: Start over
- **WHEN** an agent zone's agent exited and the user presses New session
- **THEN** the zone shows a new, empty session with its agent starting

#### Scenario: Can't continue, can choose
- **WHEN** an agent that offered neither `session/load` nor `session/resume` exits
- **THEN** the zone has no Continue session button, and has Sessions… and New session

#### Scenario: Profile deleted
- **WHEN** an agent zone's agent exited and its profile has since been removed from the config
- **THEN** the zone offers none of the three

### Requirement: A continued conversation's options
An agent zone whose session is continued SHALL say the agent is starting until the server has set back the option values the continued agent didn't keep, and SHALL show the agent's options as each answer changes them, ending with the session's values. Each value set back SHALL show as an info notice in the chat, and a value the agent no longer offers as a warning notice.

#### Scenario: Continue conversation with the model and mode set back
- **WHEN** the user chose the model `Sonnet` and the mode `Plan` in an agent zone, the agent exited, the user pressed Continue session, and the continued agent answers with the model `Opus` and the mode `Default`
- **THEN** the agent receives the request setting the model to `sonnet`, then the one setting the mode to `plan`, the zone's options show the model `sonnet` and the mode `plan` once it is ready, and the chat shows a notice that the agent didn't keep the session's Model, which was set back to Sonnet

### Requirement: Recent agent directories
Opening an agent zone with a new session in a known directory (a tab, a split, a session opened into a new zone, New session) SHALL record that directory as its host's most recent, removing an equal one. At most 20 directories SHALL be kept per host, and 16 hosts. Every agent profile on a host SHALL share its list, and no other host's SHALL be offered. A restored or attached zone, and an agent started in the home directory by default, SHALL record nothing.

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

### Requirement: The startup indicator
While its agent starts, an agent zone SHALL show the start's steps at the end of its chat, each once reached: connecting to the terminal server, starting the agent, opening or continuing the session, and setting its options. A finished step SHALL read in the past tense with a check; the running one in the present tense with a spinner, its text shimmering, and its elapsed whole seconds once past one second. The steps SHALL go once the agent is ready or its start ends.

#### Scenario: Starting the agent
- **WHEN** profile `Agent` is opened and its agent hasn't answered `initialize`
- **THEN** the zone shows `Connected to the terminal server` with a check, then `Starting Agent` with a spinner

#### Scenario: Opening the conversation
- **WHEN** the agent has answered `initialize` and not `session/new`
- **THEN** the zone shows `Started Agent` with a check, then `Opening a new session` with a spinner

#### Scenario: Setting the starting options
- **WHEN** profile `Agent` sets `options = { mode = "plan" }`, and the agent hasn't answered the request setting its mode
- **THEN** the zone's running step is `Setting the starting options`

#### Scenario: Continuing
- **WHEN** the user continues an exited agent's session and the agent hasn't answered `session/resume`
- **THEN** the zone's running step is `Continuing the session`, after the session so far

#### Scenario: Elapsed seconds
- **WHEN** the agent takes four seconds to answer `initialize`
- **THEN** after three seconds the running step reads `Starting Agent · 3 s`, and before one second it shows no seconds

#### Scenario: Gone when ready
- **WHEN** the agent becomes ready
- **THEN** the zone shows no start steps, and the chat is empty

#### Scenario: A start that fails
- **WHEN** the agent exits before answering `initialize`
- **THEN** the zone shows no start steps, and says the agent exited, with its standard error

### Requirement: A failure record's actions
While no turn runs and the agent is ready, the session's newest failure record SHALL show a button per action it offers, in the agent's order: `Retry` asks the server to send the failed turn's prompt again, and `New session` does what the zone's New session button does. A login action, an older record and any record while a turn runs SHALL show no button. A refused retry SHALL show its reason on the notice line.

#### Scenario: Retry
- **WHEN** a turn failed with a record offering `retry` and the user presses `Retry`
- **THEN** the chat shows the failed turn's prompt again as a new user message, and the turn works

#### Scenario: An older record
- **WHEN** two failure records offering `retry` are in the chat
- **THEN** only the newer shows `Retry`

#### Scenario: Login isn't offered
- **WHEN** a record offers `login` and `retry`
- **THEN** its alert shows `Retry` alone

### Requirement: Compactions in the conversation
A compaction SHALL be one separator marker line at its place: `Compacting session…` with a spinner while it runs; `Session compacted` and what the agent said of it (a trigger other than manual, tokens before and after, duration, each left out when unknown) once done; `Compaction failed:` and the error, in the destructive tone; or `Compaction cancelled`. With a summary, a press on the line SHALL open it in the zone's sheet.

#### Scenario: Done
- **WHEN** an automatic compaction finished from 180000 to 42000 tokens in 5.3 seconds
- **THEN** its line reads `Session compacted · automatic · 180k → 42k tokens · 5.3 s`

#### Scenario: Running
- **WHEN** a compaction is in progress
- **THEN** its line reads `Compacting session…` with a spinner

#### Scenario: The summary
- **WHEN** the user presses a completed compaction's line that has a summary
- **THEN** the zone's sheet opens showing the summary

### Requirement: Starting a new conversation with /clear
`/clear` SHALL ask the terminal server to start a new session with the zone's running agent, and the zone SHALL then show only the new session, with the same profile, directory and agent process, and the old session's option values. Until the new session is ready the zone SHALL show the old one and say a new one is starting, and prompts sent meanwhile SHALL go to the new session.

#### Scenario: An idle agent
- **WHEN** an agent zone's turn has ended after one exchange and the user sends `/clear`
- **THEN** the zone shows no earlier messages, the agent's process is the same, and a prompt sent next reaches the agent in a new session

#### Scenario: Options carried
- **WHEN** the session's mode is `plan` while the profile's starting mode is `default`, and the user sends `/clear`
- **THEN** the new session's mode is `plan`

#### Scenario: A split zone
- **WHEN** a tab has a terminal zone and an agent zone, and the user sends `/clear` in the agent zone
- **THEN** the agent zone keeps its place and focus, and the terminal zone is unchanged

#### Scenario: The agent can't start a second session
- **WHEN** the agent answers the new session's request with an error, and the user had sent `/clear`
- **THEN** the zone shows a notice that the agent couldn't start a second session and was restarted, then the new session alone, with the same directory and options

#### Scenario: The restart fails
- **WHEN** the agent started again for that clear fails to start
- **THEN** the zone shows the old session, says the agent failed to start, and offers Continue session, which continues the old session

### Requirement: The cleared conversation can be found again
`/clear` SHALL leave the old session to the agent, so an agent that lists sessions SHALL list it under Agent Sessions…. When the agent lists sessions, the window's notice line SHALL say the earlier session is there.

#### Scenario: Listed again
- **WHEN** the user sends `/clear` in a zone whose agent lists sessions, and then opens Agent Sessions…
- **THEN** the earlier session is listed

#### Scenario: Said once
- **WHEN** the new session of a zone whose agent lists sessions is ready after `/clear`
- **THEN** the notice line says the earlier session is under Agent Sessions…

### Requirement: /rename alone asks for the title
`/rename` with no title, where `/rename` is available, SHALL open a prompt to rename the session holding its current title, whose submit SHALL do what `/rename` with that title does.

#### Scenario: No title
- **WHEN** the user sends `/rename` in an agent zone whose session is titled `Hello`
- **THEN** a Rename session prompt opens holding `Hello`, and the prompt input is empty

### Requirement: A list finds its directory however it was written
A list of an agent profile's sessions SHALL be for the directory in its host's one form, and SHALL be answered by a ready zone of that profile whose directory is the same one, however either was written. The palette SHALL name the directory in that form.

#### Scenario: The run that missed
- **WHEN** on Windows the user runs `brindle agent Claude -d C:/tmp/air7/proj`, and Claude lists that directory's sessions under `C:\tmp\air7\proj`
- **THEN** the sessions palette lists them, and no message says there is no earlier session

#### Scenario: A zone in another spelling answers
- **WHEN** a ready `Claude` zone works in `C:\src\api`, and the user lists `Claude`'s sessions from a shell whose directory is reported as `c:\src\api\`
- **THEN** the list comes from that zone's agent, and no other agent is started

#### Scenario: Nothing earlier
- **WHEN** the user lists from a zone started with `-d C:/tmp/new`, and the agent has no session there
- **THEN** the palette says there is no earlier session in `C:\tmp\new`

### Requirement: Rewinding asks first
Rewind SHALL open a confirmation titled `Rewind the session?`, saying that the agent forgets this message and everything after it and that files it changed aren't changed back, with Cancel focused and a `Rewind` action. Confirming SHALL ask the terminal server to rewind; Cancel SHALL send nothing. A refused rewind SHALL show its reason on the notice line and change nothing.

#### Scenario: Cancelled
- **WHEN** the user presses Rewind and chooses Cancel
- **THEN** nothing is sent and the session is unchanged

#### Scenario: Refused
- **WHEN** the user confirms a rewind and the agent answers that background work is running
- **THEN** the notice line says background work is running and rewinding would stop it, and the session is unchanged

### Requirement: A fork opens as a chosen conversation
Fork SHALL ask the terminal server to fork before that message. The new session SHALL open as a session chosen in the sessions palette opens from a zone whose agent runs: the palette asks Split Right, Split Down or New Tab, and the new zone continues the fork. Escape at that question SHALL open nothing and say the fork is under Agent Sessions…. A refused fork SHALL show its reason on the notice line.

#### Scenario: Fork from a message into a split
- **WHEN** the user presses Fork on user message `two`, the agent forks to `f1`, and the user chooses Split Right
- **THEN** a zone to the right continues session `f1`, and the first zone's session is unchanged

#### Scenario: Escape
- **WHEN** the agent forks and the user presses escape at the question
- **THEN** no zone opens, and the notice line says the fork is under Agent Sessions…

#### Scenario: The fork's zone shares its source's agent
- **WHEN** the user forks a session in a zone of a profile that shares its agent process and opens the fork in a split
- **THEN** both zones' sessions are listed with the same agent pid

#### Scenario: A fork with sharing off
- **WHEN** the user forks a session in a zone of a profile with `share_process = false` and opens the fork in a split
- **THEN** the new zone's session is listed with an agent pid of its own

### Requirement: Rewind and fork from the palette
`Rewind Agent Session…` SHALL list the zone's user messages that offer Rewind, newest first, each by its first line, and choosing one SHALL open the rewind confirmation. `Fork Agent Session…` SHALL list `Whole session` first when the session can be forked, then the user messages that offer Fork, and choosing one SHALL fork there. Each SHALL be listed only in an agent zone, while it has something to offer.

#### Scenario: Rewind from the palette
- **WHEN** the user runs Rewind Agent Session… and chooses `two`
- **THEN** the rewind confirmation opens for that message

#### Scenario: Fork the whole conversation
- **WHEN** the user runs Fork Agent Session… and chooses `Whole session`, then New Tab
- **THEN** a new tab's zone continues the forked session

#### Scenario: Nothing to rewind
- **WHEN** no user message of the zone offers Rewind
- **THEN** Rewind Agent Session… isn't listed in the command palette

### Requirement: Archived conversations in the palette
When the agent serves the session index, the sessions palette SHALL end with an `Archived sessions…` row listing the archived sessions of that profile and directory, under a title naming them archived, with escape going back. Choosing an archived session SHALL unarchive it, then open it as any chosen session, saying on the notice line that it was unarchived. A refused unarchive SHALL show its reason and open nothing.

#### Scenario: Listing archived conversations
- **WHEN** the agent serves the index and the user chooses `Archived sessions…`
- **THEN** the palette lists the agent's archived sessions in that directory

#### Scenario: Opening an archived conversation
- **WHEN** the user chooses archived session `Old spike`
- **THEN** the agent unarchives it, it opens as a chosen session, and the notice line says `Old spike` was unarchived

#### Scenario: An agent without the index
- **WHEN** the agent doesn't serve the index
- **THEN** the palette has no `Archived sessions…` row

### Requirement: Archiving and unarchiving from a row's menu
Choosing `Archive` SHALL archive the row's session, say on the notice line that it is under Archived sessions…, and list the palette again. Choosing `Unarchive` SHALL unarchive it without opening it, say so on the notice line, and list the archived stage again. Archiving a session a zone shows SHALL be refused saying to close its zone first, sending nothing. A refusal SHALL show on the notice line, leaving the palette open.

#### Scenario: Archive
- **WHEN** the user opens `Add paging`'s menu and chooses `Archive`
- **THEN** the agent archives it, the notice line says it is under Archived sessions…, and the sessions palette no longer lists it

#### Scenario: An open conversation
- **WHEN** a zone shows `Fix the upload test` and the user chooses `Archive` in its row's menu
- **THEN** the notice line says to close its zone first, and the agent receives nothing

#### Scenario: Unarchive
- **WHEN** the user chooses `Unarchive` in the menu of archived session `Old spike`
- **THEN** the agent unarchives it, no zone opens, the notice line says `Old spike` was unarchived, and the archived stage no longer lists it

### Requirement: Renaming from a row's menu
Choosing `Rename…` SHALL ask for the session's title in the `Rename session` prompt, holding its current title. A session a zone shows SHALL be renamed through that zone, as `/rename` renames it; any other through the agent's index. The palette SHALL then list again. An agent's refusal SHALL show on the notice line.

#### Scenario: Rename a listed conversation
- **WHEN** the user chooses `Rename…` in `Add paging`'s menu and enters `Paging API`
- **THEN** the agent renames it to `Paging API`, and the sessions palette lists it so

#### Scenario: Rename an open conversation
- **WHEN** a zone shows `Fix the upload test` and the user renames it to `Upload test` from its row's menu
- **THEN** that zone's tab and its session take the title `Upload test`, as with `/rename`

#### Scenario: An agent that refuses to rename an archived conversation
- **WHEN** the user renames an archived session from its menu, and the agent refuses because it is archived
- **THEN** the notice line says an archived session can't be renamed, and the palette stays open

### Requirement: The background-work menu
While the session holds a subagent or a background task other than the agent's own turn, the breadcrumb's row SHALL end in a dropdown listing, under `Agents`, the main agent and each subagent in start order with its state, the shown one checked; under `Background tasks`, each task with its state and kind. Choosing an agent SHALL show it; a task, open its sheet. Its button SHALL say what runs.

#### Scenario: Two subagents running
- **WHEN** the session has subagents `Explore` and `Plan`, both running, and the main agent is shown
- **THEN** the button reads `2 subagents running`, and its menu lists `Main agent` checked, `Explore` and `Plan`

#### Scenario: A task
- **WHEN** the session has one running shell task `ping` and no subagent
- **THEN** the button reads `1 task running`, and choosing `ping` opens its sheet

#### Scenario: Nothing in the background
- **WHEN** the session has never had a subagent or a background task
- **THEN** the breadcrumb's row holds no dropdown

### Requirement: Attention crosses conversations
When an agent that isn't shown, the main agent or a subagent, holds a pending permission request, the background-work menu's row for it SHALL say `Waiting for approval`, the dropdown's button SHALL lead with the count of such agents, and the agent's breadcrumb item, when the trail shows one, SHALL carry a destructive badge reading `waiting`.

#### Scenario: An ancestor waits
- **WHEN** subagent `b`, started by subagent `a`, is shown, and `a` asks permission
- **THEN** the breadcrumb's `a` item carries a destructive badge `waiting`, and `b`'s doesn't

#### Scenario: A subagent waits while main is shown
- **WHEN** the main agent is shown and subagent `Explore` asks permission
- **THEN** the button reads `1 waiting for approval`, and `Explore`'s row says `Waiting for approval`

#### Scenario: Main waits while a subagent is shown
- **WHEN** subagent `Explore` is shown and the main agent asks permission
- **THEN** the button reads `1 waiting for approval`, and the `Main agent` row says `Waiting for approval`

### Requirement: Subagent, task and goal commands in the palette
While an agent zone has focus, the command palette SHALL list Back to Main Agent while a subagent is shown, Next Subagent and Previous Subagent while the session has a subagent, Stop Background Task… while a task can be stopped, and Pause Agent Goal, Resume Agent Goal and Clear Agent Goal while the goal can take that action.

#### Scenario: The goal's actions
- **WHEN** the goal is active and the agent advertised `set` and `clear`
- **THEN** the palette lists Clear Agent Goal and neither Pause Agent Goal nor Resume Agent Goal

### Requirement: A launch's starting values are its conversation's
The starting values a `brindle agent -o` launch gives SHALL apply to the session that launch opens, as its profile's do (see "A new conversation's starting options" and "Pending starting options"), and to no other: a later New session in that zone, a split of it, and a tab of the same profile SHALL start with the profile's values alone.

#### Scenario: Pending and set
- **WHEN** profile `Agent` sets no options, and the user runs `brindle agent Agent -o mode=plan -p hi`
- **THEN** the zone shows `plan` under the prompt input as pending until the agent reports its options, the agent receives the request setting its mode to `plan` before the prompt `hi`, and the chat shows the notice `Mode: Plan`

#### Scenario: Not for the next conversation
- **WHEN** the user ran `brindle agent Agent -o mode=plan`, its agent then exited, and the user presses New session in that zone
- **THEN** the new session is started with no starting value for `mode`

#### Scenario: A value the agent doesn't offer
- **WHEN** the user runs `brindle agent Agent -o speed=fast -p hi`, and the agent offers no option `speed`
- **THEN** the chat shows a warning notice that the starting option `speed` isn't one the agent offers, and then the user message `hi`

### Requirement: A shared agent's crash in each zone
When an agent process that serves several zones crashes or is killed, each of those zones SHALL show the agent's exit as an agent's exit is shown today, with a notice saying how many other zones used the agent process and stopped with it, and SHALL offer to continue its own session. Nothing in a zone SHALL say its agent is shared while the agent runs.

#### Scenario: Two zones of a crashed agent
- **WHEN** two zones share an agent process that offered `session/resume`, and the process exits with status 1
- **THEN** each zone says the agent exited with status 1, shows a notice that one other zone used the agent process and stopped with it, and shows a Continue session button
