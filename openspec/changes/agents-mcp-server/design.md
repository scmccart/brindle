# Design

## Context

See proposal.md for why. What matters from the code and the specs:

- `acp/v1/encode.rs` writes `"mcpServers":[]` in `session/new`, `session/load`, `session/resume`, and `session/fork`. All agents must take stdio servers (ACP schema 1.22.0).
- Advertised beyond stdio, in the captured `initialize` answers: HTTP by Claude, Codex, Copilot, and the newest Antigravity; MCP over ACP by Claude and Codex only, and the schema marks it unstable.
- A stdio server given in `session/new` has worked with Claude once: `scripts/capture-air.py`'s `mcp-skill` scenario. Its call carries `_meta.claudeCode.toolName: "mcp__capture__echo"`, `name`, and, with AIR, `_meta.jetbrains.air.mcp: { server, tool }`. No such capture exists for the other agents.
- The core listens on one socket or pipe, checks that a peer runs as its user before reading, and closes a connection that sends no `HELLO` within 5 s.
- **Any process of the user can already connect to the core** and drive every session. The agent is such a process.
- A fork is made in the source's process, then closed and loaded again for its own zone (`agents-shared-process`, decision 8).

## Goals / Non-Goals

**Goals:**
- The same tool for every agent, local or remote, on Linux and Windows.
- A file always lands in the conversation whose agent sent it.
- Nothing the tool does gives an agent access it didn't have.
- A failure of the tool never fails the session.

**Non-Goals:**
- Protecting the server from the user's own processes. The socket's owner check is that boundary, and this change leaves it where it is.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| MCP messages and what each gets as an answer | pure | `remote-agent/src/server/mcp/protocol.rs` |
| Reading stdin, calling the core, writing stdout | shell | `remote-agent/src/server/mcp.rs` |
| The tool protocol's messages | pure codec | `remote-protocol/src/tools.rs` |
| Which server a session is given; whether a permission is its own tool's | pure reducer | `acp/reduce/tools_server.rs` |
| Rate limits, repeated calls, which session a token names | pure | `server/core/tools.rs` |
| The connection, and starting the copies | shell | `server/core/clients.rs`, and `agents-sent-files`' copy worker |

`server/mcp` is a role beside the core and the holder. It names neither, and uses `server/conn.rs` and `server/platform/` (`ports R5`, `R15`).

## Decisions

### 1. Transport: stdio

| | stdio | HTTP on localhost | MCP over ACP |
| --- | --- | --- | --- |
| Agents | all, by the ACP schema | four, by what they advertise | Claude and Codex |
| Stability | stable | stable | unstable in the schema |
| New surface | none: a child process and the socket the core has | a listening port any local user can reach, guarded by a token alone | none |
| Dependencies | none | an HTTP server, by hand or a crate | the schema crate's unstable feature |
| Cost | one small process a session | none | none |
| Knows the calling subagent | no | no | yes, when the agent says |

Stdio is the one that covers every agent. MCP over ACP is better for the agents that have it, and `protocol.rs` answers messages without knowing where they came from, so it can be added when it is stable.

### 2. What the agent is told

```json
{ "name": "brindle-3f9c2a1b",
  "command": "<the core's own helper>", "args": ["mcp"],
  "env": [ {"name": "BRINDLE_TOOLS_ENDPOINT", "value": "<socket or pipe>"},
           {"name": "BRINDLE_TOOLS_TOKEN", "value": "<32 hex digits>"} ] }
```

- It goes in `session/new`, `session/load`, and `session/resume`, for each session on a shared process separately. A clear's `session/new` names the same one. `session/fork` stays empty, because the fork is loaded again with its own.
- **The command** is the core's own image, its path taken when the core starts. On Windows that is the per-build copy, so an install is never blocked. The core checks that the file exists each time, and leaves the server out with a log line when it doesn't.
- **An old copy:** a session's agent runs under its holder, whose build's copy stays while the holder does. The one gap is an agent restarting the server from a copy pruned since. The tool then fails as any missing server does, until the agent is started again.
- Whether a session gets the server isn't part of the shared process's key: it is a session's list, not the process's.

### 3. The token names the session; it isn't a lock

The core makes 128 random bits for each session each time its agent starts, and keeps them in the session's state. It says which conversation a call belongs to. It stops a mix-up between sessions, and a tool process left over from an earlier run.

It is not a defence against the user's own processes, since those can already use the core's socket. So it isn't treated as a password, but it isn't scattered either:

