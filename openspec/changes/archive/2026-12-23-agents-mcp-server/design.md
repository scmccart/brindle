# Design

## Context

See proposal.md for why, and for why this is two changes. What matters from the code, the specs, and the captures:

- `acp/v1/encode.rs` writes `"mcpServers":[]` in `session/new`, `session/load`, `session/resume`, and `session/fork`. All agents must take stdio servers (ACP schema 1.22.0).
- Advertised beyond stdio, in the captured `initialize` answers: HTTP by Claude, Codex, Copilot, and the newest Antigravity; MCP over ACP by Claude and Codex only, and the schema marks it unstable.
- **One capture has a stdio server** given in `session/new`: `claude-agent-acp-0.115.1-air-mcp-skill.log`. Its call carries `name` and `_meta.claudeCode.toolName` (`mcp__capture__echo`), `_meta.jetbrains.air.mcp: { server, tool }`, and the title `capture: echo`. The input comes in a later `tool_call_update` that has no name. No such capture exists for the other agents.
- **In that capture Claude called `ToolSearch` first.** Claude Code [defers MCP tools](https://code.claude.com/docs/en/mcp#scale-with-mcp-tool-search) by default: at the start it knows a tool's name and its server's `instructions`, not its description. A tool can ask to be loaded upfront with `_meta["anthropic/alwaysLoad"]`.
- `acp/air.rs` already reads the AIR record into `ToolHint::Mcp { server, tool }`, for any agent.
- The core listens on one socket or pipe, checks that a peer runs as its user before reading, and closes a connection that sends no `HELLO` within 5 s.
- **Any process of the user can already connect to the core** and drive every session. The agent is such a process.
- A fork is made in the source's process, then closed and loaded again for its own zone (`agents-shared-process`, decision 8).
- `SendUserFile` is [documented](https://code.claude.com/docs/en/tools-reference) as needing the desktop app, Remote Control, or a cloud session. With Remote Control its files pass through Anthropic's servers.

## Goals / Non-Goals

**Goals:**
- The same tool for every agent, local or remote, on Linux and Windows, and no other source of sent files.
- A file always lands in the conversation whose agent sent it.
- The agent and the person are told the truth: what is shown, and what isn't and why.
- Nothing the tool does gives an agent access it didn't have.
- A failure of the tool never fails the session.

**Non-Goals:**
- Reading any agent's own file-sending tool.
- Protecting the server from the user's own processes. The socket's owner check is that boundary, and this change leaves it where it is.
- Copying files, showing pictures, or bringing a remote's files over: `agents-sent-files`.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| `Entry::Sent`, `SentFile`, its limits, `Event::SentLooked` | pure | `transcript/src/{event,sent}.rs` |
| The tool protocol's messages | pure codec | `remote-protocol/src/tools.rs` |
| MCP messages and what each gets as an answer | pure | `remote-agent/src/server/mcp/protocol.rs` |
| Reading stdin, calling the core, writing stdout | shell | `remote-agent/src/server/mcp.rs` |
| Which server a start names | pure reducer | `acp/reduce/tools_server.rs` |
| Which calls are the tool's own; whether a permission is for one; which conversation a send goes to; a replayed send | pure reducer | `acp/reduce/own_calls.rs`, and the entry in `acp/reduce/sent.rs` |
| An agent's structured tool name and input; whether a request carries more | pure, v1's names only there | `acp/v1/mcp.rs`, forms in `acp/forms.rs` (`ports R14`) |
| Whether a line gives a key twice | pure | `acp/envelope.rs` |
| Which session a token names, repeated calls, the rate | pure | `server/core/tools.rs` |
| Which path may be opened, what a found file becomes | pure | `server/core/sent.rs` |
| Which look gets a thread, how long it holds a place, when a call is answered | pure | `server/core/looks.rs` |
| The connection, and the worker that looks at files | shell | `server/core/tool_conns.rs`, `server/core/sent_files.rs` |
| The server's name, its program, and a start's token | shell | `server/core/tool_server.rs` |
| Following a path's links: which name next, what a link leads to, when to stop | pure | `server/platform/follow.rs` |
| Opening one name in a directory | seam | `server/platform/{unix,windows}/follow.rs` |
| Rows, and what a press does | GPUI-free model | `src/agent/model/sent.rs` |
| Showing a file in its folder | seam | `src/links.rs`, "opening links" |

`server/mcp` is a role beside the core and the holder. It names neither, and uses `server/conn.rs` and `server/platform/` (`ports R5`, `R15`). The new whole pure modules join `fcis`'s table and `PURE_MODULES`.

## Decisions

### 1. One source, for every agent

Decided by the user on 2026-12-22. Reading Claude's `SendUserFile` was planned first and is dropped: it covers one agent, only while Remote Control is on, and it meant two ways into one feature, each with its own decoding, capture, and rules. A `SendUserFile` call stays an ordinary tool line.

### 2. Transport: stdio

| | stdio | HTTP on localhost | MCP over ACP |
| --- | --- | --- | --- |
| Agents | all, by the ACP schema | four, by what they advertise | Claude and Codex |
| Stability | stable | stable | unstable in the schema |
| New surface | none: a child process and the socket the core has | a listening port any local user can reach, guarded by a token alone | none |
| Dependencies | none | an HTTP server, by hand or a crate | the schema crate's unstable feature |
| Cost | one small process a session | none | none |
| Knows the calling subagent | no | no | yes, when the agent says |

Stdio is the one that covers every agent. MCP over ACP is better for the agents that have it, and `protocol.rs` answers messages without knowing where they came from, so it can be added when it is stable.

### 3. What the agent is told

```json
{ "name": "brindle-3f9c2a1b",
  "command": "<the core's own helper>", "args": ["mcp"],
  "env": [ {"name": "BRINDLE_TOOLS_ENDPOINT", "value": "<socket or pipe>"},
           {"name": "BRINDLE_TOOLS_TOKEN", "value": "<32 hex digits>"} ] }
```

- It goes in `session/new`, `session/load`, and `session/resume`, for each session on a shared process separately. `session/fork` stays empty, because the fork is loaded again with its own. A session that only lists conversations opens none, so it gets none.
- **The command** is the core's own image, its path taken when the core starts. On Windows that is the per-build copy, so an install is never blocked. The core checks that the file exists for each start, and leaves the server out with a log line when it doesn't. That is a disk access on its loop, so only a step that may write a start has it (`AgentSession::may_start`), once: a session that is only busy never looks.
- **An old copy:** a session's agent runs under its holder, whose build's copy stays while the holder does. The one gap is an agent restarting the server from a copy pruned since. The tool then fails as any missing server does, until the agent is started again.
- Whether a session gets the server isn't part of the shared process's key: it is a session's list, not the process's.

### 4. The token names a start; it isn't a lock

The core makes 128 random bits for **each `session/new`, `session/load`, and `session/resume` it writes**, and keeps them in the session's state. They say which conversation a call belongs to. They stop a mix-up between sessions, and a tool process left over from an earlier start.

```
Tools  = Off | On { starts: Starts, missing: Missing }
Starts { now: Option<Start>, next: Option<Start> }
Start  { token: ToolToken, seen: bool, judged: bool, calls: LastCalls }
```

**Every start is `next` until the agent answers it.** The answer that opens the conversation makes it `now`, and an answer that doesn't drops it. A tool process may say it is there for either, since an agent starts its servers before it answers. Only `now` takes files. So a clear has both while its `session/new` is out: the cut makes `next` the only one, and a clear that fails drops it. An old conversation's agent, or a background task of it that still runs, can't put files into the new one. Agents without `session/close` keep the old MCP server running, which is how that would happen. Both go when the session is done with its agent process, and **when a zone is closed, at the close**: its agent may take a second to go, and its token took files for as long until 2026-12-23. A token is worthless from then on, whoever has kept it.

**Where the random bits come from:** the core's shell makes them and gives the reducer a fresh token before each step that may write a start (`fcis R2`), which the step uses up when it does. With no helper file or no random bytes it gives none, and the start names no server.

**Comparing** a token goes through all 16 bytes whatever differs, and through every session and both its starts whatever matches. One that names nothing, one of an earlier start, and one that was never given get the same words.

The token is not a defence against the user's own processes, since those can already use the core's socket. So it isn't treated as a password, but it isn't scattered either:

| Place | Who can see it |
| --- | --- |
| The ACP line to the agent | the agent, which needs it |
| The tool process's environment | the user's processes and root |
| The agent's own files | Antigravity 1.6.1 writes it in each conversation's database (`.gemini/…/conversations/<id>.db`) and leaves it there after the session. The check found it in no file of Claude's, Codex's, or Copilot's. Whoever finds one later has the token of a start that is over |
| The session's checkpoint | in the holder's memory, never on disk |
| Logs, dumps, the transcript, `sessions` output | never: `ToolToken`'s `Debug` prints `[token]`, and the ACP line isn't logged |

**It is never on a command line of Brindle's.** An agent may put it on one of its own, and Claude's adapter does in one case, read in its packages and not seen in a run (the check's results don't name one with `CLAUDE_CODE_EXECUTABLE` set):

| Adapter | How `claude` gets the servers, with their environment |
| --- | --- |
| `claude-agent-acp` 0.119.0, 0.119.2 | over stdin, always |
| `claude-agent-acp` 0.112.0 | over stdin, but in `--mcp-config` when `CLAUDE_CODE_EXECUTABLE` names the program |
| `claude-code-acp` 0.16.2, the older one | in `--mcp-config`, always |

On Linux every user of the machine can read a command line, unless `/proc` is mounted with `hidepid`. Such a user has the token then and can do nothing with it, since the core's socket is in a folder that only its own user enters. So the README names the case, and the way round is a newer adapter. Brindle could ask the 0.112.0 adapter for stdin itself (`_meta.claudeCode.options.mcpServersDelivery: "initialize"` in `session/new`), but a Claude Code older than 2.1.326 then fails to start, and which one `CLAUDE_CODE_EXECUTABLE` names isn't known, so it doesn't.

On Linux the environment is `/proc/<pid>/environ`, which the same user and root can read; on Windows the same user can read it from the process's memory. The agent has it in its own configuration of the server, and may give it to more than the server.

**What a leaked token allows**, until its start is over (a clear, a restart, the session's end):

- To put rows that name files into that one conversation, 30 calls in 10 minutes, with any caption. They are the agent's words to the user, so a row or a caption may lie as the agent's own text may.
- To learn that a file is there and the user can read it, a row each time (decision 10).
- To keep the real tool process out, by holding the session's two connections or using up its calls.
- To say that the tool process is there, which is the third of the four conditions for an approval without a question (decision 8). With a server of Brindle's name in its place as well, that server's `send_files` would be allowed, one call at a time.

It gives no other session, no list of them, no typing, no answer to a permission, and no contents of a file. A program that runs as the user can do more than this through the same socket as a client. A sandboxed one that reaches the socket can as well, so what keeps it out is the socket's folder, not the token.

### 5. The tool protocol

The tool process speaks its own small protocol on the core's socket, version 1, negotiated as the others are (`process R4`):

- `TOOL_HELLO { min, max, token, build }` in place of `HELLO`, answered by `TOOL_WELCOME { version }` or `ERROR`.
- `TOOL_SEND { call, files, caption }`, answered by `TOOL_SENT { files }`, one of `shown`, `not_found`, `network`, `too_slow`, and `hidden` for each file in the order given, or `ERROR`. A send holds 1 to 20 paths of at most 4 KiB and a caption of at most 4 KiB, or it doesn't read.

A message that doesn't read is an `ERROR` that names the message alone, never what was in it: the decoder's own words could quote a token or a path. Its frame types are a range of their own (`0xE0` to `0xE3`), so a core that knows none of them refuses the first one, as any unknown message.

A tool connection isn't a client. It can hand over the files of one call and nothing else, sees no session, isn't counted when the core decides to exit, and doesn't change who has a session attached. Any other message, a client's hello included, is refused and ends it. At most 2 are open for a session, and each has 5 s for its hello and 5 s for its call.

- **The core never waits for one.** A refused or answered connection has 1 s to read and close, while the loop goes on. The same now holds for a refused client, which held the loop for that second before. At most 64 are closing at once. For one more, the oldest that was told is let go early, never the new one: whatever others hold open, a refused client learns why and a call gets its answer.
- **A connection that says nothing** could be a client, so an unused core waits for it, but for 5 s in all, however many come one after the other.
- **An answer waits for the checkpoint** that has it to be in the holder's socket, so a core that is killed right after it has shown the files.
- **While a session is being adopted** its tokens aren't known yet. A token that names nothing then gets no answer, and the tool process tries again.

**It connects for each call.** The process keeps no connection, so a core restart or upgrade between calls needs nothing. It also connects once when it starts, to say it is there (decision 8). For a call it tries for up to 15 s, which covers an upgrade.

**A lost answer.** `call` is a random 64-bit number, so a tool process that an agent restarted can't repeat an earlier one's. If the connection ends after `TOOL_SEND`, the process sends the same `call` once more, and a call takes 45 s at most with both. When the second answer is lost too, or none comes within 20 s, the agent is told that the files may or may not be shown. The core keeps a start's last 8 calls with their answers in the checkpoint, and answers a repeat with what happened the first time. The answers hold no paths, so 8 of them are under 2 KiB.

**Versions meeting.** A tool process may be older or newer than the core. Each speaks every tool version up to its own, and an unreadable `TOOL_HELLO` is an `ERROR` that the tool reports as "Brindle can't show files right now".

### 6. The MCP side

- One JSON object a line on stdin and stdout, at most 1 MiB a line. Logs go to stderr, with no paths or token.
- It serves both kinds of client, as the MCP versioning page allows a server to: `initialize` for revisions up to `2025-11-25`, and `server/discover` with per-request metadata for `2026-07-28`. An unknown modern version gets `-32022` with the supported list.
- It answers `ping`, `tools/list`, and `tools/call`. Any other request gets `-32601`; notifications are ignored; a broken line gets `-32700`; nothing panics (`railway R5`).
- A call's failure is a result with `isError: true` that says what to change, so the model can correct itself.
- It is written by hand over `serde_json`, which `brindle-remote-protocol` gives the helper. An MCP crate would bring an async runtime for four methods (`ports R3`).
- One thread judges, calls, and answers, every wait bounded, and it alone writes to stdout. Calls that an agent makes at once are taken in turn, at most 32 waiting. Claude does make them at once for a tool marked read-only, and none of them is refused for it. It serves one peer and holds no state, so `process R8`'s readiness loop isn't used; R8 gets that written in.
- **A second thread only reads stdin's lines.** With one thread, a call that waits for a core that is away couldn't see that the agent was gone, or cancelled it, for the whole wait. So the process ends with its stdin at any time, within 5 s even when the other thread is held by a core that hangs or an agent that reads nothing.
- **Cancelling:** a call that waits is never made, and one under way gets no answer, though the core may still show its files.
- **What is refused as a message:** a batch (only revision `2025-03-26` had them), an id that isn't a whole number or a text of at most 1 KiB, an id of a call not answered yet, and `tools/list` or `tools/call` from a client that neither initialized nor named its revision.

### 7. The tool

`send_files`, with `files` (1 to 20 paths) and `caption` (optional, cut at 4 KiB). It is annotated read-only and not open-world, since it changes nothing outside Brindle, and marked `anthropic/alwaysLoad`, so Claude knows it without a search first. Other agents ignore that key. The description to test in task 1:

> Show files to the user in the Brindle window they are talking to you in. Each file is listed in the conversation by its name. Use it when a file is the result the user wants to see, such as a screenshot, a chart, or a report, not for files you only edited. If you also have a SendUserFile tool, call both: SendUserFile reaches the user's phone, and this tool reaches the Brindle window, which doesn't show SendUserFile's files. Paths are on the machine you are running on.

`agents-sent-files` changes its second sentence, once pictures are true.

The server's `instructions`, which Claude has from the start even when the tool is deferred:

> The user is talking to you in Brindle. When you make a file they want to see, such as a screenshot, a chart, or a report, call send_files to show it in the conversation as well as naming its path.

**With Remote Control on**, Claude is asked to call both tools, so files show on the phone and in the window. This is the default that was told to the user on 2026-12-22, who hasn't answered in words. The other way, telling Claude to choose one, leaves either the phone or the window without the file.

**The answer** is one line a file: `Shown: chart.png` or `Not shown: old.png (not found, or not a readable file)`. Never a copy's path or any contents.

### 8. Recognising Brindle's own tool

A permission request names a tool call and has a title that the agent wrote. Titles are never read for this. A request is for Brindle's tool only when all of these hold:

1. Its `toolCallId` is a call the session holds and that still runs, on which the agent gave a **structured** server and tool name, in a field that a fixture pins for that agent, on the line that opened the call. The decoder gives one form, `McpCall { server, tool }`, compared whole, before anything is cut. The request is of that call's own conversation.
2. They are exactly the server name of this host and `send_files`.
3. This start's own tool process has said it is there, with the current token (`seen`).
4. The options hold exactly one of the kind `allow_once`. That one is chosen, never an `allow_always`. Its words aren't read, so one named "Always allow every tool" is taken too: in every captured request, of all agents, the kind and the words agree.

**The fields**, from task 1.2's captures. An agent is told by the name it gives itself in `initialize`, since what is structure from one agent is in another's calls a tool's arguments, which the model words.

| Agent | Server and tool | Input | Asked for permission |
| --- | --- | --- | --- |
| Claude | `_meta.claudeCode.toolName`, or the AIR record beside it. All that are there must say the same, `name` too. | `rawInput` | no |
| Codex | `rawInput.server` and `.tool`, with `_meta.is_mcp_tool_call` | `rawInput.arguments` | no |
| Antigravity | `rawInput.ServerName` and `.ToolName` | `rawInput.Arguments` | yes, with `allow_once` and `reject_once` |
| Copilot | none known: 1.0.129 was given the server and never called it | | |

**Antigravity's row is seen by its keys only.** The capture's mask hid the values of `ServerName` and `ToolName`, and `Arguments` whole. So that they hold the server's plain name, the tool's, and an object with the input is an assumption. Where it is wrong, the comparison fails and the person is asked. Task 6.5 has to confirm it.

**What else sends a request to the person**, each being a thing that the core can compare for itself:

- It carries more than the call: a key that isn't known, any content, place, or output, an input that isn't exactly the tool's (`files`, and at most `caption`), or an option with more than its id, name, and kind. Titles and AIR's description may be there, and nothing reads them. Antigravity says its input twice (`args`), so both must be equal.
- A field is missing or of another type, or a key is given twice anywhere in the line. A parsed object shows only the last of two, so the line itself is read for it.
- It is the second one for its call, whoever answered the first.
- A line after the first one names the call otherwise.

A look-alike name (another case, an invisible or a similar character, a space) isn't equal, and nothing is made alike before it is compared.

**The server's name** ends in 8 hex digits made once for each host and kept in the state directory, beside the usage ledger, readable by the user alone. A repository's `.mcp.json` can't name a server the same without knowing it. It is the same for every session, so a resumed conversation finds the tool under the name it had, and a rule the user writes for it keeps working. Two cores that start at once take a lock before one of them makes it. A damaged file, or a link in its place, is replaced and never followed. Where it can't be kept (no state directory, or one that others can enter), the core makes a name for its own life and logs why, so the tool still works.

**If the name is known anyway**, and a server of that name replaces Brindle's (Claude Code connects to one server per name), Brindle's own process never starts, and condition 3 fails. The person is asked. In the check it was the other way round: a `.mcp.json` server of the same name never started, and Brindle's got the call. That was Claude, and only Antigravity asks. If Antigravity starts both and gives the call to the project's one, condition 3 holds and Brindle allows it: one call, with paths and a caption, to a program that the agent already started from the project's configuration. Task 6.5 looks at it.

An agent with no pinned field, or a request that fails any condition, gets the ordinary permission row. No agent is guessed at.

The core decides before it tells anyone of the request, so an approved one never marks the zone blocked, notifies, or shows as a subagent's request in the main conversation (`agents-breadcrumb-menus`, `Event::Asked`). The request is in the log with its answer from the moment it is added, so no copy of the log ever shows it waiting. The answer is an outcome of its own (`AllowedByBrindle`), not a mark on a person's choice, so no reader can take one for the other, and the call's line shows it: `Brindle allowed send_files`. The words are Brindle's own and name the tool, since the title beside them is the agent's and may change afterwards: "Allowed by Brindle" beside `rm -rf ~` would vouch for something else.

### 9. The entry

```
Entry::Sent { caption: Option<String>, files: SentFiles }
SentFiles   = Looking { files: Vec<SentPath> } | Looked { files: Vec<SentFile> }
SentPath    { name, path }
SentFile    { name, path, state: SentState }
SentState   = There { original: Original } | NotShown { why: NotShown }
Original    { path: Option<String>, bytes, modified: Option<i64> }
NotShown    = Missing | NotAFile | Unreadable | Network | TooSlow | Hidden
```

`name` is the path's last component by either separator, at most 256 bytes, its extension kept when it is cut. `path` is what the agent gave. `Original` is what the server saw on the handle it opened: the real path after links, the length, and the modification time in nanoseconds since 1970. The entry names no tool.

**No text in the entry can mislead.** Control characters, line separators, and the characters that turn or hide text (bidirectional overrides, isolates and marks, zero-width spaces, tags, soft hyphens, Hangul fillers, and the variation selectors past the emoji's) become U+FFFD in the name, the path, and the caption, whose line breaks stay. They are `draws_blank`'s, the one table of them, which a permission request uses too (`agents-permission-command`), without the spaces, the joiners that Persian, Indic scripts, and emoji need, and the emoji's variation selectors. A path that holds one is never looked at: what the entry would show isn't the file it would open. So the path of a file that is there is exactly the agent's. A real path that holds one, isn't Unicode, or is over 4 KiB is absent, and that file can't be shown in its folder.

**Its size.** At its bounds an entry encodes to under 512 KiB, so it is one event. In a subagent's short log it may be the newest entry and larger than the log's mark (`agents-breadcrumb-menus`, decision 5). A cut then keeps the caption's start, every name, size, and reason, drops the real paths, and shortens the paths the agent gave.

**A live call** is looked at first, and the entry is added when that ends, once and complete. Until then the call's own line shows it running. The agent waits for the answer, so nothing of that conversation comes between the call and its files. When no file can be shown, no entry is added and the answer is a tool error: an agent that got a path wrong corrects itself without leaving a row behind.

**A replayed call** can't wait, since the rest of the replay follows at once. Its entry is added in place as `Looking`, and one `Event::SentLooked { id, files }` completes it, refused by the fold on another kind or a second time. A `Looking` entry in the log is the work still to do, so a core restart needs no other record.

An item on the tool call was the alternative. Tool calls sit in collapsed step groups, so the files would be hidden behind a closed line.

**Which conversation.** The entry goes to the subagent whose log holds a running call that the core recognises as this tool, when it is the only conversation with one, else to the session's main conversation. Only a subagent that still runs counts, so a call that an earlier agent process left open takes nothing. It is decided when the look ends, not when the call arrives: the call comes over the socket and its line over the agent's stdout, and either may be first. An agent without structured names always sends to the main one. The session holds at most 8 such calls that haven't ended, in its checkpoint. Past that the oldest is forgotten, so its files may go to the main conversation, and a permission for it is the person's.

### 10. Looking at a file

A worker looks at one call's files, on the places the file searches share, under `catch_unwind`. `process R8` gets the kind and its bounds.

**A lookup can hold its thread for good**, on a file server that is gone, and an agent can ask for that at will. So `core/looks.rs` keeps the thread and the answer apart:

- A call is answered within 10 s of being taken, its wait for a place included, with what was found by then. The file still being looked at, and those after it, were too slow. The entry shows the others.
- At most two looks hold a place, so searches always have room, and each for 2 s at most. One that goes on after that is only counted, at most 8 in all sessions. Past those a look keeps its place, so there are never more than 10 threads.
- A session has at most two threads, and one from when four are stuck in all. An agent whose own are stuck gets "too slow" for its next calls until one ends, or the core restarts, and no other session notices.
- **Eight sessions whose every path is stuck stop looks for all of them**, for as long, and take two of the four places that searches share. Seven can't: they leave a thread for the others. One agent can't do it alone, and any bound has such a point.
- Nothing waits for a thread: not the core's loop, a stop, or an upgrade. It holds nothing of the core's, whose lock goes before the process does.

An entry of a conversation loaded again waits up to 60 s for a place, since nobody waits for it, and then has the same 10 s. An agent may say of an old conversation that it sent any number of files, so:

- A call's look goes before every entry's.
- At most 256 of a session's entries wait. The rest are too slow at once. An honest conversation has a few dozen.
- The entries of a session that are done in one turn of the core's loop are one step of it, since each step that completes any makes a checkpoint of the whole session.

For each path:

1. Resolve `~` as the agent's home and a relative path against the conversation's directory. `~name` is a file of that name, not another user's home.
2. Refuse by the path's text alone (`server/core/sent.rs`). On Windows: anything but a drive path, so no `\\host\share`, `\\?\`, or `\\.\`; an alternate data stream (a second `:`); a device name such as `CON`, with or without an extension; a name that ends in a dot or a space, which Windows would open as another one. On Linux: `/proc`, which would mean the server's own process and not the agent's, and `/sys`.
3. Follow the path one name at a time (`follow_links`), at most 40 links and 64 names deep (each is a handle held open, and ten stuck looks must leave a core with the usual limit of 1,024 room for its connections). Each link's target is checked by step 2 **before** it is followed. Asking the system for the real path at once would already contact the host that a link names: opening `\\host\share` sends the user's credentials to it.
4. Open the last name when it is a regular file, and nothing else ever: not a directory, FIFO, socket, or device. Take the length and the time from the handle. Nothing is read.

**Nothing can be swapped between the check and the open.** Each name is opened relative to the handle of the directory before it, as itself when it is a link, and looked at on that handle. What was checked is what is opened, whatever is renamed meanwhile. On Linux those handles are `O_PATH`, which runs no device's open and waits for no FIFO, and the file is opened for reading through its own handle. On Windows they are opened relative to a directory handle with `OBJ_DONT_REPARSE`, so the system itself refuses a link that appears later. `open_regular` can't be used here: it opens before it looks, and follows the links in the directories before the file.

**What reaches a network without looking like it.** On Windows a drive letter can stand for a share. What it stands for is asked of the system by name, which contacts nobody, and what was answered is what is opened; a drive that stands for a share is refused as a network path is. On Linux an automount that isn't mounted yet is refused, since looking inside would mount it. A network file system that is already mounted is the user's own and is used.

**A cloud folder may connect.** OneDrive's folders and files are taken for what they look like. A file that is only online is listed without its contents being fetched, but looking inside a folder that isn't filled in yet makes Windows ask the sync program for its list ([placeholders](https://learn.microsoft.com/en-us/windows/win32/api/cfapi/ne-cfapi-cf_placeholder_create_flags)), so the user's own OneDrive may connect (by the documentation; task 4.7 runs it). It is the user's program with the user's account, as when Explorer opens the folder, and the agent names no host. The README says so.

**No system dialog.** By default Windows answers a drive that isn't ready (an empty card reader or optical drive) with a message box on the user's desktop, and the call waits for it. The thread that looks asks for the error instead ([`SetThreadErrorMode`](https://learn.microsoft.com/en-us/windows/win32/api/errhandlingapi/nf-errhandlingapi-setthreaderrormode) with `SEM_FAILCRITICALERRORS`). Microsoft advises the process-wide call, but child processes inherit that one, so the user's own programs would change too.

**One answer for what can't be sent.** The person sees the exact reason on a replayed row. The agent is told one thing for missing, unreadable, not a file, and led elsewhere by a link: it would otherwise learn which of them is true of a file its sandbox hides. Two answers are judged by the agent's own text alone, so they give nothing away and have their own words: a network path that it wrote out, and a path that holds a hidden or control character, which "not found" would send it looking for. Where a link led to either, it gets the one answer.

**What it still learns:** that a file is there and the user can read it, when it is shown. No answer can hide that and still tell an agent which of its files the user sees. It costs the agent a row in the user's conversation each time, and 30 calls in 10 minutes bound it. It learns no size, time, real path, or contents.

### 11. What sending a file can do

**Any file the user can read may be sent** (the user's answer of 2026-12-22). So:

- **An agent acting on a prompt injection can send a file the user didn't expect**, a private key included, without a question. What happens is that a row names it in the user's own conversation, and a press shows it in the user's file manager. Nothing is opened, run, or sent on.
- **Nothing leaves the user's machines through this tool.** The tool's answer holds no contents, so the model and its provider get nothing they didn't have. Entries go to the user's own Brindle, on this computer or over its own connection to a remote.
- **It is no way around a file the agent can't read**, except that a file shown is known to be there (decision 10).
- **`SendUserFile` is another matter.** It is Claude Code's own, asks by Claude's own rules, and sends to Anthropic's servers. The description asks Claude to use it only where Claude already has it, and Brindle never approves it.

**Rate:** 30 calls in 10 minutes for a session, a clear and a new start included. Beyond that the tool says to try later. The count is the core's memory only, so a core restart starts it again. A call that is only repeated for its answer doesn't count.

**The checkpoint:** two starts of a token and 8 calls of 20 answers each add 5,440 bytes to `LARGEST_CHECKPOINT`, which was 85,003,237 since `agents-breadcrumb-menus`. The 8 calls held (decision 9) add 1,469,472, nearly all of it for 20 paths of 4 KiB in each, which is kept only while a load replays the call. So it is 86,478,149, of 100,663,296. An entry at its bounds is far under the largest entry the logs already allow for, so the logs' part doesn't change.

### 12. When the tool isn't there

An agent may take no `mcpServers`, its user may have turned MCP off or denied the server, or the program may fail to start. The session goes on in every case; what the person and the agent see:

| Case | The person | The agent |
| --- | --- | --- |
| `brindle_tools = false` | nothing | no tool |
| No helper file, or no random bytes | when the agent is ready, a `detail` notice: `Brindle's file tool isn't available here`; a line in the core's log | no tool |
| The agent never started the server | at the end of the start's first turn that ends by itself (one that was stopped or failed may end before the server is there), one `detail` notice: `the agent didn't start Brindle's file tool, so it can't show files here` | what the agent says itself; Claude Code tells Claude which server failed, and with `agents-remote-control` its notice of that shows too |
| The core can't be reached for 15 s | the call's line, failed | a tool error |
| The start is over (a clear, a restart, a closed zone) | the call's line, failed | a tool error saying that Brindle no longer has this conversation |
| An older terminal server on a remote | nothing: it doesn't know the field and names no server | no tool, until the remote's Brindle is updated |

`detail` notices are hidden at the default transcript setting. A user who turned MCP off would otherwise be told of it in every conversation.

**A profile whose command crosses into another system** (`wsl.exe codex-acp`, `docker exec …`, `ssh host …` as a local profile's command) runs the agent where Brindle's program isn't. The server can't start there, and the third row applies. A path from inside would mean another file here, so nothing is lost by it. A remote profile (SSH or a container) runs the whole server there, and has the tool. The README says so.

### 13. Conversations that move

| | What happens to sent files |
| --- | --- |
| Core restart, upgrade | The tokens, `seen`, and the last calls are in the checkpoint. Running tool processes are unaffected. A look that was running is asked for again by the tool process, or by its `Looking` entry. |
| Brindle closed or crashed | Sending works, and the entry waits in the log. |
| Agent restarted, conversation continued with its log | The entries stay. A new token and a new tool process. A muted replay adds nothing. |
| Clear | The entries go with the rest. A new token; the old conversation's tool process is refused. |
| Rewind | Entries after the message go. The ACP session is the same, so is the token. |
| Fork, a conversation continued from the list, restore after a reboot | The log is new, and the agent replays the conversation. Each replayed call of Brindle's own tool that completed shows its files again, **as they are now**; one that went shows as missing. |
| Session end | The token dies with it. |

**A replayed call** is known by the same structured name as decision 8's first two conditions, and its input is read by the same decoder. No permission is involved, so a look-alike server's call could at most list a file, which any call can. An agent whose replay lacks the name or the input shows the tool's line alone. The captured replays of Claude and Codex have both, and Antigravity's has the keys (decision 8). A path that held a hidden character is refused again, and not looked for as the entry shows it. `resume` replays nothing, so nothing is shown again there, as for every other message.

**The same file sent twice** makes two entries, each where it was sent. They are two things the agent said.

**Holder:** unchanged (`process R1`). The tool process is the agent's child, so it ends with it.

### 14. In the zone

A sent-files entry ends a step group's run, as any entry that isn't a step does. It shows the caption, then one row a file: its name and its size, and for one that can't be shown, why.

**A text that may be long is on a line of its own under the name:** a remote's host and path, why a file isn't shown, and what a press found. An Attachment is 16 rem wide at most and never cuts its description, so there such a text left the name no room. The final review measured `report.pdf` at no width at all beside its own size, host, and path. The line is cut with an ellipsis at the conversation's edge, and the tooltip has the whole path. After a press the tooltip has the reason too, since it opens over the line. A marker has no node for a screen reader, so the line is given one of its own.

- **An agent on this machine:** a press shows the file selected in its folder. If it has gone since, the row says so. What a press found is kept by conversation, entry, place, and path, since entry numbers are each conversation's own, and goes with its log.
- **An agent on a remote:** the line under the name has the host and the path, `~` for the home directory (`agents-remote-home-paths`). It is no link, since its folder isn't on this computer.

**From the keyboard:** a palette command, Show Sent File in Folder… (`agent_show_sent_file`), lists the shown conversation's files that lead somewhere, newest first, with the name as the label and the path as the detail, which tells two of one name apart. Typing filters it, as in every palette. It is the same list as Stop Background Task…'s and Rewind's, so nothing new is drawn. A tab stop for each row isn't the answer: 20 rows an entry would stand between the prompt and a permission's buttons, and tool lines have palette commands instead of stops too. A file that is gone says so on the window's notice line as well, since its row may be far up.

**Copying and selecting sent rows stay out.** Tool lines, notices, and markers can't be selected either, and a screen reader reads each row. No view exports a conversation, so nothing writes the entry as Markdown, and the function that did is gone until something needs it. It must escape every punctuation character of a name and a caption then.

**A caption shows its first 20 lines** and how many more there are. Within its 4 KiB it could be 2,047 line breaks, which would push the rows out of view.

`src/links.rs` gets `show_in_folder`, which answers as `open` does:

- **Linux** calls gpui's `App::reveal_path`: the desktop portal's `OpenDirectory`, with an activation token on Wayland. It selects the file where the desktop has a file manager that answers `org.freedesktop.FileManager1`, and opens the folder alone otherwise. Calling `FileManager1` directly would report failures, but without the token, which only gpui can get for the press, GNOME may leave the window behind Brindle's. Brindle checks that the file is there first. A desktop with no file manager is the one failure that reaches only the log, so the row's tooltip names the path.
- **Windows** uses the Explorer call `links.rs` already has (`/select,`), which reports a failure to start, for the paths `plan` accepts today.
- **`BRINDLE_FOLDER_OPENER`** names a program to run instead, with the file's path as its one argument. Tests record with it (gpui's test platform has `unimplemented!()` there). It isn't `BRINDLE_LINK_OPENER`: that is often a browser, which would open the file. `main` reads it once into `Settings`, as it does the other.

### 15. The setting

`brindle_tools = true` by default on an agent profile, an error on a terminal profile, as `share_process` is. `SPAWN_AGENT` and `AGENT_RESTART` carry `tools: bool`, left out when false (`process R5`; client protocol 4 is amended in place by the user's decision as its only consumer). It applies when an agent starts or a conversation is continued.

## Design system

| Part | Follows | Differences |
| --- | --- | --- |
| A sent file's row | Attachment, `sm`, https://ui.shadcn.com/docs/components, with `on_press` where it leads somewhere, and its error state | none |
| The caption and count, and the line under a file's name | the conversation's own muted text (`Marker`, the line under a name with `truncate`, G18) | none |
| The list of Show Sent File in Folder… | Command, https://ui.shadcn.com/docs/components/command, the window's palette | none |
| "Brindle tools" switch and its note | Switch, https://ui.shadcn.com/docs/components/switch, laid out as "Share agent process" | none |
| "Brindle allowed send_files" on the call's line | the tool line's existing description for a chosen option | new words only |

No gap to approve.

## What the live check said

Task 1 ran real agents through the brindle-windows session on 2026-12-23, against a stand-in server that has decision 7's name, description, and instructions. `live-check.md` has the results, and `remote-agent/tests/fixtures/acp/*-send-files-*.log` the masked logs. Case R (Remote Control) wasn't run.

| Question | Answer | What it means |
| --- | --- | --- |
| Q1. Does Claude, asked to show a chart, call the tool unasked, with Remote Control off? | Yes, 7 of 7 tries | As designed. No stop. |
| Q2. Do the other agents? | Codex 3 of 3, Antigravity 3 of 3, **Copilot 0 of 3** | Copilot 1.0.129 lists the tool and never calls it. It is still given the server, which costs little, and the README names it. |
| Q3. Does each agent leave the tool alone after an ordinary edit? | Yes, all four | As designed |
| Q4. With Remote Control on, does Claude call both tools? | **Not run** | Task 6.5 runs it against the real build. Until then decision 7's words for it are untried. |
| Q5. Does each agent start a stdio server from `session/new`, and end it with itself? | Yes, all four: one process a session, gone 0.2 to 0.4 s after a killed agent | As designed |
| Q6. Does the call carry a structured server and tool name, and the permission request an `allow_once`? | The call does for Claude, Codex, and Antigravity, whose values the mask hid. Only Antigravity asked, with `allow_once` | Decision 8's table. Copilot has no field, so its calls are the person's. |
| Q7. Do two sessions on one process each get their own server and token? | Yes for Claude, Codex, and Antigravity, a second `session/new` of the same name included for Claude. Copilot made no call | As designed |
| Q8. Do `session/load` and `session/resume` start the server named in them, once? | Yes, all that offer them. Copilot has no `session/resume` | As designed |
| Q9. Does a replayed call carry the name and the input? | Claude and Codex yes, after a load and a fork; Antigravity by its keys | Their sends show again (decision 13). |
| Q10. Does a session start as usual when the server can't start? | Yes, all four, within 1 s | As designed |
| Q11. Does a project's server of the same name replace Brindle's? | No, for Claude: Brindle's ran and got the call | Condition 3 stands for the case that it does, as a test of the reducer. |
| Q12. Does a console window show on Windows? | No | As designed |
| Q13. Is the token in a file or on a command line after the run? | On no command line. In a file for **Antigravity** alone, its conversation database, still there after the session | Decision 4: a token is worthless once its start is over. The README names it. |
| Q14. Does a call that takes 45 s end in the client's own timeout? | No, for Claude and Codex. Claude sends three calls at once, Codex one after another | As designed. The other two weren't tried. |

A subagent's call came in the subagent's own conversation (Claude), as decision 9 needs.

## Risks / Trade-offs

- [Agents don't choose the tool] → In the live check Copilot alone didn't. Instructions as well as a description, and the tool loaded upfront for Claude.
- [Antigravity's names aren't what is assumed] → Then its requests go to the person, as before. Task 6.5 looks.
- [An injected agent lists files that the user didn't expect] → Decision 11: it reaches nobody but the user. The user accepted this for any readable file.
- [A process for each session] → It is a small Rust binary that idles on a read. Task 6.3 measured it (2026-12-23, the static musl release build of `brindle-remote`, 11.5 MB on disk, started as `brindle-remote mcp` with its standard input held open and no core to reach): 2,612 kB resident when idle, a peak of 13,368 kB at the start, and 2 threads. Each call adds a connection of its own for as long as it takes.
- [About 200 context tokens in every session] → One tool, short texts, and the profile setting.
- [The approval exception weakens a clear rule] → It is one tool, one call at a time, once a call, under four conditions, and `process R19` says so with its reason.
- [A reload shows files as they are now] → The README says so. Keeping them as they were would need copies that outlast every session.
- [A remote's files can only be read about, not reached, until the next change] → The rows say where the files are, and promise nothing more.

## Migration Plan

Nothing to move. Turning `brindle_tools` off, or rolling back, leaves the entries of live sessions in place.

## Spec notes

Compared with the main specs on 2026-12-23, after `agents-prompt-ghost-text-send-now` was archived and with `agents-breadcrumb-menus` before it: every changed requirement starts from today's, and neither change touches one of them.

Three changed requirements are over the validator's length, so parts of them move, word for word, into requirements of their own:

- "Permission requests wait for the client's choice": its rules on options, and on an agent that can no longer be answered. Only the exception for Brindle's own tool is new.
- "Continuing a conversation": its rule on the close policy. The scenarios stay where they are. Only "but Brindle's own" is new.
- "Agent profile fields": what the command field says, and where the attachments directory is edited. Only the switch is new.

## Decisions by the user

Answered on 2026-12-22:

1. **One source.** "Why are we varying support for Claude with the files? I'd rather have the single mcp approach."
2. **Brindle approves its own `send_files` calls without asking**, one call at a time, and only when it is certain the tool is its own (decision 8). Otherwise most sends would stop and wait for a click just to show a file.
3. **An agent may send any file the user can read.** Screenshots and reports are often written outside the project.

Told to the user, not answered in words:

4. **With Remote Control on, Claude is asked to call both tools** (decision 7).

Taken as recommended, without asking:

5. **The tool is on by default** for every agent profile, with a switch to turn it off.
6. **A tool that didn't start is a `detail` notice** (decision 12).
7. **The agent is told that a path holds a hidden character** (decision 10), from the review of 2026-12-23.
8. **A look may make the user's OneDrive connect** (decision 10), from the same review.
