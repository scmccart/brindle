# Proposal

**Depends on:** `agents-usage-claude` (archived, #179: the agent-neutral limits model, now shown in the Context card's limit sections after `agents-ui-ai-elements`).
**Next:** `agents-usage-copilot` (adds its decoder to the reader beside the agent built here), `agents-usage-ledger`.

**Status: planned (2026-12-11).** Split out of `agents-usage-limits` (#177); this change keeps Codex's part. Proposal, specs, design and tasks are written. The decoder's fixtures wait on the capture requests in design.md ("Capture requests"); everything else builds on the existing fixtures. The HTTP capture the draft planned is dropped (design, decision 11).

## Why

Codex's limits (its five-hour and weekly windows, credits, plan) reach neither ACP nor anything Brindle reads today. They are only in the rollout files Codex writes beside itself. Reading them there, where the agent runs, works for local, SSH and container agents alike.

## What we found

### Over ACP

Codex sends a turn's tokens in the `session/prompt` answer (`usage`, `_meta.quota`) and its context use in `usage_update` (`used`, `size`), and nothing about limits in any capture (`remote-agent/tests/fixtures/acp/codex-*`, codex-acp 2.12.0–2.13.0). Its `initialize` answer names it `@agentclientprotocol/codex-acp`, and its ACP `sessionId` is a UUIDv7.

### On disk (codex-cli 0.172.0, surveyed 2026-11-30 on Linux: keys and counts only)

`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`; `state_5.sqlite`, `goals_1.sqlite`.
- **Limits, only here.** Each `event_msg` of type `token_count` carries `rate_limits`: `limit_id`, `limit_name`, `primary` and `secondary` (`used_percent`, `window_minutes`, `resets_at`), `credits` (`has_credits`, `unlimited`, `balance`), `individual_limit`, `spend_control_reached`, `plan_type` and `rate_limit_reached_type`.
- It also carries `info.total_token_usage` and `last_token_usage` (input, cached, cache-write, output, reasoning, total), `model_context_window`, and turn and thread totals.
- The `threads` table holds the title, cwd, git sha, branch and origin, `tokens_used` and the CLI version. `thread_goals` holds `token_budget` and `tokens_used`.

The rollouts are named by Codex's thread id, which the survey took to be the ACP `sessionId` the server already keeps, so a reader can attribute them to Brindle's own conversations without guessing. Capture C1 confirms it (design, "Capture requests").

### How Orca does it (`stablyai/orca` at 9e6aa91d)

It polls `chatgpt.com/backend-api/wham/usage` with the ChatGPT login (every 15 minutes by default, 30 s floor), and can spend `rate-limit-reset-credits`. That reads the CLI's stored tokens and calls an undocumented endpoint, and can't reach an agent on another host. Its history scans the rollouts with a checkpoint per file.

## What Changes

1. **A reader beside the agent.** The terminal server (`brindle-remote`), which runs where the agent runs, reads the rollout of each Codex session it runs: when the session is ready and when a turn ends, the newest `token_count` record's `rate_limits` from the end of the file, and nothing else. A tolerant decoder pinned by fixtures (`railway R5`). It reads nothing for sessions it didn't start, and nothing for other agents. Built agent-neutral, so `agents-usage-copilot` adds a decoder to it.
2. **Kept with the conversation.** What the reader finds is kept in the conversation's details beside what the agent said of its session, by source (`codex`), as read. It lives as the usage does: through core restarts, upgrades, the agent's exit and a continue.
3. **Codex's limits in the zone**, through `agents-usage-claude`'s limits model: the primary and secondary windows as limit sections of the Context card, named by their length (`5h`, `Week`). Credits and the plan go in the dump, as read.
4. **Wire:** an optional field of the conversation's details in the transcript, additive within client protocol 4 (unshipped), with its fixture and fuzz case (`process R5`, `R6`). No new message and no new protocol version: the draft's separate server message is dropped (design, decision 6).

## Capabilities

### New Capabilities
None.

### Modified Capabilities
- `agent-sessions`: the server reads a Codex session's limits from the agent's own rollout file, keeps them with the conversation, and sends them with it.
- `agent-zones`: Codex's limit windows in the Context card, named by their length.
- `command-line`: a window's length on its `--- limit` line, and what the server read in `--- session-info`.

## Impact

- `brindle-remote`: a pure module for the agent's files (which agent, where its files are, the rollout decoder), the reducer's read requests and their results, a shell module that runs the reads on the core's bounded workers, one seam item for the agent's home, and an optional checkpoint field.
- `brindle-transcript`: `SessionDetails` gains an optional `files` map.
- Brindle: the limits model reads Codex's windows; the dump.
- Docs: `process R8`'s worker exception and `ports R15`'s helper bands, in the same change as the code.
- No config key, no new dependency, no new protocol version.

## Open questions

See design.md, "Open Questions": a per-profile opt-in for reading the rollouts, and showing credits in the Context card. Finding the rollout is decided (by the session id in the file name; decision 3), as is the freshness question (decision 4 and capture C2).
