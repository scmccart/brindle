# Feedback batch captures (2026-12-17, Windows, main 0fb8590e)

Scripts: `scripts/capture-feedback-batch.py` (jobs A+B), `-extra.py` (fresh-process load, `/cwd` `/add-dir`), `-adddirs.py` (`additionalDirectories` on session/new).
Redacted: prompt text -> `<prompt>`, home path/user/email scrubbed, key names matching auth/cookie/token/secret/email blanked. Agent reply text kept. Scratch dirs C:\bcap\{A,B,C,D}. ACP protocolVersion 1 negotiated by all four.
Versions: claude-agent-acp 0.118.1 (Haiku 5.5), codex-acp 2.16.1, copilot 1.0.127, agy 1.5.27. Gemini CLI is not installed here: skipped.
Prompts: P1 = remember a codeword; run pwd; `cd ..` in a separate call; pwd again. P2 = recall codeword; pwd; list files; write written.txt.

## Job A: changing cwd

| | Claude | Codex | Copilot | Antigravity |
|---|---|---|---|---|
| loadSession | yes | yes | yes | yes |
| sessionCapabilities | additionalDirectories, close, delete, fork, list, options, resume, status, systemPrompt, title | additionalDirectories, close, delete, fork, list, options, resume, systemPrompt, title | close, list | additionalDirectories, close, fork, list, load, resume |
| session/load, same process, cwd=B | OK, tools+write land in B, history kept | OK, same | error -32602 "already loaded"; fresh process OK (history kept, tools+write in B) | accepted, **tools stay in A** (write landed in A) |
| session/resume cwd=C (fresh process) | OK, lands in C | OK, lands in C | not advertised | accepted, **stays in A** |
| session/fork cwd=D | OK, lands in D, history kept | OK | not advertised | **OK, lands in D, history kept** (the only way to move agy) |
| `cd ..` persists across tool calls | no (Claude also refuses leaving allowed dirs: "Shell cwd was reset") | no | no | no |
| agent cwd mechanism | additionalDirectories on session/new (write to C worked) | additionalDirectories (worked) | `/cwd DIR` slash command: changes cwd of the live session, next pwd = DIR. `/add-dir DIR`: write there worked. `/list-dirs` | additionalDirectories (worked, 1 permission prompt); `agy --add-dir` flag |

`session/set_cwd` is -32601 on all. Claude load/resume resets the model config to default (sonnet) -- reapply set_config_option. Caveat: additionalDirectories test has no control run (Claude auto mode and Codex may write outside cwd anyway).

## Job B: usage and quota

- **Claude**: in-band. `usage_update` has `_meta["_claude/rateLimit"]` = {status, resetsAt, rateLimitType, unifiedWindows{five_hour,seven_day:{utilization (0-1), resetsAt, status}}, usageScopes{others:{<id>:{utilization,resets_at,at_limit}}}, overageStatus...} and a second `usage_update` with `cost{amount,currency}`; prompt result `_meta.quota` has token_count and model_usage. initialize advertises `quota:{}`. `/usage` is an advertised slash command and returns markdown with 5-hour %, weekly all-models %, weekly Fable %, reset times, session cost. `/cost` and `/stats` answer through the model (not advertised). The project `statusLine` command was NOT run by claude-agent-acp (no hit file). On disk: nothing in ACP mode; `~/.claude/statusline-input.json` is only written by interactive Claude Code (`rate_limits.five_hour/seven_day.{used_percentage,resets_at}`).
- **Codex**: in-band `usage_update` {used,size} (context only); prompt result `_meta.quota.token_count/model_usage`. `/status` is an advertised slash command; its reply includes "codex 30d limit: 84% left (resets ...)", account plan, context window. On disk `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` token_count lines carry `rate_limits.primary{used_percent,window_minutes,resets_at}` (this free account: one 30-day window, `secondary` null, `plan_type` free, `credits`).
- **Copilot**: in-band only `usage_update` {used,size} and `session_info_update`; prompt result `usage` tokens (no `_meta`). No quota %. `/usage` (advertised) prints "Requests: 0.18 AI Credits (10s)" for the session only. `/cost`, `/status` go through the model (tools get_context_remaining / session_usage SQL). On disk `~/.copilot/session-state/<id>/events.jsonl`: `session.usage_checkpoint` {totalNanoAiu,totalPremiumRequests,...}, `session.usage_record`, and `session.shutdown.accountingSnapshot` {totalPremiumRequestCost,totalNanoAiu,tokenDetails,modelMetrics}. No account-level quota % found anywhere on disk or in-band.
- **Antigravity**: in-band `usage_update` {used,size} and session_info_update only; session/new `_meta.antigravity.tier` {name:"Google AI Pro",id}. initialize `_meta.antigravity.tier:true`. Quota exists only via CLI `agy usage` (tab-separated: group, "Five Hour Limit Remaining"/"Weekly Limit Remaining", %, reset UTC) for groups "Gemini Models" and "Claude and GPT models"; not an ACP slash command (the model ran `agy usage` itself when asked `/usage`/`/quota`). Cheapest source: spawn `agy usage`. State dir `~/.gemini/antigravity-cli` has no quota file.
- **Gemini**: not installed, not captured.
