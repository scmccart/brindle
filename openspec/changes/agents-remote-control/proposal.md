# Proposal

**Depends on:** `agents-commands` (slash commands in agent zones), archived. Coordinates with `agents-air-extensions` (Brindle declares `_meta.jetbrains.air`) and `agents-acp-v2`.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-08).** From the user's dogfooding note: "We need to enable toggle of the agent's remote connection settings when they support it. I know that may not be ACP, but we need to figure out a way." This change has no design, specs or tasks yet.

## Why

Several agents can now be driven from their vendor's web or mobile app while they run on this machine:
- Claude Code's Remote Control, from claude.ai/code or the Claude app.
- Copilot CLI's remote control, from GitHub web, GitHub mobile or VS Code.
- Antigravity's (`agy`) remote control.
- Codex, through its desktop app.

In Brindle the only way in today is typing the agent's own command into the prompt, where such a command exists. Nothing in the zone shows whether remote control is on or where to reach it, so a person who walks away from the desk can't see or flip that state from the zone.

The user's profiles run four agents: Claude (claude-agent-acp), Codex (codex-acp), Copilot (`copilot --acp`) and agy (Antigravity CLI, `agy acp`; Gemini CLI users were moved to it).

## What we found

| Agent | Remote control in the ACP session | Outside the session | Structured state |
| --- | --- | --- | --- |
| Claude (claude-agent-acp) | Adapter-served `/remote-control [name \| off]`, advertised in `available_commands_update`; replies with the session URL | `claude --remote-control`; `remoteControlAtStartup` setting (startup auto-connect, reported as a notice) | None |
| Copilot (`copilot --acp`, CLI 1.0.122) | Advertises `remote` ("Show remote status or toggle remote control from GitHub web and mobile"); unverified whether it toggles over ACP and what it replies | `copilot --remote-control` (connect at startup), `--connect [sessionId]` | None (config options are `mode` and `allow_all`) |
| agy (`agy acp`, 1.5.20) | None: no remote command advertised; config options `model`, `thought_level`, `mode`; no flag in `agy acp --help` | Top-level `agy --remote-control`; machine-level `agy remote-control` daemon (`start`, `status`, `stop`) | None in the session (`status` on the daemon) |
| Codex (codex-acp) | None | Codex desktop app only (macOS; Settings > Connections) | None |

Copilot and agy were probed locally on 2026-12-08 (`initialize` and `session/new` over stdio, and their `--help`).

