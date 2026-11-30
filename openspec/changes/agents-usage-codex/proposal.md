# Proposal

**Depends on:** `agents-usage-claude` (the agent-neutral limits model and the footer's limits display).
**Next:** `agents-usage-copilot` (reuses the reader beside the agent built here), `agents-usage-ledger`.

**Status: draft, proposal stage (2026-11-30).** Split out of `agents-usage-limits` (#177); this change keeps Codex's part. It has no design, specs or tasks yet. **Next step: an HTTP capture of Codex** (below), then the design.

## Why

Codex's limits (its five-hour and weekly windows, credits, plan) reach neither ACP nor anything Brindle reads today. They are only in the rollout files Codex writes beside itself. Reading them there, where the agent runs, works for local, SSH and container agents alike.

## What we found

### Over ACP

Codex sends a turn's tokens in the `session/prompt` answer (`usage`, `_meta.quota`), and nothing about limits in any capture.

### On disk (codex-cli 0.172.0, surveyed 2026-11-30 on Linux: keys and counts only)

`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`; `state_5.sqlite`, `goals_1.sqlite`.
- **Limits, only here.** Each `event_msg` of type `token_count` carries `rate_limits`: `limit_id`, `limit_name`, `primary` and `secondary` (`used_percent`, `window_minutes`, `resets_at`), `credits` (`has_credits`, `unlimited`, `balance`), `individual_limit`, `spend_control_reached`, `plan_type` and `rate_limit_reached_type`.
- It also carries `info.total_token_usage` and `last_token_usage` (input, cached, cache-write, output, reasoning, total), `model_context_window`, and turn and thread totals.
- The `threads` table holds the title, cwd, git sha, branch and origin, `tokens_used` and the CLI version. `thread_goals` holds `token_budget` and `tokens_used`.

The rollouts are keyed by Codex's thread id, which is the ACP `sessionId` the server already keeps, so a reader can attribute them to Brindle's own conversations without guessing.

### How Orca does it (`stablyai/orca` at 9e6aa91d)

It polls `chatgpt.com/backend-api/wham/usage` with the ChatGPT login (every 15 minutes by default, 30 s floor), and can spend `rate-limit-reset-credits`. That reads the CLI's stored tokens and calls an undocumented endpoint, and can't reach an agent on another host. Its history scans the rollouts with a checkpoint per file.

## What Changes (to design)

1. **A reader beside the agent.** `brindle-remote`, which runs where the agent runs, tails the rollout of each session Brindle started for its `token_count` events, usage fields only. A tolerant decoder per Codex version, pinned by fixtures (`railway R5`). It reads nothing for sessions Brindle didn't start. Built here so `agents-usage-copilot` (and the ledger's Claude detail) can add decoders to it.
2. **Codex's limits in the zone**, through `agents-usage-claude`'s limits model and footer display: the primary and secondary windows, credits when present.
3. **Wire:** an additive server message carrying the parsed limits, with a negotiated version and transcript tests (`process R4`–`R6`).

## HTTP capture (next step)

As `agents-usage-claude`'s: `HTTPS_PROXY` to a local mitmproxy, the CA trusted through `SSL_CERT_FILE` or Codex's own option (it is Rust); record headers' names, rate-limit values and body keys, never auth or prompt text. A8 has Codex. Never from a subagent.

## Open questions

- Whether reading the rollouts needs a per-profile opt-in, given that they hold whole conversations even though only usage fields are read.
- Whether the rollout's `rate_limits` lag the provider's (written per turn only), and whether the capture shows a fresher source.
- Finding the rollout for a session: by its id in the file name, or through `state_5.sqlite`'s `threads`.
