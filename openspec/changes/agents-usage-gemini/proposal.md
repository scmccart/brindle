# Proposal

**Depends on:** `agents-quota-status` (the quota model and its displays, which any Gemini source would feed).
**Next:** nothing depends on it.

**Status: proposal stage; decided overnight 2026-12-17, for the user's review.** Decision D9.1 of the feedback batch: proposal only, blocked on a capture, preferring ACP's quota channel upstream. It has no design, specs or tasks yet.

## Why

The user needs usage-window percentages for every agent, Gemini CLI included. Gemini CLI wasn't installed on the capture machine, so nothing of it was captured (JOB B and C, 2026-12-17 and 18). Read from its source only (local install 0.71.1, research-usage.md §A), its ACP mode sends no `usage_update` and no `quota`. Internally it calls Code Assist's `retrieveUserQuota` (buckets per model with `remainingFraction` and `resetTime`, emitted as `quotaChanged(remaining, limit, resetTime)`), but only for "Login with Google" users; API-key (AI Studio) and Vertex users have no such endpoint. `/stats` is an interactive-UI command.

## What Changes

Once a source is chosen, Gemini's windows would feed `agents-quota-status`'s model and show as Claude's and Codex's do. The candidates, best first:

1. **ACP's quota channel upstream** (preferred). Gemini CLI already holds the figures in-process; adopting the "Quotas and limits" RFD (`quota` capability, `quota/status`, `quota/status_update`) would need nothing more from Brindle than `agents-quota-status`. Recommended: file or upvote the request with the Gemini CLI project; the RFD stabilises after two agents and one client ship it, and Claude's and Codex's adapters already have.
2. **A CLI read like Antigravity's**, if Gemini CLI has or gains a non-interactive quota command: a capture would show whether `/stats` or a `/quota` works over ACP and what it costs, and whether any subcommand prints the buckets.
3. **Calling `retrieveUserQuota` with Gemini's stored OAuth credentials**: rejected, as every stored-credential route was (`agents-usage-codex` decision 11, `agents-usage-copilot` decision 9, D9.4): Brindle never uses another app's credentials, and the call couldn't reach an agent on another host.

## Capture request (for the brindle-windows session; subagents never run real agents)

- Gemini CLI's `initialize` answer over ACP (does it offer `quota`?), a one-prompt run's notifications, and `/stats`, `/quota` and `/usage` sent as prompts (do they answer over ACP, as prose or data, and do they spend a turn?).
- `gemini --help` and any subcommand that prints quota, with its stdout, stderr and exit codes logged in and logged out, for a "Login with Google" account and, if available, an API-key one.

## Open questions

1. Whether the user wants Gemini covered by a CLI read at all if upstream ACP quota is coming.
2. For API-key and Vertex users, who have no windows, whether the zone should say so (`no plan limits`) or show nothing.

## Capabilities

### Modified Capabilities
- `agent-sessions`, `agent-zones` and `settings-dialog`'s Usage section, once a source is chosen (none if upstream ACP quota alone is enough).

## Impact

- With upstream ACP quota: none beyond `agents-quota-status` (a scope table entry for Gemini's pool names in `src/agent/model/quota.rs`).
- With a CLI read: a reader beside `agents-usage-antigravity`'s (`remote-agent/src/usage/`), its fixtures, and `process R8`'s exception.
