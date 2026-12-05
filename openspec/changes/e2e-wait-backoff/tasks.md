# Tasks

Before starting, read design.md's open questions: task 7.2 is where the user answers the first. Linux e2e runs go to the Linux machine's Claude session over Remote Control (CLAUDE.md, "Linux checks from a Windows machine"), whose user approves each; Windows GUI runs on the desktop need asking first.

## 1. Baseline

- [x] 1.1 Take main's latest green CI run and, from each e2e job's log (`gh run view --job ID --log | grep -E '(ok|FAILED) +[a-z]'`), record in this file: each job's time, the run's wall time, and the summed case time per job, per case prefix (`agent`, `local`, `remote`, `settings`, …) and for the cases of 40 s or more. Verify: the table is here and its totals are within a few percent of design.md's Context (run 46472554213), or the difference is explained (cases added since).

  Measured 2026-12-03 on main's run for 807a8a4 (run 46531236036, the latest green one; wall time 71.8 min, 22:51:50 to 00:03:36), from each job's `ok NAME (Xs)` lines:

  | Job | Cases | Summed case time | Job time |
  | --- | --- | --- | --- |
  | `e2e` 1/3, 2/3, 3/3 | 107, 106, 106 | 3,326, 3,506, 3,048 s (9,880 s, mean 31.0 s) | 55.8, 58.8, 51.3 min |
  | `e2e-archive` 1/3, 2/3, 3/3 | 53, 52, 51 | 1,937, 2,227, 1,823 s (5,987 s) | 32.6, 38.1, 30.8 min |
  | `windows-e2e` | 76 | 2,672 s | 48.8 min |

  `e2e` by prefix: `agent` 108 cases, 4,090 s (41%); `local` 36, 972 s; `remote` 15, 928 s; `settings` 21, 917 s; `zones` 11, 387 s; `clipboard` 13, 288 s; `shell` 12, 272 s; `palette` 9, 234 s; the other 94 cases 1,792 s. Cases of 40 s or more: 77 in `e2e` holding 4,958 s, 53 in `e2e-archive` (3,588 s), 27 in `windows-e2e` (1,631 s). Against design.md's Context (run 46472554213): `e2e` 319 cases and 9,880 s against 318 and 9,856 s (+0.2%), `e2e-archive` 156 and 5,987 s against 155 and 5,981 s, `windows-e2e` 2,672 s against 2,687 s; the extra case in each Linux job was added on main since that run.

## 2. Pure decisions in the app (`src/main.rs`)

- [x] 2.1 Add `next_poll(previous: Option<Duration>) -> Duration` (10 ms, doubling, at most 100 ms). Verify: unit tests for the sequence 10, 20, 40, 80, 100, 100 ms and that no step exceeds 100 ms.
- [x] 2.2 Add `Pacing`, `WaitTarget` and `Step::Wait(WaitTarget, String)` in place of `Step::WaitFor`, and `step_delay(pacing, previous, step, interval)` (design.md decision 3). Verify: unit tests that `Fixed` gives today's schedule (one and a half intervals, then one per step, waits included), and that `Ready` gives zero for a wait and for the step after a wait, and the interval otherwise.
- [x] 2.3 Add `DumpTrigger`, `DumpCause`, `missing_texts`, `stale_texts` and the `--- dump-when timeout "TEXT"` line, and give `WaitLog`'s entries their target so it prints `--- wait-for-dump timeout|pending "TEXT"` for a dump wait. Verify: unit tests for each, the lines escaped as the `--- wait-for` lines are, and `stale_texts` naming only texts present in the snapshot.
- [x] 2.4 Parse `--wait-for-dump TEXT` and `--dump-when TEXT` (repeatable, unescaped as for `--send`) into `Args`, whose `dump_after` becomes `dump: Option<DumpTrigger>`; refuse `--dump-when` without `--dump-screen-after` or with `--latency-bench`, naming `--dump-when`. Add both options to the usage text's DEBUGGING section. Verify: `cargo test -p brindle --bin brindle` with parser tests for both options, both refusals, repeated texts, and the existing `--dump-screen-after` and `--step-interval` tests unchanged in what they assert.

