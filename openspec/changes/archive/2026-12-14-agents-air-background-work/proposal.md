# Proposal

**Depends on:** `agents-air-extensions` (Brindle declares `_meta.jetbrains.air`).
**Coordinates with:** `agents-acp-v2`, whose open question 3 holds the user's note on subagents. ACP v2 covers subagents, background work and plan files itself, and the AIR doc says its v2 core leaves these extensions to v2.
**Next:** nothing depends on it.

**Status: designed (2026-12-11), ready to apply.** Split from the user's request to implement claude-agent-acp's AIR extensions (2026-12-06). The user's decisions on subagents (below) are binding; the rest was decided as recommended while the user was away, listed in design.md's "Open questions for the user". The user answered them on 2026-12-13: G25 and G26 approved (the goal's line without iterations or a last reason), no Stop All Background Work, the file-change report deferred. The captures B1–B13 (2026-12-11) are committed and folded into design.md (2026-12-14); open questions 7 and 8, raised by them and in implementation, were answered on 2026-12-14: unlinked subagents are reached from the dropdown and Next Subagent, with a Brindle-made spawn line proposed as `agents-subagent-spawn-line`, and four child logs of about 640 KiB (624 KiB each, with an open output and plans beside them) are checkpointed within the holder's 64 MiB.
**Coordinates with (unmerged):** `agents-air-session-management` (client messages 70–73, core 48, gap G24) and `agents-air-codex` (the AIR declaration constant, `/goal`'s state). This change takes client messages 74–76 and gaps G25–G26; whichever lands later renumbers.

## Why

Claude does work that a turn's tool rows don't show well: commands it moves to the background, subagents and forked skills that run their own conversations, a plan kept in a file, and a long-running goal. claude-agent-acp's AIR extensions (https://github.com/agentclientprotocol/claude-agent-acp/blob/main/docs/air-extensions.md, experimental, Apache-2.0) report each of these as structured updates. Without them, a backgrounded command looks finished, and a subagent is one tool row.

## What Changes

(As first proposed; what was taken and how is under "Open questions" below and in design.md.)

- **Async tasks** (`asyncTasks`): `async_task_spawned`, `async_task_progress` and `async_task_state_update` (running, paused, completed, failed, stopped), a `backgrounded` marker on the Bash tool call, and `_session/async_task/stop`. Brindle could list a session's background tasks with a stop button.
- **Subagents** (`nativeSubagentSessions` or ACP's own `clientCapabilities.subagents`; `backgroundSubagents`): child sessions with `subagent_spawned` and `subagent_state_update`, the child's output in the child session, and turns that end while background subagents go on. Prefer ACP's own subagents (the revised RFD that non-AIR clients get) over AIR's earlier draft, if the adapter lets a client that declares AIR choose. How a child shows was decided by the user on 2026-12-06 (see "Subagents in the zone" below).
- **Plan file** (`planFile`): ExitPlanMode names the plan's file in place of its text. Brindle would read and show the file, through the session's host.
- **Agent file-change report** (`agentFileChangeReport`): the files a turn changed, reported before the turn ends, marked as never complete. It could feed a "changed files" summary on the turn.
- **Goal** (advertised by the agent; `_session/goal` with `set`, `pause`, `resume`, `clear`): a session-long objective with its status and iterations, which outlives a turn and survives a cancel.

**codex-acp sends these too (2026-12-08).** codex-acp implements AIR as well (`agents-air-codex`): its goal, async tasks (background terminal commands), file-change report and native subagent bridge follow its own doc (https://github.com/agentclientprotocol/codex-acp/blob/main/docs/air-extensions.md). Design each for both adapters; `agents-air-codex` lists what Codex's doc adds.

## Subagents in the zone (decided, user, 2026-12-06)

- **A child replaces the conversation.** Opening a subagent swaps the zone's conversation for the child session's, drawn by the same renderer (messages, tool lines, Sheets, the dump). Going back to the main conversation swaps it back. Each conversation keeps its own scroll position.
- **The zone's Breadcrumb grows** (shadcn Breadcrumb, https://ui.shadcn.com/docs/components/breadcrumb): `agents-zone-breadcrumb` already draws one in a row directly above the prompt input, always shown, its first item the zone's directory (replacing the `Main` first drafted here). Opening a child adds items after it to say which conversation is shown, such as `~/src/api › code-reviewer`, and handles depth (a skill a subagent started, with the ellipsis item). Once a child is open, the directory becomes a link back to the main conversation. The user first suggested a Navigation Menu under the prompt input, left of the add button. That was reconsidered: Navigation Menu is shadcn's site navigation, and a control that changes the conversation belongs where the eye is, not inside the input frame.
- **Entry points.** The subagent's own tool line in the main conversation opens it, and shimmers while the child runs. Beside the breadcrumb, a dropdown (Model Selector style) lists every child with its status, for when that line has scrolled away.
- **The prompt input is hidden** while a child that can't be prompted is shown (the user's call). A child that can be prompted keeps the input, and prompts go to that child.
- **Attention crosses views.** A permission request in a conversation that isn't shown marks its breadcrumb item and dropdown row as blocked, so a session never stalls unseen.
- **Keyboard and dump:** palette actions Back to Main and Next/Previous Subagent. The dump names the conversation shown.

## Side effects inherited from `agents-air-extensions`

Declaring AIR already changes two things this change owns, listed in `agents-air-extensions`' design decision 2:

- **A5:** a subagent's streamed text no longer reaches the root session unless the client declares native subagents, `subagent-transcript` or `forwardSubagentText`. Since `agents-air-extensions`, a subagent's report shows only in its Agent or Task call's content; the interleaved text is gone (the user accepted this on 2026-12-06). This change's subagent presentation brings the child's text back, in the child's own conversation.
- **A8:** an approved plan's id is `plan-mode:<tool call id>` rather than one `plan-mode`, so each plan review is its own plan, kept until the agent removes it or the person dismisses it. If reviews pile up above the prompt (`agents-air-extensions` task 1.1's captures say), a follow-up dismisses a `plan-mode:` plan once a later one is approved. The plan file (`planFile`) here changes the same plans.

## Open questions (decided 2026-12-11, as recommended; design.md)

- **Which to take from AIR now.** Async tasks, native subagent sessions, background subagents and the goal. Not the plan file: the path every client already gets in ExitPlanMode's input fills the approved plan's file (design decision 11). The file-change report goes to a proposal-only follow-up, `agents-air-file-changes`, for its cost on every Claude turn (decision 1). ACP v2's forms map onto the same records in `agents-acp-v2` (decision 15).
- **ACP's own subagents or AIR's draft.** Both adapters give an AIR client the draft whichever signal it sends, so Brindle reads the draft on v1; the records follow the RFD's model so v2 maps onto them (decision 2). Brindle doesn't declare `clientCapabilities.subagents`, which would send agents that aren't AIR a form it doesn't read (decision 1).
- **Where background tasks and the goal show.** Tasks: on their own tool lines, and in the dropdown at the breadcrumb row's end, which lists conversations and tasks in two groups, each task opening a sheet with Stop (decisions 9, 10). The goal: a line in the plans area, gap G25, approved; its controls are palette actions (decision 12). No Stop All Background Work (the user's answer; decision 8).
- **Protocol.** Client protocol 4 is unreleased and amended in place: three client messages, four transcript events, optional fields (decision 14).

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: the AIR declaration; subagent conversations, their state, links, bounds and watches; turns that end while subagents work; background tasks and stopping them; the goal and its controls; an approved plan's file; what a clear cuts; keys read from `session_info_update`.
- `agent-zones`: showing a subagent's conversation, the breadcrumb's trail, the hidden prompt input, a subagent's and a backgrounded command's line, the background-work menu, attention across conversations, a task's sheet, the agent's own turn as working, palette actions, the dump.

## Impact

- `transcript/`: threads, child records, tasks, the goal, `ToolHint::Subagent`, a tool call's `backgrounded`, four events; fixtures and fuzz cases.
- `remote-protocol/`: `AGENT_WATCH` 74, `AGENT_STOP_TASK` 75, `AGENT_GOAL` 76; `thread` on four messages; `Welcome::background`.
- `remote-agent/`: the declaration, the decoders, a reducer that routes each child session to its own log, tasks, the goal, bounds, the checkpoint, the core's per-connection watches, the fake agent.
- `src/agent/`: per-thread copies, the shown conversation, the trail, the dropdown, the lines, sheets, palette actions, the dump. `ui/`: `SheetFooter`, icon `bot`.
- `scripts/capture-air.py`: the B1–B13 scenarios.

## Licensing

As for `agents-air-extensions`: the doc is Apache-2.0 and sets no terms of its own. Specs paraphrase and link it, and never copy its text.
