# Proposal

**Depends on:** `agents-option-defaults` (an agent profile's starting values, `Phase::Applying` and `Purpose::Starting`), implemented and archived.
**Next:** the proposal-only change `agents-option-restore-fresh` (a continue into a new session, which this change leaves out: design decision 6).

## Why

`agents-option-defaults` decision 6 assumed that "a continued conversation keeps its own values, Brindle sets none", and asked for captures to prove it (its capture request 1). The captures (`origin/capture/option-defaults`: `claude-agent-acp-0.113.0`, `codex-acp-2.12.1` and `copilot-1.0.117` `-continue-options.log`) prove it wrong:

- **Claude (`session/resume`):** the mode is kept; the model isn't: it comes back as `sonnet` after it was set to `default` (Opus). No update follows.
- **Codex (`session/resume`):** neither the mode nor the model is kept; both come back as the agent's defaults. No update follows (Codex says in a message that the model differs, and suggests switching back).
- **Copilot (`session/load`):** both are kept. A `config_option_update` and a `current_mode_update` follow during the load's replay, the first with a transient empty `currentValue` for the mode.
- **Antigravity (`session/resume`)**, from the later captures on `origin/capture/option-restore`: neither is kept (`plan` → `default`, `gemini-3.8-flash` → `gemini-4-hydrogen`). Those captures also show that a model set back on a resumed Claude or Codex session takes effect (the next turn's `_meta.quota.model_usage` names it); see design.md's capture requests.

So a user who continues a Claude or Codex conversation, by Continue conversation or a login's restart, silently gets another model, and with Codex another mode, from the one the conversation had. The footer shows the agent's values, but nothing says they changed, and the next prompt runs on them.

## What Changes

- **On a continue, the terminal server sets back the conversation's values.** When the agent answers `session/resume` or `session/load` of the session's own conversation, the server compares each option with the value it last had in the conversation, and sets back each that differs, one at a time before the agent is ready, through the `Phase::Applying` of `agents-option-defaults`, model options first. The agent stays starting meanwhile, so a prompt waits for it.
- **The profile's starting values don't apply to a continue**, as before.
- **A kept value the agent no longer offers** (the option, or that choice) is a warning notice in the conversation, not a failure. A set the agent refuses is the existing refusal notice. Each value set back is an info notice.
- **What a conversation keeps:** each option's value as last in effect while the conversation was open, kept across the agent's stop, in the session's checkpoint. Values an agent reports before its answer (Copilot's transient empty mode during a load) and a value that is none of the option's choices are never kept, so they trigger no set and no notice.
- **Mode notices:** a mode set back adds no `Mode:` notice; one that can't be set back still does.
- No new message, wire field, transcript event or dump line.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: a continued conversation's values set back, which values are kept, what can't be set back, restarts; the starting values' continue scenarios and the mode notice on a continue change with it.
- `agent-zones`: the zone while a continued conversation's values are set back.

## Impact

- **`brindle-remote-agent`**: a new pure `acp/reduce/restore.rs` (the kept values, their order and texts, and the restore step), `Phase::Applying`'s kind, the kept values updated in `acp/reduce/options.rs`, `ready` in `acp/reduce/lifecycle.rs`, and the checkpoint's `kept` and `restoring` fields and the applying phase's kind (`acp/checkpoint/state.rs`, format 2, amended).
- **`brindle`**: nothing in `src/`.
- **Tests:** the three captures as fixtures with a replay test each, reducer and checkpoint unit tests, real-role tests with the fake ACP agent (`remote-agent/tests/agents.rs`), the e2e case `agent-option-set-back`, and `agent-option-continue` changed (a mode set back rather than announced).
- **Docs:** `docs/code-map.md`'s ACP client entry, README.md's agent options, and `fcis`'s whole pure modules table.
