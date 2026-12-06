# Proposal

## Why

The e2e suite has 362 cases and costs about 14,200 seconds of case time per CI run across its jobs. The audit in `docs/reference/e2e-audit-ledger.md` (2026-12-05) found that only 103 of them check something a lower-tier test cannot: pixels, the real window manager, another program, more than one launch, a real shell running Brindle's script, Docker, SSH, or the debug hooks themselves. The other 259 are e2e cases because the lower tiers lack a harness, not because the behaviour needs the launched app.

The criterion is adequacy, never volume: a case moves only when a lower-tier test would fail for the same regressions it catches.

## What Changes

No behaviour a user sees changes. This change moves test coverage down a tier and deletes the e2e cases it replaces.

- **Build the missing lower-tier harnesses** the ledger's `MOVE` verdicts name:
  - Brindle's client against a real core and holder (`client-real-core`), run by plain `cargo test` on Linux and Windows. Two `#[ignore]`d tests in `src/server/client` do this by hand today.
  - An agent zone inside a `Workspace` test (`workspace-agent`).
  - Output and scanner finds fed into a `Terminal` entity through a sink (`terminal-feed`).
  - A session start that a `Workspace` test can supply (`workspace-session`).
  - The settings dialog hosted in a test window (`settings-dialog`), with the config path passed in (`config-path`).
  - The built `brindle` binary run with no display, for what it prints and exits with before any window (`cli-process`).
  - A clock passed in where two paths read `Instant::now()`, and five single-case seams (the link opener, the helper lookup, a scripted relay link, a multi-piece upload, the headless font app).
- **Write the lower-tier tests** for the 222 `MOVE` cases and the moving shares of the 14 `SPLIT` cases, each asserting what its ledger entry says the case asserts.
- **Delete each e2e case in the same commit as the test that replaces it.** A `SPLIT` case keeps only the share its entry says must stay.
- **Delete the 23 `PARTS` cases**, whose parts are tested below and whose join a staying case runs. Each goes only while the case named in its `Join held by` stays.
- **Fill the gaps the audit found with no test at any tier**: a bare `file://` URL found as a link, "Copy Last Agent Message" on Markdown, a permission request for a tool call the agent never sent, a split refused in a terminal login's zone, the motion clock released after an image upload, and the Linux core leaving colour queries unanswered.
- **Reword the testing architecture** so a view test in a GPUI test window is a proper home for GUI behaviour, and e2e is for what only the launched app shows (`testing R13` and the "which layer" table).
- **Keep the ledger current**: every deleted case leaves the ledger, and the audit skill's checker passes at the end of every group.

The expected end state is about 117 e2e cases (103 kept and 14 trimmed) and roughly 4,600 seconds of case time per run, down from 14,200.

`cases.md` in this change lists every case by the harness group it waits on.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. No requirement in `openspec/specs/` changes: the same behaviour is specified and tested, at a lower tier. The change sets `skip_specs: true`.

## Impact

- **Tests:** `tests/e2e/cases/*.rs` and `tests/e2e/cases/{mod,win}.rs` (about 245 cases removed or trimmed); new and extended tests in `src/server/client/`, `src/workspace.rs`, `src/agent/`, `src/terminal/`, `src/settings_dialog*`, `src/zone_view.rs`, `src/links.rs`, `src/main.rs`, `remote-agent/tests/`, and a new `tests/cli.rs`.
- **Production code, seams only:** the agent zone's connection, the session start, the settings dialog's config path, the link opener, the helper lookup, and two clock reads become arguments. No decision moves and no behaviour changes.
- **CI:** `cargo test --workspace` gains the client-against-a-real-core tests on Linux and Windows, so it runs somewhat longer. The e2e shards, `e2e-archive`, and `windows-e2e` run far fewer cases; the shard count and the Windows case filter in `.github/workflows/ci.yml` are revisited.
- **Docs:** `docs/architecture/testing-architecture.md`, `docs/reference/e2e.md`, `docs/reference/ci.md`, `docs/code-map.md`, `.agents/rules/` reminders that repeat the changed facts, `openspec/config.yaml`'s task rule naming test layers, and `docs/reference/e2e-audit-ledger.md`.
- **Risk:** coverage lost by a lower test that asserts less than its case did. The design's per-case rule (the new test must fail when the behaviour is broken, shown once per group) and the ledger's refuted `PARTS` list are the guard.