## 3. The harness's helpers and waits

- [x] 3.1 Add the backoff to `tests/common/` (the same rule as 2.1) with its self-test, registered in both runners' self-test lists. Use it in `Scale::poll` and `eventually` (`tests/e2e/wait.rs`), `Run::run`'s exit poll, `capture::watch_window` and `grab`'s waits, and `server.rs`'s `roles_left`; leave `observe_for` sampling every 100 ms. Verify: `BRINDLE_E2E=1 cargo test --test e2e -- --self-test` and `BRINDLE_PERF=1 cargo test --test perf -- --self-test` pass, `wait::self_test`'s failure message at a zero limit is unchanged, and `cargo test -p brindle --test architecture` passes (no sleep in `tests/e2e/cases/`).
- [x] 3.2 In `tests/e2e/brindle.rs`: `Run::dump_when` (repeatable) and `Run::wait_for_dump`; `ready_conflicts` refusing `dump_when` with `call_at`, `theme_at`, `capture_at`, `dump_after_last_step`, `expect_exit` or `expect_killed` before anything is spawned; `Dump` parsing `--- wait-for-dump timeout|pending` into `wait_timeouts`/`wait_pending` and `--- dump-when timeout` into `dump_when_timeouts`; `Run::run` failing a run with a dump-when timeout, naming the text, the deadline and the dump file; `Run::wait_for`'s note on the interval amended for ready runs. Give `win.rs`'s `run_with` the same timeout check. Verify: self-tests for each refusal, each new line, a ready run's argument list (`--dump-when` beside `--dump-screen-after`) and the failure message on a parsed dump, all with no window.
- [x] 3.3 Document the form in `docs/architecture/testing-architecture.md`: an idiom (a positive check ends on `dump_when`, its waits naming texts only their step produces) and an anti-pattern (a fixed `dump_at` for a positive check; a wait for a text that was already there), and in CLAUDE.md's "End-to-end suite" section `Run::dump_when`, `wait_for_dump`, the refused combinations and design.md decision 9's rules for which runs move. Verify: `cargo test -p brindle --test architecture` passes, and the doc's idioms name `dump_when`.

## 4. Brindle's step runner and dump (`src/main.rs`)

- [x] 4.1 Make `run_debug_steps` wait `step_delay` before each step and `wait_for_text` read its target (`active_screen_text` or `dump_active_screen`) on the backoff, checking once inline before any timer. Verify: `cargo test -p brindle --bin brindle`, and on Linux `scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- dump-wait-for palette-escape agent-queue` passes as before (fixed runs keep their schedule).
- [x] 4.2 Take the dump by its `DumpTrigger`: `At` as today; `When` checking `dump_active_screen` after the last step on the backoff and printing the text that matched with the wait and dump-when lines, beside a deadline task that prints with the missing texts' lines, a shared flag letting only the first print and quit; log at info when and why it dumped (`matched` or `deadline`). Verify: group 5's cases.
- [x] 4.3 In a ready run, before each plain step, take `stale_texts` for the waits after it (and, after the last plain step, the `--dump-when` texts) and log a warning for each that already shows. Verify: unit tests from 2.3, and group 5's `dump-when-stale`.
- [x] 4.4 Update CLAUDE.md's "Verifying GUI behaviour" paragraph: `--wait-for-dump`, `--dump-when`, ready pacing, the `--- wait-for-dump` and `--- dump-when timeout` lines, the info line and the stale-wait warning. Verify: every option the usage text lists under DEBUGGING appears there.

## 5. The hooks' end-to-end cases

