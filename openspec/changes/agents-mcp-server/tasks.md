# Tasks

Tasks marked *after the check* wait for task 1.3. The others don't depend on its answers and may be built before it.

## 1. The live check

- [x] 1.1 Add `scripts/capture-send-files.py`: the stand-in stdio server with design decision 7's name, description, and instructions, the scenarios of the request in `~/.cache/claude-tasks/brindle/feedback-1222/send-files-live-check.md`, and its masking filter, applied in memory before a log is opened; verify it runs every scenario against `brindle-fake-acp-agent` or a scripted client with no real agent, and that a test message holding an email, a path, a token, and a Remote Control link leaves none of them in its output
- [x] 1.2 Once the user agrees, have the brindle-windows session run that request with Claude, Codex, Copilot, and Antigravity; verify the masked fixtures are in `remote-agent/tests/fixtures/acp/` with a note in its README, and that the request's results table is filled in. (2026-12-23: done but for case R, Remote Control, which task 6.5 runs)
- [x] 1.3 Apply the answers to design.md ("What the live check said"), the specs, and these tasks, and take a stop result to the user before going on; verify `openspec validate agents-mcp-server --strict` passes and no row of that table is left open. (Q4 is the one with no answer yet: task 6.5 has it)

## 2. The shared contracts

- [x] 2.1 Add `transcript/src/sent.rs` and `Entry::Sent`: `SentFiles`, `SentPath`, `SentFile`, `SentState`, `NotShown`, `Original`, the limits, the cut for a subagent's log, and the entry as Markdown; verify with unit tests over names with separators, control characters, and bidirectional overrides, a caption of Markdown syntax, and 21 files
- [x] 2.2 Add `Event::SentLooked`, the fold, the log's bounds, and `PermissionOutcome::AllowedByBrindle`; verify with `transcript/tests/events.rs`, the fold's tests for a second completion and a wrong kind, `fuzz.rs`, the older fixtures unchanged, and `limits.rs`'s assertions for the largest entry
- [x] 2.3 Add `remote-protocol/src/tools.rs`: `TOOL_HELLO`, `TOOL_WELCOME`, `TOOL_SEND`, `TOOL_SENT`, the version range, bounds, and `ToolToken`, whose `Debug` hides it; verify with the transcripts `tools-send` and `tools-refused`, the decoder in `fuzz.rs`, and a test that no debug form holds a token
- [x] 2.4 Add `tools` to `SPAWN_AGENT` and `AGENT_RESTART`, left out when false; verify the older fixtures are unchanged and `client-agent-tools` pins the new form
- [ ] 2.5 Add `follow_links`: the pure walk in `server/platform/follow.rs`, one name at a time, each link's target given to a check before it is followed, at most 40, and what opens one name in `server/platform/{unix,windows}/follow.rs`; verify with unit tests of the walk in both platforms' path styles over a tree in memory, and on both platforms with real files for links, a chain, a loop, dangling links, junctions, a directory swapped for a link, and a target the check refuses, which is never opened. (2026-12-23: built, and its Linux and pure tests pass. Its Windows tests are type-checked only: check this off once they pass on Windows)

## 3. The server's decisions

