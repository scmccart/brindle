# Tasks

Never run `cargo fmt` (the repository isn't rustfmt-formatted). A task that consumes a capture (design.md, "Capture requests") builds from the docs' shapes with a `handwritten-*` fixture until the capture exists, and isn't checked off until the capture replays through it.

## 0. Answers and captures

- [ ] 0.1 Put the open questions for the user (design.md, 1–10) to the user one at a time; record each answer in design.md and `decisions.md`, change only the tasks an answer names, and verify `openspec validate agents-air-session-management --strict` passes.
- [ ] 0.2 Add the scenarios `cursors`, `rewind`, `fork`, `index` and `others` to `scripts/capture-air.py` (the declaration of design decision 1, the scrubbing the design lists), hand capture requests R1–R6 to the brindle-windows session, and verify each log lands under `remote-agent/tests/fixtures/acp/` with its scrubbing checked by reading it.

## 1. Shared contracts

- [ ] 1.1 `brindle-transcript`: `Point`, `PointUse`, `Entry::User.point`, `Conversation.fork`, `Event::Pointed`, `Event::Rewound` with their fold (a cut drops `from` and later entries, keeps plans, conversation, options, commands), page and replay (no `rewound` after a cut), fuzz cases and fixtures `pointed.json`, `rewound.json`, `added-user-point.json` under `transcript/tests/fixtures/v4/`; verify `cargo test -p brindle-transcript` passes and every existing fixture is unchanged byte for byte.
- [ ] 1.2 `brindle-remote-protocol`: `AGENT_REWIND` 70, `AGENT_FORK` 71, `AGENT_ARCHIVE` 72, `AGENT_RENAME` 73, `AGENT_FORKED` 48, `AgentList.archived`, `AgentConversations.index`, `ListedConversation.{archived, state, prompted}` with `RowState`, `Welcome::manage`; the module doc's tables; codec tests, fixtures and fuzzing; verify `cargo test -p brindle-remote-protocol` passes with existing fixtures unchanged.
- [ ] 1.3 `acp/limits.rs` rows for a cursor id, the anchors and cursors maps, `Pointed` and `Rewound` within `MAX_EVENT`; verify the limits tests pass.

## 2. ACP readers and writers (`brindle-remote-agent`, pure)

- [ ] 2.1 The declaration: AIR capabilities plus `sessionIndex` and `sessionRewind`, and `session.cursors: {}`, one constant with its bytes pinned by the encode test (rebase on `agents-air-codex`'s `planContentDelta` if it landed first); verify the pinned-bytes test.
- [ ] 2.2 `acp/v1/decode.rs`: `cursor_update` read by hand from the raw JSON into `forms::Cursor { id, anchor, uses }` (each anchor type, `before`/`after`, capabilities omitted, `null`, or an object), and each user, agent and thought chunk's `messageId`; an unreadable update ignored; a property test with arbitrary JSON; replay R1's captures; verify the decode tests pass.
- [ ] 2.3 `acp/air.rs`: `agent_capabilities(meta)` (`AgentAir`, archive and rename only with the index), `list_row(meta)` (`archived`, `state` into `RowState`, `lastPromptAt`; unknown state left out), and `rewind_answer(value)` (`RewindAnswer`, `RewindRefusal::Other` for an unknown reason, an unreadable answer as `Other`); `sessionCapabilities.fork` into `Initialized.forks`; property tests; check against R1's and R4's captures; verify the `air` tests pass.
- [ ] 2.4 `acp/v1/encode.rs` and `forms::Request::{Rewind, Fork, Archive, Rename}`: `_session/rewind`, `session/fork` with and without `cursorId`, `_session/archive`, `_session/unarchive`, `_session/rename`, and `session/list` with `_meta.jetbrains.air.list {limit: 100, archived}` only when the agent serves the index; verify the encode tests pin each line.

## 3. The reducer (`acp/reduce/`, pure)

- [ ] 3.1 `cursors.rs`: the anchors map (filled as entries are added, a run's later `messageId`s mapped to its entry, trimmed with the log), `place(anchor, log, anchors)`, the cursors map, `Pointed` on place, on a uses change and on a clear, a newer cursor replacing an older on one entry, muted replays placed; unit tests for each design decision 3 case and R1's capture replayed; verify `cargo test -p brindle-remote-agent acp::reduce::cursors` passes.
- [ ] 3.2 `rewind.rs`, the request: `Command::Rewind { entry }` and its refusals (not ready, a turn, a waiting prompt, a rewind, clear or fork out, no rewind point, no `sessionRewind`), `Purpose::Rewind`, `rewinding` in `Ready` queueing prompts; unit tests; verify they pass.
- [ ] 3.3 `rewind.rs`, the answer: `Rewound` then the notice and `OK`; each refusal's words as `ERROR`; a JSON-RPC error's notice, with `-32602` clearing the point; `authRequired` to the login flow; queued prompts sent after; R2's captures replayed; verify the unit and replay tests pass.
- [ ] 3.4 The checkpoint: the anchors and cursors maps, `Purpose::Rewind { entry }` kept without its request id; a restored rewind cuts on the late answer; round-trip and adoption tests; verify `cargo test -p brindle-remote-agent acp::checkpoint` passes.
- [ ] 3.5 `fork.rs`: `Command::Fork { entry? }` and its refusals, `session/fork`, then `session/close` of the new session, then `AGENT_FORKED`'s output; an error or unreadable answer refused; not checkpointed (its id counted); R3's captures replayed; verify the unit tests pass.
- [ ] 3.6 `list.rs`: the index request and `archived` scope, the reply's `index` and rows' facts, the refusal of an archived list without the index; R4's captures replayed; verify the list tests pass.
- [ ] 3.7 `rename.rs` and archive: `Command::{Archive, Rename}` in `Ready` and `Choosing`, refusals (no capability, own conversation, one out, empty title), the agent's errors in words (Codex's `archived` reason), not checkpointed; R4's captures replayed; verify the unit tests pass.
- [ ] 3.8 Every capture R1–R4 and R6 (`*-air-{cursors,rewind,fork,index,others}*.log`) replays through the reducer with no fault, beside the existing `every_*_air_capture_replays` tests; verify that test passes.

## 4. The terminal server's shell and real-role tests

- [ ] 4.1 The core's handlers for the four requests and `AGENT_FORKED` on the asking client's connection, `policy::AgentRequest` entries for the by-name refusal below protocol 4, `WELCOME.manage` on protocol 4; verify the core's handler tests pass.
- [ ] 4.2 The fake ACP agent: scripted `cursor_update`s, `_session/rewind` (rewound and each refusal), `session/fork`, `_session/archive`/`unarchive`/`rename`, the index's `session/list` and its AIR `initialize` answer; its parser tests; verify `cargo test -p brindle-remote-agent --bin brindle-fake-acp-agent` passes.
- [ ] 4.3 Real roles (`remote-agent/tests/agents.rs`): a rewind cuts and answers; a refused rewind cuts nothing; a SIGKILLed core with a rewind out cuts on the late answer; prompts during a rewind wait; verify the tests pass.
- [ ] 4.4 Real roles: a fork's `session/fork`, `session/close` and `AGENT_FORKED`; archive and rename through a chooser; an archived list; a request naming the session's own conversation refused; verify the tests pass.

## 5. Brindle's models (pure, `src/agent/`)

- [ ] 5.1 `src/agent/model/points.rs`: `message_actions(entry, conversation, agent, turn)` with unit tests for each condition of design decision 10, the rewind confirmation's words, the restored draft rule (empty input only, no attachments), and the refusal shown; the dump's ` point=` on user entries, ` rewinding`, and `--- confirm rewind`; verify the unit tests pass.
- [ ] 5.2 `src/agent/conversations.rs`: rows' state words after the time and before `open`, `ago(prompted)` else `updated`, `latest_plan` by `prompted`, the `Archived conversations…` row and stage (title, escape back, its own More…), opening an archived row as unarchive-then-open, the dump's `archived=yes` and `index=yes`; unit tests; verify they pass.
- [ ] 5.3 `rename_target(id, zones)` and `archive_plan` (an `open` row disabled with its detail), the rewind and fork palettes' rows (newest first, first lines, `Whole conversation` first), and when each of the four new actions is listed; unit tests; verify they pass.

## 6. Brindle's shell and UI

- [ ] 6.1 `brindle-ui`: add lucide `undo-2` and `git-fork` to the icon set if missing (`ui/README.md`'s icon list), and confirm `Message`'s footer actions take a ghost `icon-sm` Button with a Tooltip (shadcn Message's `MessageActions`); verify `cargo test -p brindle-ui` passes.
- [ ] 6.2 `src/agent/view.rs`: Rewind and Fork in a user message's footer (Message's `MessageActions`: `Button` ghost `icon-sm`, `Tooltip` "Rewind to here", "Fork from here"), not keyboard stops; the client requests (`Requests::{rewind, fork, archive, rename}`, `src/remote/`), sent only to a core with `manage`, off the UI thread; GPUI test-window tests that the actions show and hide; verify they pass.
- [ ] 6.3 The rewind confirmation (`CloseTarget::Rewind`, shadcn AlertDialog as the close confirmation's), the refusal on the notice line, the restored draft; `AGENT_FORKED` opening through the open-in question (shadcn Command), escape's notice; Workspace tests; verify they pass.
- [ ] 6.4 `src/actions.rs` and `src/workspace/conversations.rs`: `agent_rewind`, `agent_fork`, `agent_archive_conversation`, `agent_rename_conversation` (shadcn Command palettes), the archived stage, unarchive-then-open, the "Rename conversation" prompt for a listed row, the notices; Workspace tests; verify they pass.
- [ ] 6.5 E2E (`tests/e2e/cases/agent_air_sessions.rs`, `needs_fake_agent()`): `agent-rewind`, `agent-rewind-refused`, `agent-fork-message`, `agent-fork-whole`, `agent-conversations-archived`, `agent-conversations-archive-rename`, driven by the debug hooks and dumps; verify they pass under `scripts/with-xvfb` in a `systemd-run --user --scope`.
- [ ] 6.6 Manual checks in `docs/manual-checks/README.md`: pointer presses and tooltips on the message actions; a real Claude and Codex rewind (and a `backgroundWork` refusal), fork and archive, handed to the brindle-windows session; verify the entries are listed with their steps.

## 7. Documentation and coordination

- [ ] 7.1 `docs/code-map.md`: the cursors and points, rewind, fork and the index in the `terminal/`/`server/` agent entries and the conversations palette's; the `brindle-remote-protocol` module doc and `docs/reference/debug-hooks.md` for the new dump fields; verify `cargo test --workspace` (with the architecture test) and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass.
- [ ] 7.2 `ui/README.md`: list G24 under the gaps waiting for the user (not built), unless 0.1 answered it; verify the README names it with this change.
- [ ] 7.3 ACP v2: when an `agents-acp-v2` change exists under `openspec/changes/`, add to its design a note that v2's `cursor_update` and `session/fork` map onto `place` and `Request::Fork`, and that rewind isn't offered on v2 (design decision 14), and verify `openspec validate agents-acp-v2 --strict` passes; until it exists, verify `docs/code-map.md`'s ACP seam entry names decision 14.
