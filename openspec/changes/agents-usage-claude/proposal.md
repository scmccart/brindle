# Proposal

**Depends on:** `agents-session-info` (archived, #170: every `session_info_update` and `usage_update` field kept, `_meta` included, and the footer's context and cost note).
**Next:** `agents-usage-codex` (reuses the limits model and footer display built here), `agents-usage-ledger`.

**Status: draft, proposal stage (2026-11-30).** Split out of `agents-usage-limits` (#177), which surveyed all four agents; this change keeps Claude's part. It has no design, specs or tasks yet. **Next step: an HTTP capture of Claude** (below), then the design.

## Why

An agent zone shows how full the conversation's context is and, when the agent sends it, the session's cost (`agents-session-info`). It says nothing about the account's limits, the five-hour and weekly windows that decide when the agent stops working. Claude already sends those limits in-band with every `usage_update`, and Brindle keeps them, so showing them needs no new source.

## What we found

### Over ACP (fixtures in `remote-agent/tests/fixtures/acp/`, `claude-0.113.0-*` and `claude-agent-*` logs)

claude-agent-acp sends its limits with every `usage_update`, in `_meta._claude/rateLimit`:
- `status` (such as `allowed_warning`), `rateLimitType` (the window nearest its limit, such as `seven_day`), `utilization` (0.51) and `resetsAt` (epoch seconds);
- `overageStatus`, `overageDisabledReason` and `isUsingOverage`;
- `unifiedWindows`, the same per window (`five_hour`, `seven_day`, …: `utilization`, `resetsAt`).

`agents-session-info` keeps all of it, and nothing shows it.

It also sends a turn's tokens in the `session/prompt` answer: `usage` (input, output, cached read and write, total) and `_meta.quota` (`token_count` and `model_usage[]` per model, with reasoning tokens).

### On disk (surveyed 2026-11-30 on Linux: keys and counts only)

`~/.claude/projects/<cwd>/<session>.jsonl` (the adapter's sessions say `entrypoint: "sdk-ts"`) and `~/.claude/stats-cache.json` hold per-response usage and account-wide totals, but no limits: Claude sends those in-band. The disk detail is for totals, so it belongs to `agents-usage-ledger`, not here.

### How Orca does it (`stablyai/orca` at 9e6aa91d, read 2026-11-30)

First it read Claude Code's OAuth token and polled `https://api.anthropic.com/api/oauth/usage` (`five_hour`, `seven_day`, model-scoped weekly limits, spend and extra usage). That got 429s, so now it installs a status line: Claude ≥ 2.1.80 passes `rate_limits` to it from its API responses, and Orca posts them back at most every 15 s, keeping up to 64 sessions per account. Its limits model is a window (`usedPercent`, `windowMinutes` 300 or 10,080, `resetsAt`), extra-usage balances and a `failureKind` taxonomy.

Brindle gets the same windows in-band, on any host the agent runs on, with no token reading or polling.

## What Changes (to design)

1. **An agent-neutral limits model.** A window (kind, used fraction, reset time) plus overage state, parsed from `_claude/rateLimit` at the boundary (`types`), tolerant of missing and unknown fields (`railway R5`). `agents-usage-codex` fills the same model from Codex's rollouts.
2. **Limits in the zone.** Show the windows at the footer's end beside the context note (used, reset time, overage), with the warning colour near the limit, as the context note does from 80%. A tooltip or the dump lists every window.
3. **Dump and tests.** A `--- limits …` line in `--dump-screen-after`, unit tests over the fixtures' `usage_update`s, and an e2e case with the fake ACP agent sending `_claude/rateLimit`.

## HTTP capture (next step)

Capture Claude's own HTTPS traffic in a scratch project, under the same multi-step task as the plan captures (`capture/plans`), to learn what the provider sends that the agent passes neither over ACP nor to disk: rate-limit headers (`anthropic-ratelimit-*`, `retry-after`), a usage or quota call the CLI makes itself, or an entitlement answer at start.
- **Tooling:** `HTTPS_PROXY` to a local mitmproxy, its CA trusted for that process only through `NODE_EXTRA_CA_CERTS`.
- **Record:** method, host, path, status, response header names and rate-limit values, the JSON bodies' keys. Never auth headers, cookies or prompt text. Redact as the ACP captures are, before anything is committed.
- **Where:** brindle-windows, or A8. Never from a subagent (real agents).

## Open questions

- Whether Claude's status-line `rate_limits` (Orca's path) or the HTTP headers carry anything `_claude/rateLimit` doesn't, such as model-scoped weekly windows.
- Which window the footer shows when there are several: the nearest its limit (`rateLimitType`), or all of them.
