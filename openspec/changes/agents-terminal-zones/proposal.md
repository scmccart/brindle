# Proposal

**Depends on:** `agents-client-terminals` (the commands the terminal server runs for an agent through ACP's `terminal/*` methods, shown in the tool call's row), implemented and archived.
**Next:** nothing depends on it.

**Status: held on evidence (2026-12-11).** The captures this change waited for exist, and no agent calls `terminal/create`: Claude, Codex, Copilot and Antigravity each run commands in their own runner, and ACP v2 drops the client terminal methods. design.md records the evidence, recommends keeping the change proposal-only (decision 1), says what would revive it (decision 2) and keeps recommended answers to the questions below for a revival (decision 4). It writes no delta specs (`skip_specs`), and its tasks only re-check the evidence with fresh captures.

## Why

`agents-client-terminals` runs an agent's command on a PTY of 160 by 50 that no person sees: its output is filtered to plain text, read back by the agent and shown in the tool row. A command that wants a person never gets one. A prompt, a pager, a `sudo` password, an interactive installer or a test runner's watch mode just waits until the agent kills or releases it. And a command whose output is a screen, such as a progress bar or `top`, shows as the text the filter keeps, not as the screen. The design's rejected option was a terminal zone of the command, drawn by Brindle's emulator, that the user can see and type into. This change records that option.

## What Changes

- A command the agent runs could be shown in a terminal zone of its own, beside the agent zone, drawn by the emulator from the command's own bytes. The user could type into it, and the agent would still read its output back.
- Possibly: the zone opens only on demand (a button on the tool row), or by itself when the command waits for input.

Open questions, answered only on a revival (design.md decision 4 recommends answers):
1. **Sharing the session:** the command is the agent's (`SessionMeta.agent`, not listed, never attached). A zone needs a client to attach it, so the session would become one a client can see while the agent still owns its life. How it is listed, attached and restored, and what closing the zone does (nothing, or a kill).
2. **Size:** the command's PTY is fixed at `COMMAND_COLS` by `COMMAND_ROWS`. A zone would resize it, and the agent's read-back would see output wrapped at the zone's width.
3. **When it opens:** always, on demand, or when the command seems to wait (no output for a while and the process reading its terminal).
4. **Layout:** where the zone goes in the agent's tab, how several commands share it, and when the zone closes after the command ends.
5. **Core restarts:** `agents-client-terminals` ends the commands at a core restart. A zone would keep a held session a person can see, which argues for adopting such commands rather than ending them.

## What the full changes already say

- `agents-client-terminals`: commands are PTY sessions of the agent's own holder, marked by `SessionMeta.agent`, kept apart from the core's sessions (`Core.commands`), ended with the agent's process and at a core restart, and shown only as the tool row's output (design decisions 4, 5 and 9).
- `agents-tool-content`: the tool row's `Output` item, its bounds, and Codex's `_meta` output.
- `zones-mixed-tabs`: a terminal zone beside an agent zone in one tab.

## Capabilities

### New Capabilities
- None expected.

### Modified Capabilities
None while the change is held. A revival would modify:
- `agent-sessions` (added by `agents-sessions`): an agent's command shown and typed into.
- `agent-zones` (added by `agents-profiles`): a command's zone.
- `terminal-server`: listing and attaching an agent's command.

## Impact

- `remote-agent/src/server/core/commands.rs`: attaching a command, its size, and perhaps adopting it.
- `remote-protocol/`: listing an agent's command, or a message to attach one.
- `src/workspace/`, `src/agent/`: the zone and its layout.
