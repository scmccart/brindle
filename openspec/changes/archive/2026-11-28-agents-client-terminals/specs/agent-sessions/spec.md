## MODIFIED Requirements

### Requirement: The server is the agent's ACP client
On starting an agent session the server SHALL send `initialize` asking for ACP protocol version 1, with client capabilities that offer no file system methods, that offer the terminal methods only when the session was started with terminals allowed, and its name and version, then `session/new` with the session's working directory as an absolute path and no MCP servers. The session SHALL be ready for prompts once `session/new` succeeds.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent, without allowing terminals
- **THEN** the agent receives `initialize` with `protocolVersion` 1, no `fs` and no `terminal` capability, and then `session/new` with the absolute working directory and an empty `mcpServers`

#### Scenario: Initialize offering terminals
- **WHEN** a client starts an agent session running the fake ACP agent with terminals allowed
- **THEN** the agent receives `initialize` with `clientCapabilities.terminal` true and no `fs` capability

#### Scenario: Home-relative directory
- **WHEN** a client starts an agent session with working directory `~/src` and `HOME=/home/u` in its environment
- **THEN** the agent receives `session/new` with `cwd` `/home/u/src`

### Requirement: The server answers the agent's requests
The server SHALL answer every request the agent sends. A request for a method the server did not offer (file system, terminal when not offered, elicitation, or any other) SHALL get JSON-RPC error `-32601`. A notification the server does not know SHALL be ignored. A permission request SHALL be answered only as "Permission requests wait for the client's choice" says, and a terminal request as the requirements on an agent's commands say. Each request SHALL be answered once, even when the core restarts or is upgraded between reading the request and the agent's next message.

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

## ADDED Requirements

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
