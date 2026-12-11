# Proposal

**Depends on:** `agents-air-background-work` (which deferred it, its design decision 1).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-11).** Split from `agents-air-background-work` while the user was away. No design, specs or tasks yet.

## Why

Both AIR adapters can report the files a prompt's turn changed (`agentFileChangeReport`; claude-agent-acp's and codex-acp's `docs/air-extensions.md`, "Agent file-change report"), which ACP alone can't: it describes one tool call's change at a time. A "changed files" summary at each turn's end would tell a person what to review.

It was left out of `agents-air-background-work` for its cost and its gaps:
- Claude turns on SDK file checkpointing for the whole session once declared, and runs a dry-run rewind of up to 2 s before every prompt's answer.
- Both adapters mark the list incomplete (`declaredComplete: false`): Claude's misses Bash and most subagents; Codex's misses shell commands, generators and child processes.
- Step groups (`agents-tool-steps`) already sum each turn's `+a −r` from the diffs Brindle shows.

## What Changes (to design)

- Declare `agentFileChangeReport`, and add `_meta.jetbrains.air.agentFileChangeReportRequest { version: 1, requestId }` to each `session/prompt`, a fresh request id per prompt.
- Read the `session_info_update` report: match the request id, ignore duplicate, stale, malformed and unavailable reports; keep the paths, `truncated` and Codex's `uncertainty`.
- Show the paths at the turn's end: for example a Marker at the turn's end ("Changed 3 files") opening a Sheet that lists them, perhaps as AI Elements' File Tree (https://ui.shadcn.com/docs/ai-elements/radix/file-tree). A design-system table and any gap go to the user.

## Open questions

- Whether the cost on every Claude turn is worth it, or whether the report is asked for only when a turn edited something Brindle can't see (a Bash call), or per profile.
- Where the list shows, and whether it says it may be incomplete.
- Each new event kind or field needs client protocol and transcript tests (`process R4`–`R6`).
