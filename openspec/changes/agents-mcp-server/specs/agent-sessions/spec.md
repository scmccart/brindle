# Spec Delta

## ADDED Requirements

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

### Requirement: The send_files tool
Brindle's MCP server SHALL offer one tool, `send_files`, taking 1 to 20 paths and an optional caption. A call SHALL add the files to the calling session's conversation as sent files, under the same rules and bounds as files sent any other way. The tool's description SHALL tell an agent that also has `SendUserFile` to use that one.

#### Scenario: Two images
- **WHEN** an agent calls `send_files` with `/p/a.png` and `/p/b.png` and the caption `Before and after`
- **THEN** the conversation gets one sent-files entry with both images and the caption, and the agent is told that both are shown

#### Scenario: From a subagent
- **WHEN** one subagent of a session has a running `send_files` call, and no other conversation of the session has one
- **THEN** the files are in that subagent's conversation

### Requirement: What send_files answers
The tool's result SHALL say for each file whether it is shown, and why not when it isn't. It SHALL hold no file contents and no path of a copy. A missing file and an unreadable one SHALL get the same answer.

#### Scenario: One is missing
- **WHEN** an agent calls `send_files` with `/p/a.png`, which exists, and `/p/gone.png`, which doesn't
- **THEN** `a.png` is shown, and the result says `gone.png` was not found or not readable

#### Scenario: Wrong arguments
- **WHEN** an agent calls `send_files` with no files
- **THEN** it gets a tool error saying that at least one path is needed, and nothing is added

### Requirement: A tool call reaches its own session
Each session SHALL have a token of its own, made at random each time its agent starts, by which the server knows which conversation a call belongs to. A call with a token that names no live session SHALL be refused and add nothing. The token SHALL NOT be put on a command line, in a log, or in the transcript, or be written to disk by Brindle.

#### Scenario: Two zones on one agent process
- **WHEN** two sessions share one agent process and the second's agent calls `send_files`
- **THEN** the files are in the second session's conversation, and the first's is unchanged

#### Scenario: Left over from an earlier start
- **WHEN** a session's agent was restarted, and the MCP server of the earlier start sends a file
- **THEN** the call is refused, and nothing is added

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
The server SHALL take one `send_files` call at a time from a session and at most 30 in 10 minutes, and SHALL refuse more with a tool error that says to try later. A message to the MCP server that is longer than 1 MiB or can't be read SHALL be answered with an error or ignored, and SHALL NOT end it.

#### Scenario: Too many calls
- **WHEN** an agent calls `send_files` 31 times within a minute
- **THEN** the 31st call gets a tool error saying to try later, and adds nothing

#### Scenario: A broken line
- **WHEN** the MCP server is sent a line that isn't JSON, then a `tools/list`
- **THEN** it answers the first with a parse error and the second with its tool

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
A permission request SHALL count as Brindle's own only when its tool call has a structured name from the agent that is exactly Brindle's `send_files` on the server it gave this session, and that server has reported to the core with the session's token since the agent started. A title SHALL never be used to decide.

#### Scenario: A title that imitates it
- **WHEN** an agent asks permission for a call titled `brindle: send_files` whose structured name is another tool's
- **THEN** the request waits for the user

#### Scenario: A server that took its name
- **WHEN** a project's own configuration defines a server with the name of Brindle's, the agent runs that one instead, and asks permission for its `send_files`
- **THEN** the request waits for the user, since Brindle's server never reported

#### Scenario: No structured name
- **WHEN** an agent that gives no structured tool names asks permission for `send_files`
- **THEN** the request waits for the user

### Requirement: The name of Brindle's MCP server
The name of Brindle's MCP server SHALL end in a random part made once for each host, kept where only the user can read it, and SHALL be the same for every session on that host.

#### Scenario: The same after a restart
- **WHEN** the host is restarted and a conversation from before is continued
- **THEN** the MCP server has the name it had

#### Scenario: Two hosts
- **WHEN** agent sessions run on two hosts
- **THEN** their MCP servers' names differ

### Requirement: A permission request's options are bounded
A request SHALL keep at most its first 16 options; an option whose id is empty, longer than 1 KiB or holds a control character SHALL be left out, since its id must be sent back unchanged; an option's name SHALL be cut at 4 KiB. When options were left out the log SHALL say how many, and a request left with no option is answered `cancelled`, as one offering none is.

#### Scenario: No option left
- **WHEN** the agent asks permission with one option, whose id is empty
- **THEN** the agent receives `cancelled`, and the log says one option was left out

### Requirement: A permission request whose agent can't be answered
When the agent process that asked can no longer receive a choice, because it exited, was lost with its holder, was hung up to be started again, or its session's ACP handling failed, the request SHALL be recorded as cancelled in the log at that moment, and the agent SHALL receive `cancelled` for it if it is still running. The log's pending permission requests SHALL always be exactly the ones the agent is waiting on.

#### Scenario: The agent exits
- **WHEN** a permission request waits and the agent exits
- **THEN** the request is recorded as cancelled, and a client attaching afterwards is shown no pending request

## MODIFIED Requirements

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

### Requirement: Permission requests wait for the client's choice
A permission request from the agent SHALL be added to the log with its options and mark the turn blocked. The server SHALL answer it only with the option an attached client chose, or `cancelled` on a cancel, never on its own, except a request for Brindle's own tool. With no client attached it SHALL wait, however long. An answer to a request already answered, or naming an option the request does not offer, SHALL be refused with an error.

#### Scenario: Allowed by the client
- **WHEN** the agent asks permission with options `allow-once` and `reject-once`, and the attached client chooses `allow-once`
- **THEN** the agent receives outcome `selected` with option `allow-once`, the entry records it, and the turn is working again

#### Scenario: No client attached
- **WHEN** the agent asks permission in a detached session and no client attaches for a minute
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
