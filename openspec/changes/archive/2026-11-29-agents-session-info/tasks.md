# Tasks

Run every cargo command with `CARGO_TARGET_DIR=/home/scmccart/src/brindle/target-si` and `TMPDIR=/var/tmp/bp`. Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings` at the end of each group. E2E runs go under `systemd-run --user --scope --quiet scripts/with-xvfb env …`.

## 1. The shared contracts (design decisions 1, 7, 8)

- [x] 1.1 Add `ContextUsage { used, size }` and `Conversation.usage` and `Conversation.retitle` (each defaulted and left out when unset) in `transcript/src/event.rs`; extend the replay property test and `src/fuzz.rs` with them; add `tests/fixtures/v4/conversation-usage.json` and `conversation-retitle.json` with `BRINDLE_REGEN_FIXTURES=1`, and check that `git status` shows only the new files; verify with `cargo test -p brindle-transcript`.
  Done: both fields and fixtures, the fuzz's conversations draw them, and `acp/limits.rs`'s row covers them. The new draws exposed a fold bug (a page reaching into trimmed entries), fixed in its own commit with `FoldError::PageTrimmed`.
- [x] 1.2 Add `AgentInfo.title` (left out when `None`) and `AGENT_SET_TITLE` (`MSG_AGENT_SET_TITLE` = 30, 25 before the rebase, `ToCore::AgentSetTitle(AgentSetTitle { req, session, title })`) in `remote-protocol/src/client.rs` with its round trip and fuzzing; add the `client-agent-set-title` and `client-agent-list-titled` transcripts to `remote-protocol/tests/transcripts.rs`, the older fixtures byte for byte; verify with `cargo test -p brindle-remote-protocol`.
  Done: with `client-agent-set-title-refused` and `-old-client` as well; four fixtures added, none changed. Committed with 3.1, since the core's exhaustive matches need the message, after group 2.

## 2. The server's ACP client (decisions 2, 3, 8)

- [x] 2.1 Decode `usage_update` into `Update::Usage(ContextUsage)` in `acp/v1/decode.rs` (and the form in `acp/forms.rs`), with unit tests for whole numbers, a missing, negative, fractional and string `used` or `size`, and `cost` ignored, plus the capture tests decoding every captured `usage_update`; verify with `cargo test -p brindle-remote-agent acp::v1`.
  Done: `usage()` reads both by hand; every captured `usage_update` decodes as sent, each agent's first asserted. The first eight captures now send no ignored kind, so that check names `usage` instead.
- [x] 2.2 Read `sessionCapabilities.title` into `Initialized::retitle` (an object offers it), encode `Request::SetTitle` as `session/set_title`, and add `Dialect::set_title_result` reading the answer's `title`; unit tests from the Claude, Codex, Copilot and Antigravity `initialize` answers, the encoded line, and answers with a title, without one and not an object.
  Done: every captured `initialize` answer checked (only Claude 0.112 and Codex 2.12 offer it); a `null` answer reads as empty, as resume's and load's do (design decision 8 says so).
- [x] 2.3 Apply usage in the reducer (`acp/reduce/`): own session only, only when it differs, nothing before a conversation, applied and not counted during a muted load, kept by `ready` for the same ACP session, dropped for a new one; carry `Greeting::retitle` into each `Conversation`; unit tests for each, and the capture replays asserting each agent's last usage.
  Done: `Step::usage` beside `retitle`; tests in the new `reduce/rename.rs` and the capture replay `every_captured_session_keeps_its_last_usage_and_title_capability`.
- [x] 2.4 Add `Command::SetTitle { title }`, its refusals (`NotReady`, `TitleNotOffered`, `NoTitle`, `TitleBusy`; an equal title `OK` with nothing sent), `Purpose::SetTitle` in `acp/rpc.rs` and the answer (the stored title, else the sent one, cleaned; an error or unreadable answer a warning notice); unit tests for each, and for a stop with a rename in flight.
  Done: in `reduce/rename.rs`; `Rpc::forget_sets` drops a rename with the option sets.
- [x] 2.5 Write the greeting's `retitle` in `acp/checkpoint/state.rs` (left out when false); round-trip a checkpoint with usage, `retitle` and a rename in flight, and decode the pinned base from before this change with `retitle` false; verify with `cargo test -p brindle-remote-agent acp::checkpoint`.
  Done: `PINNED_CREATING` is a greeting phase's base record, which this build still writes byte for byte.

## 3. The server's shell (decisions 7, 8)

- [x] 3.1 Handle `AGENT_SET_TITLE` in `server/core/clients.rs` and `agents.rs` as an `AgentCommand` carrying `Command::SetTitle`, refused by name below protocol 4 (`policy::AgentRequest::SetTitle`); set `AgentInfo.title` from the conversation in `Agent::info`; unit tests in `agents.rs` and `policy.rs`.
  Done: the app's exhaustive `ToCore` matches name the message too (`connection.rs`, `endpoint_env.rs`); the client's request comes in 5.3.
- [x] 3.2 Show the title in `list_line` (`agent: done · TITLE`) in `server/cli.rs`, with unit tests for a titled and an untitled agent session.
  Done: `--json` prints the field through serde, with no code of its own.
- [x] 3.3 Add the real-role tests in `remote-agent/tests/agents.rs`: usage reaches the client and survives a SIGKILLed core; a rename reaches the fake agent as `session/set_title`, its answer titles the conversation, `LIST` carries the title, and a second rename before the answer is refused; and in `manage.rs`, `brindle-remote list` and `list --json` show a titled agent session's title. Add the fake agent helpers to `support/fake_agent.rs`; verify with `cargo test -p brindle-remote-agent --test agents --test manage`.
  Done: `TITLES`, `usage` and `TestClient::set_title`; the plain agent's refusal is in the rename test. Groups 1–3: `cargo test --workspace` 3219 passed (baseline 3193), clippy clean once a test enum in `main.rs` allowed `large_enum_variant` (`SessionInfo` grew).

## 4. brindle-ui (decision 6)

- [x] 4.1 Add `FooterNote { label, tone }`, `FooterTone::{Muted, Warning}` and `PromptInput::set_footer_note` in `ui/src/components/prompt_input.rs`, drawn at the footer row's end and neither pressable nor a stop; unit tests for a note beside items, a note alone, a press asking nothing, and no new stops; show both in `ui/examples/gallery.rs`; verify with `cargo test -p brindle-ui prompt_input`.
  Done: the warning tone takes the held label's colour (`set_held_color`; the tokens have no warning colour), listed in `ui/README.md`'s differences. The gallery's `--check` under `scripts/with-xvfb`: 67 ok, 53 skipped, 0 failed.

## 5. Brindle (decisions 5, 7, 8, 9)

- [x] 5.1 Add `src/agent/model/usage.rs` (pure): `usage_note(ContextUsage) -> UsageNote { label, level, percent }`, `UsageLevel::{Normal, High}` and `HIGH_USAGE_PERCENT`, with unit tests for the labels and levels in design decision 12; and `ChatModel::usage_note()` from the conversation the zone last saw.
  Done: a whole pure module, added to `fcis`'s first table and `PURE_MODULES` (with `acp/reduce/rename.rs`, missed in 2.4); a share past `u64` saturates.
- [x] 5.2 Push the note into `PromptInput::set_footer_note` in `src/agent/view.rs`, and add the `--- usage` dump line after the option lines (and to `wait_text`) in `model/dump.rs`, with unit tests for the line and its absence.
  Done: `footer_note_of` maps `High` to `FooterTone::Warning`; tests in `model/dump.rs` and `agent/view/tests.rs`.
- [x] 5.3 Add `ChatModel::retitle(title) -> bool` (pure: ready, `retitle`, a different title), `Requests::set_title` with `Sent::SetTitle` and `Replied::TitleRefused`, and the client request through `src/remote/mod.rs` and `src/remote/local/{session, connection, endpoint_env}.rs`; unit tests for the decision and the refusal's notice.
  Done: the refusal reads "the conversation wasn't renamed: WHY" and goes to the notice line through `OptionRefused`'s event; an unsent rename shows nothing. `endpoint_env.rs`'s arms came with 3.1.
- [x] 5.4 Pass a rename prompt's manual title to the tab's active zone (`Workspace::rename_tab_at` → `ZoneTreeView::retitle_active` → `Agent::retitle`), with no call for a cleared or restored title; unit tests where the zone tree's tests reach it.
  Done: `zone_view.rs`'s `a_renamed_tab_renames_its_active_agents_conversation`; a restore never reaches `rename_tab_at`.
- [x] 5.5 Add the conversation's title to an agent row's label in `src/picker/sessions.rs`'s `session_row` (`agent · done · TITLE`), with unit tests for a titled and an untitled row and the filter matching the title.
  Done: `an_agent_row_reads_its_conversations_title`.

## 6. End to end and docs

- [x] 6.1 Add e2e case `agent-usage`: a fake agent reports 29754 of 400000 (`--- usage … percent=7 level=normal label="Context 7% · 29.8k/400k"`), then, behind a gate, 340000 of 400000 (`level=high`), and a relaunch that reattaches the detached session shows the last usage; verify with `cargo test --test e2e -- agent-usage`.
  Done: passes under `scripts/with-xvfb`; the harness reads `--- usage` as an agent line, with a self-test row.
- [x] 6.2 Add e2e case `agent-session-rename`: a fake agent that advertises `sessionCapabilities.title` gets `session/set_title` with `Build` after a rename through the rename prompt, and after a quit the sessions palette's row reads `agent · done · Build`; an agent that doesn't advertise it receives no `session/set_title`; verify with `cargo test --test e2e -- agent-session-rename`.
  Done: passes under `scripts/with-xvfb`; it checks the `session/set_title` params exactly (`{"sessionId":"s1","title":"Build"}`).
- [x] 6.3 Run every agent e2e case (`cargo test --test e2e -- agent`) and the sessions palette cases, and check they pass.
  Done: `-- agent local-server` under `scripts/with-xvfb` in a user scope: 121 passed, 0 failed, 2 skipped (`remote-agent-ssh`, `remote-agent-login-terminal`: no static musl fake agent built).
- [x] 6.4 Update CLAUDE.md's dump paragraph (the `--- usage` line) and manual checks (the note's look, a real rename), and `docs/code-map.md`'s `brindle-transcript`, protocols, ACP client, management, `agent/` and sessions palette entries.
  Done: also the code map's `brindle-ui` prompt input passage and README.md's agent sessions paragraph.

## 7. Rebase, captures and every field kept (2026-11-29; decisions 8, 14–17)

- [x] 7.1 Rebase onto `origin/main`, keeping both sides of every conflict; `AGENT_SET_TITLE` becomes 30 (25 is retired there), its three hex fixtures' type byte with it; `PURE_MODULES` and `fcis`'s table merged.
  Done: baseline after the rebase 3478 passed, 0 failed.
- [x] 7.2 Cherry-pick `origin/capture/session-info`'s logs and `scripts/capture-session-info.py`; confirm decision 8 from them and revisit decision 4 (now decision 15).
  Done: both agents answer `{"title": STORED}`, normalised; Claude 0.113's cost is cumulative.
- [x] 7.3 Inventory every key of every `session_info_update` and `usage_update` in every capture, and keep each: `SessionDetails` in `transcript/src/event.rs`, `InfoUpdate`/`UsageUpdate`/`CostForm` decoded with every other key kept, merged and bounded in the new pure `acp/reduce/info.rs` (`PURE_MODULES`, `fcis`'s table), `CONVERSATION_EVENT` in `acp/limits.rs`; tests from the real logs for each field, the checkpoint round trip and the transcript fixture `conversation-details.json`.
  Done: the fold fuzz's new draws exposed a page that left the log's first entries out; fixed in its own commit.
- [x] 7.4 Carry `updatedAt` in `AgentInfo.updated_at` with the transcript `client-agent-list-updated`; show the cost in the footer note, the update time in the sessions palette's row, and the `--- session-info` line in the dump.
- [x] 7.5 Extend `agent-usage` and `agent-session-rename`, and the dump parser and its self-test; update CLAUDE.md and `docs/code-map.md`.

## Workflow follow-up

- ~~Send the design's capture requests; revisit decision 8 if an adapter refuses `session/set_title` or replaces the title afterwards, and decision 4 with a cumulative cost.~~ Answered (group 7).
- A footer item for Claude's model or rate limits (decision 17), if wanted.
- Archive the change in the implementation PR once its checks pass.
