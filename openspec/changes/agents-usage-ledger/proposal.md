# Proposal

**Depends on:** `agents-usage-claude`, `agents-usage-codex`, `agents-usage-copilot`.
**Next:** nothing depends on it yet.

**Status: draft, proposal stage (2026-11-30).** Split out of `agents-usage-limits` (#177); this change keeps the part across agents. It has no design, specs or tasks yet.

## Why

Nothing keeps usage across conversations, so there is no answer to "how much have I used this week, per agent?". The per-agent changes show each zone's limits and cost; this one totals them.

## What we found

- **Claude** (Claude Code SDK under the ACP adapter): `~/.claude/projects/<cwd>/<session>.jsonl` holds, per API response, `message.model` and `usage` (input, output, cache read, `cache_creation.ephemeral_5m_input_tokens` and `ephemeral_1h_input_tokens`), `output_tokens_details.thinking_tokens`, `server_tool_use` (web search and fetch counts), `service_tier`, `speed`, `stop_reason`, `effort`, `requestedModel`, `requestId`, and each record's cwd, `gitBranch` and timestamp. `~/.claude/stats-cache.json` holds account-wide totals per model (tokens, `costUSD`, `webSearchRequests`, `contextWindow`), daily activity, session counts and hours of use.
- **Codex and Copilot:** their usage fields are read by the per-agent changes' reader.
- **Antigravity** (1.5.17): `~/.gemini/antigravity-cli/conversations/<id>.db` is SQLite, but every field is a protobuf blob (`steps`, `gen_metadata`, `executor_metadata`). Nothing about tokens or quota can be read without its schema, and it sends nothing over ACP. Not worth mining; no per-agent change.
- **Orca** (`src/main/claude-usage/`, `codex-usage/`) scans Claude's project transcripts and Codex's rollouts with a checkpoint per file, and totals sessions, turns, tokens and cache reuse by model and project over 7, 30 or 90 days or all time, estimating cost from built-in price tables.

## What Changes (to design)

1. **A Claude decoder** in the reader beside the agent, for per-response `usage`, the detail ACP's `usage_update` lacks.
2. **A usage ledger per profile.** Totals by agent profile and model across conversations and restarts (tokens, cost or credits, requests), with a place to read them, such as the sessions palette or a settings section.

## Open questions

- Where the ledger lives: in the server, which survives clients and sees every host's sessions as they arrive, or in the client, which sees only its own windows. And what a continued conversation counts once.
- Whether price tables (Orca's cost estimate) belong in Brindle, or only costs an agent reports (Copilot's `cost`, Claude's `costUSD`).
- Whether sessions Brindle didn't start are counted, behind an opt-in.
