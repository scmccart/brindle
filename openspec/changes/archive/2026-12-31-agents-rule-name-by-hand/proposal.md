# Proposal

**Depends on:** `agents-permission-rules` (PR #375).

## Why

The rule editor opens with the name filled in as the request's command. A filter written by hand can allow far more than that request: with `.kind == "execute"` saved from a request to run `cargo test`, a later `rm -rf build` reads `Allowed by rule "cargo test"`. The review of #375 found it, and the user chose this fix on 2026-12-31.

## What Changes

- The filled-in name is there while the filter is empty or a chosen suggestion. Once the filter is written or changed by hand, the name is empty, and the rule goes by its number, as in `Allowed by rule 3 (Claude)`.
- Choosing a suggestion again, or emptying the filter, brings it back.
- A name that the user typed, or emptied, stays whatever the filter becomes.

## Capabilities

### Modified Capabilities
- `agent-zones`: when the rule's name is filled in.

## Impact

`src/rule_editor/model.rs` and `src/rule_editor.rs`. No change of the look, the config, or the wire.
