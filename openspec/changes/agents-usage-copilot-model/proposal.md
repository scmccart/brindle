# Proposal

**Depends on:** `agents-billing-plan` (its decision 11 fixed the same split for Claude).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-22).** Found while building `agents-billing-plan`; the user hasn't decided anything here yet. It has no design, specs or tasks.

## Why

Settings › Usage shows one Copilot conversation on two rows, as if it had used two models:

- `auto` has its tokens and turns. Copilot's prompt answers give `usage` and name no model, so the ledger falls back to the session's `model` option, whose value is `auto`.
- `mai-code-2-flash` has its AI credits, premium requests and requests. Those come from Copilot's own event log (`events.jsonl`), whose usage records name the model that ran.

The evidence is in the repository's captures. All 55 prompt answers with `usage` (Copilot CLI 1.0.115 to 1.0.127, `remote-agent/tests/fixtures/acp/copilot-*.log`) name no model, and neither does any `usage_update`. Every session's option is `auto`, "Let Copilot pick the best model", and nothing at start-up or later in the session says which model that was. The three usage records of `agent-files/copilot/copilot-1.0.124-usage-records.jsonl` all name `mai-code-2-flash`, and carry each request's tokens too.

Claude had the same split, and `agents-billing-plan` could fix it by reading the model id that comes with each cost. Copilot sends no such id in the session.

## What Changes

- A Copilot conversation's tokens, turns, credits and requests would be on the row of the model that ran, by its full id, so the person reads one row per model.
- Usage already counted under `auto` would stay there.

## Open questions

1. **Where the model comes from.** The event log is read after the turn's answer, when the tokens are already counted. Three ways: count the tokens under the newest model the log named, which is `auto` for a first turn; hold them until the read; or take the tokens from the log's records, which have a model per request, instead of from the answers.
2. **The answers' tokens are a running total of the agent process.** If Copilot picks another model for a later turn, what was added since goes to one model. The log's records could say which, request by request.
3. **When the log can't be read** (no file, a host without it, a record with no model): stay on `auto`, or say "Unknown model".
4. **A paid plan.** The captures are from a Free account, where `auto` is the only choice. Whether a chosen model's option value is the id the log uses needs a capture.
5. Whether turns should follow the tokens, or stay where they are when a turn used two models.

## Capabilities

### Modified Capabilities
- `agent-usage-ledger`: which model's row a Copilot conversation's figures are counted on.

## Impact

- `remote-agent/src/agent_files/copilot.rs` (sums per model, if the log's tokens are used), `remote-agent/src/acp/reduce/usage.rs`, `kind_of` in `remote-agent/src/usage/mod.rs`, and `docs/code-map.md`. No wire or file format change is expected.
