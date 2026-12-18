# Proposal

**Depends on:** nothing unbuilt. It builds on the usage changes on main: `agents-usage-claude`, `agents-usage-codex`, `agents-usage-copilot` and `agents-usage-ledger` (all archived), and on `agents-shared-process` (one agent process serves several sessions). Its user-facing words follow `agents-session-wording` ("session", "agent process").
**Next:** `agents-usage-antigravity` feeds the model this change adds from its own reader. Copilot's quota comes through this change once Copilot adopts ACP's quota channel; Brindle builds no other reader for it, and Gemini CLI is out of scope (both the user's decisions of 2026-12-18). `agents-billing-plan` is independent but shares the Usage section (its design, "How the Usage section composes"). `agents-acp-v2` (open) must implement the dialect items this change adds for its own version (design, decision 2).

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review.** Decisions D9.1, D9.2, D9.3 and D9.5 of the feedback batch are the design: ACP's quota channel is the primary source for Claude and Codex; no hidden `/usage` or `/status` turns; no agent process started just to read limits; "used %" everywhere, the zone showing the current model's windows and any in warning, Settings › Usage showing all. Live captures (JOB C, branch `capture/feedback-batch-20261217` at 79e6c920, `quota/README.md`) settle the wire: `quota/status` needs no session and costs no turn (about 2 s); Claude pushes `quota/status_update`, Codex never does.

## Why

The user needs usage-window percentages for every agent. Today Brindle shows Claude's from `_claude/rateLimit` (two windows, no per-model weekly window, no extra usage) and Codex's from its rollout file (only as fresh as the last turn, and only on the host where the file is). Both agents already send a better source over ACP, the "Quotas and limits" RFD's `quota/status_update` and `quota/status`, and Brindle drops it: it is the agent's own account-level answer, needs no files, credentials, slash commands or API calls, and works on any host the agent runs on.

## What Changes

- The terminal server reads ACP quota from every agent process that offers it in `initialize`: it keeps the last `quota/status_update` snapshot per agent process, and asks with `quota/status` when the process is greeted, after a turn ends with no update during it (Codex, which never pushes), at most once a minute, and when Settings › Usage asks. It never starts an agent process to ask, and never sends a slash command.
- One closed model of the account's limits, pools of meters (window length, used share, amounts, reset, status), with the time it was read and where it came from, used by the zone, the ledger and Settings › Usage. Claude's `_claude/rateLimit` and Codex's rollout `rate_limits` stay as fallbacks for older adapters, mapped onto the same model and never mixed with a quota snapshot meter by meter.
- Each session's conversation carries its agent process's snapshot, so every zone of a shared process shows it, and it survives core restarts, upgrades and the agent's exit.
- The zone's Context card shows the plan's windows, any pool's window in warning, a model's own window (Claude's "Fable weekly") only while that model is the session's current one or it warns, and extra usage as an amount; a snapshot read more than 6 hours ago says when.
- A turn the agent refuses with ACP's quota-exceeded error says which limit was reached and when it resets.
- The usage ledger keeps the latest snapshot per agent profile and agent, as it keeps Claude's and Codex's reports today. Settings › Usage shows every pool and window per host and agent profile, and asks each host for fresh limits when it opens.
- Two messages, `QUOTA_READ` (client 81) and `QUOTA` (core 51), and `WELCOME.quota`, amend client protocol 4 in place, by the user's rule that protocols aren't binding while the user is their only consumer.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the server keeps the agent's quota per agent process, asks for it, carries it on each conversation, bounds it and keeps it across restarts.
- `agent-zones`: the zone's limits come from the agent's quota first; which windows show; how a model's window and extra usage read; an old snapshot is marked; the statuses ACP names warn and reach; a turn refused at a limit says so.
- `agent-usage-ledger`: the ledger keeps the agent's quota snapshot as its limits; a client can ask for fresh limits.
- `settings-dialog`: the Usage section shows every pool and window per host and agent profile, marks old reports, and asks for fresh limits when shown (all added requirements; `agents-billing-plan` alone modifies "Usage section keeps Brindle's count apart from the agents' figures").

## Impact

- `brindle-transcript`: the quota model (`transcript/src/quota.rs`), `SessionDetails.quota`.
- `brindle-remote-protocol`: `QUOTA_READ` (81), `QUOTA` (51), `WELCOME.quota`, transcripts and fuzzing.
- `brindle-remote-agent`: the v1 decoder and encoder of `quota/status_update`, `quota/status` and the `-32003` error (`acp/v1/`), new dialect items (`acp/dialect.rs`) and forms; connection-wide routing (`acp/share.rs`); a pure `QuotaWatch` (`acp/quota.rs`); the reducer's quota input; the ledger's `LimitSource::Quota`; the core's timer and `QUOTA_READ` handling.
- `brindle`: the client's request (`src/server/client`); `src/agent/model/limits.rs` built on the quota model, with pool scopes and staleness; the Context card's sections; the Usage section's limits; the dump's limit lines.
- No new dependency; the schema crate stays at `=1.22.0` (design, decision 2).
- Docs: `docs/code-map.md`, `docs/reference/debug-hooks.md`, `remote-protocol/src/client.rs`'s protocol notes, `docs/manual-checks/README.md`.
