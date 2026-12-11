# Proposal

**Depends on:** `agents-option-defaults` (starting values carried by `SPAWN_AGENT` and set by the terminal server before the agent is ready).
**Next:** `agents-option-memory` adds its remembered layer to the layering this change defines (design decision 5). Of the three option changes, this one lands first.

`agents-option-defaults` left this change out (its design decision 8).

## Why

A script that runs `brindle agent NAME -p PROMPT` can only start in the options its profile names, so a one-off run in plan mode, or on another model, needs a profile of its own.

## What Changes

- `brindle agent` takes starting values on its command line, `-o/--option KEY=VALUE` (repeatable, named as the profile's `options` keys are), over the profile's `options` for that launch's conversation only.
- Malformed values, a key given twice, more than 32 values (with the profile's), and `-o` with `-c`/`-r` are usage errors, status 2, before any window.
- A launch handed to a running Brindle carries the values under a new request kind, so a running Brindle from before this change refuses it (status 1) rather than open the tab without them.
- The server's notice for a starting value the agent doesn't offer stops saying "the profile's", since a value may come from the command line.

The proposal's open questions are answered in design.md: the flag's shape (decision 1), the hand-off (decision 6), and the usage errors (decisions 3 to 5).

## Capabilities

### Modified Capabilities
- `command-line`: `-o/--option`, its usage errors and its hand-off.
- `agent-zones`: a launch's values are its conversation's alone.

## Impact

- `src/main.rs` (`parse_args_from`, `AgentLaunch`, `launch_profile`), `src/config.rs` (the shared entry check), `src/instance.rs` (`AgentRequest::options`, the `agent-options` kind), `src/workspace/launch.rs` and the workspace's launch path, `src/agent/spawn.rs` (`starting_options`' layers), `remote-agent/src/acp/reduce/starting.rs` (the notice's wording).
- README.md and `--help`; `docs/code-map.md`.
- No wire, checkpoint or state-file change.
