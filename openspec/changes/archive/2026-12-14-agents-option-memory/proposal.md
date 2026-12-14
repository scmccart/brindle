# Proposal

**Depends on:** `agents-option-defaults` (an agent profile's starting values, which the terminal server sets before the agent is ready), and `agents-option-flags` (the layering of starting values; this change adds a layer to it).
**Next:** `agents-option-restore-fresh` adds its table to the state file this change defines.

`agents-option-defaults` left this change out (its design decision 7): a profile there names fixed starting values only.

## Why

A user who changes an agent's mode or model in one conversation often wants the next one to start the same way, without editing the profile each time. Fixed values in the profile don't follow what the user last chose.

## What Changes

- An agent profile can set `remember_options = true` (off by default): each new conversation of the profile then starts with the option values the person last chose in its conversations, over the profile's `options` per key; a launch's `-o` values still win.
- Only the person's own changes in this Brindle count, once the agent shows them current; the agent's own changes, starting values and values set back don't.
- The values are kept per profile on this machine, in a new state file `agent-options.toml` beside `session.toml`, which `agents-option-restore-fresh` shares.
- Forget Remembered Options in the command palette goes back to the profile's fixed values.

The proposal's open questions are answered in design.md: where (decision 1), what counts (decision 2), which wins and going back (decisions 3 and 6), opting in (decision 4).

## Capabilities

### Modified Capabilities
- `profiles`: `remember_options` and what it remembers.
- `agent-zones`: forgetting, and remembered values pending.
- `session-restore`: the agent options file.

## Impact

- `src/config.rs` (`remember_options`), new `src/agent_options.rs` (the file and the remembered values), `src/agent/model/options.rs` (pending choices), `src/agent/mod.rs`, `src/agent/spawn.rs` (the remembered layer), `src/workspace.rs`, `src/main.rs`, `src/actions.rs`.
- README.md; `docs/code-map.md`.
- No wire, reducer or checkpoint change.
