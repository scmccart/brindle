# Tasks

The repository isn't rustfmt-formatted: never run `cargo fmt`. No `_ =>` arm on any Brindle enum: every `match` on `Entry` names the new kind.

## 0. Decisions

- [ ] 0.1 Put design.md's "Open decisions for the user" to the user one at a time, record each answer with its date under its question, and update the decisions, the spec deltas and these tasks where an answer isn't the recommendation; verify with `openspec validate agents-subagent-spawn-line --strict`.

## 1. The shared contract (`brindle-transcript`, limits, checkpoint)

- [ ] 1.1 Add `Entry::Subagent { thread: ThreadId }` (`"type":"subagent"`) to `transcript/src/event.rs` with its doc (design decision 2), and an arm for it in every `match` on `Entry` across the workspace (the fold, page, fuzz, the reducer's modules, limits, the checkpoint, the client's list, steps, facts, attention, points, question, notices, dump, `src/server/client/session.rs`), each saying what the kind is to that code; verify `cargo build --workspace --all-targets` and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass.
- [ ] 1.2 Add the fixture `transcript/tests/fixtures/v4/added-subagent.json` and its round-trip in `transcript/tests/events.rs`, a fold and a page test holding the entry, and a fuzz case in `fuzz.rs`; verify `cargo test -p brindle-transcript` passes and every existing fixture is unchanged (`git diff --stat transcript/tests/fixtures` shows only the new file).
- [ ] 1.3 Add the entry's row to `remote-agent/src/acp/limits.rs` (its measure a constant under `ENTRY_LIMIT` and `MAX_EVENT`, at most `MAX_CHILDREN` per session) and check `LARGEST_CHECKPOINT`'s pinned figure is unchanged (decision 9); make the checkpoint's decoder (`acp/checkpoint/state.rs`) refuse a subagent entry naming a thread at or above the next thread id, in the main log or a child's (decision 10); verify with a limits test and a checkpoint decode test of each refusal.

## 2. The reducer (`brindle-remote-agent`)

- [ ] 2.1 In `acp/reduce/children.rs` `subagent_spawned`, after a new record's `Event::Child`, add `Entry::Subagent { thread }` to the parent's log with `add_in` (decision 3); verify with unit tests in that file: a new spawn adds one entry after what the log held; a repeat announcement adds none; a spawn past `MAX_CHILDREN`, a refused one and a muted replay's add none; a child kept with `log: Dropped` gets its entry; a nested spawn's entry goes in the parent subagent's log and none in main; a nested spawn under a dropped log adds none; a message streamed across the spawn continues in a new agent entry after it.
- [ ] 2.2 Extend `the_subagent_captures_give_each_child_its_record_and_log` (`acp/reduce/mod.rs`) to check each capture's subagent entries and their place: B3 (message, entry, `echo done`), B5 (two entries in spawn order), B6 (an entry for each `/tally`, the second child linked to the Skill call and its entry still in the log), B11 (one entry before the `wait` call); and `the_background_work_load_capture_replays` (B7): the shown replay's log holds the user message, then the entry, then the later calls, and the muted replay adds no entry to the kept log; verify `cargo test -p brindle-remote-agent acp::reduce` passes.
- [ ] 2.3 Check the entry survives a core restart and reaches an attached client: extend the checkpoint round-trip test for a log holding a subagent entry, and the real-process test `a_subagents_log_and_waiting_request_survive_a_core_kill` to find the entry in the main page after the kill; verify `cargo test -p brindle-remote-agent` passes.

## 3. The client's model (pure, `brindle`)

