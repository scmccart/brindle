# Proposal

**Depends on:** `agents-usage-codex` (the reader beside the agent, `SessionDetails.files`, the read triggers).
**Next:** `agents-usage-ledger`.

**Status: designed (2026-12-11).** Split out of `agents-usage-limits` (#177); this change keeps Copilot's part. The draft's HTTP capture is dropped (design.md, decision 9): the only limits source it could find is an endpoint called with the user's stored GitHub login, which `agents-usage-codex` already rejects for Codex. Captures P1–P3 (design.md) pin the record's shape, the folder and the timing.

## Why

Copilot sends nothing about limits or cost over ACP, but records each request's cost and AI credits on disk, in the session's own event log. A zone can show what its session has spent, read beside the agent the way `agents-usage-codex` reads Codex's limits, for local, SSH and container agents alike.

## What we found

### Over ACP

Nothing about limits or cost in any capture (`remote-agent/tests/fixtures/acp/copilot-1.0.115` to `1.0.122`). `agentInfo.name` is `Copilot`; session ids are UUIDv4; `usage_update` carries `used` and `size` only; the `session/prompt` answer carries the turn's tokens.

### On disk (Copilot CLI 1.0.116, surveyed 2026-11-30 on Linux: keys and counts only)

`~/.copilot/session-state/<id>/events.jsonl`; `session-store.db`.
- Each `session.usage_record` event's `data.usage`: model, `provider`, input, output, cache read and write, reasoning tokens, **`cost`** and **`copilotUsage.totalNanoAiu`** (AI credits), `aiCreditsStatus`, `duration`, `timeToFirstTokenMs`, `interTokenLatencyMs`, `reasoningEffort`, `finishReason`.
- The DB's `assistant_usage_events` holds the same per turn, plus `request_multiplier` (the premium-request weight). `sessions` holds the cwd, repository, branch and summary.
- No quota or remaining entitlement on disk.

The session directory is keyed by the ACP `sessionId`.

### How Orca does it

It has no Copilot fetcher.

## What Changes

1. **A Copilot source** in `agents-usage-codex`'s reader beside the agent: `Source::Copilot`, its session-state folder, and a decoder that sums the `session.usage_record` events of the session's `events.jsonl`, read forward from where the last read stopped, tolerant per CLI version and pinned by fixtures.
2. **The sums kept with the conversation**, in `SessionDetails.files["copilot"]`: no new wire message and no new protocol version.
3. **The session's AI credits in the zone**, in the Context card's existing `Cost` row (`agents-session-info`; G10 of `agents-ui-ai-elements`), and on the button when there is no usage.
4. **The dump**: `credits=` on `--- usage`, and the sums as read in `--- session-info`'s `files=`.
5. **No limits.** Nothing on disk or over ACP holds a quota.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the server reads a Copilot session's usage records beside the agent, keeps their sums with the conversation, and bounds what it reads.
- `agent-zones`: a Copilot zone shows the session's AI credits in the Context card.
- `command-line`: the dump's `--- usage` line carries Copilot's credits.

## Impact

- `brindle-remote-agent`: `src/agent_files/` (`copilot.rs`, `Source::Copilot`), `src/acp/reduce/files.rs`, `src/acp/checkpoint/state.rs` (Copilot's home as a key of `files_home`), and `src/server/core/agent_files.rs` (the forward read and its cursor).
- `brindle`: `src/agent/model/usage.rs` (`Spend`, the credits label) and `src/agent/model/dump.rs`.
- No change to `brindle-transcript` beyond `agents-usage-codex`'s `files` map, and none to `brindle-ui`.
- Docs: `docs/code-map.md`, `docs/reference/debug-hooks.md`, and `docs/manual-checks/README.md`.

## Open questions

Answered in design.md: `aiCreditsStatus` is kept and dumped, not shown; `request_multiplier` lives only in the SQLite store and isn't read (decision 7); `cost`, whose unit is unknown, is kept and dumped, not shown, until capture P1 names its unit (Open Questions 1). The opt-in question is `agents-usage-codex`'s Open Question 1, and this change follows its answer.
