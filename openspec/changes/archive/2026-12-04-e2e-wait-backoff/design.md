# Design

## Context

See proposal.md for why. What the time is spent on, measured on main's run for f8a732d (run 46472554213, 2026-11-30), from the runner's `ok NAME (Xs)` lines in each job's log:

| Job | Cases | Summed case time | Job time |
| --- | --- | --- | --- |
| `e2e` (3 shards, `BRINDLE_E2E_SLOW=2`) | 318 | 9,856 s (mean 31.0 s, median 23.4 s) | 58, 56, 51 min |
| `e2e-archive` (3 shards, `SLOW=2`) | 155 | 5,981 s | 35, 35, 31 min |
| `windows-e2e` (`SLOW=2`) | 76 | 2,687 s | 50 min (45 in the suite) |

- **The schedule sets the time, not the machine.** The 155 cases both Linux jobs ran (a debug build in `e2e`, the release archive in `e2e-archive`) took 5,965 s and 5,981 s, a mean difference of 0.14 s per case. `palette-zone-action` (three steps, `dump_at(5.0)`, so 10 s at `SLOW=2`) took 11.2 s; `dump-grid-geometry` (`dump_at(5.0)`) 12.1 s. About 1–2 s a run is launch, quit and the server's stop; the rest is the fixed schedule.
- **Where the Linux time is:** `agent-*` 107 cases, 4,070 s (41%); `local-server-*` 971 s; `remote-*` 930 s; `settings-*` 916 s. The 77 cases of 40 s or more hold 4,954 s, half of it.
- **Brindle's side** (`src/main.rs`, `run_debug_steps`): from the window's opening it waits half an interval, then one interval before every step (`--step-interval`, 1 s, which the harness stretches to 2 s on CI). A `--wait-for` (`wait_for_text`) is a step like any other: it first waits its interval, then polls `Workspace::active_screen_text` every 100 ms for at most 30 intervals, and the step after it waits another interval. The dump is a separate timer, `--dump-screen-after` seconds from the window's opening, whatever the steps have done; it prints `Workspace::dump_active_screen` (read-only) and the `WaitLog` lines, then quits.
- **The harness's side** (`tests/e2e/brindle.rs`, `Run::run`): it passes `dump_at` stretched (or `dump_after_last_step`'s unscaled offset after the last step's time), runs timeline events (`call_at`, `theme_at`) at fixed times on a thread, takes `capture_at` captures at a fixed time after the window appears, then polls for Brindle's exit every 100 ms until the dump time plus 30 s. `Scale::poll` and `eventually` poll a condition every 100 ms; `observe_for` samples for its whole window (an absence check). `tests/common/server.rs`'s stop polls every 100 ms.
- **In the cases:** 499 `Run::new` outside `win.rs` and 9 in it, beside `win.rs`'s own `run_with`; 565 `dump_at` (the 399 with a literal average 9.0 s, 18 s on CI); 639 `wait_for`; 49 `call_at`, 48 `capture_at`, 18 `dump_after_last_step`; 51 `poll`, 15 `eventually`, 1 `observe_for`.

So the harness's waits are already condition polls; the time is in the two clocks that have no condition: the dump time and the step interval.

## Goals / Non-Goals

**Goals:**
- A run whose expected state arrives on time finishes when it arrives, not at its scheduled time.
- A failing run fails no later than today: every deadline and limit keeps its value, stretched by `BRINDLE_E2E_SLOW` as today.
- No new way to flake: a run moves to the new schedule only where its checks allow it, and the new schedule warns about the one hazard it adds (decision 5).
- Measured before and after, per case and per job.

**Non-Goals:**
- Runs with timeline events or captures (49 `call_at`, 48 `capture_at`): they need a signal from the harness to Brindle; a follow-up (open question 3).
- The perf suite: its cases include one step interval by design, and its baselines would break.
- `BRINDLE_E2E_SLOW`, the step interval's scaling (`testing R5`) and the shard counts.
- Shortening the interval between two plain steps: nothing tells Brindle when a step's effect is complete.
- `observe_for`, and the unscaled offsets of `dump_after_last_step`, which measure one of Brindle's own limits.

## Layer map