**Claude Code** (https://code.claude.com/docs/en/remote-control):
- Remote Control starts in one of four ways:
  - `claude remote-control`;
  - `claude --remote-control`;
  - the `/remote-control` command;
  - automatically at every session start when the `remoteControlAtStartup` setting is on. The setting is changed through `/config`; when it's unset, it defers to an organisation default or a rollout.
- Turning the setting off stops only the automatic start; the command still works.
- Reports say some versions of the VS Code extension and Desktop ignored the setting (for example https://github.com/anthropics/claude-code/issues/29929). An organisation policy can disable Remote Control entirely.

**claude-agent-acp** (https://github.com/agentclientprotocol/claude-agent-acp; `src/remote-control.ts`, `src/adapter-command.ts`, `src/v1/remote-control.ts`):
- **Who serves the command:** the CLI's own `/remote-control` is terminal-bound and not offered to SDK hosts, so the adapter serves it.
  - `/remote-control [session name]` connects, and is idempotent.
  - `/remote-control off` disconnects.
  - It calls the Agent SDK's `Query.enableRemoteControl(enabled, name?)`, which returns `session_url` and `connect_url` (not yet in the SDK's public types).
- **Advertising:** it lists the command in `available_commands_update` (`name: "remote-control"`, `input.hint: "[session name | off]"`), but only when the SDK query supports it, and it drops the entry when Claude Code offers a command of the same name.
- **Reply:** plain text, as an agent message or a notice: "Remote Control is active … <session_url> … Run /remote-control off to disconnect." A failure, such as a policy refusal, also comes back as text, never as an error.
- **Start-up:** when Claude Code's `initialize` returns `remote_control_auto_enable` (from `remoteControlAtStartup`, a policy or a rollout), the adapter connects on its own and sends a "Remote Control connected" notice with the URL. The notice goes as an ACP `notice` update when the client declares `clientCapabilities.session.notices` (the ACP Session Notices RFD), and otherwise as an AIR advisory record or transcript text.
- **Busy:** while the command runs, the session counts as busy (`docs/air-extensions.md`, the rewind `busy` reason).
- **No state:**
  - There is no session config option, state update or `_meta` field that reports whether Remote Control is on.
  - The prompt command is the only way to toggle it; there is no extension method.
  - A notice can't be withdrawn, so the adapter reports a connection as an event, not as a state.
- **Remote input:** messages typed in claude.ai or the mobile app arrive in the ACP session as user messages from another client.

**Copilot CLI** (https://blog.github.com/changelog/2026-05-18-remote-control-for-copilot-cli-sessions-now-generally-available-on-mobile-web-and-vs-code/, https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server):
- Remote control of a CLI session from GitHub web, mobile and VS Code is generally available. For Copilot Business and Enterprise, an admin must enable the policy.
- `copilot --acp` advertises a `remote` command in `available_commands_update`. Its interactive help reads "/remote — Show remote status or toggle remote control from GitHub web and mobile".
- The CLI also takes `--remote-control` ("Create a remote connection for the CLI session on start up") and `--connect [sessionId]`.
- Not verified:
  - whether `/remote` sent as an ACP prompt really toggles;
  - which arguments it takes (`on`, `off`, none);
  - what text it returns.

**Antigravity CLI (`agy`)**:
- `agy acp` advertises no remote command (its commands include `goal`, `compact`, `schedule`, `browser` and `plan`), and its config options are `model`, `thought_level` and `mode`. `agy acp --help` has no remote flag.
- agy has a top-level `--remote-control` start-up flag and a `remote-control` subcommand that runs a daemon (`start`, `status`, `stop`). That works at the machine level, outside the ACP session, so Brindle can't drive it from a session. At most it could be a profile-level or machine-level control.

**Codex** (https://developers.openai.com/codex/remote-connections.md, https://developers.openai.com/codex/app/mobile, https://openai.com/index/work-with-codex-from-anywhere/):
- Codex's phone control runs through the Codex desktop app on the host: macOS today, with Windows "coming soon". It's set up under Settings > Connections.
- The docs say setup isn't available from the Codex CLI or IDE extension. Nothing found exposes it through `codex-acp` or app-server, so Brindle has no toggle to drive today.

## Candidate mechanisms

1. **A known remote-control command per agent, surfaced as a toggle (recommended first step).** Brindle keeps a small table of known remote-control commands: Claude's `remote-control [name | off]` and Copilot's `remote [on | off]` (arguments to confirm).
   - When an agent advertises one of them in `available_commands_update`, the zone offers a remote-control toggle (menu item or toolbar toggle).
   - The toggle sends the agent's command as a prompt and shows any URL in the reply as a link with a copy action.
   - It works with today's agents and ACP v1, with no wire change between agent and server.

   Costs:
   - The command is a prompt: it takes a turn slot, is refused while busy and queues like one.
   - Brindle has to recognise command names and parse the URL from free text, per agent.
   - The on/off state is inferred from Brindle's own last command and any start-up notice, so it can drift (a policy refusal, a reconnect from another client, a restart).
   - The table is agent-specific knowledge, which Brindle has avoided so far. Keeping it in one place, keyed by the advertised command, limits the damage.
2. **An ACP session config option, if an agent advertises one.**
   - A boolean `remote-control` option would fit Brindle's existing option machinery (mode, model, flags), and it would carry real state.
   - No agent advertises one today, so it needs upstream changes.
   - ACP config options are select-only in v1; booleans are the `agents-option-flags` question.
3. **Per-profile launch setting.** A profile key that starts the agent with remote control on: Claude Code's `--remote-control` or `remoteControlAtStartup`, Copilot's `--remote-control`, or agy's `--remote-control`.
   - It's cheap, and it's the only route for agy, whose ACP session offers nothing.
   - It's start-up only, with no toggle during a session.
   - It depends on each agent honouring the flag in ACP mode. That's unverified for Copilot and agy, and unreliable under SDK hosts for Claude.
   - The flag differs per agent.
4. **An AIR-style extension (Claude) or its equivalent upstream (Copilot).**
   - Brindle asks claude-agent-acp for a capability (for example `_meta.jetbrains.air.remoteControl`) with a `_session/remote_control` request that returns `{ enabled, sessionUrl }`, plus a state update when it changes. Copilot would need an equivalent.
   - This gives clean state and takes no prompt turn.
   - It's upstream work on experimental extensions that Brindle doesn't control.
5. **A Brindle `_meta` capability.** Brindle declares its own capability and each agent answers it.
   - It has the same upstream dependency as option 4, with less chance of adoption.
   - It's only worth it if option 4 is refused.

The likely shape is option 1 now, for Claude and Copilot:
- The control is written against a small "remote access" model: whether it's offered, on/off/unknown, and the link. A structured mechanism (option 2 or 4) can then replace the command underneath without changing the zone.
- Brindle also asks upstream for a structured signal.
- agy is an open question (question 9). Codex is left out until it exposes something a client can drive.

## What Changes (to design)

- The zone shows whether the agent offers remote control (through a known command it advertises). It lets the person turn it on or off, and shows the session link (open, copy) while it's on.
- Brindle shows a start-up connection notice, such as claude-agent-acp's "Remote Control connected", in that control as well as in the transcript. If the design takes notices as the structured path, Brindle declares `clientCapabilities.session.notices`.
- Messages that arrive from another client are shown as such, if the agent marks them.

## Open questions

1. **Mechanism:** start with the known commands (option 1), wait for an upstream extension (option 4 or 2), or both. Is a per-agent table of command names acceptable agent-specific knowledge, or should the control appear only once there is a structured signal?
2. **State:** how much Brindle claims about on/off when it can only infer it, and how it words a state it can't confirm (after a restart, a reconnect, a refusal).
3. **Placement:** a toolbar toggle, an item in the zone's menu, or a session option beside mode and model. Which shadcn/ui pattern does it follow (`design R…`), and where does the link live?
4. **Busy sessions:** does a toggle while the agent is working queue behind the turn, or is it refused? The agents themselves refuse while busy.
5. **Session name:** whether to offer `/remote-control <name>` for Claude, and whether to default it to the zone title.
6. **Start-up default:** whether a profile can start with remote control on (option 3), given the agents' own settings may already do it.
7. **Security:** the session URL hands control of a local agent to the person's vendor account. Does Brindle confirm before turning it on, and does it keep the link out of logs and checkpoints?
8. **Codex:** confirm nothing in codex-acp or app-server exposes the desktop app's remote connections before leaving it out.
9. **agy's daemon:** agy's remote control is a machine-level daemon (`agy remote-control start | status | stop`) plus a `--remote-control` start-up flag, outside the ACP session. Does Brindle offer it at all? If so, is it a profile launch flag (option 3), or a machine-level control that runs the daemon's subcommands? On a remote endpoint, that control would run them on that machine. Or is it left to the user's own terminal?
10. **Copilot's `/remote` over ACP:** before the design, confirm:
    - that the command toggles when sent as an ACP prompt;
    - which arguments it takes;
    - what it returns (status text, URL);
    - how it answers when the admin policy is off.

## Capabilities

### Modified Capabilities
- `agent-zones` (the control and its link), and `agent-sessions` (notices and the command's state, if the server tracks it).

## Impact

- `remote-agent/src/acp/`: available commands, notices, a declared notices capability, and the per-agent command table.
- The client protocol, if the server reports remote-control state.
- The agent zone view in `src/`, and `brindle-ui` for the control.
