# Remote Control capture (task 2.1)

Taken 2026-12-25 on Windows: claude-agent-acp 0.119.2, Claude Code 2.1.355 (the adapter's SDK), model haiku, permission
mode `auto`, an empty throwaway directory, no Brindle window. `initialize` was what Brindle declares on 5d2b3424, plus
`session.notices` and `terminal`. The user's settings have `remoteControlAtStartup: true`; nothing was changed and
nothing extra was passed to ask for it.

Logs, in `remote-agent/tests/fixtures/acp/`:

- `claude-agent-acp-0.119.2-remote-control.log`: start-up, the commands, and a command sent during a turn.
- `claude-agent-acp-0.119.2-remote-control-rewind.log`: the same session loaded in a new process, then the rewind and
  the cancel. (The first process got no `before:` cursor for its only prompt.)

Masked: the link's id, session and cursor uuids, paths. `availableCommands` is cut to `remote-control`, and
`configOptions` to mode and model. The link is `https://claude.ai/code/session_…` (no query).

## What was sent and what came back

| Step | Reply |
| --- | --- |
| `session/new`, settings as they are | started by itself: notice, `info`, "Remote Control connected" / "Continue this session from claude.ai/code or the Claude mobile app: <link>\nRun /remote-control off to disconnect." `remote-control` is in the commands |
| `off` while on | message "Remote Control is off. Run /remote-control to reconnect." |
| `/remote-control` while off, and while on | message "Remote Control is active. Continue this session from claude.ai/code or the Claude mobile app:\n\n<link>\n\nRun /remote-control off to disconnect." |
| `off` while off | the same "is off" message |
| `off` while a turn runs | **a JSON-RPC error**, -32600, "Invalid request: Remote Control can't be changed while Claude is working. Try again when the turn ends." The turn goes on |
| `session/load` | the start-up notice again |
| `_session/rewind` while on | `{"rewound":true}`, then **the start-up notice again** |
| `/remote-control` after the rewind | "is active" |
| `off`, then `session/cancel` at once | `stopReason: "cancelled"`, no message at all |
| `off` afterwards | "is off" |

Command replies are `agent_message_chunk`s without a `messageId`, and end `end_turn` with no usage.

## Against design.md

- The notice's title and the replies' first words match decision 3.
- The refusal during a turn is an error, not a message; the design says the command "is never an error".
- A rewind reconnects by itself and says so, so the state comes back after the clearing that decision 3 does.
- A cancelled `off` says nothing, so the state after it is not known from the answer. Whether it had disconnected
  was not checked.
- From the adapter's source, not captured: after the user turns it off, a restart (a rewind) leaves it off.