| Part | Kind | Where |
| --- | --- | --- |
| `DumpTrigger`, `Pacing`, `WaitTarget`, `DumpCause`; `step_delay`, `next_poll`, `missing_texts`, `stale_texts`, the dump-when lines | pure | `brindle`, `src/main.rs`, beside `wait_for_limit` and `WaitLog`, tested in its `tests` module |
| Parsing `--dump-when` and `--wait-for-dump`, and their refusals | pure (the boundary) | `parse_args_from`, `src/main.rs` |
| The step runner, the wait loop, the dump loop and the deadline timer | shell (GPUI foreground tasks) | `run_debug_steps`, `wait_for_text`, `src/main.rs` |
| What a wait reads | existing read-only models | `Workspace::active_screen_text`, `Workspace::dump_active_screen` |
| The harness's backoff | pure harness helper | `tests/common/`, in both runners' `--self-test` |
| `Run::dump_when`, `Run::wait_for_dump`, `ready_conflicts`, the new dump lines | pure harness helpers and the harness's shell | `tests/e2e/brindle.rs`, `tests/e2e/wait.rs` |
| The hooks' own cases | e2e | `tests/e2e/cases/{dump,cli,win}.rs` |

No crate reference, seam or platform `cfg` changes (`ports R1`, `R4`): GPUI's timer is the same on both platforms. No wire message, config key or state file changes, so `process R4`–`R6` and `R15` aren't engaged, and nothing runs in the terminal server (`process R1`–`R3`, `R12`). A run with `--dump-when` has a dump time and one with `--wait-for-dump` has a step, so `Args::is_debug_run` keeps both from handing themselves to a running Brindle, as today.

## Decisions

### 1. A condition for the dump, with today's time as its deadline (`testing R7`, `R9`)

`--dump-when TEXT` (repeatable) gives the dump a condition: once the last step has run, Brindle checks the dump it would print and prints that same text as soon as it contains every TEXT. `--dump-screen-after` keeps its meaning as a time counted from the window's opening, now the latest the dump comes. A run that is on time ends when its state is reached; a run that isn't dumps exactly when it does today, and says which text was missing (`--- dump-when timeout "TEXT"`, decision 7).

The condition is only checked after the last step: before it, the state can satisfy a check by not yet having changed (spec, "Not before the last step").

*Alternative: dump when the screen has been quiet for a while.* That is padding under another name: a slow shell's output arrives after any quiet period lavapipe allows, and it can't tell "done" from "not started". Rejected.

*Alternative: the harness evaluates its own Rust checks on dumps Brindle streams, and tells Brindle to quit.* More general, but it needs a quit channel into a GUI process on both platforms and many dumps on stdout, and the cases' checks already read as "the dump has this line". Rejected for now; open question 3 may want such a signal for captures.

### 2. The backoff: check at once, then 10 ms doubling to 100 ms

Every condition wait (Brindle's `--wait-for`, `--wait-for-dump` and dump check; the harness's `Scale::poll`, `eventually`, its exit poll after the dump, `capture::watch_window` and `grab`'s waits, and `server.rs`'s `roles_left`) checks at once, then after 10, 20, 40, 80 and then every 100 ms, until its unchanged limit. `next_poll(previous: Option<Duration>) -> Duration` is the one pure rule, in `src/main.rs` and in `tests/common/` (the harness can't link the app's binary crate; each copy is a few lines, tested where it lives).

The user asked for backoff "up to the current wait time". Read literally, the gaps would double until the deadline (on a 30 s limit, checks at 12.8 s and 25.6 s), and a state reached at 13 s would be seen at 25.6 s: passing runs would get slower, the opposite of the goal and what `testing R9` forbids. So the gaps double only up to today's poll period, and the deadline is today's limit: a state is seen at most 100 ms after it holds, as today, and within a few milliseconds when it holds early.

The backoff alone saves little (at most 90 ms a wait); decisions 1 and 3 are where the time is.

*Alternative: keep 100 ms.* Simpler, but each early condition costs up to 100 ms, and a run has several. Rejected.

