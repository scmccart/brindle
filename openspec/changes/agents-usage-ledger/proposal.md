# Proposal

**Depends on:** `agents-usage-claude`, `agents-usage-codex`, `agents-usage-copilot` (all archived).
**Next:** `agents-usage-outside-sessions` (proposal only) would count conversations Brindle didn't start.

**Status: designed (2026-12-13).** Split out of `agents-usage-limits` (#177) on 2026-11-30; the user's decisions of 2026-12-13 settle its open questions (below) and are the design's. Gap G30 (a `Table` component) and the ledger's durable state folder were approved by the user on 2026-12-13; captures U1–U4 (design.md) are for the brindle-windows session.

## Why

Nothing keeps usage across conversations, so there is no answer to "how much have I used this week, per agent?". The per-agent changes show each zone's limits and cost; this one totals them.

## What we found

- **Claude** (Claude Code SDK under the ACP adapter): `~/.claude/projects/<cwd>/<session>.jsonl` holds, per API response, `message.model` and `usage` (input, output, cache read, `cache_creation.ephemeral_5m_input_tokens` and `ephemeral_1h_input_tokens`), `output_tokens_details.thinking_tokens`, `server_tool_use` (web search and fetch counts), `service_tier`, `speed`, `stop_reason`, `effort`, `requestedModel`, `requestId`, and each record's cwd, `gitBranch` and timestamp. `~/.claude/stats-cache.json` holds account-wide totals per model (tokens, `costUSD`, `webSearchRequests`, `contextWindow`), daily activity, session counts and hours of use.
- **Codex and Copilot:** their usage fields are read by the per-agent changes' reader.
- **Antigravity** (1.5.17): `~/.gemini/antigravity-cli/conversations/<id>.db` is SQLite, but every field is a protobuf blob (`steps`, `gen_metadata`, `executor_metadata`). Not worth mining; no per-agent change.
- **Orca** (`src/main/claude-usage/`, `codex-usage/`) scans Claude's project transcripts and Codex's rollouts with a checkpoint per file, and totals sessions, turns, tokens and cache reuse by model and project over 7, 30 or 90 days or all time, estimating cost from built-in price tables.
- **Over ACP, at design (2026-12-13), from `remote-agent/tests/fixtures/acp/`:** every agent captured answers `session/prompt` with a `usage` object (`inputTokens`, `outputTokens`, `cachedReadTokens`, `cachedWriteTokens`, `thoughtTokens`, `totalTokens`), which Brindle doesn't read yet. Claude's, Codex's and Antigravity's are the turn's own; Copilot's grow from turn to turn, a running total. Claude's and Codex's adapters also send `_meta.quota.model_usage`, the turn's tokens per model. Claude's `usage_update` `cost` grows within an agent process and starts again after a `session/resume` in a new one (`claude-agent-acp-0.113.0-option-restore.log`). No agent sends an absolute total for a limit window: Claude and Codex send shares.

## What Changes

1. **A usage ledger per host.** Each host's terminal server keeps one, persisted in a state file that outlives clients, core restarts, upgrades and reboots. It counts each conversation Brindle started once, by its ACP session id, in UTC day rows by agent profile, agent and model: tokens (input, output, cache read, cache write, thinking where known), requests, turns, and the cost, AI credits and premium requests the agent itself reported.
2. **What the agent reports is authoritative.** A running total an agent reports is taken as the conversation's value, replacing rather than adding to it; per-response figures fill only what no total covers; the agents' limit figures (shares, resets, statuses, balances) are kept and shown exactly as last reported, never derived from Brindle's sums.
3. **The prompt answer's `usage` read** in the ACP v1 module, with its `_meta.quota.model_usage`, as the per-turn figures.
4. **A Claude decoder** in the reader beside the agent, for per-response `usage` from Claude's project transcript, feeding the conversation's `files` (as Codex's and Copilot's sources do) and the ledger.
5. **A `USAGE` request in client protocol 4**, amended in place before it ships, answered with the host's ledger rows for a UTC day range.
6. **A "Usage" section in the settings dialog**: a period (7, 30 or 90 days, or all time), totals per host, agent profile and model, a sum of the hosts it reached, and each agent's last reported limits beside them, labelled as the agent's.

## Decisions (2026-12-13), resolving the open questions

1. **The ledger lives in the server, per host.** A continued conversation adds only what is new.
2. **Reported figures only.** No price tables and no estimated cost.
3. **Only conversations Brindle started.** Scanning the agents' histories for others is out of scope, proposed as `agents-usage-outside-sessions`.
4. **A Usage section in the settings dialog** with a period select and totals per host, agent profile and model.
5. **What the agent sends is authoritative** (What Changes 2).

## Capabilities

### New Capabilities
- `agent-usage-ledger`: what a host's server counts of the conversations it started, how a figure joins the count (reported totals replace, per-turn figures add, per-response figures fill gaps), its persistence and bounds, the agents' last reported limits, and the request that reads it.

### Modified Capabilities
- `agent-sessions`: the server reads Claude's per-response usage beside the agent into the conversation's `files`.
- `settings-dialog`: a fifth section, Usage.

## Impact

- `brindle-remote-agent`: a new pure helper module `usage/` (Band 2), the ACP v1 prompt answer's `usage`, a reducer output for usage reports, `agent_files/claude.rs`, the core's ledger shell (`server/core/usage.rs`) and its state file, a seam item for the state directory.
- `brindle-remote-protocol`: `USAGE` (client message 78) and `USAGE_LEDGER` (core message 49) in protocol 4, `WELCOME`'s `usage`, transcript tests.
- `brindle`: the connection's request, a pure model for the section, the section's view, and `brindle-ui`'s `Table` (G30).
- No config key. A new state file, `usage-ledger.json`.
