# Tasks

Never run `cargo fmt`: the repository isn't rustfmt-formatted. No wire change: every existing fixture stays byte for byte. Failing tests first.

## 1. The record

- [x] 1.1 Keep the record's task at a resume, in `subagent_spawned` (`acp/reduce/children.rs`). Verify: reducer tests of a start with and without a task, resumed with and without one, by the held id and a generation of it; of a saved record with a later task, which stays; and the SendMessage capture's replay.

## 2. The zone, docs, and checks

- [x] 2.1 Have the e2e case `agent-subagent-spawn-line` check the start line's task after each message. Verify: it passes headless.
- [x] 2.2 Update `README.md`, `docs/reference/debug-hooks.md`, `docs/manual-checks/README.md`, and the comments that say the task is the latest. Verify: they say what the code does.
- [x] 2.3 Run `cargo test --workspace` with `BRINDLE_TEST_REQUIRE=built-helpers,git`, clippy, the `agent-subagent*` e2e cases under `scripts/with-xvfb`, and `openspec validate agents-start-line-first-task --strict`. Verify: all pass.

## Workflow follow-up

- Archive on the implementation PR.
