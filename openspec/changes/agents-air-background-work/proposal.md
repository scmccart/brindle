# Proposal

**Depends on:** `agents-air-extensions` (Brindle declares `_meta.jetbrains.air`).
**Coordinates with:** `agents-acp-v2`, whose open question 3 holds the user's note on subagents. ACP v2 covers subagents, background work and plan files itself, and the AIR doc says its v2 core leaves these extensions to v2.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-06).** Split from the user's request to implement claude-agent-acp's AIR extensions. The user chose to build the display extensions first (`agents-air-extensions`) and keep this group as a proposal. It has no design, specs or tasks yet. Subagents wait for the user's thinking on how Brindle should show them.

## Why

Claude does work that a turn's tool rows don't show well: commands it moves to the background, subagents and forked skills that run their own conversations, a plan kept in a file, and a long-running goal. claude-agent-acp's AIR extensions (https://github.com/agentclientprotocol/claude-agent-acp/blob/main/docs/air-extensions.md, experimental, Apache-2.0) report each of these as structured updates. Without them, a backgrounded command looks finished, and a subagent is one tool row.

## What Changes (to design)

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

## Open questions

- Which of these to take from AIR, and which to wait for in ACP v2 (`agents-acp-v2`). Prefer ACP's own subagents over AIR's draft, so the presentation above works for both.
- Where background tasks and the goal show: the zone header, a row above the prompt input as the plan does, or a Sheet.
- Each new event kind needs a client protocol version and transcript tests (`process R4`–`R6`).

## Licensing

As for `agents-air-extensions`: the doc is Apache-2.0 and sets no terms of its own. Specs paraphrase and link it, and never copy its text.
