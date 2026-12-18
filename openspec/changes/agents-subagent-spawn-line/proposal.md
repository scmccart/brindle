# Proposal

**Depends on:** `agents-air-background-work` (subagent threads, child records, the background-work dropdown and Next Subagent; its open question 7).
**Next:** nothing depends on it.

**Status: designed (2026-12-18), open decisions listed.** Split from `agents-air-background-work` (2026-12-14) by the user's answer to its open question 7: unlinked subagents are reached from the dropdown and Next Subagent there, and a line Brindle makes at the spawn waits here. design.md, the spec deltas and tasks.md are written; the open questions below are decided in design.md (decisions 1, 3, 5, 7 and 8), and the four that need the user are under its "Open decisions for the user", each with its recommendation.

## Why

The user's 2026-12-06 decision is that a subagent's own tool line opens its conversation. `agents-air-background-work` draws that line only on a call a subagent is linked to, linked from structured data alone, never guessed. The captures of `agents-air-background-work` (2026-12-11, `remote-agent/tests/fixtures/acp/`, its design's "Capture results") show that for most subagents there is no such call:

- **B3 (Claude, `claude-agent-acp-0.117.1-air-subagent.log`).** The Agent call is not reported on the root session at all: no `tool_call`, no update. `subagent_spawned {subagentSessionId, name, task, prompt, capabilities}` carries no tool call id. The child's updates carry `_meta.claudeCode.parentToolUseId` from their second on, naming the unreported call, so it names nothing Brindle holds.
- **B5 (Claude, parallel).** Two subagents started in one message each have their own session and `parentToolUseId`; neither Agent call is reported, so the child's session id is the only thing that tells them apart.
- **B7 (Claude, `session/load`).** The replay re-announces each child under a made-up id `ROOT:replay-subagent:TOOLUSEID`, with its history, and its `subagent_state_update` at the replay's end; the Agent call isn't replayed either.
- **B11 (Codex).** `subagent_spawned {subagentSessionId, name: "List files", task: "Delegated task for List files"}`: no `prompt`, a placeholder `task`, and nothing that links the child to a spawn call.

The one Agent call ever reported (B8) was a first try that failed with `nonExecutionKind: "automode-unavailable"`, which Claude retried unreported. The one linked kind is a forked skill run through the Skill tool (B6). So a Claude or Codex subagent has no line in its parent's conversation, and the person finds it only in the dropdown or by Next Subagent.

## What Changes (to design)

- At `subagent_spawned` on the conversation or a subagent, Brindle adds an entry of its own to the parent's log, at the spawn's place, naming the child's thread; a child already linked to a call (a forked skill's Skill call) gets none, so no subagent has two lines.
- The entry is drawn as the AI Elements Subagent pattern's line (https://ui.shadcn.com/docs/ai-elements/radix/subagent), as `agents-air-background-work`'s `subagent_line` draws a linked call: lucide `bot`, the child's name and task, its status from the child record, and a press that opens the child's conversation.
- A new transcript entry kind and its wire form (`process R4`–`R6`), with fixtures, fold and replay tests, a row in `acp/limits.rs`, and its place in a muted and a shown replay (B7's children come at their spawn's place, their ends at the replay's end).

## Open questions

- Whether the dropdown and Next Subagent prove too far in use, which was the recommendation's condition for building this.
- Where the line goes in a step group (`agents-tool-steps`), since it isn't a tool call, and whether a group stays live while its child runs.
- Whether a muted replay's spawn, which adds no record, adds a line, and how a replayed child's line finds the record of the live child it was.
- Whether Codex's placeholder `task` is shown at all.

Each is decided in design.md: building now (decision 1, open decision 1), the line as a step whose group stays live while its subagent runs (decision 7, open decision 3), no line from a muted replay and a line that names its subagent's number rather than an ACP id (decision 8), and no task on the line (decision 5, open decision 2).

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: a subagent entry in the parent's log at a new subagent's announcement, its protocol 4 form, and an unlinked subagent reached from its line.
- `agent-zones`: the start line, its press, one line for a linked subagent, step groups holding a start line, the dump's entry line, and an unlinked subagent's line.

## Impact

- `brindle-transcript`: a new `Entry` kind, its fixture, fold, page and fuzz case; every `match` on `Entry` in the three crates gains an arm.
- `brindle-remote-agent`: `acp/reduce/children.rs`, `acp/limits.rs`, `acp/checkpoint/state.rs`, the capture tests.
- `brindle`: `src/agent/tool.rs`, `src/agent/model/` (children, list, steps, dump), `src/agent/view.rs`, an e2e case, `docs/reference/debug-hooks.md`, `docs/code-map.md`, `docs/manual-checks/README.md`.
- Client protocol 4 and the checkpoint, both unreleased, are amended in place.
