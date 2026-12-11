# Tasks

Docs only until applied. Never run `cargo fmt` (the repository isn't rustfmt-formatted).

## 1. Start

- [ ] 1.1 Rebase on main and re-read what this change touches, since `agents-air-codex` and `agents-usage-codex` (unmerged) change the reducer: `KeptValue`, `kept_values`, `resolve_kept`, `Step::restores`, `apply_restoring`, `said_set_back` and `restored` (`acp/reduce/restore.rs`), `ready`, `Opened`, `Applied` and `choose_conversation` (`acp/reduce/lifecycle.rs`), `AgentSession`'s `kept`/`restoring`/`starting` (`acp/reduce/mod.rs`), the checkpoint's state fields (`acp/checkpoint/state.rs`), `Agent::continuing` and `agent_spawn_refusal` (`server/core/{agents, policy}.rs`), `AgentConversation` and `AgentChoose` (`remote-protocol/src/client.rs`), `spawn::continuing` and `AgentZone::choose` (`src/agent/`), and `agents-option-memory`'s `agent_options.rs` if it has landed (else take its file definition and the `session-restore` requirement "The agent options file" into this change, design.md's Assumes). Note in design.md's Context anything that moved. Verify with `openspec validate agents-option-restore-fresh --strict`.

## 2. Shared contract

- [ ] 2.1 Add `KeptOption`, `MAX_KEPT_NAME`, `AgentConversation::kept` and `AgentChoose::kept` (optional, omitted when empty) to `remote-protocol/src/client.rs`, with the encoding's round trip, a message without `kept` unchanged byte for byte, the new fixture `client-agent-kept-values.hex` (decision 2's sequence) in `tests/transcripts.rs`, and both messages with `kept` in `fuzz.rs`. Verify with `cargo test -p brindle-remote-protocol`.

## 3. The server's pure code

- [ ] 3.1 Make `KeptValue` the protocol's `KeptOption` (its checkpoint form as free functions in `restore.rs`), add `AgentSession::brought`, seed `kept` and `brought` from a choose in `choose_conversation`, extend `restores` to a brought conversation, clear `brought` at the first `ready`, and give `said_set_back` decision 4's brought text. Reducer tests for the `agent-sessions` delta: continued in a new session (resume forgetting both, model first, ready after), chosen in a choosing session (load), kept by the agent (no set), a value brought back said, a miss said as a kept value's, starting values still not applied to the continue. Verify with `cargo test -p brindle-remote-agent acp::reduce`.
- [ ] 3.2 Add `Refused::{KeptTooLarge, KeptWithoutConversation}` to the choose (decision 7) and the spawn's bounds to `policy::agent_spawn_refusal`, with unit tests for each bound and for a new conversation chosen with values. Verify with `cargo test -p brindle-remote-agent acp::reduce` and `cargo test -p brindle-remote-agent server::core::policy`.
- [ ] 3.3 Checkpoint `brought` (format 2, amended in place: written only while set), with a round trip, a state without it reading as before, and an adoption before the continue's answer that still sets back (the `agent-sessions` restart scenario). Verify with `cargo test -p brindle-remote-agent acp::checkpoint`.

## 4. The server's shell

- [ ] 4.1 Seed the session from `SPAWN_AGENT`'s `conversation.kept` in `Agent::continuing` (`server/core/agents.rs`), and add real-role tests with the fake ACP agent (`remote-agent/tests/agents.rs`): a spawn continuing a conversation with kept values gets them set back before ready; a choose with them likewise; one with values the agent kept sends no set; a spawn past a bound is refused with nothing listed. Verify with `cargo test -p brindle-remote-agent --test agents`.

## 5. Brindle

- [ ] 5.1 Add `kept_from` to the zone's options model (decision 6's rule) with unit tests mirroring `kept_values`' cases (each kind, a select's invalid value keeping the earlier, a stop keeping the record, nothing recorded before ready or without a conversation). Verify with `cargo test -p brindle agent::model::options`.
- [ ] 5.2 Add the `[[conversations]]` table to `agent_options.rs` (128 most recently changed, 32 values each, an unreadable entry left out, kept as read by the profiles' writes and the other way round), with round-trip and bound tests. Verify with `cargo test -p brindle agent_options`.
- [ ] 5.3 Record each zone's values into the table as they change (coalesced, instance only, off the UI thread), and bring them in `spawn::continuing` and the choose (palette, `-c`, `-r`, a choosing zone), never in `AGENT_RESTART`. `Workspace` tests in a GPUI test window for the `agent-zones` delta: a restored tab whose session was lost brings its values, a palette choice of a conversation never shown brings none, and a value reported in passing doesn't replace the record. Verify with `cargo test -p brindle workspace::window_tests`.

## 6. End to end and docs

- [ ] 6.1 Add the e2e case `agent-option-restore-fresh` (`tests/e2e/cases/agent_options.rs` and the case list): with `BRINDLE_STATE_DIR` and `BRINDLE_REMOTE_DIR` set, the user sets the model in the options palette and steps the mode, Brindle quits and the terminal server is stopped, then `brindle agent Fake -c` continues the conversation whose agent answers with its defaults: the sets reach the agent model first, the dump's option lines show both values, and the notice says the model was set back as Brindle last had it. Verify with `systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- agent-option-restore-fresh`.
- [ ] 6.2 Update `docs/code-map.md` (the restore in `server/`, the zone's record, `agent_options.rs`'s second table) and README.md's sentence on continued conversations' options. Verify by reading the changed entries.
- [ ] 6.3 Run the full checks. Verify with `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.

## Workflow follow-up

- Archive the change in the implementation PR, syncing its delta specs.
