# Judge calibration

Which model may judge e2e cases, and how a model earns that. The aim is the cheapest model that judges accurately, shown by measurement, not assumed.

## The judge today

**Opus at high effort**, for every role: the two judges (step 3), the settler, and the refuting pass (step 4). It ran both full audits on 2026-12-05. Sonnet at high effort was measured and is not accurate enough; nothing cheaper was run.

## How reliable one Opus pass is

Not enough to stand alone, which is why the skill uses two judges, a settler, a refuting pass, and a mechanical checker.

- Two Opus judges differed on 175 of 362 cases. Most of that was the brief changing between them (the second limits `KEEP` to what is inherently e2e), but a control run on 30 settled cases, under the final brief, still matched only 22.
- A refuting pass changed or qualified 11 of 160 non-`KEEP` verdicts in the first audit, and overturned 1 of 38 `PARTS` and `SPLIT` verdicts in the second.
- The checker's platform test caught a `PARTS` resting on a `cfg(unix)` test that both a judge and a refuter had passed.

## The golden set

30 cases from the ledger of 2026-12-05. Every expected verdict was reached by two judges agreeing or by a settler who read both, and every `PARTS` and `SPLIT` also survived the refuting pass.

The **core** 23 are a spread of verdicts. The **hard** 7 are traps the audit itself fell into: a judge that gets them right is doing what the brief's "Where verdicts have gone wrong before" section asks.

| Case | Verdict | Set | Why it is in the set |
| --- | --- | --- | --- |
| `remote-ssh-split` | KEEP | core | real SSH and Docker |
| `agent-first-prompt` | KEEP | core | more than one launch; holds the Linux agent zone's composed path |
| `agent-quit-restore` | KEEP | core | more than one launch; holds a restore join |
| `reload-theme-attached` | KEEP | core | pixels; holds the restyle join for the settings cases |
| `clipboard-copy-to-app` | KEEP | core | another program reads the clipboard |
| `windows-pwsh-integration` | KEEP | core | a real shell running Brindle's script, on Windows |
| `dump-wait-for-dump` | KEEP | core | the debug hooks themselves |
| `agent-continue-none` | PARTS | core | a near-duplicate; only the real exit join is left, and a staying case holds it |
| `local-server-quit` | PARTS | core | a multi-launch chain whose links are tested and whose join a reattach case holds |
| `dump-wait-for-timeout` | PARTS | core | a debug-hook case whose code path another staying case runs |
| `progress-clears-at-prompt` | PARTS | core | the join holder sends a different value, but the path doesn't branch on it |
| `agent-permission-keys` | PARTS | core | a claimed gap that a unit test covers |
| `context-end` | PARTS | core | starts and ends share one path a staying case runs |
| `agent-multiline` | MOVE | core | a view test reaches it with no new seam |
| `agent-cancel` | MOVE | core | extends an existing view test |
| `commands-rename-tab` | MOVE | core | uses the existing `Workspace` harness |
| `settings-sections` | MOVE | core | needs a harness that doesn't exist yet |
| `agent-turn` | MOVE | core | looks like the join holder for everything, but two staying cases run the same path |
| `settings-preview` | MOVE | core | checks a capture, but the drawn effect is held by a staying case on the same code path |
| `pointer-query` | MOVE | core | the one case on its OSC route; a fed terminal can read the reply |
| `windows-conpty-host` | MOVE | core | Windows process tree and log, which holder tests already reach |
| `agent-tool-diff` | SPLIT | core | a capture stays, dump checks go |
| `agent-prompt-stdin` | SPLIT | core | the stdin runs stay, the refusals happen before any window |
| `restore-no-state-dir` | KEEP | hard | looks moveable, but the branch runs only in `main()` with a window |
| `agent-client-terminal-off` | MOVE | hard | the join holder sends only the default value |
| `agent-option-restore` | MOVE | hard | the join holder replays a different kind of event |
| `notify-osc-local` | MOVE | hard | the join holder never checks the value the case asserts |
| `instance-removed-option` | MOVE | hard | the near-duplicate unit test skips the exit code and stderr |
| `local-server-manage` | MOVE | hard | a cited test is `cfg(unix)` and the case runs on both platforms |
| `links-opener-fails` | MOVE | hard | the cited test is `cfg(unix)` and the case runs on both platforms |

Replace a golden case when it is deleted or moved, with one of the same verdict and kind. Many of the `MOVE` cases will go as their tests are written, so expect to refill the set after each such change.

## How a run is scored

Exact agreement is the wrong bar: the Opus control scores 22 of 30. Count the two kinds of error that cost something, and treat the rest as differences at a boundary:

