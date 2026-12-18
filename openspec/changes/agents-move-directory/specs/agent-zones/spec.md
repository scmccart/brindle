# Spec Delta

## ADDED Requirements

### Requirement: Moving an agent session to another directory
While an agent zone has focus and its host's terminal server moves sessions, the command palette SHALL list `Move Agent Session to Directory…`, bound to the action `agent_move_session`. Choosing it SHALL open the directory palette for the zone's host, titled `Move session to…`, without the zone's own directory among its rows. Choosing a directory SHALL move the session there; escape or a press outside SHALL move nothing.

#### Scenario: Moved from the palette
- **WHEN** a local Claude zone is idle in `~/src/api`, `~/src/web` is a recent directory, and the user runs `Move Agent Session to Directory…` and chooses `~/src/web`
- **THEN** the zone's session moves to `~/src/web`, and the breadcrumb reads `~/src/web`

#### Scenario: The zone's own directory isn't offered
- **WHEN** the zone is in `~/src/api`, which is also the host's most recent directory, and the user runs `Move Agent Session to Directory…`
- **THEN** the palette doesn't list `~/src/api`

#### Scenario: Escape
- **WHEN** the palette is open for a move and the user presses escape
- **THEN** nothing is sent, the session stays in its directory, and keyboard focus is back on the zone

#### Scenario: An older terminal server
- **WHEN** the zone's host runs a terminal server that doesn't say it moves sessions
- **THEN** the command palette doesn't list `Move Agent Session to Directory…`

### Requirement: When a session can't be moved now
Running `Move Agent Session to Directory…` while a turn runs, a prompt waits, the agent isn't ready, or a fork, clear or move of the session is under way SHALL open no palette and SHALL say on the notice line why the session can't be moved now. A typed directory that is the session's own SHALL move nothing and say the session is already there.

#### Scenario: During a turn
- **WHEN** the agent is answering a prompt and the user runs `Move Agent Session to Directory…`
- **THEN** no palette opens, and the notice line says to stop the turn or wait for it before moving the session

#### Scenario: The same directory typed
- **WHEN** the session is in `/srv/app` and the user types `/srv/app/` in the move's palette and presses enter
- **THEN** nothing is sent, and the notice line says the session is already in `/srv/app`

### Requirement: How a session is moved
A move SHALL fork the session into the new directory and close the source when the agent offers fork. Otherwise, for Claude, Codex and Copilot, it SHALL resume or load the session with the new directory in a new agent process. Otherwise it SHALL start a new session there. Antigravity SHALL NOT be moved by loading or resuming its session, nor any agent Brindle doesn't know. The agent's new process SHALL be started in the new directory and SHALL NOT be one that already runs.

#### Scenario: Antigravity is forked
- **WHEN** an Antigravity zone that offers fork, load and resume is moved from `C:\work\a` to `C:\work\d`
- **THEN** the agent is asked to fork the session with the directory `C:\work\d`, never to load or resume it there, and the zone continues the fork in an agent process started in `C:\work\d`

#### Scenario: Copilot is loaded again
- **WHEN** a Copilot zone, which offers load but neither fork nor resume, shares its agent process with another zone and is moved to `~/src/web`
- **THEN** the session is closed on the shared process, a new Copilot process starts in `~/src/web` and loads the same session with that directory, and the other zone's agent keeps running

#### Scenario: Gemini starts a new session
- **WHEN** a Gemini zone, which offers load but no fork, is moved to `~/src/web`
- **THEN** a new Gemini session starts in `~/src/web` in a new agent process, after the confirmation of "A session moved by starting a new one"

### Requirement: A moved session keeps its history
When the agent kept the session's history (a fork or a load), the zone SHALL keep its chat, followed by a notice `Moved to DIR; the agent kept the session`, and SHALL say the agent is starting until it is ready in the new directory. The session's option values the agent didn't keep SHALL be set back as a continued session's are. A fork's source SHALL stay listed under Agent Sessions… in the old directory.

#### Scenario: Claude's model set back
- **WHEN** a Claude zone with the model `sonnet` is moved to `~/src/web`, and the continued fork answers with the model `default`
- **THEN** the agent receives the request setting the model to `sonnet`, the chat ends with the move's notice and a notice that the Model was set back, and the options show `sonnet`

