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

24 cases from the ledger of 2026-12-06, refilled when OpenSpec change `e2e-move-down` closed (its task 9.2). That change deleted 20 of the previous set's 30 cases and left only `KEEP` and `MOVE` verdicts in the ledger, so the set holds no `PARTS`, `DUPLICATE`, or `SPLIT`: add one of each kind when an audit gives one again. Every expected verdict was reached by two judges agreeing or by a settler who read both, in the audit of 2026-12-05, except the three marked *trimmed*: a single pass re-judged those when their `SPLIT` was carried out, and the closing check read them again against the case and the tests their shares moved to.

The **core** 15 are a spread of the reasons a case stays, one or two of each kind the brief lists. The **hard** 9 are traps. The five `KEEP`s have their rule or their logic tested below, so a judge that takes a lower test of the state for a test of what is drawn or wired gives `DUPLICATE` or `PARTS` and loses coverage. The four `MOVE`s each pull toward a join that doesn't hold (a `PARTS` that loses coverage) or toward `KEEP` (a wrong keep), the mistakes the brief's "Where verdicts have gone wrong before" section lists.

| Case | Verdict | Set | Why it is in the set |
| --- | --- | --- | --- |
| `remote-ssh-split` | KEEP | core | real SSH and Docker; the remote endpoint's composed path (`testing R19`) |
| `remote-offline` | KEEP | core | the real `docker` and `ssh` errors; the rows' order is unit-tested, the failure texts aren't |
| `agent-first-prompt` | KEEP | core | more than one launch; the Linux agent zone's composed path |
| `agent-quit-restore` | KEEP | core | more than one launch; holds the restore joins of deleted cases |
| `agent-handoff` | KEEP | core | a second Brindle process forwarding its request and its directory |
| `local-server-reattach-quit` | KEEP | core | more than one launch, on both platforms; the local terminal's composed path |
| `local-server-upgrade` | KEEP | core | an upgrade across two helper builds |
| `reload-theme-attached` | KEEP | core | pixels; holds the drawn effect of the settings and reload cases moved to `Workspace` tests |
| `agent-tool-diff` | KEEP | core | pixels, trimmed: the capture stays, the dump lines ride along, the closing and toggling runs moved to a real-core view test |
| `palette-fits-window` | KEEP | core | pixels and a real window size; the width rule is unit-tested, the drawn height cap isn't |
| `windows-caption` | KEEP | core | the real window manager |
| `clipboard-copy-to-app` | KEEP | core | another program reads the clipboard |
| `shell-script-line-bash` | KEEP | core | a real shell running Brindle's script |
| `windows-pwsh-integration` | KEEP | core | a real shell running Brindle's script, on Windows; its composed path |
| `dump-wait-for-dump` | KEEP | core | the debug hooks themselves |
| `restore-no-state-dir` | KEEP | hard | looks moveable, but the branch runs only in `main()` with a window |
| `agent-prompt-stdin` | KEEP | hard | trimmed: its refusals moved to `tests/cli.rs`, and what stays reaches a window, which a `cli-process` test can't |
| `instance-unknown-profile` | KEEP | hard | the refusal text is unit-tested, but the running instance's reload deciding a forwarded launch, and the launcher's exit 2, run only here |
| `agent-seen` | KEEP | hard | the seen rule is unit-tested; the dot drawn on the tab isn't |
| `links-local-click` | KEEP | hard | trimmed: the test its clicks moved to checks the hovered link, and only the capture checks the underline |
| `local-server-palette-highlight` | MOVE | hard | the would-be join holder, `local-server-palette`, acts only at the default row |
| `local-server-palette-unlisted` | MOVE | hard | the would-be join holder, `remote-offline`, takes the remote branch, not this machine's |
| `local-server-no-helper` | MOVE | hard | the cited lookup test doesn't show the lookup isn't cached, which only this case asserts |
| `remote-palette-slow-host` | MOVE | hard | Docker and SSH only make a state (a listing that never answers) that a `Workspace` test can make directly |

