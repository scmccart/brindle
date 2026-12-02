# Tasks

## 1. Stop wire message envelopes at `SessionSink`

- [x] 1.1 Define `ConversationPage`, `AttachmentChunk`, and `FoundFiles` in `src/server/agent.rs` and update `SessionSink::{conversations, attachment, files}` in `src/server/sink.rs`.
- [x] 1.2 Map `ToClient::{AgentConversations, Attachment, AgentFiles}` to the new payload structs in `src/server/client/connection.rs`, and update `src/agent/{conversations,sink,tests}.rs` and connection test sinks.

## 2. Enforce wire-envelope boundary and update docs

- [x] 2.1 Add `WIRE_ENVELOPES`, `only_the_server_client_names_wire_envelopes`, and `a_wire_envelope_outside_the_server_client_is_found` to `tests/architecture.rs`.
- [x] 2.2 Update `docs/architecture/illegal-states-unrepresentable.md` (`types R9` and Enforcement), `docs/c4/3-components-app.md`, and `docs/code-map.md`.

## 3. Verification

- [x] 3.1 Verify `cargo test --locked -p brindle --test architecture`, `cargo test --locked -p brindle --bin brindle`, and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass with zero failures and zero warnings.

## Workflow follow-up

- Archive `arch-wire-types-boundary` after implementation and verification complete.
