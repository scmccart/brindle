# Proposal

**Depends on:** `agents-option-defaults` (starting values carried by `SPAWN_AGENT` and set by the terminal server before the agent is ready).
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `agents-option-defaults` left it out (its design decision 8).

## Why

A script that runs `brindle agent NAME -p PROMPT` can only start in the options its profile names, so a one-off run in plan mode, or on another model, needs a profile of its own.

## What Changes

- `brindle agent` takes starting values on its command line, over the profile's `options` for that launch.

Open questions, to answer before a design:
1. **The flag's shape:** a generic `--option KEY=VALUE` (repeatable, named as the profile key names them), or `--mode` and `--model` alone.
2. **The hand-off:** a launch beside a running Brindle is handed to it through the instance protocol, which must carry the values; what a running Brindle from before this change does with them (refuse, as it does `-c` and `-r`).
3. **Usage errors:** a malformed value, and the bounds of `agents-option-defaults` decision 10, as status 2 before any window opens.

## Capabilities

### Modified Capabilities
- `command-line`, and `agent-zones` for the values a launch sets.

## Impact

- `src/cli.rs` (or wherever `brindle agent` is parsed), `src/instance.rs`, `src/agent/spawn.rs`.
