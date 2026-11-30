# Tasks

Before starting, read design.md's open questions: task 7.2 is where the user answers the first. Linux e2e runs go to the Linux machine's Claude session over Remote Control (CLAUDE.md, "Linux checks from a Windows machine"), whose user approves each; Windows GUI runs on the desktop need asking first.

## 1. Baseline

- [ ] 1.1 Take main's latest green CI run and, from each e2e job's log (`gh run view --job ID --log | grep -E '(ok|FAILED) +[a-z]'`), record in this file: each job's time, the run's wall time, and the summed case time per job, per case prefix (`agent`, `local`, `remote`, `settings`, …) and for the cases of 40 s or more. Verify: the table is here and its totals are within a few percent of design.md's Context (run 46472554213), or the difference is explained (cases added since).

## 2. Pure decisions in the app (`src/main.rs`)

- [ ] 2.1 Add `next_poll(previous: Option<Duration>) -> Duration` (10 ms, doubling, at most 100 ms). Verify: unit tests for the sequence 10, 20, 40, 80, 100, 100 ms and that no step exceeds 100 ms.
- [ ] 2.2 Add `Pacing`, `WaitTarget` and `Step::Wait(WaitTarget, String)` in place of `Step::WaitFor`, and `step_delay(pacing, previous, step, interval)` (design.md decision 3). Verify: unit tests that `Fixed` gives today's schedule (one and a half intervals, then one per step, waits included), and that `Ready` gives zero for a wait and for the step after a wait, and the interval otherwise.
- [ ] 2.3 Add `DumpTrigger`, `DumpCause`, `missing_texts`, `stale_texts` and the `--- dump-when timeout "TEXT"` line, and give `WaitLog`'s entries their target so it prints `--- wait-for-dump timeout|pending "TEXT"` for a dump wait. Verify: unit tests for each, the lines escaped as the `--- wait-for` lines are, and `stale_texts` naming only texts present in the snapshot.
- [ ] 2.4 Parse `--wait-for-dump TEXT` and `--dump-when TEXT` (repeatable, unescaped as for `--send`) into `Args`, whose `dump_after` becomes `dump: Option<DumpTrigger>`; refuse `--dump-when` without `--dump-screen-after` or with `--latency-bench`, naming `--dump-when`. Add both options to the usage text's DEBUGGING section. Verify: `cargo test -p brindle --bin brindle` with parser tests for both options, both refusals, repeated texts, and the existing `--dump-screen-after` and `--step-interval` tests unchanged in what they assert.

## 3. The harness's helpers and waits

- [ ] 3.1 Add the backoff to `tests/common/` (the same rule as 2.1) with its self-test, registered in both runners' self-test lists. Use it in `Scale::poll` and `eventually` (`tests/e2e/wait.rs`), `Run::run`'s exit poll, `capture::watch_window` and `grab`'s waits, and `server.rs`'s `roles_left`; leave `observe_for` sampling every 100 ms. Verify: `BRINDLE_E2E=1 cargo test --test e2e -- --self-test` and `BRINDLE_PERF=1 cargo test --test perf -- --self-test` pass, `wait::self_test`'s failure message at a zero limit is unchanged, and `cargo test -p brindle --test architecture` passes (no sleep in `tests/e2e/cases/`).
- [ ] 3.2 In `tests/e2e/brindle.rs`: `Run::dump_when` (repeatable) and `Run::wait_for_dump`; `ready_conflicts` refusing `dump_when` with `call_at`, `theme_at`, `capture_at`, `dump_after_last_step`, `expect_exit` or `expect_killed` before anything is spawned; `Dump` parsing `--- wait-for-dump timeout|pending` into `wait_timeouts`/`wait_pending` and `--- dump-when timeout` into `dump_when_timeouts`; `Run::run` failing a run with a dump-when timeout, naming the text, the deadline and the dump file; `Run::wait_for`'s note on the interval amended for ready runs. Give `win.rs`'s `run_with` the same timeout check. Verify: self-tests for each refusal, each new line, a ready run's argument list (`--dump-when` beside `--dump-screen-after`) and the failure message on a parsed dump, all with no window.
- [ ] 3.3 Document the form in `docs/architecture/testing-architecture.md`: an idiom (a positive check ends on `dump_when`, its waits naming texts only their step produces) and an anti-pattern (a fixed `dump_at` for a positive check; a wait for a text that was already there), and in CLAUDE.md's "End-to-end suite" section `Run::dump_when`, `wait_for_dump`, the refused combinations and design.md decision 9's rules for which runs move. Verify: `cargo test -p brindle --test architecture` passes, and the doc's idioms name `dump_when`.

## 4. Brindle's step runner and dump (`src/main.rs`)