| Place | Who can see it |
| --- | --- |
| The ACP line to the agent | the agent, which needs it |
| The tool process's environment | the user's processes and root |
| The agent's own files | whatever the agent writes there (task 1 looks) |
| The session's checkpoint | in the holder's memory, never on disk |
| Logs, dumps, the transcript, `sessions` output | never: `ToolToken`'s `Debug` prints `[token]`, and the ACP line isn't logged |

It is never on a command line. A new agent start makes the old one useless, as does the session's end.

### 4. The tool protocol

The tool process speaks its own small protocol on the core's socket, version 1, negotiated as the others are (`process R4`):

- `TOOL_HELLO { versions, token, build }` in place of `HELLO`, answered by `TOOL_WELCOME { version }` or `ERROR`.
- `TOOL_SEND { req, call, files, caption }`, answered by `TOOL_SENT { req, files: [{ path, shown | why }] }` or `ERROR`.

A tool connection isn't a client. It can send nothing else, sees no session, isn't counted when the core decides to exit, and doesn't change who has a session attached. At most 2 are open for a session.

**It connects for each call.** The process keeps no connection, so a core restart or upgrade between calls needs nothing. It also connects once when it starts, to say it is there (decision 7). For a call it tries for up to 15 s, which covers an upgrade.

**A lost answer.** If the connection ends after `TOOL_SEND`, it sends the same `call` number once more. The core keeps the last 8 call numbers of a session with their entries, in the checkpoint, and answers a repeat with what happened the first time.

**Versions meeting.** A tool process may be older or newer than the core. Each speaks every tool version up to its own, and an unreadable `TOOL_HELLO` is an `ERROR` that the tool reports as "Brindle can't show files right now".

### 5. The MCP side

- One JSON object a line on stdin and stdout, at most 1 MiB a line. Logs go to stderr, with no paths or token.
- It serves both kinds of client, as the MCP versioning page allows a server to: `initialize` for revisions up to `2025-11-25`, and `server/discover` with per-request metadata for `2026-07-28`. An unknown modern version gets `-32022` with the supported list.
- It answers `ping`, `tools/list`, and `tools/call`. Any other request gets `-32601`; notifications are ignored; a broken line gets `-32700`; nothing panics (`railway R5`).
- A call's failure is a result with `isError: true` that says what to change, so the model can correct itself.
- It is written by hand over `serde_json`, which `brindle-remote-protocol` gives the helper. An MCP crate would bring an async runtime for four methods (`ports R3`).
- It reads, calls, and answers on one thread, every wait bounded, and exits when stdin closes. It serves one peer and holds no state, so `process R8`'s readiness loop isn't used; R8 gets that written in.

### 6. The tool

`send_files`, with `files` (1 to 20 paths) and `caption` (optional), annotated read-only and not open-world, since it changes nothing outside Brindle. The description to test in task 1:

> Show files to the user in the Brindle window they are talking to you in. Images appear as pictures; other files appear as links that show the file in the user's file manager. Use it when a file is the result the user wants to see, such as a screenshot, a chart, or a report, not for files you only edited. If you also have a SendUserFile tool, use that one instead: it reaches the user's phone too, and Brindle shows its files as well. Paths are on the machine you are running on.

The result is `Shown: chart.png` or `Not shown: big.iso (over 50 MiB)`, one line a file. Never a copy's path or any contents.

**Which conversation.** The entry goes to the conversation whose running call the core recognises as this tool (decision 7), a subagent's when exactly one has such a call, else the session's main one.

### 7. Recognising Brindle's own tool

A permission request names a tool call and has a title that the agent wrote. Titles are never read for this. A request is for Brindle's tool only when all of these hold:

1. Its `toolCallId` is a call the session holds, on which the agent gave a **structured** tool name in a field that a fixture pins for that agent. For Claude that is `_meta.claudeCode.toolName`.
2. That name is exactly `mcp__<server name>__send_files`.
3. This session's own tool process has said it is there with the current token since this agent started.
4. The options hold exactly one of the kind `allow_once`. That one is chosen, never an `allow_always`.

**The server's name** ends in 8 hex digits made once for each host and kept in the state directory, readable by the user alone. A repository's `.mcp.json` can't name a server the same without knowing it. It is the same for every session, so a resumed conversation finds the tool under the name it had.

**If the name is known anyway**, and a server of that name replaces Brindle's, Brindle's own process never starts, and condition 3 fails. The person is asked.

An agent with no pinned field, or a request that fails any condition, gets the ordinary permission row. No agent is guessed at.

The core decides before it tells anyone of the request, so an approved one never marks the zone blocked, notifies, or shows as a subagent's request in the main conversation (`agents-breadcrumb-menus`, `Event::Asked`). The approval is in the log as any answer, marked as Brindle's, so it can be seen on the call's line.