*Alternative: start below 10 ms.* On Windows every GPUI main-thread wake is a posted message, and `WM_PAINT` comes only when none waits (CLAUDE.md, the Windows pitfalls, `terminal/pace.rs`); timers much below 10 ms would risk crowding it out. The first check runs inline, with no timer, and `windows-dump-when` checks the window still paints and quits. Rejected.

### 3. Ready pacing, which `--dump-when` turns on (`types R1`)

In a run with `--dump-when`, a wait step starts looking as soon as the step before it has run, and the step after a wait runs as soon as the wait ends. Every other step keeps today's spacing. The pure rule:

```rust
enum Pacing { Fixed, Ready }
enum WaitTarget { Screen, Dump }        // --wait-for, --wait-for-dump

/// How long before `step` runs, after `previous` (none: the window just opened).
fn step_delay(pacing: Pacing, previous: Option<&Step>, step: &Step, interval: Duration) -> Duration
// Fixed: none → 1.5 intervals, else 1 interval (today's schedule).
// Ready: a wait, or a step after a wait → zero; otherwise as Fixed.
```

A wait's limit is still 30 intervals. Pacing isn't stored: it follows from `DumpTrigger` (decision 7), so a ready-paced run without a dump condition, or a fixed one with one, can't be built.

Why coupled to `--dump-when`: a fixed dump time is counted from the window's opening, so with steps that finish earlier or later each time, a fixed dump would observe the end state for a varying time. Ready steps are only worth having with a dump that follows them.

*Alternative: change `--wait-for` for every run.* It would change 639 waits in about 500 runs at once, and every wait that today relies on the interval to let the old state go (decision 5) would become a flake in the same commit. Rejected: runs move one at a time (decision 8).

*Alternative: drop the interval between plain steps too.* A `--send` to a shell, a new tab or an agent's reply has effects later than the step; only the case knows what to wait for, and says so with a wait. Rejected.

### 4. `--wait-for-dump` (`testing R2`)

`--wait-for` matches the active zone's screen text, or an agent zone's lines without `zone=` and `at=`, plus the conversations palette. Many checks are about the rest of the dump: `--- focus`, `--- palette`, `--- menu`, `--- settings`, `--- zones`, `--- input`. `--wait-for-dump TEXT` matches the dump as `--dump-screen-after` would print it at that moment, without the wait lines. It is a wait step in every respect: its limit, warning and timeout are `--wait-for`'s, and its lines are `--- wait-for-dump timeout|pending "TEXT"`.

*Alternative: widen `--wait-for` to the dump.* An existing wait could then be satisfied early by a tab title or an input line holding the same text (a typed command is often both), and pass before its screen does. Rejected.

### 5. A stale wait is warned about

Today's interval hides one hazard: a wait whose text was already there before the step it follows. With the interval, the old state has usually gone by the time the wait looks (an agent's `turn=ended:end_turn` from the last turn, replaced by `turn=working` once the new prompt is sent); with ready pacing, the wait would hold at once and the next step would run early. So in a ready run, just before each plain step, Brindle checks the texts of the waits after it (up to the next plain step) and, after the last plain step, the `--dump-when` texts, and logs a warning for each that already shows (`stale_texts`, pure).

It is a warning, not a failure: a plain step that changes the active tab or zone (`new_tab`, `activate_tab_2`) makes a `--wait-for` compare different screens, and would fail a correct run. The migration reads every migrated run's log for the warning (group 7 of tasks.md), and a wait it names gets a text only the step's effect produces: a new entry number, a count, an `echo` of `$((1+1))`.

*Alternative: fail the run.* False failures on tab and zone changes, above. Rejected.

*Alternative: nothing, and rely on review.* The hazard is the one most likely to turn a migrated run into a flake (`testing R9`), and it is cheap to detect. Rejected.

### 6. The UI thread (`process R13`)

Each check builds the screen text or the whole dump on the UI thread, as `--wait-for` does today every 100 ms; with the backoff it is at most 10 times a second after the first 150 ms, only in debug runs, and only while a wait or the dump is pending. The dump that matched is the one printed: the check and the print are one update, so nothing changes between them.

### 7. Types and failures (`types R1`, `R4`; `railway R6`)

