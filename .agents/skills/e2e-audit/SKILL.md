---
name: e2e-audit
description: Audit Brindle's e2e suite for cases a lower-tier test could adequately cover, and keep the ledger of verdicts current. Use when the user asks to audit, review, trim, or slim the e2e suite, asks which e2e cases are fluff or could be unit or integration tests, asks why e2e is slow or costly and what could move down, or asks to refresh or re-run the e2e audit, even if they don't name this skill. Reports verdicts and changes no test; moving a case is a separate change the user approves.
---

# e2e audit

Finds the e2e cases that don't need to be e2e cases, the same way each time, and records a verdict for every case in a ledger kept in the repository.

## The criterion

A case is fluff only if **a lower-tier test would fail for the same regressions it catches**. Volume is not fluff: runtime, the number of cases in an area, and "it's only a variant" are never reasons to move a case. Timings are collected so the report can say what each move would save, and for nothing else.

The audit judges and reports. It changes no test. A `MOVE` means writing a new lower-tier test (sometimes a new harness or a small refactor first) and deleting the case in the same PR, and a `DUPLICATE` means deleting the case alone; both are the user's to approve from the report.

## Why it is built this way

Repeatable results come from four things, so keep all four:

- **A ledger with hashes** (`docs/reference/e2e-audit-ledger.md`). Each entry carries a hash of its case's text. A case whose hash still matches keeps its verdict and is not judged again, so a periodic run costs only the new and changed cases and can't flip old verdicts by chance.
- **One brief** (`references/brief.md`), given to every judge unchanged. It holds the criterion, the tiers, what only e2e can cover, and the entry format.
- **Evidence in every verdict.** A `DUPLICATE` cites the one lower test that makes the same assertion as `` `file.rs::fn` ``, and `scripts/check_ledger.py` fails if that function doesn't exist.
- **Parts count only with a held join.** Most cases that look covered below are covered in pieces: the server's half in one test, the client's half in another, never together. That is adequate only when another e2e case that stays runs the same join, so the `PARTS` verdict must name it, and the checker fails if that case isn't staying. This is the user's decision (2026-12-05): parts alone are not coverage. It also means a `PARTS` case can only be deleted while its named case stays, so deleting or moving a case that holds joins sends its dependants back to be judged.
- **A calibrated judge, judged twice, then refuted.** `references/calibration.md` records which model may judge and what was measured. No single pass is reliable enough alone, so each case gets two judges, a settler where they differ, and a refuting pass on every verdict that deletes a case without a new test.

What makes a periodic run give the same results is the ledger, not the judge: an unchanged case is never judged again. Don't re-judge the whole suite to "refresh" it without a reason (a new harness, a changed brief); a fresh pass will move some verdicts across the `KEEP` and `PARTS` line for no change in the code.

## Steps

Run from the repository root. Keep working files in `~/.cache/claude-tasks/brindle/e2e-audit/` (below, `$WORK`).

1. **Find what needs judging.**

   ```sh
   python3 -I .agents/skills/e2e-audit/scripts/check_ledger.py docs/reference/e2e-audit-ledger.md --stale > $WORK/stale.tsv
   ```

   Each line is a case, its file, its function, its batch, and `new` or `changed`. Nothing listed means the ledger is current: skip to step 5. To judge everything again (after a new test harness lands, or when the user asks for a full audit), treat every case in `scripts/inventory.py`'s output as stale.

2. **Get timings**, for the report only: `.agents/skills/e2e-audit/scripts/timings.sh > $WORK/timings.tsv`.

