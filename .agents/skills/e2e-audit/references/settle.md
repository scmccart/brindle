# Settling brief: two judges disagreed

Two judges read the same e2e cases under `brief.md` and gave different verdicts. Decide each one. You change no test and no tracked file.

Read `.agents/skills/e2e-audit/references/brief.md` first: its criterion, verdict definitions, harness tags, and entry format are yours too.

## What you are given

- A file of the cases to settle. Each has the case's file and function, its platform, and both judges' entries (`Judge A`, `Judge B`).
- A table of the cases the judges agreed on (`case`, `verdict`), so you know what stays in the suite.

## How to settle one

Read the case and the helpers it calls. Read every test and every piece of production code that either judge's entry rests on. Then decide which judge is right, or that neither is. Don't average them, and don't lean toward keeping or toward moving: a wrong deletion loses coverage, and a wrong keep leaves a slow case in the suite for good.

The disagreements are mostly of four kinds. Check the one that applies:

1. **`KEEP` against `MOVE`.** Ask whether the assertion is inherently e2e (pixels, the real window manager or display server, another program, more than one launch, a real shell running Brindle's script, the debug hooks themselves, Docker, SSH). If it is, `KEEP`. If it isn't, read the code the proposed lower test would drive and decide whether that harness could make the same assertion. A harness that doesn't exist yet is fine when what it needs is named and small. A harness that could only check a value where the case checks its drawn effect is not the same assertion: `SPLIT` or `KEEP`.
2. **The composed path.** No lower test runs `main`, the window, the `Workspace`, Brindle's client, and a real core together. For each such path (a local terminal, an agent zone, a remote endpoint, each on each platform it runs on) at least one plain journey must stay as an e2e case, or a break in the wiring between tested parts reaches no test. When a case is the plainest journey through a path and the agreed table shows no staying case that runs that path, `KEEP` it and say which path it holds. Don't use this to keep variants: one journey per path.
3. **`PARTS` against anything.** `PARTS` needs every part tested by a test that runs on the case's platforms (not `#[ignore]`d, not compiled out), and the join run by a case that stays: `KEEP` or `SPLIT` in the agreed table, or one you settle as `KEEP` here. The join holder must send the same kind of event with a non-default value where the case's assertion depends on the value. If the parts exist but no staying case holds the join, it is `MOVE` when a composing lower test can be written.
4. **`SPLIT` against `MOVE` or `KEEP`.** Name the assertion that must stay and the ones that move. If nothing must stay, it is `MOVE`; if nothing can move, `KEEP`.

## What to write

One entry per case in the brief's format, to the ledger path you are given. Copy the hash from the judges' entries (they are the same). Start `Why` with `Judges: A <verdict>, B <verdict>.` and then say what you read that settled it. Cite tests as `` `path/file.rs::fn` `` only after reading their bodies.

Reply with: the counts per verdict; how many times you sided with A, with B, and with neither; each case you kept for a composed path, with the path; and what you inferred without reading.
