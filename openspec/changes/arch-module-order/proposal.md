# Proposal

**Depends on:** the C4 pages (`docs/c4/`, 2026-11-30), whose level 3 pages hold the reading this change turns into a rule.
**Next:** `arch-client-port-types`, `arch-session-plumbing`, `arch-notify-handles`, `arch-workspace-shared-items` and `arch-palette-rows` each retire rows of the exception list this change writes. They can land before it or after: before, and the list starts shorter.

**Status: proposal stage.** This change has no design, specs or tasks yet. It records a gap the 2026-11-30 architecture review of `docs/c4/` found: nothing holds the order between the modules inside a crate.

## Why

`docs/architecture/README.md`'s dependency rule orders the six crates, and `tests/architecture.rs` checks it from the manifests. Inside a crate there is no order: no rule says which module of `src/` or of `remote-agent/src/` may name which, and `ports R13` only asks that code be "organised by concern".

The review read every `use` item and `crate::` path of both binaries' production code:

- **The helper is one-way.** `server/` names `acp/`, `pty`, `conpty/` and `liveness.rs`; `conpty/` names `pty`; none of them names `server/`, and the core and the holder never name each other. That is kept by habit and review.
- **The app sorts into seven bands with nine references pointing up** (`docs/c4/3-components-app.md`, "Layering"). Without the nine its components form a graph with no cycle. With them, `remote/` and `agent/` name each other, as do `remote/` and `terminal/`, `notify/` and `terminal/`, and `workspace.rs` and five of the modules under it.
- **Nobody knew.** The first C4 overview drew the app with none of the nine, after two passes against the source. A tenth would go in as quietly.

A rule with a check is what keeps the helper's order, stops the app's list growing, and lets the five retirement changes show their result as a row removed.

## What Changes

- **Rule:** a new `ports` rule (`R15`): inside `brindle` and `brindle-remote-agent`, a module names only modules of its own band or a lower one. `ports-and-adapters.md` gets the bands of each crate, taken from the C4 pages.
- **Exceptions:** `docs/architecture/README.md`'s "Exceptions in force" gets one row listing the upward references still there, each as a pair of modules, ended by the `arch-` change that retires it.
- **Check:** a test in `tests/architecture.rs`, on the scanner it already has (`use_paths`, `resolved_paths`, production code only as `ports R4` defines it), that fails on:
  - an upward reference that isn't on the list;
  - a listed pair with no reference left;
  - a list that differs from the README's row.

  Unit tests show the scanner finds a planted reference, as the platform check's do.
- **Docs:** `docs/c4/3-components-{app,server}.md` (the layering tables become the rule's picture), `CLAUDE.md` ("The rules broken most often") and `.claude/rules/{app,remote-agent}.md`.

No behaviour, wire, config or state change.

Open questions, to answer before a design:
1. **What a band is made of.** Top-level modules, or the components the C4 page draws? `remote/` is one top-level module and two components (`remote/local/`, and the rest), and `zone_view.rs` and `zone_tree.rs` are two modules three bands apart.
2. **A total order, or a few forbidden pairs.** Seven bands is a lot to hold in review. The same nine are caught by a short list of "MUST NOT name" lines (`remote/` names nothing of `agent/`, `terminal/` or the views; `notify/` names no entity; nothing names `workspace`). Which reads better in the doc, and which fails more usefully in the test?
3. **Re-exports.** `remote::protocol` is `brindle-remote-protocol`, `terminal::{context, progress, shell_integration, status}` and `notify::osc` are `brindle-term-core`'s, and `zone_view` re-exports `zone_tree`'s types. The review counted those as references to a crate. Does the check resolve them through a list, or do the re-exports go, so that a path says what it names?
4. **Inside a band and inside a role.** `agent/view.rs` names `terminal_view::LinkFailed`; the core's `policy.rs` names `clients::ClientToken`. Are references between modules of one band free, and is the helper checked between its top-level modules only?
5. **`main.rs` and test code.** The composition root names everything by design. Test modules pair layers freely today (`remote/local/session.rs`'s tests name `agent::shared`).

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None: no behaviour changes. The change declares no spec, as `enforce-platform-seams` did.

## Impact

- `tests/architecture.rs`: one or two tests and their unit tests.
- `docs/architecture/ports-and-adapters.md` (the rule, the bands, Enforcement) and `README.md` (the exception row, "Enforcement").
- `docs/c4/3-components-app.md`, `3-components-server.md`; `CLAUDE.md`; `.claude/rules/`.
- No source file changes unless question 3 removes re-exports.
