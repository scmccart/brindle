# Job C: quota channels (2026-12-18; claude-agent-acp 0.118.1, codex-acp 2.16.1, agy 1.5.27, copilot 1.0.128)

available_commands_update lists dropped; prompt text, user name, GitHub login scrubbed.

## ACP `quota/status` (Claude, Codex) -- *-quota.jsonl, *-quota-summary.json
- initialize: `agentCapabilities.quota: {}` on both.
- `quota/status` request works with params `{}`, `{sessionId}`, or null; **no session needed** (Codex answered before session/new); no turn is consumed (no prompt, no token usage; ~2 s latency, it is a network fetch).
- Response: `{pools:[{poolId,label?,url?,state,meters:[{meterId,label,usedPercent,window (ISO8601 duration),resetsAt,status?}]}]}`.
  - Claude pools: `plan` (meters five_hour PT5H, seven_day P7D), `seven_day_fable`, `extra_usage` (state unavailable, no meters). `usedPercent` is 0-100 with one decimal.
  - Codex pools: `codex` (meter `primary` "30d limit", P30D), `credits` (state exhausted, no meters). Whole percents.
- `quota/status_update` notification (same payload as the response params): **Claude** pushes it after every `quota/status` call and whenever usage changes during/after a prompt (3 updates in the one-prompt run: 10.6 -> 10.7 -> 10.9 five_hour). **Codex pushed none** in the run (even though usedPercent went 16 -> 17 after the prompt), so poll `quota/status` after turns.
- Also seen: `auth/status_update` and `_auth/status_update` notifications.

## Antigravity `agy usage` -- agy-*.stdout.txt / .stderr.txt
- Text (default, same with NO_COLOR=1; no colour codes at all): 4 tab-separated rows `<group>\t<bucket name>\t<remaining %>\t<reset RFC3339 or empty>`, `\n` endings, stdout, exit 0; the 100% row has an empty last field.
- `agy usage --json` (= `--output-format json`; also text|stream-json): one JSON object, `response` = the same text, `command.data.groups[].buckets[]` = {id (gemini-weekly, gemini-5h, 3p-weekly, 3p-5h), name, window (weekly|5h), remaining_fraction (0-1), reset_time?, description}. Prefer this.
- `agy usage --help` prints to **stderr**, exit 0. Unknown flag: usage + "Error: flags provided but not defined: -bogus", exit 2. Unreachable network (dead proxy): stderr "Error: retrieving quota summary: failed to retrieve user quota summary: failed to get load code assist response: Post ... loadCodeAssist: proxyconnect ...", exit 1, no stdout.

## Copilot `account.getQuota` -- copilot-headless-getquota.json, scripts/capture-copilot-headless-quota.py
- Start: `copilot --headless --port N` (`--server` also works; port 0 = random, prints `CLI server listening on port P`). Set `COPILOT_CONNECTION_TOKEN` or any local client is accepted (it warns).
- Framing: LSP-style `Content-Length: N\r\n\r\n` + JSON-RPC 2.0 over TCP on localhost (vscode-jsonrpc).
- Handshake: first call `connect {token}` -> `{ok, protocolVersion:4, version, taskKinds, ...}`; anything before it (even `ping`) returns error -32001 AUTHENTICATION_REQUIRED.
- `account.getQuota {}` needs **no session** and works right after connect: `{quotaSnapshots:{chat,completions,premium_interactions:{isUnlimitedEntitlement,entitlementRequests,usedRequests,remainingPercentage,resetDate?,hasQuota,overage,usageAllowedWithExhaustedQuota,overageAllowedWithExhaustedQuota,tokenBasedBilling}}}`. This account: chat 200 entitlement, 7 used, 96.5% remaining, reset 2027-01-01; completions 2000/0; premium_interactions entitlement 0, hasQuota false (token-based billing). `resetDate` absent on some snapshots.
- Also available: `status.get`, `auth.getStatus` {isAuthenticated, authType, host, login}.
