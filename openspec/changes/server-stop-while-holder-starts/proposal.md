# Proposal

**Depends on:** nothing unbuilt.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-19).** A follow-up found while building `profiles-ask-directory`, whose review asked for it (`testing R9`, `R11`). This change has no design, specs or tasks yet.

## Why

`brindle-remote stop` can leave a holder running. When the core is stopped while a holder it has just started is still starting, the core logs "stopping: hanging up 0 session(s)", because it doesn't count the holder as a session yet. The holder then logs "couldn't tell the starter it is listening: Broken pipe" and stays up, owning its shell, with no core to reach it. The real-core test harness reports it as "left running after `brindle-remote stop`".

`profiles-ask-directory`'s new real-core test hit it when the core was stopped about 25 ms after the holder started. The test now waits for the first tab's shell to run before going on, so it steps around the race instead of covering it. In use, the window is short, but a quit, an upgrade or a `stop` right after opening a tab can leave a holder and its shell behind: an orphaned process, and a terminal the user can't reattach to until the next core adopts it, if it does.

## What Changes

- **A starting holder is part of what `stop` ends.** Candidates, to be settled in the design: the core counts a holder from the moment it spawns it (not from its listening line), and `stop` waits for that holder to report or ends it; or a holder whose starter's pipe breaks before it is adopted exits instead of staying up. Either way `stop` leaves nothing running (`process R16`: quit-time work in the quit path).
- **A test that covers the race.** A real-core test that stops the core while a holder is starting and checks that nothing is left, with no sleep (`testing R9`): the harness holds the holder at its listening step, for example through a test-only hook, rather than racing a timer.
- **`profiles-ask-directory`'s test** drops its wait for the first shell once this lands.

## Open questions

1. **Count or exit.** Whether the core should own a starting holder (adopt it late, or end it at `stop`), or whether a holder that can't tell its starter it is listening should exit on its own. The second is simpler, but it could lose a shell during an upgrade's hand-over, where the starter's pipe can close on purpose.
2. **Windows.** Whether ConPTY holders show the same race, and whether the job object already ends them at `stop`.
3. **The test hook.** How to hold a holder at its listening step in a release-shaped binary without a production path that only tests use (`ports R10`).

## Capabilities

### Modified Capabilities
- `terminal-server` (stopping the server, and a holder's start).

## Impact

- `remote-agent/src/server/core.rs` and its holder start (`processes`/`daemon` paths), `remote-agent/src/server/holder*` (what a holder does when its starter's pipe breaks), `remote-agent/tests/core.rs` and `remote-agent/tests/support/` (the race test and the hook), the real-core test in `profiles-ask-directory` that waits for the first shell, `docs/code-map.md`.
