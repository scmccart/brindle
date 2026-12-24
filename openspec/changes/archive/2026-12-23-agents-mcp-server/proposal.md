# Proposal

**Depends on:** nothing unfinished. It builds on `agents-shared-process`, `agents-tool-content`, and `agents-remote-home-paths`, all archived.
**Next:** `agents-sent-files`, which shows what this change records as pictures, and brings a remote's files to the user's machine.

**Status:** asked for by the user on 2026-12-22: "ACP lets us send an MCP config with the init, right? Let's add a Brindle one and see if it'll use it to send files to the conversation. This is a major change, so we'll need to design it well." Rewritten the same day after the user's decision on sources: "Why are we varying support for Claude with the files? I'd rather have the single mcp approach."

## Why

Agents make files the user wants to see: a screenshot, a chart, a report. In an agent zone they are only a path in a message or a tool call's line. Every ACP session start carries a list of MCP servers, which Brindle sends empty, so Brindle can give every agent, on this computer or a remote one, the same way to send a file to the user.

Claude Code has a tool of its own for this, `SendUserFile`. Brindle doesn't read it: it exists only with Remote Control or the desktop app, and one way for every agent is what the user chose.

Whether agents choose Brindle's tool was unknown, so a live check came before anything that depends on it (`live-check.md`, 2026-12-23): Claude, Codex, and Antigravity do, and Copilot doesn't.

## What Changes

- **Brindle gives each agent session an MCP server**, `brindle-remote mcp`, started by the agent over stdio on the agent's host. It is named in `session/new`, `session/load`, and `session/resume`.
- **It has one tool, `send_files`**: 1 to 20 paths and an optional caption. The agent gets back which files are shown and why any isn't, and nothing else.
- **The conversation lists what was sent**, where it was sent: the caption, and each file by name and size. For an agent on this computer, a press shows the file selected in its folder. A remote's file names its host and path. Pictures and downloads are the next change.
- **Each session has its own token**, new at every start and clear, so files land in the conversation that sent them, even when zones share an agent process.
- **Brindle approves its own tool's permission requests**, once each, when it can tell for certain that the request is for its own tool. This is an exception to "a person answers every permission", which the user confirmed on 2026-12-22.
- **A conversation loaded again shows its sends again**, with the files as they are then.
- **A profile setting, `brindle_tools`**, on by default, with a switch in the Settings editor.

## Why two changes

One change would be about 60 tasks, too many for one PR. The cut is between two things that are each whole:

1. **This change** is the server, the tool, and a plain list of what was sent. Nothing in it promises a picture: the tool's description and its answer say that files are listed by name.
2. **`agents-sent-files`** adds copies, pictures, the image view, and downloads, to entries that this change already makes.

So the display never lands without its source, and what lands first is complete by itself. This change also holds the live check, since almost everything uncertain is here.

## Out of scope

- Reading `SendUserFile`. Its call stays an ordinary tool line, as today.
- Thumbnails, the image view, copies, and downloads: `agents-sent-files`.
- Other tools (asking the user, opening zones, notifications). The server is built so one can be added, and none is.
- MCP servers of the user's own in a Brindle profile. Agents read their own configuration for those.
- Sending files to the phone.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: the MCP server each session is given, its tool, its identity and bounds, the permission exception, and the sent-files entry.
- `agent-zones`: how sent files, and an approval Brindle gave, show.
- `command-line`: sent files in the dump.
- `profiles`: `brindle_tools`.
- `settings-dialog`: its switch.

## Impact

- `remote-agent/src/server/mcp/`: the new role. `acp/v1`, `acp/reduce`: the server list, the approval, the entry. `server/core`: tool connections and a worker that looks at files. `server/platform`: resolving a path.
- `transcript/`: a new entry kind and one event. `remote-protocol/`: a small tool protocol of its own on the core's socket, and one additive field on `SPAWN_AGENT` and `AGENT_RESTART`.
- `src/links.rs`: showing a file in its folder. `BRINDLE_FOLDER_OPENER` names a program to use instead of the file manager.
- `src/agent/`, `src/config.rs`, and the Settings editor.
- `docs/architecture/process-architecture.md` (R8 and R19), README, `docs/code-map.md`, and the C4 diagrams.
- One more small process per agent session on the agent's host.
- No new crates.
