# Proposal

**Depends on:** nothing. It follows `agents-messaged-line-from-call`, whose open question it settles.
**Next:** nothing depends on it.

**Status: approved (2026-12-24).** The user decided that a later message doesn't change the start line.

## Why

A subagent's start line shows the task the agent sent last. So once the subagent is messaged again, the line where it started says something it wasn't started with, and the same text shows a second time in the `Messaged` line below it. Loaded again, the same conversation shows the first task there, since the agent replays no resume.

## What Changes

- A subagent's start line always shows the task it was started with, live and after a load. A later message shows in its own `Messaged` line alone.
- A subagent started with no task has a one-line start line for good.
- The subagent's record keeps its first task, as it keeps its first name. A resume no longer replaces it.

What stays as it is:

- Nothing else shows the record's task but the dump, whose `subagent` line says what the start line does. The conversation menu, a linked call's line, the subagent's own conversation, and notifications never did.
- A resume runs the subagent again, and its message entry holds the task that resume sent.
- A conversation saved by an earlier build loads as before. One whose record already holds a later task keeps that one: the first isn't in it.

## Capabilities

### Modified Capabilities

- `agent-sessions`: "A subagent's resume is marked in its parent's log" keeps the record's task.
- `agent-zones`: "A subagent's task on its start line" shows the first task.

## Impact

- **`brindle-remote-agent`**: `src/acp/reduce/children.rs` (`subagent_spawned`).
- No change to the wire's form, the checkpoint's, the client, or `brindle-ui`.
- **Tests:** the reducer's, and the e2e case `agent-subagent-spawn-line`.
- **Docs:** `README.md`, `docs/reference/debug-hooks.md`, and `docs/manual-checks/README.md`.
