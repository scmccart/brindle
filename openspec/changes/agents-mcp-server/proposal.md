# Proposal

**Depends on:** `agents-sent-files` (the sent-files entry, its copies, and how the zone shows them).
**Next:** nothing depends on it.

**Status:** asked for by the user on 2026-12-22: "ACP lets us send an MCP config with the init, right? Let's add a Brindle one and see if it'll use it to send files to the conversation. This is a major change, so we'll need to design it well."

## Why

Only Claude can send files to the user today, and only with Remote Control on. Every ACP session start carries a list of MCP servers, which Brindle sends empty, so Brindle can offer every agent a way to send files, on this computer or a remote one.

Whether agents choose the tool is unknown. The first task finds out with real agents, before anything is built.

## What Changes

- **Brindle gives each agent session an MCP server**, `brindle-remote mcp`, started by the agent over stdio on the agent's host. It is named in `session/new`, `session/load`, and `session/resume`.
- **It has one tool, `send_files`**: paths and an optional caption. The files show in the conversation as `agents-sent-files` shows them. The agent gets back which files were shown and why any weren't, and nothing else.
- **It works beside `SendUserFile`:** its description tells an agent that has `SendUserFile` to use that instead, since only that reaches the phone.
- **Each session has its own token**, so files land in the conversation that sent them, even when zones share an agent process.
- **Brindle approves its own tool's permission requests**, once each, when it can tell for certain that the request is for its own tool. This is an exception to "a person answers every permission", which the user confirmed on 2026-12-22.
- **A profile setting, `brindle_tools`**, on by default, with a switch in the Settings editor.

## Out of scope

- Other tools (asking the user, opening zones, notifications). The server is built so one can be added, and none is.
- MCP servers of the user's own in a Brindle profile. Agents read their own configuration for those.
- Sending files to the phone.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: the MCP server each session is given, its tool, its identity and bounds, and the permission exception.
- `agent-zones`: how a file sent this way, and an approval Brindle gave, show.
- `profiles`: `brindle_tools`.
- `settings-dialog`: its switch.

## Impact

- `remote-agent/src/server/mcp/`: the new role. `acp/v1` and `acp/reduce`: the server list and the approval. `server/core`: the tool connection.
- `remote-protocol/`: a small tool protocol of its own on the core's socket, and one additive field on `SPAWN_AGENT` and `AGENT_RESTART`.
- `src/config.rs` and the Settings editor.
- `docs/architecture/process-architecture.md` (R8 and R19) and `docs/security/`.
- One more process per agent session on the agent's host.
- No new crates.