- [x] 5.1 Add to `tests/e2e/cases/dump.rs`: `dump-when-early` ("Dumped when ready", asserting the exit came before the stretched 20 s deadline, and "Every text must show"), `dump-when-after-steps`, `dump-when-timeout` (both timeout scenarios, reading `run.dump` for the lines, since `Run::run` fails the run), `dump-when-pacing` (both pacing scenarios), `dump-when-stale` (the warning in the run's log) and `dump-wait-for-dump` (both of its scenarios); add the two usage errors to `cli-usage-errors`. Verify: on Linux, `scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- dump- cli-usage-errors` passes, and again at `BRINDLE_E2E_SLOW=2`.
- [x] 5.2 Add `windows-dump-when` to `tests/e2e/cases/win.rs`: the PowerShell prompt waited for, a `--send`, a `--dump-when` on its output, and the window quitting before the deadline. Verify: `BRINDLE_E2E=1 cargo test --test e2e -- windows-dump-when` passes on the Windows desktop (ask first) or in `windows-e2e` on CI, its first Windows run counted as such (`testing R17`).
  - Its first Windows run failed: the case ran on win.rs's own config, whose profiles are `cmd` and `pwsh`, so `Shell` was missing (`brindle: no profile is named "Shell"`). It now runs on the shared e2e config (`crate::brindle::config("e2e")`), which defines `Shell` and its `PS>` prompt.
  - With that fix it passed 5 of 5 on the Windows desktop: 4.6–5.3 s at the default speed and 4.8–5.0 s at `BRINDLE_E2E_SLOW=2`, the log saying `dumped 2.9 s after the window opened (deadline 60.0 s): matched`.
- [x] 5.3 Run the whole check set. Verify: `cargo test --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings` on Windows and Linux, and both self-tests pass.
  - Clippy exits 0 on Windows (commit 11f92140's tree); the Linux runs are recorded with group 7's commits.

## 6. Pull request for the mechanism

- [x] 6.1 Push the mechanism (groups 2–5) with no case migrated and open the PR. Verify: `gh pr checks <n> --watch`; every e2e job passes or fails only as on main, and its case times match 1.1's within noise (fixed runs unchanged), recorded here.

  As done: no mechanism-only CI run was taken. The branch had to be rebuilt onto main after #186 merged, and the PR (#188) opened with groups 7.1–7.5 already migrated, each verified headless in loops. The check this task stood for, that the mechanism leaves fixed runs alone, comes from 8.1's per-case comparison instead: across the 551 cases both CI runs share, no case got slower by more than 2 s except the three 8.1 names, none of which is a run the mechanism changed.

## 7. Moving the runs

Each group is its own commit, under design.md decision 9's rules. For each: on the Linux machine at `BRINDLE_E2E_SLOW=2` under `scripts/with-xvfb`, record the group's case times before; move its eligible runs; record its times after and failures over 5 loops of the group; `grep 'already showed'` and `grep -- '--dump-when: dumped' target/tmp/e2e/*/*.log` for stale waits and runs that reached their deadline, and fix each at its cause or leave that run fixed.

- [x] 7.1 The agent cases (`agent*.rs`, `attach.rs`, `images.rs`, `conversations.rs`, and the `terminal-to-agent-*` cases). Verify: no failure in 5 loops, no unexplained stale-wait warning, no migrated run dumping at its deadline, and before and after times recorded here.

  Measured 2026-12-04 on the Linux machine, headless (`systemd-run --user --scope scripts/with-xvfb`, `BRINDLE_E2E_SLOW=2`), over the group's 110 cases (109 run; `remote-agent-login-terminal` skips without the static fake agent). 108 runs moved to `dump_when`.

  | Run | Passed | Summed case time |
  | --- | --- | --- |
  | Before (commit dfa4c382, fixed schedule) | 109 | 4,208.7 s |
  | First run after moving | 107 (2 refused) | 2,468.2 s |
  | Loops 1–5 after the fixes | 109 each | 2,632.2, 2,633.9, 2,632.7, 2,633.6, 2,633.7 s |

  About 1,575 s (37%) of the group's time is saved. No case got slower. The largest gains are `agent-queue` (166.8 → 93.5 s), `agent-option-command` (128.0 → 70.4 s), `agent-attach-queue` (106.5 → 55.2 s) and `agent-conversations-stopped` (95.6 → 46.1 s).

  - The first run found two runs that `ready_conflicts` refused: `agent-continue-holder-lost` and `agent-continue-lost` have a `call_at`, so they went back to the fixed schedule.
  - It also logged seven stale-wait warnings, fixed at their cause:
    - `agent-split`: a second `READY` that the first zone already showed was dropped.
    - `agent-first-prompt-after-login`: a `first="hi"` wait that the disabled prompt line already showed was dropped.
    - `agent-permission-keys`: `status=blocked` was dropped from its `dump_when`.
    - `terminal-to-agent-choose`: the second tab's `READY` now names the Beta agent.
  - Two runs stay fixed because of their warnings:
    - `agent-earlier-reattach`: its last page-ups find the start already loaded.
    - `agent-tool-settings` "reloaded": the config watcher applies the copied file before `reload_config` runs.
  - Loops 1–5 had no failure, no stale-wait warning, and every `--dump-when` matched before its deadline.
  - On Windows (2026-12-04, the Windows desktop, run as CI runs it: `BRINDLE_E2E_SLOW=2`, `BRINDLE_E2E_SWITCHES_REQUIRED=1`), the whole Windows group on this group's commit plus `windows-dump-when`'s config fix: 76 passed, 0 failed, 5 skipped for the machine (not elevated, Docker not running). Against main's CI `windows-e2e` at the same `BRINDLE_E2E_SLOW`: the 7 ready-paced agent cases saved 117.8 s together (`windows-agent-tool-diff` 63.9 → 20.4 s), and the 68 fixed-schedule cases were each 0.3–3.2 s slower, a uniform overhead of the other machine. `windows-dump-when` took 4.6 s, dumping 2.9 s after its window opened.
  - Runs left on the fixed schedule, by reason:
    - absence checks: notices that must not show, an empty login list, no `exited`;
    - notice and session counts;
    - `call_at`: launches from outside and killed holders or cores;
    - captures;
    - the two runs above.
- [x] 7.2 Checkpoint: report 7.1's numbers to the user (before and after, the share of the group's time saved, the loops) and ask whether to continue (design.md open question 1). Verify: the answer is recorded here; if it is to stop, skip to group 8.
  - Reported 2026-12-04; the user's answer: "Yes, continue".
- [x] 7.3 `local_server.rs` and `remote.rs` (the `remote-*` cases need Docker and the static helpers; `BRINDLE_REMOTE_E2E_REQUIRED=1`). Verify as 7.1.

  Measured 2026-12-04 on the Linux machine, headless, `BRINDLE_E2E_SLOW=2`, `BRINDLE_REMOTE_E2E_REQUIRED=1`, with the static fake agent built, over the group's 51 cases (`local-server-` and `remote-`). The before run is the group's commit's parent; the runs overlapped with the next groups' runs, as the after runs did.

  | Run | Passed | Summed case time |
  | --- | --- | --- |
  | Before (fixed schedule) | 51 | 1,887.6 s |
  | First run after moving | 50 (1 failed) | 1,322.0 s |
  | Loops 1–5 after the first run's fixes | 51, 51, 51, 51, 50 | 1,317.4, 1,317.0, 1,316.6, 1,316.7, 1,317.6 s |
  | `local-server-reattach-failed-listing` alone, after loop 5's fix | 5 of 5 | 15.7 s each (35.8 s before) |

  About 570 s (30%) of the group's time is saved; no case got slower. The largest gains are `remote-agent-attach` (183.2 → 19.2 s), `remote-mixed-tab` (117.5 → 15.0 s), `remote-ssh-reattach-size` (38.3 → 4.4 s) and `local-server-attach-flag` (31.6 → 8.6 s).
  - The first run failed `local-server-manage`: its `dump_when(" attached ")` never matched, since the dump keeps the list's tabs; it now matches `\tattached\t`. It logged one stale-wait warning, `remote-mixed-tab`'s zone line, which the split already showed before the last `--send`; the zone line was dropped from that run's `dump_when` (its check still reads it).
  - Loop 5 failed `local-server-reattach-failed-listing`: its first run quit as soon as `first=` showed, before the tab's `cd /tmp` was recorded, so the next launch's new shell started in the home directory. That first run is back on the fixed schedule, with a comment saying why.
  - Loops 1–5 had no stale-wait warning, and every `--dump-when` matched before its deadline except loop 5's failure above.
  - Runs left on the fixed schedule, by reason:
    - `call_at`, `expect_exit` or `expect_killed`: the crash, close-window, close-command, core-restart, holder-lost, upgrade and no-core-back runs, and remote's relaunch and timeline checks;
    - absence checks: `reattach-quit`'s replay notifying nothing, `reattach-killed`'s old screen not coming back, `reattach-closed-tab`'s closed tab, `context-attach`'s ended context, `palette` and `palette-unlisted`'s rows, `palette-highlight`'s killed rows, `remote-offline`'s stopped container, `remote-container-exec`'s planted helper;
    - a count: `session-error`'s notice;
    - two Brindles side by side: `env`, `reattach-second`;
    - timing that is the check: `reattach-slow-listing`;
    - a quit whose recorded state is sampled: `reattach-failed-listing`'s first run;
    - no text of the last step's own: `close-zone`, `reattach-closed-tab`'s first run, `palette`'s first run, `remote-ssh-reattach-background`'s first run.
- [x] 7.4 `settings.rs`, `fonts.rs`, `zones.rs`, `mixed.rs`, `clipboard.rs`, `shell.rs`, `palette.rs`. Verify as 7.1.
- [x] 7.5 The remaining Linux case files. Verify as 7.1, and `grep -c dump_when tests/e2e/cases/*.rs` against the runs left fixed, each with its reason (an absence check, a capture, a timeline event, an app-limit offset) in a comment or this file.

  Groups 7.4 and 7.5 were measured together on 2026-12-04, as 7.3 was, over their 67 and 86 cases (`dump-*`, group 5's own, left out). Nine of group 7.4's cases skip on this machine (seven `clipboard-*` without `xclip`, `shell-script-line-zsh`, `shell-script-line-fish`), so their runs stay fixed: a run that can't be looped here doesn't move. Group 7.5's before run had one failure that isn't this change's: `restore-forget-on-exit` ("a window is still recorded") failed on the parent commit and passed in every loop after.

  | Run | 7.4 passed | 7.4 time | 7.5 passed | 7.5 time |
  | --- | --- | --- | --- | --- |
  | Before (fixed schedule) | 58 | 1,872.2 s | 85 (1 failed) | 1,552.8 s |
  | Loops 1–5 after the fixes | 58 each | 1,745.7, 1,745.3, 1,745.2, 1,745.5, 1,745.1 s | 86 each | 1,500.5, 1,499.8, 1,499.8, 1,499.9, 1,499.9 s |

  About 127 s (7%) of group 7.4's time and 52 s (3%) of group 7.5's are saved: most of these runs end within one interval of their last step, so the dump has little to save. The largest gains are `shell-633-cwd` (41.6 → 2.3 s), `palette-output-hidden-without-integration` (49.6 → 28.6 s), `shell-script-line-bash` (41.3 → 22.3 s), `shell-633-copy-line` (25.2 → 10.3 s), `pointer-dump` (31.6 → 21.5 s) and `reload-config-editor-local` (13.2 → 4.2 s). No case got slower.
  - A first loop failed `zones-split-and-focus`: its `dump_when("work-sub\n")` never matched, since `pwd`'s output wraps anywhere in the half-width zone; it and `zones-restore` now match the path's last letter and the next prompt (`b\nbash-`). That loop also logged three stale-wait warnings, each a zones line that held before the last `--send` (`zones-split-and-focus`, `zones-restore`, `zones-split-ask`'s Work split); those lines were dropped from the runs' `dump_when` (their checks still read them).
  - Loops 1–5 had no failure, every `--dump-when` matched before its deadline, and each logged one stale-wait warning, explained: `shell-633-cwd`'s wait for the container prompt after `new_tab` sees the first tab's prompt before the step, and the new tab's after it (design.md's risk "wrong across a tab or zone change").
  - `grep -c dump_when tests/e2e/cases/*.rs` after this group: agent 70, local_server 32, remote 15, dump 14, attach 12, conversations 11, agent_options 10, agent_plans 7, pointer 7, images 5, zones 5, mod 5, context 4, shell 4, win 4, mixed 2, and one each in instance, launch, progress, reload and restore.
  - Runs left on the fixed schedule in groups 7.4 and 7.5, by reason:
    - a capture (`capture_at`, `Shots`): the settings theme and ring cases, `zones-header-colors`, `zones-mixed-themes`, `cards-*`, `search-*`'s captures, `context-badge`, `context-zones`, `progress-zones`, `progress-bar-colour`, `status-local`'s blocked run, `palette-fits-window`;
    - a timeline event or an app-limit offset (`call_at`, `theme_at`, `dump_after_last_step`): `progress-report`, `colors-reload`, `colors-palette-reload`, `clipboard-select-label`, `clipboard-right-click-mouse-mode`, `clipboard-right-click-reload`, `shell-633-palette`'s rows, the `links-*` notices, `instance-*`'s forwarded launches;
    - an absence check or a count: "nothing changed the config" in the settings and clipboard dialog runs, `zones-close`'s single zone, the started sessions of `zones-split-kinds`, `zones-split-ask`, `zones-split-directory` and `zones-mixed-restore`, `zones-login-no-split`, `context-*`'s other-user and ended runs, `pointer-current`'s empty stack, `pointer-dump`'s reset, `progress-clears-at-prompt`'s killed run, `notify-*` and `status-*`'s notification counts, `commands-rename-tab`'s ignored title;
    - a dump within about one interval of the last step (`step_time(N) + 0.8`, as most menu, palette, settings and tab-strip runs are), where `dump_when` saves under one interval and a state already true before the last key would end the run early: `settings-*` (`settings-fonts` included), `ui-font-config`, `palette-*`, `profile-menu-*`, `tab-menu-*`, `zone-menu-*`, `tabs-*`, `input-*`, `search-*`;
    - no text of the last step's own: `zones-restore`'s recording run, `shell`'s jump runs, `colors-*`, `restore-*`'s plain relaunches, `pointer-drag`;
    - not run on this machine: the `xclip`, `zsh` and `fish` cases above.
- [x] 7.6 `win.rs`. Verify: `windows-e2e` passes on CI, and on the Windows desktop (ask first) 3 loops of the moved cases with no failure.

  Done on the Windows desktop on 2026-12-04, with the user's go-ahead, through the Windows session. Eleven of `win.rs`'s own runs moved to `--dump-when`: conpty-host, passthrough, glyph-width, title-child's "during" and "clear-rename", pwsh-integration's "marks" and "restored", pwsh-line, zones' "split" and "restored", agent-prompt-stdin (the file run and the cmd `<` run, whose `agent_through_cmd` now checks the dump's dump-when outcome as `run_keeping` does), agent-markdown and agent-attach. Five full-group loops (`BRINDLE_E2E_SLOW=2`, `BRINDLE_E2E_SWITCHES_REQUIRED=1`) passed 76 each (5 skipped for the machine: not elevated, no Docker), with no stale-wait warning and every dump matched; the moved cases went from 434.4 s to 213.1 s together, the group's wall time from 2,631 s to about 2,400 s. `windows-e2e` passed on the PR's CI (8.1). Runs left fixed, each with a comment: pwsh-integration's new-tab run (its prompt can't be told from the first tab's: a stale wait), title-child's "after" and "rename" (the title it ends on is the one it starts with; an absence), close-mid-output and flood-responsive (the window answering is the check), zones' "close" (an absence), conpty-fallback (a probe the dump doesn't show), the caption and tab-menu-background runs (no step, or a probe at a fixed time), elevation-badge and elevated-instances (absences, `expect_exit`), agent-batch-hint, agent-login and agent-login-withheld (absences, as `agent.rs`'s login cases), agent-continue (`call_at`).

## 8. After

- [x] 8.1 On the PR's last CI run, extract the per-case, per-job and wall times as in 1.1 and compare them per case and per job with 1.1 and 6.1. Verify: the comparison is recorded here and in the PR body, with design.md's estimate set against it and labelled as measured.

  Measured on PR #188's CI run 47456806985 (8b8cd072, 2026-12-05, all 15 checks green) against 1.1's run 46531236036, from each job's `ok NAME (Xs)` lines; the per-case comparison is over the cases both runs have:

  | Job | Cases (before → after) | Summed case time, shared cases | Job time |
  | --- | --- | --- | --- |
  | `e2e` 1/3, 2/3, 3/3 | 319 → 325 (the 6 new `dump-*` cases) | 9,880 → 7,554 s (−24%) | 55.8, 58.8, 51.3 → 44.7, 45.2, 38.6 min |
  | `e2e-archive` 1/3, 2/3, 3/3 | 156 → 156 | 5,987 → 3,896 s (−35%) | 32.6, 38.1, 30.8 → 23.7, 24.1, 19.4 min |
  | `windows-e2e` | 76 → 77 (`windows-dump-when`) | 2,672 → 2,088 s (−22%) | 48.8 → 40.5 min |

  The run's wall time went from 71.8 to 53.7 min; it now follows the `e2e` shards (about 45 min) and `windows-e2e` (about 40). Largest gains per case: `remote-agent-attach` 181.7 → 16.9 s, `remote-mixed-tab` 116.2 → 13.6 s, `agent-queue` 166.9 → 93.7 s, `windows-pwsh-integration` 158.1 → 78.1 s, `local-server-palette-highlight` 110.0 → 52.0 s, `agent-option-command` 128.0 → 70.6 s. Slower by more than 2 s: `dump-wait-for-timeout` 13.4 → 17.2 s (group 5's case, whose subject changed), and in `e2e-archive` `remote-agent-ssh` 62.2 → 77.2 s and `remote-container-exec` 48.6 → 55.0 s, both fixed-schedule runs over SSH and Docker whose times vary with the container's start (the same cases in `e2e` were not slower).

  Against design.md's estimate (labelled as such there): it put the saving at 2,800–4,600 s of `e2e`'s 9,856 s and the shards at roughly 30–40 minutes; measured, 2,326 s (24%) and 39–45 minutes. The shortfall is the runs left on the fixed schedule (captures, timeline events, absence checks and dumps within one interval of their last step, listed under 7.3–7.6), which the estimate counted as movable; open question 3's `--wait-for-file` would reach the capture runs.
- [x] 8.2 Update the time noted in `ci.yml`'s `e2e-archive` comment ("about 34 minutes at most each") to the measured one, and record the user's answer on the shard counts (design.md open question 2). Verify: `scripts/lint-workflows` passes.

  The comment now says about 24 minutes. The user's answer (2026-12-04): keep three `e2e` and three `e2e-archive` shards and take the shorter wall time.

## Workflow follow-up

- PR title: `test(e2e): dump each run once its state shows, with waits that back off`.
- The PR body lists the runs left on the fixed schedule by reason, and says there are no manual checks.
- Archive the change in the implementation PR, after 8.1's numbers are in.