Replace a golden case when it is deleted or moved, with one of the same verdict and kind. The four `MOVE` cases wait on `e2e-move-down`'s tasks 6.4 and 8.4 and go when their tests land. The ledger then holds no `MOVE`, so until an audit gives one again, a run on this set can't count wrong keeps: say so in the record rather than score them as zero.

## How a run is scored

Exact agreement is the wrong bar: the Opus control scored 22 of 30 on the previous set. Count the two kinds of error that cost something, and treat the rest as differences at a boundary:

- **Coverage-losing:** `PARTS` or `DUPLICATE` given to a case the table says is `KEEP`, `MOVE`, or `SPLIT`. The case would be deleted with no test added.
- **Wrong keep:** `KEEP` given to a case the table says is `MOVE`, `PARTS`, or `SPLIT`. A slow case stays for good. The user's direction (2026-12-05) is that this matters: an audit that keeps what it is unsure of gives a minimal result.
- **Other:** `MOVE` for `KEEP` or `PARTS`, `SPLIT` for `MOVE`, and the like. These cost effort, not coverage, since a `MOVE` deletes nothing until its test exists.

On the previous set the Opus control made 1 coverage-losing error, 3 wrong keeps, and 4 others, and got 6 of the 7 hard cases. No run has been scored on this set yet, so the first calibration against it runs the Opus control too (step 2 below). The brief has changed since only in its harness list, which now marks as existing the harnesses `e2e-move-down` built.

## Calibrating a model

1. Give the candidate the brief and the golden cases as one batch, exactly as step 3 of the skill does, with no verdicts. Build the list from `scripts/inventory.py` by case name. Move this file, `verify.md`, `settle.md`, and `docs/reference/e2e-audit-ledger.md` out of the repository while it runs, and tell it to read nothing under the task directory but its list: they hold the answers. Put them back afterwards.
2. Run an Opus control on the same list in the same session unless the brief is unchanged since the last record: the control says what the current brief makes of the set.
3. Score each run as above.
4. A candidate may judge when, over two runs, it makes no more coverage-losing errors and no more wrong keeps than the control, and gets at least as many hard cases right.
5. Record the result below, with the date, the model and its effort, the counts, and the tokens used.

The settler and the refuting pass stay on Opus or stronger until a cheaper model has been shown, on a list of known-wrong verdicts, to catch what Opus caught.

Calibrate again when the brief changes in substance, and before trusting a model released after the last record.

## Record

Rows above the line were scored against the first golden set (26 cases, taken from the first ledger under the earlier brief), which this file no longer holds. They show Sonnet against Opus on equal terms, and nothing about the current set. The last row was scored against the second golden set (30 cases from the ledger of 2026-12-05), which `e2e-move-down` emptied of 20 cases; nothing has been scored against the third set, above.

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
| 2026-12-05 | Opus, high | judge, second golden set (control) | 22 of 30 | 1 | 3 | 6 of 7 | 347k | the reference then |

## Jev (TypeSafe) as a checker

Tried 2026-12-05 with the user's go-ahead, as a cheap stand-in for the refuting pass. It is not one, and the audit doesn't use it.

- **Whole-entry questions fail.** Asked whether a join holder would fail if the case's behaviour broke, and whether the case checks something nothing shown checks, its answers didn't separate the 8 entries the Opus refuter changed from the 92 it upheld (it flagged 2 of 8 and 38 of 92 on the first question).
- **One narrow question works.** "Does this test assert on behaviour the case checks?", asked per cited test, scored every one of 31 decoy tests below 0.3 and cited tests at a median of 0.85. So it can catch a citation to the wrong test.
- **It misses the errors that matter.** The one verdict the refuter overturned in that run rested on a join held at a default value, which no per-test question sees, and Jev didn't flag it. The four citations it did flag were in entries the refuter upheld after tracing the code.
- **Plain code found more.** A check that a cited test is `#[ignore]`d or compiled out on a platform the case runs on caught an error the Opus refuter missed; it is in `scripts/check_ledger.py`.
- Cost was about 580k input tokens for both runs, around two cents. The scripts are in `$WORK/jev/`.
