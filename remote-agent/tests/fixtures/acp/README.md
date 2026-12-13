# ACP fixtures

Most logs here are named for the agent, its version and the capture; the scripts that made them are named in their changes' designs. Logs added with a note:

- `copilot-1.0.125-usage-continue.log`, `copilot-1.0.125-usage-continue-load.log`: made by the brindle-windows session on 2026-12-13 with `scripts/capture-usage-ledger.py copilot-continue` against Copilot CLI 1.0.125 (`copilot --acp --model auto`), on a Copilot Free account, under `scripts/acp-log-wrapper.py` (OpenSpec change `agents-usage-ledger`, capture request U2): one prompt, the agent ended, `session/load` in a new agent, one more prompt. Emails and the user name replaced.
- `claude-agent-acp-0.117.1-usage-cost.log`, `-usage-cost-resume.log`, `-usage-cost-load.log`: made the same day with `scripts/capture-usage-ledger.py claude-cost` against claude-agent-acp 0.117.1 (capture request U3): two prompts, the agent ended, `session/resume` in a new agent and two prompts, then `session/load` in another and one prompt. Emails and the user name replaced.
