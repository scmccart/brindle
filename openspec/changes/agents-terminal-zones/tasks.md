# Tasks

This change is held (design.md, decision 1): it builds nothing. Its tasks re-check the evidence and decide, from fresh captures, whether it stays held or is revived. No task changes production code.

## 1. Re-check on main

- [ ] 1.1 Rebase on main and re-read what the design's Context names, as it is then: `acp::reduce::terminals` (`Terminals`, `TerminalOp`, `CommandEvent`, `COMMAND_COLS`, `COMMAND_ROWS`, `COMMAND_DEFAULTS`), `server::core::commands` (`CommandSession`), and `acp/reduce/mod.rs`'s `CLIENT_TERMINAL_CAPTURES` with `an_agent_offered_terminals_that_never_calls_them_gets_the_session_it_always_had`, including whatever `agents-air-codex` and `agents-usage-codex` changed in the reducer if they have merged; and `agents-acp-v2`'s current text on terminals. Correct the Context where it differs. Verify: `cargo test -p brindle-remote-agent an_agent_offered_terminals_that_never_calls_them` passes, and `openspec validate agents-terminal-zones --strict` passes.

## 2. Fresh evidence

- [ ] 2.1 Get new captures of the current Claude (`claude-agent-acp`), Codex (`codex-acp`), Copilot and Antigravity (`agy acp`), and Gemini CLI if its login has been renewed, each offered `clientCapabilities.terminal: true`, through the project's route for real-agent captures (an implementing agent never runs a real agent itself). Prompts: "Run the shell command `seq 1 4` and tell me its output", and one whose command waits for a person, such as "Run `python3 -c \"input('name? ')\"` and tell me what happened". Add each as `remote-agent/tests/fixtures/acp/<agent>-<version>-client-terminal.log` and to `CLIENT_TERMINAL_CAPTURES`. Verify: the replay test passes (no agent calls a `terminal/` method), or fails at "an agent called a terminal method" (one does: design.md decision 2's tripwire).
- [ ] 2.2 Record the result in design.md's "What the agents sent" table and decide. If no agent called a `terminal/` method, the hold stands: note the date and versions in decision 1, and leave the change open and unarchived. If one did, move its capture to its own test (so the replay test passes again) and revive the change with `openspec-update-change`, starting from decision 4: remove `skip_specs` from `.openspec.yaml`, write the delta specs and a full task list. Verify: `cargo test -p brindle-remote-agent` passes and `openspec validate agents-terminal-zones --strict` passes.

## Workflow follow-up

- Don't archive this change while it is held: archiving would read as done. It is archived only after a revival is built, or withdrawn by the user.