- [ ] 3.1 Factor the state words out of `tool::subagent_line` into one pure function both lines use, and add `tool::spawn_line(log, thread, children) -> SpawnLine` (`Shown { thread, name, status, description } | Linked | Unknown`; decision 5) with unit tests: running, blocked (`waiting for approval`), each end (completed plain with no words, failed `Error` with `failed`, cancelled, disconnected, `Other` by name), linked, no record, another parent; the subagent's task never in the line; verify `cargo test -p brindle agent::tool` passes and `subagent_line`'s existing tests are unchanged.
- [ ] 3.2 Add `BlockBody::Subagent { thread, name, status, description }`, decided at render from `spawn_line` as `ChatModel::tool_line` decides a tool line; give the entry `Role::Step { drawn: true, pending: None }` when `Shown` and `Role::Skip` when `Linked` or `Unknown` (decision 4); make `Context::child_runs` true for a subagent entry whose child is live (decision 7); verify with step tests in `model/list/steps.rs` and list tests: B3's order makes one group of the line and the call, B5's two lines make `Took 2 steps`, a group with a running child's line stays `Live` after the turn ends and goes `Done` at the child's end, a failed child isn't counted failed, a linked child's entry neither draws nor cuts a run, and a record arriving after its entry redraws the line.
- [ ] 3.3 Route a press on the start line to `LinePress::Conversation(thread)` (decision 6), showing the subagent or, for a `Dropped` log, `LOG_DROPPED` with the shown conversation kept; verify with model tests in `model/children.rs`.
- [ ] 3.4 Print the entry in the dump as `subagent thread=N name="NAME" state=STATE[ linked]` (decision 12) with a dump test, and document the line and the `subagent:ENTRY` element in `docs/reference/debug-hooks.md`; update `docs/code-map.md`'s entries for `tool.rs`, the step groups and `model/children.rs`; verify `cargo test -p brindle agent::model::dump` passes.

## 4. The view and end-to-end cases

- [ ] 4.1 Draw `BlockBody::Subagent` in `src/agent/view.rs` as the AI Elements Subagent pattern's line, composed of `brindle-ui`'s `TraceLine` (`trace.rs`) with lucide `bot`, the name as title and the state's word as description, setting no styling (`design R1`, `R5`), as a hit element `subagent:ENTRY` whose press takes 3.3's route; verify with view tests in a GPUI test window (`src/agent/view/tests/background.rs`): an unlinked subagent's line is drawn and its press shows the subagent's conversation with focus on it; a linked subagent shows the call's line and no start line; a dropped log's press leaves main shown with the notice; the line shows `waiting for approval` while the subagent waits.
- [ ] 4.2 Add the e2e case `agent-subagent-spawn-line` (`tests/e2e/cases/agent_background.rs`, registered in `cases/mod.rs`): the fake agent announces a subagent no call names, which says a line and stays running behind a `wait-file` gate; the case waits for the dump's `subagent thread=1 name="…" state=running` entry line, clicks `@subagent:N`, waits for `--- shown thread=1`, and goes back with Back to Main Conversation; check `agent-subagent-open` and `agent-subagent-attention` still pass with their (linked, hidden) entries; verify `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e -- agent-subagent` passes, run under `systemd-run --user --scope`.
- [ ] 4.3 Add to `docs/manual-checks/README.md` a check that a real pointer press on a start line opens the subagent and a pointer press on a step group holding one opens and closes it; verify the entry lists its steps and expected results.

## 5. Integration

- [ ] 5.1 Hand the real-agent check to the brindle-windows session (subagents here never run real agents): a Claude Explore subagent (B3's prompt), two in parallel (B5's), a forked skill through the Skill tool (B6's), and a Codex subagent (B11's), each showing one line that opens its conversation, and a `session/load` of the first showing its line at the spawn's place; record the results under design.md decision 8.
- [ ] 5.2 Run `cargo test --workspace`, `cargo test -p brindle --test architecture`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and `openspec validate agents-subagent-spawn-line --strict`; verify all pass.

## Workflow follow-up

- Archive the change on the implementation PR, syncing the delta specs into `openspec/specs/agent-sessions/spec.md` and `openspec/specs/agent-zones/spec.md`.