- [ ] 4.1 Make `run_debug_steps` wait `step_delay` before each step and `wait_for_text` read its target (`active_screen_text` or `dump_active_screen`) on the backoff, checking once inline before any timer. Verify: `cargo test -p brindle --bin brindle`, and on Linux `scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- dump-wait-for palette-escape agent-queue` passes as before (fixed runs keep their schedule).
- [ ] 4.2 Take the dump by its `DumpTrigger`: `At` as today; `When` checking `dump_active_screen` after the last step on the backoff and printing the text that matched with the wait and dump-when lines, beside a deadline task that prints with the missing texts' lines, a shared flag letting only the first print and quit; log at info when and why it dumped (`matched` or `deadline`). Verify: group 5's cases.
- [ ] 4.3 In a ready run, before each plain step, take `stale_texts` for the waits after it (and, after the last plain step, the `--dump-when` texts) and log a warning for each that already shows. Verify: unit tests from 2.3, and group 5's `dump-when-stale`.
- [ ] 4.4 Update CLAUDE.md's "Verifying GUI behaviour" paragraph: `--wait-for-dump`, `--dump-when`, ready pacing, the `--- wait-for-dump` and `--- dump-when timeout` lines, the info line and the stale-wait warning. Verify: every option the usage text lists under DEBUGGING appears there.

## 5. The hooks' end-to-end cases

- [ ] 5.1 Add to `tests/e2e/cases/dump.rs`: `dump-when-early` ("Dumped when ready", asserting the exit came before the stretched 20 s deadline, and "Every text must show"), `dump-when-after-steps`, `dump-when-timeout` (both timeout scenarios, reading `run.dump` for the lines, since `Run::run` fails the run), `dump-when-pacing` (both pacing scenarios), `dump-when-stale` (the warning in the run's log) and `dump-wait-for-dump` (both of its scenarios); add the two usage errors to `cli-usage-errors`. Verify: on Linux, `scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- dump- cli-usage-errors` passes, and again at `BRINDLE_E2E_SLOW=2`.
- [ ] 5.2 Add `windows-dump-when` to `tests/e2e/cases/win.rs`: the PowerShell prompt waited for, a `--send`, a `--dump-when` on its output, and the window quitting before the deadline. Verify: `BRINDLE_E2E=1 cargo test --test e2e -- windows-dump-when` passes on the Windows desktop (ask first) or in `windows-e2e` on CI, its first Windows run counted as such (`testing R17`).
- [ ] 5.3 Run the whole check set. Verify: `cargo test --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings` on Windows and Linux, and both self-tests pass.

## 6. Pull request for the mechanism

- [ ] 6.1 Push the mechanism (groups 2–5) with no case migrated and open the PR. Verify: `gh pr checks <n> --watch`; every e2e job passes or fails only as on main, and its case times match 1.1's within noise (fixed runs unchanged), recorded here.

## 7. Moving the runs

Each group is its own commit, under design.md decision 9's rules. For each: on the Linux machine at `BRINDLE_E2E_SLOW=2` under `scripts/with-xvfb`, record the group's case times before; move its eligible runs; record its times after and failures over 5 loops of the group; `grep 'already showed'` and `grep -- '--dump-when: dumped' target/tmp/e2e/*/*.log` for stale waits and runs that reached their deadline, and fix each at its cause or leave that run fixed.

- [ ] 7.1 The agent cases (`agent*.rs`, `attach.rs`, `images.rs`, `conversations.rs`, and the `terminal-to-agent-*` cases). Verify: no failure in 5 loops, no unexplained stale-wait warning, no migrated run dumping at its deadline, and before and after times recorded here.
- [ ] 7.2 Checkpoint: report 7.1's numbers to the user (before and after, the share of the group's time saved, the loops) and ask whether to continue (design.md open question 1). Verify: the answer is recorded here; if it is to stop, skip to group 8.
- [ ] 7.3 `local_server.rs` and `remote.rs` (the `remote-*` cases need Docker and the static helpers; `BRINDLE_REMOTE_E2E_REQUIRED=1`). Verify as 7.1.
- [ ] 7.4 `settings.rs`, `fonts.rs`, `zones.rs`, `mixed.rs`, `clipboard.rs`, `shell.rs`, `palette.rs`. Verify as 7.1.
- [ ] 7.5 The remaining Linux case files. Verify as 7.1, and `grep -c dump_when tests/e2e/cases/*.rs` against the runs left fixed, each with its reason (an absence check, a capture, a timeline event, an app-limit offset) in a comment or this file.
- [ ] 7.6 `win.rs`. Verify: `windows-e2e` passes on CI, and on the Windows desktop (ask first) 3 loops of the moved cases with no failure.

## 8. After

- [ ] 8.1 On the PR's last CI run, extract the per-case, per-job and wall times as in 1.1 and compare them per case and per job with 1.1 and 6.1. Verify: the comparison is recorded here and in the PR body, with design.md's estimate set against it and labelled as measured.
- [ ] 8.2 Update the time noted in `ci.yml`'s `e2e-archive` comment ("about 34 minutes at most each") to the measured one, and record the user's answer on the shard counts (design.md open question 2). Verify: `scripts/lint-workflows` passes.

## Workflow follow-up

- PR title: `test(e2e): dump each run once its state shows, with waits that back off`.
- The PR body lists the runs left on the fixed schedule by reason, and says there are no manual checks.
- Archive the change in the implementation PR, after 8.1's numbers are in.
