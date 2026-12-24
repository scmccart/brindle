# Tasks

The repository isn't rustfmt-formatted: never run `cargo fmt`. Failing tests first.

## 1. Two messages in a row

- [x] 1.1 Give `Run` the open message's id digest and end the run at a chunk with another id (decision 5), in `acp/reduce/mod.rs`, for the main log and a subagent's, a cited link included; keep it in the checkpoint's `run` and a subagent's; verify with unit tests of the table's five rows for messages, thoughts, and replayed prompts, live, in a shown replay, and in a subagent's log, of a message past an entry's size, and of a checkpoint taken with a message open, and with a test that in every capture fixture no message id comes back after another took its place.

## 2. The shared contract

- [ ] 2.1 Add `ToolHint::Message { thread, text }`, and take `name` and `call` out of `Entry::SubagentMessage`, in `brindle-transcript`, with their fixtures (decision 6), cut, fold, page, and fuzz cases; verify `cargo test -p brindle-transcript` passes and `git diff --stat` shows only the replaced form's fixtures changed.
- [ ] 2.2 Bound and check both: `acp/limits.rs`'s rows and `acp/checkpoint/state.rs`'s refusals; verify with their tests and that `LARGEST_CHECKPOINT` moves by no more than task 1.1's digest.

## 3. The reducer

- [ ] 3.1 Read `recipient_kind` in `air::message` (decision 2); verify with unit tests of the traces' forms, an absent kind, another kind, and names at odds.
- [ ] 3.2 Rework `acp/reduce/messages.rs` to decide the recipient at the call's input and give the call its hint, and `subagent_spawned` to add no entry for a resume a call sent (decisions 2 and 3); remove the match by name, the count of holders, and the emptying at turns; verify with unit tests written from the traces: two messages in a turn with one resume, by id beside two namesakes, by an ambiguous and an unknown name, a load by name and by id, an input in parts, from a permission request, a namesake after the call, a failed call before and after its resume, a call in a subagent's log, a nested subagent, a trim, a rewind, a core restart before and after the input, and a resume with no call; and the SendMessage capture's replay.

## 4. The client

- [ ] 4.1 Draw the line from the call's hint and the record's name (decision 4), and take out `Facts::messaged`; verify with list, model, and view tests: a call with no resume, two in a turn, a failed call, an ambiguous one beside a standalone line, a subagent of another conversation, a record that comes after, the splice, older pages, and the press.
- [ ] 4.2 Print `hint=message thread=N message="TEXT"` on the call's dump line, and a message entry with the record's name and no call; update `docs/reference/debug-hooks.md`, `docs/reference/e2e.md`, `docs/code-map.md`, `docs/manual-checks/README.md`, and `README.md`; verify with the dump tests.
- [ ] 4.3 Change the e2e case `agent-subagent-spawn-line`: a resumed message, a queued one with no resume, and a resume with no call; verify the `agent-subagent*` cases pass headless.

## 5. Integration

- [ ] 5.1 Run `cargo test --workspace` with `BRINDLE_TEST_REQUIRE=built-helpers,git`, clippy, and `openspec validate agents-messaged-line-from-call --strict`; verify all pass.
- [ ] 5.2 Hand the brindle-windows session the check with real Claude: two messages in a turn, one by id, two namesakes, and the load of each.