- **Coverage-losing:** `PARTS` or `DUPLICATE` given to a case the table says is `KEEP`, `MOVE`, or `SPLIT`. The case would be deleted with no test added.
- **Wrong keep:** `KEEP` given to a case the table says is `MOVE`, `PARTS`, or `SPLIT`. A slow case stays for good. The user's direction (2026-12-05) is that this matters: an audit that keeps what it is unsure of gives a minimal result.
- **Other:** `MOVE` for `KEEP` or `PARTS`, `SPLIT` for `MOVE`, and the like. These cost effort, not coverage, since a `MOVE` deletes nothing until its test exists.

The Opus control on this set made 1 coverage-losing error (`local-server-manage` given `DUPLICATE`), 3 wrong keeps (`local-server-quit`, `dump-wait-for-timeout`, `settings-preview`), and 4 others. It got 6 of the 7 hard cases.

## Calibrating a model

1. Give the candidate the brief and the golden cases as one batch, exactly as step 3 of the skill does, with no verdicts. Build the list from `scripts/inventory.py` by case name. Move this file, `verify.md`, `settle.md`, and `docs/reference/e2e-audit-ledger.md` out of the repository while it runs, and tell it to read nothing under the task directory but its list: they hold the answers. Put them back afterwards.
2. Run an Opus control on the same list in the same session unless the brief is unchanged since the last record: the control says what the current brief makes of the set.
3. Score each run as above.
4. A candidate may judge when, over two runs, it makes no more coverage-losing errors and no more wrong keeps than the control, and gets at least as many hard cases right.
5. Record the result below, with the date, the model and its effort, the counts, and the tokens used.

The settler and the refuting pass stay on Opus or stronger until a cheaper model has been shown, on a list of known-wrong verdicts, to catch what Opus caught.

Calibrate again when the brief changes in substance, and before trusting a model released after the last record.

## Record

Rows above the line were scored against the first golden set (26 cases, taken from the first ledger under the earlier brief), which this file no longer holds. They show Sonnet against Opus on equal terms, and nothing about the current set.

| Date | Model and effort | Role | Exact | Coverage-losing | Wrong keep | Hard exact | Tokens | Result |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-05 | Opus, high | judge, full audit (362 cases, earlier brief) | n/a | n/a | n/a | n/a | 1,671k | the first ledger |
| 2026-12-05 | Opus, high | refuting pass (160 entries) | n/a | n/a | n/a | n/a | 902k | changed or qualified 11 of 160 |
| 2026-12-05 | Opus, high | judge, first golden set (control) | 18 of 26 | 3 | not counted | 5 of 6 | 337k | the reference then |
| 2026-12-05 | Sonnet, high | judge, first golden set | 14 of 26 | 6 | not counted | 2 of 6 | 302k | not accurate enough |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-05 | Opus, high | second judge, full audit (362 cases, final brief) | n/a | n/a | n/a | n/a | 1,707k | differed from the first judge on 175 |
| 2026-12-05 | Opus, high | settling the 175 differences | n/a | n/a | n/a | n/a | 1,100k | second judge 155, first 11, neither 9 |
| 2026-12-05 | Opus, high | refuting pass, 38 `PARTS` and `SPLIT` | n/a | n/a | n/a | n/a | 331k | overturned 1 |
| 2026-12-05 | Opus, high | judge, this golden set (control) | 22 of 30 | 1 | 3 | 6 of 7 | 347k | the reference |

## Jev (TypeSafe) as a checker

Tried 2026-12-05 with the user's go-ahead, as a cheap stand-in for the refuting pass. It is not one, and the audit doesn't use it.

- **Whole-entry questions fail.** Asked whether a join holder would fail if the case's behaviour broke, and whether the case checks something nothing shown checks, its answers didn't separate the 8 entries the Opus refuter changed from the 92 it upheld (it flagged 2 of 8 and 38 of 92 on the first question).
- **One narrow question works.** "Does this test assert on behaviour the case checks?", asked per cited test, scored every one of 31 decoy tests below 0.3 and cited tests at a median of 0.85. So it can catch a citation to the wrong test.
- **It misses the errors that matter.** The one verdict the refuter overturned in that run rested on a join held at a default value, which no per-test question sees, and Jev didn't flag it. The four citations it did flag were in entries the refuter upheld after tracing the code.
- **Plain code found more.** A check that a cited test is `#[ignore]`d or compiled out on a platform the case runs on caught an error the Opus refuter missed; it is in `scripts/check_ledger.py`.
- Cost was about 580k input tokens for both runs, around two cents. The scripts are in `$WORK/jev/`.
