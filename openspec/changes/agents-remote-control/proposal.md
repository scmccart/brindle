# Proposal

**Depends on:** `agents-commands` (slash commands in agent zones), archived. Coordinates with `agents-air-extensions` (Brindle declares `_meta.jetbrains.air`) and `agents-acp-v2`.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-08).** From the user's dogfooding note: "We need to enable toggle of the agent's remote connection settings when they support it. I know that may not be ACP, but we need to figure out a way." This change has no design, specs or tasks yet.

## Why

Claude Code's Remote Control lets a person continue a running session from claude.ai/code or the Claude mobile app. In Brindle the only way in today is typing `/remote-control` into the prompt, which works only because claude-agent-acp serves that command itself, and nothing in the zone shows whether Remote Control is on or where to reach it. A person who walks away from the desk can't see or flip that state from the zone.

## What we found

**Claude Code** (https://code.claude.com/docs/en/remote-control):
- Remote Control starts from `claude remote-control`, `claude --remote-control` or `/remote-control`, or at every session start when the `remoteControlAtStartup` setting is on (set through `/config`; when unset it defers to an organisation default or a rollout). Turning the setting off stops only the automatic start; the command still works.
- Reports say the setting is honoured in the terminal but has been ignored by the VS Code extension and Desktop in some versions (for example https://github.com/anthropics/claude-code/issues/29929). An organisation policy can disable Remote Control entirely.

**claude-agent-acp** (https://github.com/agentclientprotocol/claude-agent-acp, `src/remote-control.ts`, `src/adapter-command.ts`, `src/v1/remote-control.ts`):
- The CLI's own `/remote-control` is terminal-bound and not offered to SDK hosts, so the adapter serves it: `/remote-control [session name]` connects (idempotently), `/remote-control off` disconnects. It calls the Agent SDK's `Query.enableRemoteControl(enabled, name?)`, which returns `session_url` and `connect_url` (not yet in the SDK's public types).
- It advertises the command in `available_commands_update` (`name: "remote-control"`, `input.hint: "[session name | off]"`) only when the SDK query supports it, and drops the entry when Claude Code offers a command of the same name.
- The answer is plain text (agent message or a notice): "Remote Control is active … <session_url> … Run /remote-control off to disconnect." A failure, such as a policy refusal, comes back as text, never an error.
- At session start, when Claude Code's `initialize` returns `remote_control_auto_enable` (from `remoteControlAtStartup`, policy or rollout), the adapter connects by itself and sends a notice "Remote Control connected" with the URL. Notices go as ACP `notice` updates when the client declares `clientCapabilities.session.notices` (the ACP Session Notices RFD), otherwise as AIR advisory records or transcript text.
- While the command runs, the session is busy (`docs/air-extensions.md`, the rewind `busy` reason).
- There is **no session config option, no state update and no `_meta` field** that reports whether Remote Control is on, and no extension method to toggle it other than the prompt command. A notice can't be withdrawn, so the adapter reports a connection as an event, not a state.
- Messages typed in claude.ai or the mobile app arrive in the ACP session as user messages from another client.

**Codex** (https://developers.openai.com/codex/remote-connections.md, https://developers.openai.com/codex/app/mobile, https://openai.com/index/work-with-codex-from-anywhere/):
- Codex's phone control runs through the Codex desktop app on the host (macOS today; Windows "coming soon"), set up under Settings > Connections. The docs say setup isn't available from the Codex CLI or IDE extension, and nothing found exposes it through `codex-acp` or app-server. No toggle exists for Brindle to drive today.

## Candidate mechanisms

1. **The agent's advertised command, surfaced as a toggle (recommended first step).** When an agent advertises `remote-control` in `available_commands_update`, the zone offers a Remote Control control (menu item or toolbar toggle) that sends `/remote-control` or `/remote-control off` as a prompt, and shows the reply's URL as a link with a copy action. Works with today's adapter and ACP v1, no wire change between agent and server. Costs: the command is a prompt (it takes a turn slot, is refused while busy, and is queued like one); Brindle must recognise a well-known command name and parse the URL from free text; the on/off state is inferred from Brindle's own last command and the start-up notice, so it can drift (a policy refusal, a reconnect from another client, a restart). Name-matching one agent's command is agent-specific knowledge Brindle has avoided so far.
2. **An ACP session config option, if an agent advertises one.** A boolean `remote-control` option would fit Brindle's existing option machinery (mode, model, flags) and carry real state. No agent advertises one today; it needs an upstream change to claude-agent-acp, and ACP config options are select-only in v1 (booleans are the `agents-option-flags` question).
3. **Per-profile launch setting.** A profile key that starts Claude with Remote Control on (Claude Code's `--remote-control` flag, or `remoteControlAtStartup` through the agent's settings or env). Cheap, but start-up only: no toggle during a session, it depends on Claude honouring the setting under the SDK (reports above say hosts have ignored it), and it's Claude-specific.
4. **An AIR-style extension.** Ask claude-agent-acp for a capability (for example `_meta.jetbrains.air.remoteControl`) with a `_session/remote_control` request returning `{ enabled, sessionUrl }` and a state update when it changes. Clean state and no prompt turn, but it's upstream work on an experimental extension Brindle doesn't control.
5. **A Brindle `_meta` capability.** Brindle declares its own capability and the adapter answers it. Same upstream dependency as 4 with less chance of adoption; only worth it if 4 is refused.

The likely shape is 1 now, with the control written against a small "remote access" model so 2 or 4 can replace the command underneath without changing the zone, plus a request upstream for 4 (or 2). Codex is left out until it exposes something a client can drive.

## What Changes (to design)

- The zone shows whether the agent offers Remote Control, lets the person turn it on or off, and shows the session link (open, copy) while it's on.
- Brindle shows the adapter's start-up "Remote Control connected" notice in that control as well as in the transcript, and declares `clientCapabilities.session.notices` if the design takes notices as the structured path.
- Messages that arrive from another client are shown as such (if the agent marks them).

## Open questions

1. **Mechanism:** start with the advertised command (1), wait for an upstream extension (4 or 2), or both. Whether recognising the `remote-control` command by name is acceptable agent-specific knowledge, or whether the control should appear only once there is a structured signal.
2. **State:** how much Brindle claims about on/off when it can only infer it, and how it words a state it can't confirm (after a restart, a reconnect, a refusal).
3. **Placement:** a toolbar toggle, an item in the zone's menu, or a session option beside mode and model; what shadcn/ui pattern it follows (`design R…`), and where the link lives.
4. **Busy sessions:** a toggle while the agent is working queues behind the turn or is refused; the adapter itself refuses while busy.
5. **Session name:** whether to offer `/remote-control <name>` (default the zone title?).
6. **Start-up default:** whether a profile can start with Remote Control on (3), given Claude's own setting may already do it.
7. **Security:** the session URL hands control of a local agent to the person's claude.ai account; whether Brindle confirms before turning it on, and whether the link is kept out of logs and checkpoints.
8. **Codex:** confirm nothing in codex-acp or app-server exposes the desktop app's remote connections before leaving it out.

## Capabilities

### Modified Capabilities
- `agent-zones` (the control and its link), and `agent-sessions` (notices and the command's state, if the server tracks it).

## Impact

- `remote-agent/src/acp/` (available commands, notices, a declared notices capability), the client protocol if the server reports remote-control state, the agent zone view in `src/`, and `brindle-ui` for the control.
