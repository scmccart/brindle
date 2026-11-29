# Proposal

**Depends on:** `agents-option-defaults` (an agent profile's starting values, which the terminal server sets before the agent is ready).
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `agents-option-defaults` left it out (its design decision 7): a profile there names fixed starting values only.

## Why

A user who changes an agent's mode or model in one conversation often wants the next one to start the same way, without editing the profile each time. Fixed values in the profile don't follow what the user last chose.

## What Changes

- A profile can start new conversations with the options last chosen in one of its conversations, beside or instead of its fixed `options`.

Open questions, to answer before a design:
1. **Where the choice is kept:** Brindle's state directory (per profile, per machine), or the terminal server (per endpoint, surviving with no Brindle running).
2. **What counts as a choice:** only the user's own changes, or the agent's too.
3. **Which wins:** the remembered choice or the profile's `options`, and how a user goes back to the fixed values.
4. **Opting in:** a profile key (`remember_options = true`) or always on.

## Capabilities

### Modified Capabilities
- `profiles`, `agent-sessions`, and `session-restore` if Brindle's state keeps the choice.

## Impact

- `src/config.rs`, the state file or the server's per-endpoint store, and the spawn's starting values.
