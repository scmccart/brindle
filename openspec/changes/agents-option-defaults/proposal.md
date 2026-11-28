# Proposal

**Depends on:** `agents-commands` (the session options the server keeps, and the request that sets one), implemented and archived.
**Next:** the proposal-only changes `agents-option-memory`, `agents-option-flags` and `settings-agent-profiles` take up what this one leaves out.

The user left this out of `agents-commands` on 2026-11-25. Its nine open questions are answered in design.md (decisions 1 to 9, each decided by the implementer and flagged for review).

## Why

With `agents-commands` a user can see and change an agent's mode, model and other options, but only by hand and only for the conversation in front of them. Every new conversation starts with whatever the agent picks. Someone who always wants one agent to start in its plan mode, or on a particular model, sets it again each time, and a conversation started from a script with `brindle agent -p` runs its first prompt before anyone can.

## What Changes

- **An agent profile names starting values** for its agent's options: `options = { mode = "plan", model = "sonnet" }`. A key names an option by category (`mode`, `model`, `thought_level`, `model_config`), else by the agent's id, else by its name; a value matches a choice by its value, else by its name, ignoring case, and `true`/`false` an on/off option.
- **The terminal server sets them**, carried by `SPAWN_AGENT` (an additive field of client protocol 4, amended), once the agent answers `session/new` and before the agent is ready: one at a time, the model first. So a `-p` first prompt, which waits for the agent to be ready, runs with them, and a launch with no Brindle attached gets them too.
- **New conversations only:** a conversation continued by resume or load keeps whatever it had.
- **A value the agent doesn't offer**, and one it refuses, is a warning notice in the conversation, and the start goes on.
- Not in this change: remembering the last choice, `brindle agent` flags for them, and editing them in the settings dialog.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `profiles`: the `options` key on an agent profile.
- `agent-sessions`: starting values, how they match, what can't be set, new conversations only, bounds, and restarts.
- `agent-zones`: the zone and the first prompt while starting values are set.

## Impact

- **`brindle-remote-protocol`**: `StartingOption`, `StartingValue`, `SpawnAgent::options`, a new transcript fixture.
- **`brindle-remote-agent`**: `acp/reduce/starting.rs` (new, pure), `Phase::Applying` and `Purpose::Starting` in the reducer, the checkpoint's `starting` field and phase (format 2, amended), the spawn's bounds in `server/core/policy.rs`, and the core passing the values to the session.
- **`brindle`**: `src/config.rs` (the key, its checks, a config finding), `src/agent/spawn.rs` and `src/remote/local/connection.rs`.
- **Tests:** unit, transcript, real-role and the e2e cases `agent-option-defaults` and `agent-option-defaults-refused`.
- **Docs:** README.md's Agent tabs, `docs/code-map.md`.
