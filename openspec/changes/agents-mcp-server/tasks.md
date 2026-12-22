# Tasks

## 1. The live check, before anything is built

- [ ] 1.1 Add a `send-files` scenario to `scripts/capture-air.py` and `capture_shared.py`: a stand-in stdio server with design decision 6's tool, name, and description, which records its environment, its start and end, and the methods it is sent; verify it runs against `brindle-fake-acp-agent` or a scripted client with no real agent
- [ ] 1.2 Have the brindle-windows session run it with Claude, Codex, Copilot, and Antigravity: five tries each of "make a chart of these numbers and show it to me" with the tool never named, the permission request in the agent's default mode, two sessions on one process, a `session/load`, and an agent killed; verify the sanitized fixtures and a table of the results are in the change folder
- [ ] 1.3 With Claude, also run it with Remote Control on, with a project `.mcp.json` server of the same name, and from a subagent, and look for the token in the agent's files and command lines; verify each result is recorded against design.md's "What task 1 can change"
- [ ] 1.4 Apply what the results change to design.md, the specs, and these tasks, and take a stop result to the user before going on; verify `openspec validate agents-mcp-server --strict` passes

## 2. The shared contracts

- [ ] 2.1 Add `remote-protocol/src/tools.rs`: `TOOL_HELLO`, `TOOL_WELCOME`, `TOOL_SEND`, `TOOL_SENT`, the version range, bounds, and `ToolToken`, whose `Debug` hides it; verify with the transcripts `tools-send` and `tools-refused`, the decoder in `fuzz.rs`, and a test that no debug form holds a token
- [ ] 2.2 Add `tools` to `SPAWN_AGENT` and `AGENT_RESTART`, left out when false; verify the older fixtures are unchanged and `client-agent-tools` pins the new form

## 3. The server's decisions

- [ ] 3.1 Add `acp/reduce/tools_server.rs`: the server each start is given, and encode it in `session/new`, `session/load`, and `session/resume` and not in `session/fork`; verify with encoder and reducer tests for a new, continued, cleared, and forked session, tools off, and a missing helper
- [ ] 3.2 Read the structured tool name for each agent task 1 pinned, in `acp/v1/decode.rs`; verify with unit tests over the fixtures, and that a title alone gives no name
- [ ] 3.3 Decide the automatic approval by decision 7's four conditions; verify with a reducer test for each condition failing alone, a request with only `allow_always`, and a server of the same name with no announcement
- [ ] 3.4 Add the pure part of `server/core/tools.rs`: the session a token names, repeated calls, and the rate; verify with unit tests that pass `now`
- [ ] 3.5 Checkpoint the token, the announcement, and the last calls; verify with round-trip tests, and that a new agent start replaces the token
- [ ] 3.6 Change `process R19` for the approval and `process R8` for the role, and add the new whole pure modules to `fcis`'s table and `PURE_MODULES`; verify with `cargo test -p brindle --test architecture`

## 4. The MCP role

- [ ] 4.1 Add `server/mcp/protocol.rs`: both kinds of client, `ping`, `tools/list`, `tools/call`, and errors; verify with unit tests over the messages task 1 captured, unknown versions, over-long lines, and arbitrary bytes
- [ ] 4.2 Add the `mcp` role in `server/mcp.rs`, with its environment, bounded waits, one repeat of an unanswered send, and its end when stdin closes; verify with real-process tests in `remote-agent/tests/` on Linux and Windows
- [ ] 4.3 Accept tool connections in the core apart from clients; verify with real-process tests that one can't attach or list sessions, doesn't keep an unused core running, and is refused with a wrong or old token
- [ ] 4.4 Pass a send to `agents-sent-files`' copy worker, choose its conversation, and answer when the copies end; verify with real-process tests for two sessions on one agent process, a subagent's call, a missing and an unreadable file getting the same answer, and the rate limit
- [ ] 4.5 Make the host's name suffix once, readable by the user alone, on both platforms; verify with tests for a missing, damaged, and link-replaced file, and two cores starting at once
- [ ] 4.6 Test a core restart and an upgrade during a call; verify in `remote-agent/tests/upgrade.rs` that the files show once and the tool gets its answer

## 5. The app

- [ ] 5.1 Add `brindle_tools` to agent profiles; verify with `src/config.rs` tests for the default, `false`, and the error on a terminal profile
- [ ] 5.2 Add the "Brindle tools" switch to the profile editor on shadcn's Switch; verify with view tests for its default, saving, and its absence for a terminal profile
- [ ] 5.3 Show "Allowed by Brindle" on the call's line and let the fake agent start and call the server it is given; verify with a view test and the e2e case `agent-send-files`, local and remote, and record the role's memory in the change folder

## 6. Documentation and the last check

- [ ] 6.1 Document the tool, the setting, the approval, and what the agent can and can't learn in the README, the default config, `docs/code-map.md`, and `docs/security/`; verify each name matches the code
- [ ] 6.2 Update the C4 container and component diagrams with the new process; verify they render
- [ ] 6.3 Have the brindle-windows session repeat task 1.2 against the real build; verify each agent's result, and add what only a person can see (the phone with Remote Control on) to `docs/manual-checks/README.md`
