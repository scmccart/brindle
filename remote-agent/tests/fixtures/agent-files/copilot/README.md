# Copilot CLI usage fixtures

Made by the brindle-windows session on 2026-12-11 with `scripts/capture-copilot-usage.py` against Copilot CLI 1.0.124 (`copilot --acp --model auto`), on a Copilot Free account (OpenSpec change `agents-usage-copilot`, capture requests P1 to P3):

- `copilot-1.0.124-usage-records.jsonl`: the `session.usage_record` lines of one conversation's `session-state/<id>/events.jsonl` (two prompts, `/usage`, a `session/load` in a new agent, a third prompt), redacted as the design's P1 says: every string except `type`, `provider`, `model`, `aiCreditsStatus`, `finishReason`, `reasoningEffort` and `timestamp` is `"<redacted>"`, numbers kept. No other line was copied.
- `copilot-1.0.124-facts.json`: the first line's keys (no values), the lines' `type` counts, Copilot's own `/usage` replies, each `assistant_usage_events` row's numbers for the session (read-only, numbers and model names only), P3's times and sizes per turn, and P2's paths with `COPILOT_HOME` set.
- `/usage` totals: 0.21 AI Credits before the quit (records' `totalNanoAiu` 179,850,000 + 29,146,000 = 208,996,000), 0.23 after the continue's prompt (+ 21,290,000): `totalNanoAiu` is in billionths of an AI Credit, and `/usage` counts the whole conversation across the continue. Each record's `cost` (1.0) equals the row's `request_multiplier` (1.0).
- No premium/included pair: the Free plan refused `claude-sonnet-5.5` at `session/new` and `/model gpt-6-luna` ("only Auto mode is available on your plan"), so all three turns ran on `auto` (`mai-code-2-flash`).