#### Scenario: The source is listed
- **WHEN** a Codex session moved from `~/src/api` to `~/src/web` by a fork, and the user opens Agent Sessions… in a Codex zone in `~/src/api`
- **THEN** the source session is listed there, and not open

### Requirement: A session moved by starting a new one
Before moving a session whose agent can't keep it, Brindle SHALL ask for confirmation, saying that the agent starts a new session in the new directory without the earlier one, and that a summary will be put in the prompt input to edit and send. Cancel SHALL move nothing. After the move the chat SHALL start over as `/clear` leaves it, the earlier session listed as a cleared one is, and the option values SHALL be carried as a clear carries them.

#### Scenario: Confirmed
- **WHEN** the user moves a Gemini zone to `~/src/web` and confirms
- **THEN** a new session starts in `~/src/web`, the chat holds only the move's notice, and nothing has been sent to the agent

#### Scenario: Cancelled
- **WHEN** the user moves a Gemini zone to `~/src/web` and chooses Cancel at the confirmation
- **THEN** nothing is sent, and the session stays where it was

### Requirement: The summary of a session moved by starting a new one
After a session moved by starting a new one, the prompt input SHALL hold a summary that Brindle wrote from the chat before the move: the old and new directories, the session's title, the user's prompts by their first lines, newest last, and the agent's last reply, cut so the summary is at most 4 KiB. It SHALL NOT be sent until the user sends it. A draft already in the prompt input SHALL follow the summary after a blank line.

#### Scenario: Edited and sent
- **WHEN** a Gemini session titled `Fix upload` with the prompts `add a retry` and `run the tests` is moved from `~/src/api` to `~/src/web`
- **THEN** the prompt input holds a summary naming `~/src/api`, `~/src/web`, `Fix upload`, `add a retry` and `run the tests`, and the agent receives it only when the user sends it, as edited

#### Scenario: A draft is kept
- **WHEN** the prompt input holds the draft `and then deploy` when the move is confirmed
- **THEN** after the move the prompt input holds the summary, a blank line, and `and then deploy`

### Requirement: A move that fails leaves the session where it was
A fork the agent refuses SHALL leave the agent running in the old directory, with its reason on the notice line. A new agent process that can't start, or that refuses to continue or start the session in the new directory, SHALL leave the zone ended with the agent's words after "the session couldn't be moved to DIR:", and Continue session SHALL resume the session in its old directory.

#### Scenario: The fork refused
- **WHEN** the user moves a Claude zone and the agent refuses the fork with `cwd not allowed`
- **THEN** the notice line says the session couldn't be moved, followed by `cwd not allowed`, the agent is still ready, and the breadcrumb shows the old directory

#### Scenario: The load refused
- **WHEN** the user moves a Copilot zone from `~/src/api` to `~/src/web` and the new process answers the load with an error `session not found`
- **THEN** the zone says the session couldn't be moved to `~/src/web`, followed by `session not found`, and Continue session continues it in `~/src/api`

### Requirement: A moved session's directory
After a move, the breadcrumb, file mentions, the agent's terminals, Continue session, a restored zone and the session listing SHALL use the new directory, and the new directory SHALL be recorded as its host's most recent agent directory.

#### Scenario: Restored in the new directory
- **WHEN** a session was moved to `~/src/web`, and Brindle is quit and launched again with the tab restored
- **THEN** the zone's breadcrumb reads `~/src/web`, and its agent continues the session in `~/src/web`

#### Scenario: File mentions
- **WHEN** the session was moved to `~/src/web` and the user types `@read` in the prompt input
- **THEN** the files offered are those under `~/src/web`

#### Scenario: Offered next time
- **WHEN** the session was moved to `~/src/web` and the user opens a local agent profile with no `cwd`
- **THEN** the directory palette lists `~/src/web` among the recent rows, before the ones recorded earlier

### Requirement: A chosen directory that is gone when the session moves
A directory chosen for a move that is no longer a directory on the zone's host when the move starts SHALL move nothing: the notice line SHALL say the session can't be moved there, naming the directory and the host, and the agent SHALL keep running where it was.

#### Scenario: Removed after the choice
- **WHEN** the user chooses `/srv/new` for a move of an `A8` zone, and `/srv/new` is removed on `A8` before the move starts
- **THEN** the notice line says the session can't be moved because `/srv/new` isn't a directory on `A8`, and the agent is still ready in its directory
