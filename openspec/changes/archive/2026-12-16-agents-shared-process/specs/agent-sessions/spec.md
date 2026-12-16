## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: The server is the agent's ACP client
On starting an agent process the server SHALL send `initialize` asking for ACP protocol version 1, with client capabilities that offer no file system methods, that offer the terminal methods only when the session was started with terminals allowed, and its name and version, then, for each agent session on that process, `session/new` with the session's working directory as an absolute path and no MCP servers. A session SHALL be ready for prompts once its `session/new` succeeds.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent, without allowing terminals
- **THEN** the agent receives `initialize` with `protocolVersion` 1, no `fs` and no `terminal` capability, and then `session/new` with the absolute working directory and an empty `mcpServers`

#### Scenario: Initialize offering terminals
- **WHEN** a client starts an agent session running the fake ACP agent with terminals allowed
- **THEN** the agent receives `initialize` with `clientCapabilities.terminal` true and no `fs` capability

#### Scenario: Home-relative directory
- **WHEN** a client starts an agent session with working directory `~/src` and `HOME=/home/u` in its environment
- **THEN** the agent receives `session/new` with `cwd` `/home/u/src`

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
