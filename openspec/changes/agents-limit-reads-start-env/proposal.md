# Proposal

**Depends on:** `windows-env-from-registry` (the fresh Windows base environment).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-21).** A follow-up found while building `windows-env-from-registry`: the user chose to keep the limit reader out of that change and track it here. This change has no design, specs or tasks yet.

## Why

Brindle reads an Antigravity profile's limits by having the terminal server's core run the `agy` reader (`remote-agent/src/usage/agy.rs`, `run_env`). The client sends only the profile's `env`. The core lays it over its own environment, which is fixed when the core started, often by an earlier Brindle. So on Windows a variable the user added since, such as a proxy or an API base URL, reaches new tabs and agents but not the limit reader. That reader can then disagree with the agent it reports on. Secrets mapped by the profile are in the same position: the `secrets` spec has the reader skip while secrets are locked, but even when they're unlocked, the reader gets only what the core passes on.

## What Changes

- The client sends a limit read the complete start environment, built as for an agent start of the same profile (the fresh Windows base, Brindle's defaults, the profile's `env` and its secrets). The core runs the reader with it instead of its own environment.
- That is a wire change: a new negotiated protocol version carries the environment, with transcript tests (`process R4`–`R6`). An older core keeps today's behaviour.
- Values stay redacted in every `Debug` and log, as an agent start's environment does.

## Capabilities

### Modified Capabilities
- `agent-zones` or `agent-usage` (whichever holds the limit-reading requirements): the reader's environment.
- `terminal-server`: the limit read request's new field and version.

## Impact

- `src/server/client` (the request), `brindle-remote-protocol` (the message), `remote-agent/src/usage/agy.rs` (`run_env`), transcript tests, and `docs/code-map.md`.
