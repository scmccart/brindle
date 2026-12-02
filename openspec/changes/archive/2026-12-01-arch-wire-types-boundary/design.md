# Design: `arch-wire-types-boundary`

## Context

`docs/architecture/illegal-states-unrepresentable.md` rule **R9** previously left open whether current-version protocol structs and bounds from `brindle_remote_protocol` may be held outside the server client (`src/server/`). In practice, current-version value types (`OptionValue`, `PromptAttachment`, `UploadKind`, `StartingOption`, `StartingValue`, `SpawnStart`, `AgentConversation`, `ListedConversation`, `AgentActivity`, `Policy`, `SessionInfo`, `AgentInfo`) and bounds (`MAX_STARTING_OPTIONS`, `MAX_STARTING_TEXT`, `LIST_NOT_OFFERED`) are shared directly across `agent/`, `config.rs`, `terminal/`, `picker/`, `reattach.rs`, and `layout.rs`, while three frame-routed wire message envelopes carrying `req` and `session` (`AgentConversations`, `AgentFiles`, `AttachmentPiece`) crossed `SessionSink` into `agent/`.

## Goals / Non-Goals

**Goals:**
- Clarify `types R9` cleanly: persisted representations and wire message envelopes (`ToCore`, `ToClient`, `Frame`, `RelayMessage`, `RelayHost`, and frame-routed message structs carrying `req`/`session`) MUST stop at the serialization / `src/server/` boundary, while current-version plain value types and shared protocol bounds carrying no old forms, compatibility fields, or sentinels MAY cross past `src/server/`.
- Stop `AgentConversations`, `AgentFiles`, and `AttachmentPiece` at `SessionSink`, introducing plain payload types (`ConversationPage`, `AttachmentChunk`, `FoundFiles`) in `src/server/agent.rs`.
- Add an architecture test (`only_the_server_client_names_wire_envelopes`) and unit test in `tests/architecture.rs` enforcing that no production file under `src/` outside `src/server/` names a wire message/envelope type.

**Non-Goals:**
- Duplicating current-version plain protocol values or bounds that have no compatibility fields/sentinels.
- Changing any wire message, behavior, or configuration format.

## Decisions

1. **Refine `types R9` in `docs/architecture/illegal-states-unrepresentable.md`:**
   - Distinguish wire message envelopes (`ToCore`, `ToClient`, `Frame`, `RelayMessage`, `RelayHost`, and `req`/`session` message structs) and compatibility/sentinel forms (must stop in `src/server/`) from current-version plain values and bounds (`OptionValue`, `PromptAttachment`, `UploadKind`, `StartingOption`, `StartingValue`, `SpawnStart`, `AgentConversation`, `ListedConversation`, `AgentActivity`, `Policy`, `SessionInfo`, `AgentInfo`, `LIST_NOT_OFFERED`, `MAX_STARTING_OPTIONS`, `MAX_STARTING_TEXT`, `RequestId`, `SessionId`), which may travel into the model.
2. **Replace leaked `SessionSink` envelopes in `src/server/agent.rs`:**
   - Add `ConversationPage`, `AttachmentChunk`, and `FoundFiles` (without `req` or `session`) to `src/server/agent.rs`.
   - Convert `AgentConversations`, `AttachmentPiece`, and `AgentFiles` inside `Connection` (`src/server/client/connection.rs`) when calling `SessionSink::{conversations, attachment, files}`.
   - Update `src/server/sink.rs`, `src/agent/sink.rs`, `src/agent/conversations.rs`, and `src/agent/tests.rs`.
3. **Architecture check:**
   - Add `WIRE_ENVELOPES` and `only_the_server_client_names_wire_envelopes` (+ `a_wire_envelope_outside_the_server_client_is_found`) in `tests/architecture.rs`, checking all `src/` production files outside `src/server/`.
