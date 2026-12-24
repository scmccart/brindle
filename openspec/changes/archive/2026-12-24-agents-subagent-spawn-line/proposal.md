# Proposal

**Depends on:** `agents-air-background-work` (subagent threads, child records, the background-work dropdown and Next Subagent; its open question 7), and `agents-breadcrumb-menus` (every held subagent's log, the conversation menu).
**Next:** nothing depends on it.

**Status: designed; decisions confirmed 2026-12-18.** Split from `agents-air-background-work` (2026-12-14) by the user's answer to its open question 7: unlinked subagents are reached from the dropdown and Next Subagent there, and a line Brindle makes at the spawn waits here. The user answered the design's four open decisions on 2026-12-18 (design.md, "Decided by the user"): build now; the line shows the name and the task as sent; a group holding a running subagent's line stays live; one live line at the first spawn, plus an inert "Messaged NAME" line at each resume.

**Revised 2026-12-18 with the SendMessage capture** (task 0.1, done: commit `b4084282` on `capture/spawn-line-sendmessage`). Claude resumes a subagent under a new id, `BASE:generation:N`, which the shipped reducer takes for a new subagent: a bug in shipped behaviour, fixed here (design decision 3a). **Tier** (the user, 2026-12-18): task 2.1, the fix, goes to Tier 1 and lands first on its own; the rest stays in Tier 2. **Revised again 2026-12-18 by the user:** the Messaged line replaces the SendMessage tool row when one matches the resume (design decision 6a, "Decided by the user", 5, superseding the earlier answer that both show). Each resume is matched to its own SendMessage call by tool name, recipient and message text, first in first out among identical messages, so several messages to one subagent each become their own Messaged line.

**Refreshed 2026-12-24 against the code it is built on** (`main` at 02da5450 with `agents-prompt-paste-attachment` stacked on it). `agents-breadcrumb-menus` landed first: a held subagent always has a log, full or short, through its end, a rewind, and a restart, so a line's press always has a conversation to show, and the "gone log" scenario, its task parts, and the design's dropped logs went. The background-work menu is the conversation menu. `LARGEST_CHECKPOINT` is 86,480,053 bytes and this change adds nothing to it. An entry can now be cut to a bound (`Entry::cut_to`), so both new kinds say how. Task 2.1 landed on its own, as planned.

## Why

The user's 2026-12-06 decision is that a subagent's own tool line opens its conversation. `agents-air-background-work` draws that line only on a call a subagent is linked to, linked from structured data alone, never guessed. The captures of `agents-air-background-work` (2026-12-11, `remote-agent/tests/fixtures/acp/`, its design's "Capture results") show that for most subagents there is no such call:

- **B3 (Claude, `claude-agent-acp-0.117.1-air-subagent.log`).** The Agent call is not reported on the root session at all: no `tool_call`, no update. `subagent_spawned {subagentSessionId, name, task, prompt, capabilities}` carries no tool call id. The child's updates carry `_meta.claudeCode.parentToolUseId` from their second on, naming the unreported call, so it names nothing Brindle holds.
- **B5 (Claude, parallel).** Two subagents started in one message each have their own session and `parentToolUseId`; neither Agent call is reported, so the child's session id is the only thing that tells them apart.
- **B7 (Claude, `session/load`).** The replay re-announces each child under a made-up id `ROOT:replay-subagent:TOOLUSEID`, with its history, and its `subagent_state_update` at the replay's end; the Agent call isn't replayed either.
- **B11 (Codex).** `subagent_spawned {subagentSessionId, name: "List files", task: "Delegated task for List files"}`: no `prompt`, a placeholder `task`, and nothing that links the child to a spawn call.

The one Agent call ever reported (B8) was a first try that failed with `nonExecutionKind: "automode-unavailable"`, which Claude retried unreported. The one linked kind is a forked skill run through the Skill tool (B6). So a Claude or Codex subagent has no line in its parent's conversation, and the person finds it only in the conversation menu or by Next Subagent.

**It also fixes shipped behaviour** (task 2.1, landed on its own ahead of the rest). The SendMessage capture (`claude-agent-acp` 0.117.1, 2026-12-18) shows a resume announced as `subagent_spawned` for `BASE:generation:2`, with another name and the SendMessage text as its task, its options on the generation id but its answer on the base id, and a `subagent_state_update` for each id. The reducer shipped by `agents-air-background-work` looked ids up exactly, so it kept the generation as a second subagent that did nothing and ended, while the real subagent's answer landed in a log whose record stayed completed: the subagent never ran again, and each resume spent one of the 64 subagent places.

## What Changes

- At a new subagent's `subagent_spawned`, on the conversation or a subagent, the server adds a subagent entry to the parent's log at the spawn's place, naming the child's thread. It draws as the subagent's one live line, unless a call is linked to the child (a forked skill's Skill call), whose line is then the subagent's line.
- The live line follows the AI Elements Subagent pattern (https://ui.shadcn.com/docs/ai-elements/radix/subagent): lucide `bot`, the child's name, its status from the child record, and beneath it the task exactly as the agent sent it, cut to one line (Codex's placeholder included; no task, no second line). A press opens the child's conversation. A resume updates it again.
- **Fix:** a `subagent_spawned` whose id is `BASE:generation:N` (exactly that form, `N` a positive integer, `BASE` a held subagent's id) resumes BASE: no new subagent is kept, the record keeps its name, takes the new task and runs again, and the generation's updates, permission requests and `subagent_state_update` go to BASE's thread. A generation of a subagent not held is ignored as an unannounced session.
- At each resume (that, or a repeat of the held id), the server adds a message entry at the resume's place carrying the name and task the resume sent: an inert line "Messaged NAME" with the task beneath when one was sent. It has no live state; a press opens the child's conversation. When the resume matches one of the turn's Claude SendMessage calls (tool name `SendMessage`, recipient the subagent's first name, message the resume's task), the entry names that call and the call's row is drawn as the Messaged line in its place; otherwise the Messaged line stands alone at the resume's place.
- A group holding a running subagent's live line stays live while the subagent runs.
- Two new transcript entry kinds and their wire forms, amended into unreleased protocol 4 (`process R4`–`R6`), with fixtures, fold and replay tests, rows in `acp/limits.rs`, and their place in a muted and a shown replay.
- The SendMessage capture, made by the brindle-windows session, becomes a fixture in `remote-agent/tests/fixtures/acp/` with a replay test.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: a resume under a generation id (a subagent's state, modified), a subagent entry in the parent's log at a new subagent's announcement, a message entry at each resume, their protocol 4 forms, and an unlinked subagent reached from its line.
- `agent-zones`: the live line and its task, the Messaged line, their press, one live line for a linked subagent, step groups holding them, the dump's entry lines, and an unlinked subagent's line.

## Impact

- `brindle-transcript`: two new `Entry` kinds, their fixtures, cut, fold, page, and fuzz cases; every `match` on `Entry` in the three crates gains two arms.
- `brindle-remote-agent`: `acp/reduce/children.rs` (the generation parse and `Children::thread`, the entries), a new `acp/reduce/messages.rs` (the SendMessage match), `acp/air.rs` and `acp/v1/decode.rs` (SendMessage's tool name and input into `ToolDetail`), `acp/forms.rs`, `acp/limits.rs`, `acp/checkpoint/state.rs`, the capture tests, and the SendMessage capture as a new fixture.
- `brindle`: `src/agent/tool.rs`, `src/agent/model/` (children, list, steps, dump), `src/agent/view.rs`, an e2e case, `docs/reference/debug-hooks.md`, `docs/reference/e2e.md`, `docs/code-map.md`, `docs/manual-checks/README.md`, and `README.md`.
- Client protocol 4 and the checkpoint, both unreleased, are amended in place.
