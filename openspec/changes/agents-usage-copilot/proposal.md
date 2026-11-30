# Proposal

**Depends on:** `agents-usage-codex` (the reader beside the agent).
**Next:** `agents-usage-ledger`.

**Status: draft, proposal stage (2026-11-30).** Split out of `agents-usage-limits` (#177); this change keeps Copilot's part. It has no design, specs or tasks yet. **Next step: an HTTP capture of Copilot** (below), which decides whether it has limits to show at all.

## Why

Copilot sends nothing about limits or cost over ACP, but records each request's cost and AI credits on disk. A zone could show what the session has spent, and the HTTP capture may find an entitlement or quota answer to show as limits.

## What we found

### Over ACP

Nothing about limits or cost in any capture.

### On disk (Copilot CLI 1.0.116, surveyed 2026-11-30 on Linux: keys and counts only)

`~/.copilot/session-state/<id>/events.jsonl`; `session-store.db`.
- Each `session.usage_record` event's `data.usage`: model, `provider`, input, output, cache read and write, reasoning tokens, **`cost`** and **`copilotUsage.totalNanoAiu`** (AI credits), `aiCreditsStatus`, `duration`, `timeToFirstTokenMs`, `interTokenLatencyMs`, `reasoningEffort`, `finishReason`.
- The DB's `assistant_usage_events` holds the same per turn, plus `request_multiplier` (the premium-request weight). `sessions` holds the cwd, repository, branch and summary.
- No quota or remaining entitlement on disk.

The session directory is keyed by the ACP `sessionId`.

### How Orca does it

It has no Copilot fetcher.

## What Changes (to design)

1. **A Copilot decoder** in `agents-usage-codex`'s reader, for `session.usage_record` events, tolerant per CLI version and pinned by fixtures.
2. **The session's cost and credits in the zone**, in the footer's existing cost note (`agents-session-info`), from the summed records.
3. **Limits**, only if the capture finds a source.

## HTTP capture (next step)

As `agents-usage-claude`'s, with `NODE_EXTRA_CA_CERTS` for Copilot's Node CLI. Look for an entitlement or quota call at start and per-request headers. A8 has Copilot. Never from a subagent.

## Open questions

- How `aiCreditsStatus` and `request_multiplier` relate to the premium-request allowance, and whether that is shown.
- The opt-in question shared with `agents-usage-codex`.