### 8. What sending a file can do

`agents-sent-files` decides what is copied: regular files only, links followed, no network or device paths, and limits. For this tool:

- **Any file the user can read may be sent** (the user's decision 2). It goes only to the user's own Brindle, and the agent gets no contents back.
- **The gain for a confined agent** is one bit: whether a file its sandbox hides exists, from "not there" or "can't be read". So the tool gives one answer for both: "not found or not readable".
- **The copies** are in the store the agent is never told of.
- **A prompt injection** can at worst show the user an unwanted file. Nothing is opened, run, or sent on by showing it.

**Rate:** 30 calls in 10 minutes and one at a time for a session. Beyond that the tool says to try later.

### 9. Remote hosts, and what restarts do

On a remote the relay's host runs all of it: the agent, the tool process, and the core. The files come over the connection Brindle has.

- **Core restart or upgrade:** the token, the last calls, and whether the tool process has said it is there are in the checkpoint. Running tool processes are unaffected.
- **Agent restart or continue:** a new token and a new tool process.
- **Holder:** unchanged (`process R1`). The tool process is the agent's child, so it ends with it.
- **Brindle closed:** sending works, and the entry waits in the log.

### 10. The setting

`brindle_tools = true` by default on an agent profile, an error on a terminal profile, as `share_process` is. `SPAWN_AGENT` and `AGENT_RESTART` carry `tools: bool`, left out when false (`process R5`; client protocol 4 is amended in place by the user's decision as its only consumer). It applies when an agent starts or a conversation is continued.

## Failures

| Failure | Where it shows |
| --- | --- |
| The agent can't start the server | whatever the agent reports; the session goes on |
| No helper file, or no random bytes | a line in the core's log; the session starts without the tool |
| The core can't be reached for 15 s | an `isError` result |
| A bad token, or a session that ended | an `isError` result saying that Brindle no longer has this conversation |
| A file that can't be shown | its line in the result, and its row in the entry |

## Design system

| Part | Follows | Differences |
| --- | --- | --- |
| "Brindle tools" switch and its note | Switch, https://ui.shadcn.com/docs/components/switch, laid out as "Share agent process" | none |
| "Allowed by Brindle" on the call's line | the tool line's existing description for a chosen option | new words only |

No gap to approve.

## What task 1 can change

The check runs real agents through the brindle-windows session, with a stand-in server that has decision 6's name and description, before the server is built.

| Result | What it changes |
| --- | --- |
| Claude, asked for a chart with Remote Control off, doesn't call the tool in most tries | Reword the description and try twice more. If it still doesn't, stop and take it to the user. |
| With Remote Control on, Claude picks `send_files` over `SendUserFile` | Reword. If it goes on, give that session no Brindle server while `SendUserFile` is offered, which needs a way to see that. |
| An agent doesn't start a stdio server | That agent gets none, and HTTP is looked at again for it. |
| An agent's call has no structured tool name | That agent has no automatic approval. |
| A project's server of the same name replaces Brindle's | Condition 3 holds as designed; the fixture becomes its test. |
| A server given again on `session/load` starts twice, or restarts the agent's query | The list is kept the same across a load, or left out of it. |
| A console window flashes on Windows | The role is started through a windowless launcher. |
| The token is written to a file or a command line by an agent | Named in the security notes, and that agent's exposure is taken to the user. |

## Risks / Trade-offs

- [Two tools for the same thing on Claude] → The description, and task 1.
- [A process for each session] → It is a small Rust binary that idles on a read. Task 5.3 measures its memory.
- [Tool lists use context tokens in every session] → One tool with a short description, and the profile setting.
- [The approval exception weakens a clear rule] → It is one tool, one call at a time, under four conditions, and `process R19` says so with its reason.

## Migration Plan

Nothing to move. Turning `brindle_tools` off, or rolling back, leaves sent-files entries in place.

## Spec notes

"Permission requests wait for the client's choice" is over the validator's length for a changed requirement. Its rules on options and on an agent that can no longer be answered move, word for word, into two requirements of their own. Only the exception for Brindle's own tool is new.

## Decisions by the user

Answered on 2026-12-22, both as recommended:

1. **Brindle approves its own `send_files` calls without asking**, one call at a time, and only when it is certain the tool is its own (decision 7). Otherwise most sends would stop and wait for a click just to show a picture.
2. **An agent may send any file the user can read.** The file goes only to the user's own window, and screenshots and reports are often written outside the project.

Taken as recommended, without asking:

3. **The tool is on by default** for every agent profile, with a switch to turn it off.
