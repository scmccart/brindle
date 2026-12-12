# Codex rollout fixtures

Made by the brindle-windows session on 2026-12-11 with `scripts/capture-codex-usage.py` against codex-acp 2.13.0 (codex-cli 0.172.0), logged in with a ChatGPT (free) account (OpenSpec change `agents-usage-codex`, capture requests C1 and C2):

- `codex-0.172.0-token-count.jsonl`: the `event_msg`/`token_count` lines of one conversation's rollout (two prompts, a `session/resume` in a new agent, a third prompt), redacted as the design's C1 says: every string except `type`, `payload.type`, `limit_id`, `limit_name`, `plan_type`, `rate_limit_reached_type` and `timestamp` is `"<redacted>"` (there were none), `balance` zeroed (it was `null`). No other line was copied.
- `codex-0.172.0-facts.json`: the file's name with the id replaced, its folder against the session's start, its lines' `type`/`payload.type` counts, the first line's keys (no values), and C2's times and sizes per turn. No content.

The API-key case (C1's `codex-<version>-api-key.jsonl`) wasn't captured: the run used the existing ChatGPT login only.
