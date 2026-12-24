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