3. **Judge, one batch at a time.** Group the stale cases by the batch column (the batches are fixed in `scripts/inventory.py`, so every audit splits the suite the same way). For each batch start one subagent, wait for it, then start the next: several at once compete for the machine and the user has asked for one at a time. Use the model `references/calibration.md` names. The prompt is:

   - "Read `.agents/skills/e2e-audit/references/brief.md` and follow it exactly."
   - the list of cases to judge, each with its file, function, and hash from `scripts/inventory.py`;
   - the ledger path to write, `$WORK/ledger-<batch>.md`.

   **Judge each batch twice**, with two separate subagents given the same prompt and different ledger paths, and settle each difference on the evidence: read what both judges cite and decide which is right. For more than a handful, give a third subagent `references/settle.md`, a file holding both judges' entries for each differing case, and a table of the verdicts they agreed on; about 55 to 70 cases fit one run. Don't default to `KEEP`. The user's direction (2026-12-05) is that an audit which keeps everything it is unsure of gives a minimal result; `KEEP` is for what is inherently e2e, and a case held back only by a missing harness is a `MOVE` naming that harness. Fall back to the more cautious verdict only when the code can't settle it. Calibration showed why: two Opus judges given the same 26 cases and the same brief agreed with the verified ledger on only about two in three, mostly at the line between `KEEP` and `PARTS`. A single judge's verdict is one draw. Record both verdicts in the entry's `Why` when they differed.

   Give the judge nothing else: no expected verdicts, no hint of which cases you think are fluff, and no timings. A judge told what you expect tends to confirm it, and a judge shown timings starts weighing cost.

4. **Verify before merging.** A wrong `DUPLICATE`, `PARTS`, or `MOVE` loses coverage, and a judge that reads 80 cases in a sitting takes some claims from a test's name or a design it assumed. Run the checker on the assembled ledger first: settling changes verdicts, and a `PARTS` whose join holder no longer stays must be settled again (it is a `MOVE` unless another staying case sends the same kind of event). Then every `DUPLICATE`, `PARTS`, and `SPLIT` goes to a subagent whose job is to refute it. A `MOVE` deletes nothing until its test is written, so it needs refuting only when one judge alone gave it:

   - Give it `references/verify.md` and the entries to check (at most about 75 at a time, one subagent at a time), plus anything the judge's own reply said it inferred and did not read. Use the same model as the judge or a stronger one.
   - It answers `UPHELD`, `REFUTED`, or `WEAKENED` for each, with what it read.
   - You settle each `REFUTED` and `WEAKENED` yourself, by reading the case and the evidence both sides cite. A refuted `PARTS` becomes `MOVE` when the missing test can be written, and `KEEP` only when it can't.
   - Read one `KEEP` in ten yourself, the medium-confidence ones first, to see that the judge isn't keeping what a lower test already reaches.
   - Leave `UNSURE` entries as they are and list them for the user.

   Then replace the stale entries in `docs/reference/e2e-audit-ledger.md` with the new ones, drop entries for deleted cases, and run the checker until it passes:

   ```sh
   python3 -I .agents/skills/e2e-audit/scripts/check_ledger.py docs/reference/e2e-audit-ledger.md
   ```

5. **Report.** Lead with the counts per verdict and what changed since the last audit. Then the harnesses, ranked by the CI seconds of the `MOVE`s that need each (from the `Harness` field), existing ones first: this is the list of what to build to shrink the suite. Then, grouped by harness: the `DUPLICATE`s (free deletions), the `PARTS` (deletions that depend on a named case staying), the `MOVE`s with the CI seconds each would save and what must be built first, the `SPLIT`s, and the `UNSURE`s with their open question. Say which verdicts you verified yourself and which are the judge's alone. Don't draft the moves: the user picks from the report.

## What the hashes don't see

A verdict can go stale without its case changing: a lower-tier test is deleted (the checker catches a `DUPLICATE` whose cited function is gone), or a new test or harness is added that would turn a `KEEP` or `MOVE` into a `DUPLICATE` (nothing catches this). So after a change that adds a test harness for an area, judge that area's batch again in full.

## Changing the judge model

`references/calibration.md` has the golden cases, the pass rule, and the record of which models passed. Read it before using a model it doesn't name, and run the calibration it describes rather than assuming a cheaper or newer model judges the same.
