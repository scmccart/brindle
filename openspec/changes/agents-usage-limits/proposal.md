# Proposal

**Depends on:** `agents-session-info` (archived, #170: every `session_info_update` and `usage_update` field kept, `_meta` included, and the footer's context and cost note).
**Next:** nothing depends on it yet.

**Status: draft, proposal stage (2026-11-30).** It has no design, specs or tasks yet. It records what was found about agents' usage and limits, so the design can start from it. **Next step: HTTP captures** (below), to see what the agents get over the wire that neither ACP nor their files carry. It may then split in two: limits, then a ledger.

## Why

An agent zone shows how full the conversation's context is and, when the agent sends it, the session's cost (`agents-session-info`). It says nothing about the account's limits, the five-hour and weekly windows that decide when the agent stops working. Nothing keeps usage across conversations, so there is no answer to "how much have I used this week, per agent?". Two of the four agents report their limits somewhere, and three of them record more usage on disk than they send over ACP.

## What we found

### Over ACP (fixtures in `remote-agent/tests/fixtures/acp/`)

- **Claude** (claude-agent-acp, `claude-0.113.0-*` and `claude-agent-*` logs) sends its limits with every `usage_update`, in `_meta._claude/rateLimit`:
  - `status` (such as `allowed_warning`), `rateLimitType` (the window nearest its limit, such as `seven_day`), `utilization` (0.51) and `resetsAt` (epoch seconds);
  - `overageStatus`, `overageDisabledReason` and `isUsingOverage`;
  - `unifiedWindows`, the same per window (`five_hour`, `seven_day`, …: `utilization`, `resetsAt`).

  `agents-session-info` keeps all of it, and nothing shows it.
- **Claude and Codex** send a turn's tokens in the `session/prompt` answer: `usage` (input, output, cached read and write, total) and `_meta.quota` (`token_count` and `model_usage[]` per model, with reasoning tokens).
- **Copilot and Antigravity** send nothing about limits in any capture.

### On disk (surveyed 2026-11-30 on Linux: keys and counts only, no content read)

| Agent | Files | What's there that ACP doesn't carry |
|---|---|---|
| **Codex** (codex-cli 0.172.0) | `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`; `state_5.sqlite`, `goals_1.sqlite` | **Limits**, only here. Each `event_msg` of type `token_count` carries `rate_limits`: `limit_id`, `limit_name`, `primary` and `secondary` (`used_percent`, `window_minutes`, `resets_at`), `credits` (`has_credits`, `unlimited`, `balance`), `individual_limit`, `spend_control_reached`, `plan_type` and `rate_limit_reached_type`. It also carries `info.total_token_usage` and `last_token_usage` (input, cached, cache-write, output, reasoning, total), `model_context_window`, and turn and thread totals. The `threads` table holds the title, cwd, git sha, branch and origin, `tokens_used` and the CLI version. `thread_goals` holds `token_budget` and `tokens_used`. |
| **Claude** (Claude Code SDK under the ACP adapter) | `~/.claude/projects/<cwd>/<session>.jsonl` (the adapter's sessions say `entrypoint: "sdk-ts"`); `~/.claude/stats-cache.json` | Per API response: `message.model` and `usage` (input, output, cache read, `cache_creation.ephemeral_5m_input_tokens` and `ephemeral_1h_input_tokens`), `output_tokens_details.thinking_tokens`, `server_tool_use` (web search and fetch counts), `service_tier`, `speed`, `stop_reason`, `effort`, `requestedModel`, `requestId`, and each record's cwd, `gitBranch` and timestamp. `stats-cache.json` holds account-wide totals per model (tokens, `costUSD`, `webSearchRequests`, `contextWindow`), daily activity, session counts and hours of use. No limits on disk: Claude sends them in-band. |
| **Copilot** (CLI 1.0.116) | `~/.copilot/session-state/<id>/events.jsonl`; `session-store.db` | Each `session.usage_record` event's `data.usage`: model, `provider`, input, output, cache read and write, reasoning tokens, **`cost`** and **`copilotUsage.totalNanoAiu`** (AI credits), `aiCreditsStatus`, `duration`, `timeToFirstTokenMs`, `interTokenLatencyMs`, `reasoningEffort`, `finishReason`. The DB's `assistant_usage_events` holds the same per turn, plus `request_multiplier` (the premium-request weight). `sessions` holds the cwd, repository, branch and summary. No quota or remaining entitlement on disk. |
| **Antigravity** (1.5.17) | `~/.gemini/antigravity-cli/conversations/<id>.db` | SQLite, but every field is a protobuf blob (`steps`, `gen_metadata`, `executor_metadata`). Nothing about tokens or quota can be read without its schema. Not worth mining. |

The files are keyed by the agent's own session or thread id, which is the ACP `sessionId` the server already keeps. So a reader can attribute usage to Brindle's own conversations without guessing.

### How Orca does it (`stablyai/orca` at 9e6aa91d, read 2026-11-30)

- **Live limits** (`src/main/rate-limits/`): one fetcher per provider, mapped to one model: a window (`usedPercent`, `windowMinutes` 300 or 10,080, `resetsAt`), extra-usage balances (currency or credits) and a `failureKind` taxonomy.
  - **Claude:** first it read Claude Code's OAuth token and polled `https://api.anthropic.com/api/oauth/usage` (`five_hour`, `seven_day`, model-scoped weekly limits, spend and extra usage). That got 429s, so now it installs a status line: Claude ≥ 2.1.80 passes `rate_limits` to it from its API responses, and Orca posts them back at most every 15 s, keeping up to 64 sessions per account.
  - **Codex:** polls `chatgpt.com/backend-api/wham/usage` with the ChatGPT login, and can spend `rate-limit-reset-credits`.
  - Polling runs every 15 minutes by default, with a 30 s floor. Copilot has no fetcher, and nothing for Antigravity was found.
- **History** (`src/main/claude-usage/`, `codex-usage/`): it scans Claude's project transcripts and Codex's rollouts, with a checkpoint per file. It totals sessions, turns, tokens and cache reuse by model and project over 7, 30 or 90 days or all time, and estimates cost from built-in price tables.

Orca's endpoint polling reads each CLI's stored tokens and calls undocumented endpoints, with a provider's terms and rate limits to answer to. It also can't reach an agent running on another host. Brindle can get the same limits in-band (Claude) or from the agent's own files beside it (Codex).

## What Changes (to design)

1. **Limits in the zone.** Show Claude's in-band `_claude/rateLimit` windows (used, reset time, overage) at the footer's end beside the context note, with a warning near the limit. Codex's limits come from its rollout's `token_count.rate_limits`.
2. **A reader beside the agent.** `brindle-remote`, which runs where the agent runs (local, SSH, container), tails each Brindle session's files for usage fields only:
   - Codex's `token_count` events;
   - Copilot's `session.usage_record` events;
   - Claude's per-response `usage`, for the detail ACP's `usage_update` lacks.

   It has a tolerant decoder per agent and version, pinned by fixtures (`railway R5`), and reads nothing for sessions Brindle didn't start unless the user opts in.
3. **A usage ledger per profile.** Totals by agent profile and model across conversations and restarts (tokens, cost or credits, requests), kept by the server, with a place to read them, such as the sessions palette or a settings section.

## HTTP captures (next step)

Capture each agent's own HTTPS traffic in a scratch project, under the same multi-step task as the plan captures (`capture/plans`). The goal is to learn what the provider sends that the agent passes neither over ACP nor to disk: rate-limit headers (`anthropic-ratelimit-*`, `x-ratelimit-*`, `retry-after`), a usage or quota call the CLI makes itself, or an entitlement answer at start.
- **Tooling:** run the agent with `HTTPS_PROXY` set to a local mitmproxy and its CA trusted for that process only:
  - `NODE_EXTRA_CA_CERTS` for Claude's and Copilot's Node CLIs;
  - `SSL_CERT_FILE` or the CLI's own option for Codex (Rust);
  - Antigravity's proxy settings to be found.
- **Record:** method, host, path, status, the response headers' names and rate-limit values, and the JSON bodies' keys. Never record auth headers, cookies or prompt text.
- **Redaction:** as the ACP captures are, before anything is committed.
- **Where:** brindle-windows, or here on A8, which has Copilot, Antigravity and Codex. Never from a subagent (real agents).

## Open questions

- Whether Claude's status-line `rate_limits` (Orca's path) carries anything `_claude/rateLimit` doesn't, such as model-scoped weekly windows.
- Where the ledger lives:
  - in the server, which survives clients and sees every host's sessions as they arrive;
  - in the client, which sees only its own windows.

  And what a continued conversation counts once.
- Whether reading an agent's files needs a per-profile opt-in, given that they hold whole conversations even though only usage fields are read.
- Whether price tables (Orca's cost estimate) belong in Brindle, or only costs an agent reports (Copilot's `cost`, Claude's `costUSD`).
