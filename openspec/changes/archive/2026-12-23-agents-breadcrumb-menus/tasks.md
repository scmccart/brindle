# Tasks

Never run `cargo fmt`. No `_ =>` arm on a Brindle enum. Land after `agents-prompt-ghost-text-send-now` (PR #339), which this branch is stacked on.

## 1. Shared contracts

- [x] 1.1 Add `Event::{Asked, AskSettled, Cut}` to `brindle-transcript` and its fold, and remove `Child::log` and `ChildLog`. Verify: round-trip and fold tests, one with a settled ask that was never told; `cargo test -p brindle-transcript`.
- [x] 1.2 Update the protocol transcripts and fuzz cases that carry these events, and the module doc in `remote-protocol/src/client.rs`. Verify: `cargo test -p brindle-remote-protocol`.

## 2. Subagent logs

- [x] 2.1 Add the pure `cut` of an entry to a byte bound for every entry kind: text keeps its end on a character boundary, a tool call the end of its output. Verify: a test per kind, and a property test that the result is within the bound.
- [x] 2.2 Add `LogSize`, the short bounds, and the sums to `acp/limits.rs`. Verify: its asserts hold with the figures in design decision 6, and the largest-checkpoint test builds 4 full and 60 short logs.
- [x] 2.3 Shorten instead of dropping in `room_for_a_log`, start a short log when four full ones run, cut in `trim_child`, keep the logs of subagents a rewind or another conversation leaves behind, and remove `drop_log`. Verify: reducer tests for a fifth subagent, a fifth while four run, a newest entry over the mark, a request trimmed away, a cut call's open output, a rewind, and a resumed subagent with a short log.
- [x] 2.4 Checkpoint the size, and read an older dropped log as an empty short one. Verify: round-trip and old-checkpoint tests, and a property test that drives subagents, requests, and cuts, and reads a checkpoint back after every step.
- [x] 2.5 Let a segment carry a subagent log's trim, and add a performance case that checkpoints a session with 64 logs. Verify: a `policy` test of the form; `BRINDLE_PERF=1 cargo test --test perf` after a release build; record the figure in the PR. (2026-12-23, one run under Xvfb on a machine at load 28: 2.28 s from the gate, 1 s of it the step interval, for 40 MiB from 64 subagents with 320 requests.)

## 3. Asks

- [x] 3.1 Derive `Asked` and `AskSettled` from the subagents' logs in the core, live and in replay. Verify: reducer tests for asked, answered, cancelled by a stop, trimmed, the subagent's end, a call that changes, and the agent's exit; a core test that a client not watching the subagent receives them, and again after a restart.

- [x] 3.2 Read a blocked subagent as `blocked` in `Transcript::activity` while the agent is ready. Verify: fold tests with the main turn working, ended, and the agent exited; a session list test.

## 4. The zone's models

- [x] 4.1 Add `dock_line` and the conversation and tasks menus' rows in `model/children.rs` and `model/background.rs`, replacing `trail`, `background_menu`, and `background_trigger`. Verify: model tests for no subagents, nesting, tasks per owner, an unknown owner, ended tasks, and the agent's own turn.
- [x] 4.2 Add the line's `fit` steps to `model/git.rs`, in design decision 3's order. Verify: a test per step, and one that no width drops the two buttons.
- [x] 4.3 Hold the asks and give the main conversation their rows and titles; settle them. Verify: model tests with two subagents asking, and with a subagent's conversation shown.
- [x] 4.4 Count asks in `ChatModel::activity` and `blocked_body` in `model/attention.rs`, naming the subagent. Verify: model tests for the status and the notice, one after the main turn ended, and none from a replay.
- [x] 4.5 Give the trim marker's count for both the page and a live trim. (`LOG_DROPPED` went with `ChildLog` in group 2.) Verify: model tests with earlier entries still to fetch, and with none.
- [x] 4.6 Update the dump (`--- line`, `--- ask`, `--- menu`, the marker) and `docs/reference/debug-hooks.md`. Verify: dump tests.

## 5. The view

- [x] 5.1 Add `BreadcrumbItem::Menu` to `brindle-ui`'s `Breadcrumb` (shadcn Breadcrumb, "Dropdown" example) with a focus handle and semantics, a gallery entry, and `ui/README.md`; the item takes G26's badge. Verify: component tests for press, enter, space, and the menu's return of focus, and for the badge in the button's name for assistive technology.
- [x] 5.2 Draw the one line, measured in prepaint, with the two buttons as stops before the git badges'. Verify: view tests for the stops with and without subagents, for the line staying one row at 320, 560, and 1200 px, for a conversation following its end as the git badges appear, and for the `waiting` badge: shown in a subagent's conversation while the main one or another subagent waits, gone once answered, and never shown with the main conversation on screen.
- [x] 5.3 Choose from the menus: a conversation shows; a task shows its owner and opens its sheet. Verify: view tests, one with a task of another subagent than the shown one.
- [x] 5.4 Draw the asks with `Confirmation` and answer them with their thread; draw the marker with `Marker`. Verify: view tests for a press, the keyboard, a diff shown inside the request, and a second answer refused.

## 6. End to end and docs

- [x] 6.1 Update `tests/e2e/cases/agent_background.rs` for the menus, and add a case in which the fake agent's subagent asks and is answered from the main conversation. Run under `scripts/with-xvfb`. Verify: the cases pass.
- [x] 6.2 Update `docs/code-map.md` and `docs/manual-checks/README.md` (the trail, the menu, and the waiting badge entries), with a check of the menus and a narrow split by pointer on Linux and Windows.
- [x] 6.3 Run `cargo test --workspace` and the clippy command from AGENTS.md. Verify: both pass.

## 7. The review's findings (2026-12-23)

- [x] 7.1 Keep a subagent's record blocked exactly while a request of its own waits: one announced again, and one that asks after its end. Verify: reducer tests for both; the check after every reducer step; the random-steps test of what a cut leaves, with short logs, trims, cuts, and nested subagents.
- [x] 7.2 Take a double click on a `Confirmation` once. Verify: component tests with clicks, enter, space, and the event an assistive press comes as; a view test with two subagents' requests; a gallery check.
- [x] 7.3 Reveal a subagent's request that tab lands on, and give focus back when it is scrolled away. Verify: view tests with nine requests and with one in a long conversation.
- [x] 7.4 Render a waiting request only when it comes or changes. Verify: a model test that counts the rows rendered over background events with 16 waiting.
- [x] 7.5 One state a row in the conversation menu, the owner in a call's sheet, and tooltips and names that hold what a narrow line cuts. Verify: model tests, and view tests that read the tooltips and the accessibility tree.
- [x] 7.6 Name the requests' and the two buttons' focus stops in the dump's `--- focus` line, and correct the docs. Verify: a view test that walks the stops.

## Workflow follow-up

- Archive on the implementation PR.
- If `agents-subagent-spawn-line` landed first, remove its gone-log case here; else note it on that change.