```rust
/// When the dump is taken, parsed once from the arguments.
enum DumpTrigger {
    /// `--dump-screen-after` alone: at this time after the window opens.
    At(Duration),
    /// With `--dump-when`: once every text shows after the last step, at `deadline` at the latest.
    /// Built only with at least one text.
    When { texts: Vec<String>, deadline: Duration },
}
enum DumpCause { Matched, Deadline }
```

`Args::dump_after: Option<f64>` becomes `Option<DumpTrigger>`, and `Step::WaitFor(String)` becomes `Step::Wait(WaitTarget, String)` (`WaitLog` entries carry the target for their line's name). The parser refuses `--dump-when` without `--dump-screen-after` or with `--latency-bench` as usage errors naming `--dump-when` (status 2, before any window), so neither a condition without a deadline nor a dump that would race the benchmark's own quit can be built.

Failures show where they happen, in the run's own output: a wait that times out keeps its `--- wait-for…` line; a text that doesn't show by the deadline adds `--- dump-when timeout "TEXT"` after the wait lines; a stale wait is a log warning. Brindle also logs at info when it dumped and why (`--dump-when: dumped 3.2 s after the window opened (deadline 10 s): matched` or `deadline`), so a migrated run's log says how close it came to its deadline.

The deadline task and the ready task both run on the foreground executor; a shared flag lets only the first to fire print and quit.

### 8. The harness (`testing R3`, `R5`, `R7`)

- `Run::dump_when(text)` (repeatable) passes `--dump-when`; the run's `dump_at` stays its deadline. `Run::wait_for_dump(text)` adds the step.
- `ready_conflicts` (pure, self-tested) refuses, before anything is spawned, a run with `dump_when` and any of `call_at`, `theme_at`, `capture_at`, `dump_after_last_step`, `expect_exit` or `expect_killed`: each needs the fixed clock or expects no dump.
- `Dump` parses `--- wait-for-dump timeout|pending` into `wait_timeouts` and `wait_pending` (so `waited()` covers them) and `--- dump-when timeout` into `dump_when_timeouts`. `Run::run` fails a run with a dump-when timeout, naming the text, the deadline and the dump file: a `dump_when` is an expectation.
- `Scale::poll` and `eventually` take the backoff; their limits, messages and stretching are unchanged. `observe_for` keeps sampling every 100 ms for its whole window.
- `win.rs`'s `run_with` takes `--dump-when` in its arguments and applies the same timeout check.
- `Run::wait_for`'s note that a wait "takes a step's interval even when the text is already there" gains "except in a ready-paced run".

### 9. Which runs move, and how (`testing R8`–`R10`)

A run moves to `dump_when` only when:
1. every check the case makes on its dump, and on files read after it (the fake agent's received prompts, `BRINDLE_NOTIFY_LOG`), is of a state that, once reached, stays: none is "X didn't happen";
2. its `--dump-when` texts are what the last steps produce, usually the case's last `wait_for` moved into `dump_when`, with the strongest of its checks beside it;
3. every wait names a text that can't show before the step it follows (decision 5);
4. it keeps its `dump_at` as the deadline, never raised;
5. it has none of decision 8's conflicting settings.

Runs that fail rule 1 or 5 stay on the fixed schedule. A migrated run that flakes is fixed at its cause, usually a stale or missing wait, or put back on the fixed schedule; it never gets padding or a longer deadline (`testing R9`).

Runs move in groups by time share, each its own commit: `agent*.rs`, `attach.rs`, `images.rs`, `conversations.rs`; then `local_server.rs` and `remote.rs`; then `settings.rs`, `zones.rs`, `mixed.rs`, `clipboard.rs`, `shell.rs`, `palette.rs`; then the rest; then `win.rs`. Each group is looped before and after (decision 10).

### 10. Measurement

- **Before:** the per-case times, per-job times and wall time of main's latest green run when implementation starts (this design's Context is run 46472554213), taken from each e2e job's log: `gh run view --job ID --log | grep -E '(ok|FAILED) +[a-z]'`, summed per job, per prefix and for the cases of 40 s or more.
- **Per group:** on the Linux machine, under `scripts/with-xvfb` with `BRINDLE_E2E_SLOW=2`, the group's cases before and after its commit: their times, and failures over 10 loops of the group (`testing R10`); `grep -- '--dump-when: dumped' target/tmp/e2e/*/*.log` for how near each run came to its deadline, and `grep 'already showed'` for stale waits.
- **After:** the PR's CI run, extracted the same way, compared per case and per job with the before numbers, with the wall time; the results recorded in tasks.md.

### 11. Tests

- **Unit** (`src/main.rs`): `step_delay` for each pacing and each pair of step kinds; `next_poll`'s sequence and cap; `missing_texts` and `stale_texts`; the parser (`--dump-when` repeated and unescaped, `--wait-for-dump`, both refusals); `WaitLog`'s lines for both targets; the `--- dump-when timeout` line's escaping.
- **Harness self-tests:** the backoff; `ready_conflicts` for each setting; a ready run's arguments; the three new dump lines; `Run::run`'s failure message for a dump-when timeout (on a parsed dump, no window).
- **E2E:** `dump-when-early` (the spec's "Dumped when ready", which asserts the exit came before the 20 s deadline, a tenfold margin, and "Every text must show"), `dump-when-after-steps`, `dump-when-timeout` (both timeout scenarios), `dump-when-pacing` (both pacing scenarios, built so the interval's spacing can't reach the dump: no timing is asserted), `dump-when-stale` (the warning, from the run's log), `dump-wait-for-dump` (both of its scenarios), the two usage errors in `cli-usage-errors`, and `windows-dump-when` (a PowerShell prompt, a `--send`, a `--dump-when`, the window quitting before the deadline: the Windows message pump under the backoff, `testing R17`).
- **Manual:** none; nothing here needs real keys or a pointer.

## Estimate

Labelled as an estimate (`testing R11`); decision 10's numbers decide.
- Each of the ~640 Linux waits in a migrated run saves at least one interval (2 s on CI) when a step follows it, and up to two when its text is already there or appears within the interval: about 1,300–2,500 s.
- Each migrated run's tail after its last step (about one to three intervals, 2–6 s on CI) goes: about 900–2,700 s over the ~450 runs that can move.
- Together, about 2,800–4,600 s of the 9,856 s, a third to a half: the `e2e` shards from 51–58 minutes to roughly 30–40. `e2e-archive` runs the same cases and gains alike; `windows-e2e` gains once `win.rs` moves. The run's wall time then follows its slowest job.

## Risks / Trade-offs

- [A wait that relied on the interval to let an old state go passes at once and the next step runs early] → the stale-wait warning (decision 5), rule 3 of decision 9, and 10 loops per group before it lands.
- [A `--dump-when` text holds before the last step's effect is complete, and a later check sees a half-done state] → rule 2: the text is what the last steps produce, beside the strongest check; failures are fixed at cause, not padded.
- [The stale-wait warning is wrong across a tab or zone change] → it is a warning; the migration judges each.
- [Building the dump at up to 10 times a second slows a big agent zone] → only while a check is pending, as `--wait-for` today; the perf suite doesn't use `--dump-when`.
- [Two kinds of schedule in one suite] → the harness refuses the combinations that would mix them (decision 8), and the testing doc says which to use (task 3.3).
- [The savings fall short of the estimate] → the checkpoint after the first group (task 7.2) reports them before the rest moves.

## Migration Plan

Nothing is deployed: these are debug options and the test harness. Every run keeps today's schedule until its own commit gives it `dump_when`; rolling a run back is removing that call. The perf suite and any run not migrated behave exactly as today.

## Open Questions

1. **How far to migrate in this change.** Recommendation: every eligible run, in decision 9's groups, with the checkpoint after the agent group (task 7.2) reporting its numbers to the user before the rest. If that group gains under a fifth of its cases' time, stop there and revisit.
2. **Shard counts afterwards.** Recommendation: keep three Linux shards and take the wall time; revisit with the after numbers.
3. **The capture and timeline runs.** A follow-up change could add a `--wait-for-file PATH` step the harness opens once its capture matched, so those runs could move too. Recommendation: decide after the after numbers show how much of the time they hold.
4. **How firm to make the new form for new runs.** Recommendation: an idiom and an anti-pattern in `testing-architecture.md` (task 3.3), not a numbered rule, unless review keeps finding fixed dumps on positive checks.