- [x] 3.1 Add `acp/reduce/tools_server.rs`: the server and the token of each start, a clear's second one, and their encoding in `session/new`, `session/load`, and `session/resume` and not in `session/fork`; verify with encoder and reducer tests for a new, continued, cleared, refused-clear, forked, and choosing session, tools off, and a missing helper
- [x] 3.2 Add the pure part of `server/core/sent.rs`: resolving `~` and relative paths, refused paths for both platforms, what a found file becomes, and the agent's one answer for what can't be sent; verify with unit tests, including UNC, `\\?\`, device, and drive-relative paths on every platform
- [x] 3.3 Add the pure part of `server/core/tools.rs`: the start a token names, a repeated call's answer, and the rate; verify with unit tests that pass `now`
- [x] 3.4 Add `acp/reduce/sent.rs`: a live call's entry in the right conversation, none when nothing can be shown, and none for a start that is over; verify with reducer tests for a subagent's call, two conversations with a running call, a clear during a look, and a rewind after it
- [x] 3.5 Say once a start that its tool isn't there, as decision 12's table has it, with weight `detail`; verify with reducer tests for a first turn with and without the announcement, tools off, a continued session, and a clear
- [x] 3.6 Checkpoint the starts, their last calls, and `seen`; verify with round-trip tests, a `Looking` entry asking again after an adoption, and `limits.rs`'s largest checkpoint recomputed
- [x] 3.7 *After the check:* read the structured server, tool, and input for each agent that task 1 pinned (Claude, Codex, and Antigravity), in `acp/v1/mcp.rs`, into `McpCall` and the send's form, before anything is cut; verify with unit tests over the fixtures, a title alone, an input that comes in a later update, and malformed input
- [x] 3.8 *After the check:* decide the automatic approval by decision 8's four conditions; verify with a reducer test for each condition failing alone, a request with only `allow_always`, a subagent's request, and that no event before the answer marks the session blocked
- [x] 3.9 *After the check:* show a replayed call's files again, in place; verify with reducer tests over the `session/load` fixtures, a failed call, a muted replay, and 30 sends in one replay
- [x] 3.10 Change `process R19` for the approval and `process R8` for the role and the worker, and add the new whole pure modules to `fcis`'s table and `PURE_MODULES`; verify with `cargo test -p brindle --test architecture`

## 4. The MCP role and the core

- [x] 4.1 Add `server/mcp/protocol.rs`: both kinds of client, `ping`, `tools/list` with the description, annotations, and `anthropic/alwaysLoad`, `tools/call`, and errors; verify with unit tests over both kinds, unknown versions, over-long lines, wrong arguments, and arbitrary bytes
- [ ] 4.2 Add the `mcp` role in `server/mcp.rs`, with its environment, bounded waits, one repeat of an unanswered send, calls taken in turn, and its end when stdin closes; verify with real-process tests in `remote-agent/tests/` on Linux and Windows. (2026-12-23: built, and `remote-agent/tests/mcp.rs` passes on Linux; its Windows build is type-checked only. Check this off once it passes on Windows)
- [x] 4.3 Accept tool connections in the core apart from clients; verify with real-process tests that one can't attach or list sessions, doesn't keep an unused core running, and is refused with a wrong or old token
- [x] 4.4 Add the worker that looks at a call's files in `server/core/sent_files.rs`, two at once and 10 s a call at most, and answer when it ends; verify with real-process tests for two sessions on one agent process, a link, a FIFO, a missing and an unreadable file getting the same answer, the rate limit, and a look that is stuck for good holding up no other session, a step-down, or a stop
- [ ] 4.5 Make the host's name suffix once, readable by the user alone, on both platforms; verify with tests for a missing, damaged, and link-replaced file, and two cores starting at once. (2026-12-23: built, and `core::tool_server`'s tests pass on Linux; on Windows they are type-checked only. Check this off once they pass there)
- [x] 4.6 Test a core restart and an upgrade during a call; verify in `remote-agent/tests/upgrade.rs` that the files show once and the tool gets its answer
- [ ] 4.7 Run on Windows what the review of this half changed and only Windows can show, none of which has run there (2026-12-23: type-checked only); verify that `cargo test -p brindle-remote-agent --bin brindle-remote tool_conns` and `--test mcp connections_held` pass, so a refused connection is told why past the 64 that are closing; that `follow_links` on `X:\a.png`, with X: an empty card reader or optical drive, shows no system dialog, answers at once, and is told as not found; and that a file in a OneDrive folder that is only online is listed without its contents being fetched, and what a look in a folder that isn't filled in yet does

## 5. The app

- [x] 5.1 Add `brindle_tools` to agent profiles; verify with `src/config.rs` tests for the default, `false`, and the error on a terminal profile
- [x] 5.2 Add the "Brindle tools" switch to the profile editor on shadcn's Switch; verify with view tests for its default, saving, and its absence for a terminal profile
- [x] 5.3 Add `links::show_in_folder`: gpui's `reveal_path` on Linux, the existing Explorer call on Windows, and the program `BRINDLE_FOLDER_OPENER` names; verify with unit tests that the program gets the path as its one argument, a missing file is an error, a network path is refused, and `BRINDLE_LINK_OPENER` is never used
- [x] 5.4 Add `src/agent/model/sent.rs` and draw the entry's rows on shadcn's Attachment: a press on a local agent's file, and a remote's host and path; verify with unit tests, and view tests in a GPUI test window that use a recording `BRINDLE_FOLDER_OPENER` program from `Settings`
- [x] 5.5 Show "Brindle allowed send_files" on the call's line; verify with a view test that no row and no attention mark shows
- [x] 5.6 Add sent files to the zone's dump and their rows to the pointer steps' names (`src/pointer_hook.rs`), and update `docs/reference/debug-hooks.md`; verify with the dump's unit tests

## 6. End to end, docs, and the last check

- [x] 6.1 Let `brindle-fake-acp-agent` start the MCP server it is given and call it from a script; verify with its parser's tests, and document it in `docs/reference/e2e.md`
- [ ] 6.2 Add the e2e case `agent-send-files`, local and on a remote: the fake agent sends two files, the rows show, and a local row's press gives its path to a recording `BRINDLE_FOLDER_OPENER`; verify it passes under `scripts/with-xvfb` and in CI's remote job
- [x] 6.3 Document the tool (the README's paragraph on `send_files` has only what a look and the token may do so far), the setting, the approval and the agents it is for, that Copilot doesn't use the tool, what an agent can send and what it learns, commands that cross into WSL or a container, reloads, and `BRINDLE_FOLDER_OPENER` in the README, the default config, and `docs/code-map.md`, and record the role's memory in the change folder; verify each name matches the code
- [x] 6.4 Update the C4 container and component diagrams with the new process; verify they render
- [ ] 6.5 Have the brindle-windows session repeat the check's unprompted, permission, and reload cases against the real build, with the user's leave, and case R of the live check, which wasn't run (design, Q4); verify each agent's result, that Antigravity's requests are allowed by Brindle and its sends show again after a reload, which confirms the values and the input that its capture masked (design decision 8: else fix `acp/v1/mcp.rs` from what is seen), and that Copilot's zone works as usual with a tool it doesn't call, and add to `docs/manual-checks/README.md` that a press brings the file manager to the front with the file selected on GNOME (Wayland) and Windows, and that both tools' files arrive with Remote Control on
