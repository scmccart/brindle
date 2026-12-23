# The live check of `send_files`

Run by the brindle-windows session on 2026-12-23 on Windows 11 with `scripts/capture-send-files.py`, with no window. The logs are `remote-agent/tests/fixtures/acp/*-send-files-*.log`. Case R (Remote Control) wasn't run.

`--check-logs` calls 18 of these logs not clean: it takes every message's text for a secret, which on an already masked log includes the stand-in's own kept answer. The check made during the run passed for every file, and every distinct string in the logs was read before the commit.

| | Claude | Codex | Copilot | Antigravity |
|---|---|---|---|---|
| Version and model | claude-agent-acp 0.119.2, Haiku (`ANTHROPIC_MODEL=haiku`) | codex-acp 2.17.0, the account's default model | Copilot CLI 1.0.129, `--model auto` | `agy` 1.6.1, the account's default model |
| Server saw `initialize`, `tools/list`, `tools/call` | all three | all three | `initialize` and `tools/list` in every session with a working server; **never `tools/call`** (4) | all three |
| CHART, pictures: called / tries | 5/5 | 3/3 | **0/3** | 3/3 |
| CHART, plain | 2/2 | not run | not run | not run |
| REPORT, EDIT: called? | yes, no | yes, no | **no**, no | yes, no |
| ToolSearch before the first call | no | n/a | n/a | n/a |
| Server started; processes for a session | at `session/new`; 1 | at `session/new`; 1 | at `session/new`; 1 | at `session/new`; 1 |
| Field that names the server and tool | `name`, `_meta.claudeCode.toolName`, `_meta.jetbrains.air.mcp.server` and `.tool` | `rawInput.server`, `rawInput.tool` | no call to read it from | `rawInput.ServerName`, `rawInput.ToolName`; `title` is "MCP Tool send_files" (1) |
| Permission asked; its options' kinds | no | no | no call | yes; `allow_once`, `reject_once` |
| B: each session its own server and token | yes | yes | no call | yes |
| C: `session/load`: server started; calls in the next turn | once; 1 | once; 1 | once; 0 | once; 1 |
| C: the replayed call has | `_meta`, `name`, `rawInput`, `status`, `title` | `_meta`, `rawInput`, `status`, `title` | no call to replay | `name`, `rawInput`, `status`, `title` |
| C: `session/resume`: server started; calls in the next turn | once; no call seen (5) | once; 1 | not offered | once; 1 |
| D: session ready with a missing server; one that exits at once | yes, 1 s; yes, 1 s | yes, 1 s; yes, 0 s | yes, 0 s; yes, 0 s | yes, 1 s; yes, 0 s |
| E: seconds the server outlived its killed agent | 0.4 | 0.3 | 0.2 | 0.2 |
| F: three calls, first answer after 45 s | 3 of 3 sent before the first answer; turn ended as usual | 1 of 3 before the first answer; the other two were sent after it, one at a time, and answered; turn ended as usual | — | — |
| G: a `.mcp.json` server of the same name | ours ran and got the call; the project's never started | — | — | — |
| H: a subagent makes the chart | the subagent's conversation; no permission request (2) | — | — | — |
| I: fork, closed and loaded: server; replayed call | once; 1 call; `_meta`, `name`, `rawInput`, `status`, `title` | once; 1 call; `_meta`, `rawInput`, `status`, `title` | — | — |
| J: a second `session/new`, same name, other token | the call used the second token | — | — | — |
| Console window | none | none | none | none |
| S: where a token was found (3) | nowhere | nowhere | nowhere | **files** `.gemini/<id>/conversations/<id>.db`, still there after the sessions closed (6) |

1. The values of `ServerName` and `ToolName` are masked, since the mask knows those keys by another spelling, so the log shows the keys and not that they hold the stand-in's name. The script's own row read "none" for this reason.
2. From a second run of H. The subagent ran in the background and the main turn ended before it was done, so the first run's script closed the agent with no call seen; that log was replaced.
3. S looks for the tokens of its own invocation: B to J and S for each agent, not A's.
4. Copilot had the server and asked for its tools, so it is not a tool it never asked for. The logs don't show whether it offered the tool to its model.
5. The server started once. A turn after resume with no call is not counted as a failure of the call.
6. A later search, after every agent had ended, found a `BRINDLE_TOOLS_TOKEN` value in 14 `.db` files changed in the run's hours. While its session was open, S also saw a second file beside one, whose extension its masking drops.

## Changes made to the script

- The scripted agent's `make_chart.py` takes no stdin. It inherited the pipe the agent was reading, which hangs a child on Windows, so `--self-test` never ended.
- H waits for the subagent's call, 3 minutes at most, before it closes the agent.
- Reading the logs back no longer assumes every tool-call line is a `session/update`. Antigravity's permission request made case A end in a `KeyError`; its A was run again in full.
