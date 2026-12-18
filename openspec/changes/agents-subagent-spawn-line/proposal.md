# Proposal

**Depends on:** `agents-air-background-work` (subagent threads, child records, the background-work dropdown and Next Subagent; its open question 7).
**Next:** nothing depends on it.

**Status: designed; decisions confirmed 2026-12-18.** Split from `agents-air-background-work` (2026-12-14) by the user's answer to its open question 7: unlinked subagents are reached from the dropdown and Next Subagent there, and a line Brindle makes at the spawn waits here. The user answered the design's four open decisions on 2026-12-18 (design.md, "Decided by the user"): build now; the line shows the name and the task as sent; a group holding a running subagent's line stays live; one live line at the first spawn, plus an inert "Messaged NAME" line at each resume.

## Why

The user's 2026-12-06 decision is that a subagent's own tool line opens its conversation. `agents-air-background-work` draws that line only on a call a subagent is linked to, linked from structured data alone, never guessed. The captures of `agents-air-background-work` (2026-12-11, `remote-agent/tests/fixtures/acp/`, its design's "Capture results") show that for most subagents there is no such call:

- **B3 (Claude, `claude-agent-acp-0.117.1-air-subagent.log`).** The Agent call is not reported on the root session at all: no `tool_call`, no update. `subagent_spawned {subagentSessionId, name, task, prompt, capabilities}` carries no tool call id. The child's updates carry `_meta.claudeCode.parentToolUseId` from their second on, naming the unreported call, so it names nothing Brindle holds.
- **B5 (Claude, parallel).** Two subagents started in one message each have their own session and `parentToolUseId`; neither Agent call is reported, so the child's session id is the only thing that tells them apart.
- **B7 (Claude, `session/load`).** The replay re-announces each child under a made-up id `ROOT:replay-subagent:TOOLUSEID`, with its history, and its `subagent_state_update` at the replay's end; the Agent call isn't replayed either.
- **B11 (Codex).** `subagent_spawned {subagentSessionId, name: "List files", task: "Delegated task for List files"}`: no `prompt`, a placeholder `task`, and nothing that links the child to a spawn call.

The one Agent call ever reported (B8) was a first try that failed with `nonExecutionKind: "automode-unavailable"`, which Claude retried unreported. The one linked kind is a forked skill run through the Skill tool (B6). So a Claude or Codex subagent has no line in its parent's conversation, and the person finds it only in the dropdown or by Next Subagent.

## What Changes

- At a new subagent's `subagent_spawned`, on the conversation or a subagent, the server adds a subagent entry to the parent's log at the spawn's place, naming the child's thread. It draws as the subagent's one live line, unless a call is linked to the child (a forked skill's Skill call), whose line is then the subagent's line.
- The live line follows the AI Elements Subagent pattern (https://ui.shadcn.com/docs/ai-elements/radix/subagent): lucide `bot`, the child's name, its status from the child record, and beneath it the task exactly as the agent sent it, cut to one line (Codex's placeholder included; no task, no second line). A press opens the child's conversation. A resume updates it again.
- At each resume (a repeat `subagent_spawned` for a held child, as Claude's SendMessage sends), the server adds a message entry at the resume's place: an inert line "Messaged NAME" with the new task beneath when one was sent. It has no live state; a press opens the child's conversation.
- A group holding a running subagent's live line stays live while the subagent runs.
- Two new transcript entry kinds and their wire forms, amended into unreleased protocol 4 (`process R4`–`R6`), with fixtures, fold and replay tests, rows in `acp/limits.rs`, and their place in a muted and a shown replay.
- A capture of a SendMessage resume, made by the brindle-windows session, to verify what Claude sends at a resume.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: a subagent entry in the parent's log at a new subagent's announcement, a message entry at each resume, their protocol 4 forms, and an unlinked subagent reached from its line.
- `agent-zones`: the live line and its task, the Messaged line, their press, one live line for a linked subagent, step groups holding them, the dump's entry lines, and an unlinked subagent's line.

## Impact

- `brindle-transcript`: two new `Entry` kinds, their fixtures, fold, page and fuzz cases; every `match` on `Entry` in the three crates gains two arms.
- `brindle-remote-agent`: `acp/reduce/children.rs`, `acp/limits.rs`, `acp/checkpoint/state.rs`, the capture tests, and a new capture fixture from brindle-windows.
- `brindle`: `src/agent/tool.rs`, `src/agent/model/` (children, list, steps, dump), `src/agent/view.rs`, an e2e case, `docs/reference/debug-hooks.md`, `docs/code-map.md`, `docs/manual-checks/README.md`.
- Client protocol 4 and the checkpoint, both unreleased, are amended in place.
