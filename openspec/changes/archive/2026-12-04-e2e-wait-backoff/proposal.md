# Proposal

## Why

The e2e jobs are the slowest part of CI, and almost all of their time is spent waiting on a fixed schedule rather than on Brindle. On main's run for f8a732d (run 46472554213, 2026-11-30) the three `e2e` shards took 58, 56 and 51 minutes and set the run's 72-minute wall time; `e2e-archive`'s shards took 35, 35 and 31, and `windows-e2e` 50. The same 155 cases ran in `e2e` (a debug build) and `e2e-archive` (a release build) within 0.14 s of each other on average, 5965 s against 5981 s in all: a case lasts as long as its schedule says, whatever the build or machine does.

The schedule is fixed in two places. Each run dumps at a fixed `--dump-screen-after` time (399 literal `dump_at`s average 9 s, 18 s at CI's `BRINDLE_E2E_SLOW=2`), however early the screen was right. And Brindle runs its steps a fixed interval apart (2 s on CI), so a `--wait-for` costs a full interval before it first looks and another before the next step, even when its text is already there. The harness's own waits (`Scale::poll`, `eventually`) already poll for a condition every 100 ms; they aren't where the time goes.

The user asked for waits that back off exponentially up to today's wait time, so a run that is on time finishes sooner. That needs a condition to poll where today there is only a clock.

## What Changes

- **`--dump-when TEXT` (new debug option, repeatable).** The dump is taken as soon as, after the last step, the dump Brindle would print contains every TEXT. `--dump-screen-after` stays as the deadline: a run whose text never shows dumps exactly when it does today, with a `--- dump-when timeout "TEXT"` line saying which text was missing.
- **Ready pacing**, which `--dump-when` turns on for its run. A wait step starts looking as soon as the step before it has run, and the step after a wait runs as soon as the wait ends. A step that follows a plain step keeps today's interval: Brindle can't know when a plain step's effect is complete, and the case says so with a wait.
- **`--wait-for-dump TEXT` (new step).** It waits for any line of the dump (the palette, focus, zones, a menu, the settings dialog), where `--wait-for` sees only the active zone's screen or agent lines. Its timeout and pending lines are `--- wait-for-dump timeout|pending "TEXT"`.
- **Backoff.** Every condition wait, in Brindle and in the harness, checks at once, then after 10 ms, doubling to at most 100 ms, today's poll period. Each limit stays where it is, so a passing run finishes as soon as its condition holds and a failing one fails no later than today.
- **A warning for a stale wait.** In a ready-paced run, a wait whose text already showed before the step it follows is logged: it can't tell that step's effect, and without the interval to hide it, it would let the next step run too early.
- **The harness** gains `Run::dump_when` and `Run::wait_for_dump`, refuses a ready-paced run that also has timeline events, window captures, an unscaled offset after the last step or an expected exit (each needs today's fixed clock), fails a run whose `--dump-when` text didn't show, and polls with the backoff.
- **The cases migrate** run by run where every check on the dump is a positive one, keeping each run's `dump_at` as its deadline. Runs that check an absence, measure one of Brindle's own limits, capture pixels or run timeline events keep the fixed schedule.
- **Measured before and after** from the CI logs' per-case times, with each migrated group looped for flakes.

Not in this change: the runs with window captures or timeline events (48 `capture_at` and 49 `call_at` calls), which need a signal from the harness to Brindle; the perf suite, whose numbers include a step interval by design; `BRINDLE_E2E_SLOW`, the step interval's scaling (`testing R5`) and the shard counts.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `command-line`: "Debug automation hooks" gains `--wait-for-dump` and its dump lines, and the backoff of every wait; a new requirement, "Ready-paced debug runs", defines `--dump-when`, the pacing it turns on, its deadline, its timeout line, the stale-wait warning and its usage errors.

## Impact

- `src/main.rs`: argument parsing, the step runner and the dump timer; pure pacing, backoff and matching helpers with unit tests beside `wait_for_limit`. No other app code, no wire message, config key or state file, and nothing in the terminal server.
- `tests/e2e/`: `wait.rs`, `brindle.rs` (`Run`, `Dump`), new `dump-when-*` cases in `cases/dump.rs` and a Windows counterpart in `cases/win.rs`, then the migrated runs across `cases/`; `tests/common/` for the backoff shared with the perf harness's helpers.
- `docs/architecture/testing-architecture.md` (an idiom and an anti-pattern), CLAUDE.md's "Verifying GUI behaviour" and "End-to-end suite" sections.
- CI: no workflow change. Expected: roughly a third to a half off the Linux e2e shards' case time once the eligible runs migrate (design.md, "Estimate"), to be confirmed by the after measurement.
