---
paths:
  - "tests/**"
  - "remote-agent/tests/**"
  - "scripts/with-xvfb"
trigger: glob
globs: "tests/**, remote-agent/tests/**, scripts/with-xvfb"
description: "Rules for e2e, perf, real-process, and architecture tests."
---
# Tests: the opt-in suites, the real-process tests and the architecture test

You are editing a test harness or its cases. Read `docs/architecture/testing-architecture.md` before adding a kind of test, fixing a flake, or changing a harness. How the suites work today is in `docs/reference/e2e.md` (the e2e harness, its variables, the remote and agent cases, the fake ACP agent, the Docker transport test), `docs/reference/perf.md` and `docs/reference/debug-hooks.md` (the hooks and the dump format the cases parse); keep them in step with a harness change. The CI jobs that run the suites are in `docs/reference/ci.md`.

- Drive Brindle through its debug hooks (`--send`, `--action`, `--key`, the pointer steps on a cell or a named element `@NAME`, `--wait-for`, `--dump-screen-after`), never synthetic OS input (`testing R2`).
- Every case is hermetic: its own config, state and server directories, artifacts kept, processes cleaned up; never the user's config, session or server (`testing R4`). Every Brindle a case launches goes through `tests/common/server.rs`'s `isolate`, with the case's own variables after it.
- A case that sets a fault switch declares it (`Case::needs`); `Run::env` refuses an undeclared `BRINDLE_TEST_*` variable. An agent case gates the fake agent's steps on files the case creates, never on time.
- Windows on the user's desktop need asking first; headless runs use `scripts/with-xvfb` (`testing R5`).
- No fixed sleeps or padding: wait for the condition, within a limit scaled by `BRINDLE_TEST_SLOW` (unit and real-process tests) or `BRINDLE_E2E_SLOW` (e2e, through `Scale`). `tests/architecture.rs` rejects `std::thread::sleep` in `remote-agent/tests/**` outside `support/wait.rs` and in `tests/e2e/cases/**`, and any process-wide `set_var` in a test (`testing R7`, `ports R10`).
- A run whose checks are all of a state that stays ends on `Run::dump_when` with its `dump_at` as the deadline, and its waits name texts only their step produces; absence checks, captures and timeline events keep the fixed `dump_at` (`docs/reference/e2e.md`, "Ready-paced runs").
- Assert the rule, not a count that depends on timing; expected colours come from the `e2e` theme (`testing R6`, `R8`).
- A flake is fixed at its cause, with failures over N runs before and after. No retry, skip or longer wait on passing runs (`testing R9`, `R10`).
- A GUI check is never a one-off script: behaviour a GPUI test window can show (focus, keys, menus, palettes, the model behind what is drawn) is a view or `Workspace` test in `src/`, and what only the launched app shows (pixels, the window manager, another program, more than one launch, a real shell, the debug hooks) is a named case in `tests/e2e/cases/` (`testing R13`). Each composed path keeps one plain e2e journey; don't move or delete a holder `testing R19` names. What no case can reach goes on `docs/manual-checks/README.md` (`testing R16`). The perf suite reports numbers and never fails (`testing R14`).
- Test code may pair platforms with `cfg(unix)` and `cfg(windows)` (`testing`'s "Platform pairs"): `ports R4` binds production code only.
- A harness's pure helpers (its parsers, matchers and the like in `tests/e2e/`, `tests/perf/`, `rules/tests/real_shells.rs`) are tested in that harness's `--self-test`, since a `harness = false` target runs no `#[test]`: parsers MUST be, other pure helpers SHOULD be, and `fcis R8` binds production code only (`testing R3`).
- `tests/architecture.rs` encodes `docs/architecture` rules: change a list there only together with the rule in its doc, never to make a change compile.

If a rule can only be reached through an e2e case, it probably lives in a view; move it into a pure function or model and unit-test it there (`testing R1`).

Enforced by: the harness (stale or missing helper, leftover roles), the e2e and perf `--self-test`s in CI, and in `tests/architecture.rs`: `the_opt_in_suites_are_harness_false_targets`, `each_opt_in_runner_has_its_variable_list_and_self_test` (each runner names its variable, `--list`, `--self-test` and `--shard`), `test_waits_go_through_the_wait_helper` and `tests_set_no_process_environment`.
