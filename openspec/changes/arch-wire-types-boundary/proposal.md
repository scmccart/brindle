# Proposal

**Depends on:** nothing. `arch-client-port-types` reshapes the same port and is best decided first.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. It records a gap the 2026-11-30 architecture review found (`docs/c4/3-components-app.md`, "Layering"): `types R9` doesn't say how far a protocol struct may travel, and today the client protocol's message types reach the chat model and the config.

## Why

`types R9` reads: "Persisted and wire representations MUST live at the serialization boundary: the `session.toml` types, `layout::Layout`'s JSON, the protocol structs. An old form maps to a skip variant or an ignored field there and doesn't enter the in-memory model." It rules out an old form in the model. It doesn't say whether a current message struct may be held, passed and matched on past the client.

In the code it is:

- **The chat model holds them.** `agent/model/` names `protocol::client::{OptionValue, PromptAttachment, UploadKind, LIST_NOT_OFFERED}`. `agent/`'s production code as a whole names 11 of the client protocol's items across 9 files, `AgentConversations`, `ListedConversation`, `AgentConversation`, `AgentFiles`, `AttachmentPiece`, `SpawnStart` and `StartingOption` among them.
- **The ports carry them.** `SessionSink::{conversations, attachment, files}` hand the sink the message structs as decoded, and `AgentLink::set_option` takes an `OptionValue`.
- **The config builds one.** `config.rs`'s `OptionSetting::starting_value()` returns a `StartingValue`, and `options_error` reads the protocol's `MAX_STARTING_OPTIONS` and `MAX_STARTING_TEXT`.

A protocol struct's shape is frozen (`process R5`): fields are only added, and an encoding stays byte for byte. A model that holds one inherits that: it can't rename a field, close an open string into an enum, or drop what the wire keeps for an older peer. `brindle-transcript` exists because the transcript's events needed to be shared without being wire structs; the options, attachments and listings took the shorter road.

## What Changes

- **A rule.** `types R9` says which it is, in words review can cite:
  - either a protocol struct stops at the client, which maps it to a type of the app at `SessionSink` and `AgentLink`;
  - or a current-version message struct may be held past the client where it is a plain value, with what that excludes (an old form, a field kept only for an older peer, a sentinel).
- **The code follows the rule.** Under the first, the types get app-side counterparts and the client maps them. Under the second, the rule names the allowance and the code stays.
- **The config.** Whichever rule: whether `config.rs` should name the protocol crate for a profile's starting options, or hand its own value to the client, which builds the message and reports the bound it broke.
- **A check, if the first.** `tests/architecture.rs` already limits who names the ACP schema crate; the same test shape limits who names `brindle_remote_protocol::client`.

No wire change either way, and no behaviour change is intended.

Open questions, to answer before a design:
1. **Which rule.** Mapping the types costs a parallel set and a conversion each, for types that are today the same shape on both sides. Holding them costs the model its freedom to change shape. Which has bitten: is there a protocol type the model already works around?
2. **Should they be shared types instead.** `brindle-transcript` holds what Brindle and the core both fold. Option values, attachments and conversation listings are also shared meaning, not just encoding. Do they belong in a shared crate as types the protocol carries, as transcript events are?
3. **Bounds.** `MAX_STARTING_OPTIONS` is the protocol's, and the server enforces it too. Config validation naming it keeps one number; mapping at the client moves the error from a config line to a session start.
4. **`RequestId` and `SessionId`.** `types R4` already says ids inside protocol structs stay the integers they are. They are named throughout `agent/` and are not in question; the rule should say so.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None: no behaviour changes.

## Impact

- `docs/architecture/illegal-states-unrepresentable.md` (`types R9`), and `README.md` if an exception is written.
- Under the first rule: `src/agent/**` (9 files), `src/remote/mod.rs`, `src/remote/local/{connection,session}.rs`, `src/config.rs`, `tests/architecture.rs`.
- `docs/c4/3-components-app.md` (the shared-crate table), `docs/code-map.md`.
