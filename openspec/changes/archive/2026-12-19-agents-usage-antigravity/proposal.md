# Proposal

**Depends on:** `agents-quota-status` (the quota model, `QUOTA_READ`, the zone's and the Usage section's display of a snapshot). It reuses the bounded child-process seam item `run_bounded` (which kills the whole process tree) and the child-process places `ChildPlaces` that `agents-git-status` adds (its decision 2, which states the combined worst case); whichever of the two lands first adds both.
**Next:** nothing depends on it. If Antigravity adopts ACP's quota channel, `agents-quota-status` reads it with no change here, and this reader becomes its fallback.

**Status: reviewed and tiered by the user on 2026-12-18; ready to build.** It claims no message number: it amends `QUOTA_READ` (client 81) and `UsageLimits`, which `agents-quota-status` adds, in client protocol 4 in place (checked on 2026-12-19 against `remote-protocol/src/client.rs` on `feat/agents-quota-status` at 56453b8a, where `agents-quota-status` took client 81 and core 51, and against `agents-git-status`'s claim of client 79 and core 50). Decisions D9.1 and D9.3 of the feedback batch are the design: spawn `agy usage` on the agent's host, read on demand when Settings › Usage opens or a zone of the agent is shown, at most once a minute per host and profile; never start the agent's ACP process for it. The live capture (JOB C, branch `capture/feedback-batch-20261217` at 79e6c920, `quota/README.md`) fixed the format: `agy usage --json` gives groups of buckets with `remaining_fraction`, exit 1 with an `Error:` line on stderr on failure, exit 2 on an unknown flag.

## Why

The user needs usage-window percentages for every agent. Antigravity sends none over ACP (context only, and its plan's name in `session/new`'s `_meta`); its state directory holds none; its windows are only in its own CLI's `agy usage`, which reads them with Antigravity's own login and spends no tokens.

## What Changes

- The terminal server on the agent's host runs the Antigravity profile's own program as `agy usage --json`, with the profile's environment, as a bounded worker (10 s, output capped, killed past the bound), and reads its groups and buckets into the quota model: one pool per group of models, one window per bucket, the share used as 100% less what is left.
- An `agy` too old for `--json` (exit 2) is read once more in its tab-separated text form.
- It reads when a client asks for fresh limits naming an Antigravity profile (Settings › Usage, for each Antigravity profile on that host, running or not), or a shown Antigravity zone asks (when shown and when its turn ends), at most once a minute per host and profile, answering from the last read inside the minute.
- Every way a read fails is a closed outcome (the program not found, an error exit with Antigravity's message, too slow, output it can't read), shown on that profile in Settings › Usage; the last good read stays, marked by its age.
- The zone shows the windows of the group its current model belongs to (`Gemini Models 5h 30% · resets 2h`) and any group's window in warning.
- `QUOTA_READ` gains the session and the profiles to read, amending client protocol 4 in place.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the server reads Antigravity's limits with its own CLI, bounded, and each failure is an outcome.
- `agent-zones`: an Antigravity zone shows its model group's windows and asks for a read when shown.
- `agent-usage-ledger`: a fresh read reaches the named Antigravity profiles, and a failed read is answered with why.
- `settings-dialog`: the Usage section reads each Antigravity profile's limits and shows a failed read on it.

## Impact

- `brindle-transcript`: nothing; `QuotaSource::AgyCli` is declared by `agents-quota-status`.
- `brindle-remote-protocol`: `QUOTA_READ.session?` and `QUOTA_READ.readers?`, `UsageLimits.failed?`, transcripts.
- `brindle-remote-agent`: a pure reader module (`usage/agy.rs`: which profile is Antigravity's, the command, the JSON and text parsers, the outcome); the core's reader worker on `agents-git-status`'s child-process places (`ChildPlaces`, whose combined worst case that change states) and its 60 s floor; `process R8`'s exception gains the kind's bounds.
- `brindle`: the zone's ask when shown and at a turn's end (`src/agent/model/quota.rs`), the group scope, and the Usage section's readers and failures.
- Docs: `docs/architecture/process-architecture.md` (`process R8`), `docs/code-map.md`, `docs/manual-checks/README.md`.
