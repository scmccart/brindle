# Proposal

**Depends on:** nothing unlanded.
**Next:** `agents-breadcrumb-menus`, which rewrites the dock rows this change takes the suggestion button out of. Land this one first.

**Status: designed; the questions are answered** (design.md, "Questions for the user"). From the user's feedback of 2026-12-22, with the approved mockup.

## Why

The predicted prompt is a button above the input that sends at once, so it can't be read, edited, and then sent, and it takes a dock row. A queued message can only wait for the turn's end or be removed: there is no way to give it to the agent now, though Claude's, Codex's, and recent Copilot's adapters take a message mid-turn (`_session/steering`).

## What Changes

- The predicted prompt shows as ghost text inside the empty prompt input with a `Tab` key hint. Tab fills the input with it, to edit or send with enter; typing replaces it. The button above the input goes. **BREAKING:** a press no longer sends the prediction, and Tab on an empty input that shows one fills instead of moving focus.
- The queued message's row gains `Send now`, and there is an `agent_send_now` action. With an agent that advertises steering the message joins the running turn. With any other the turn is stopped and the message is sent as the next turn.
- Attachments go with the message on both paths.
- Client protocol 4, amended in place by the user's decision as its only consumer, gains the `AGENT_SEND_NOW` request, a `send_now` capability in `WELCOME`, and a `sending` state of the queue slot.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the predicted prompt's place and keys, the queue row's `Send now`, and the keyboard path.
- `agent-sessions`: sending a waiting prompt now, by steering or by stopping the turn, what a refusal, a cancel, an exit, or a core restart does to it, and cursors passing over a steered message.
- `command-line`: the dump's lines for a message being sent now and for the ghost text, and the control names.
- `ui-components`: the prompt input's ghost text, and the queue row's `Send now`, `Sending…`, and the words for a text that may have been sent.

## Impact

- `transcript/`: `Slot::Sending`, `HoldReason::Unconfirmed`, `AgentState::Ready`'s `steering`, and `Entry::User`'s `steered`, their encoding and fold.
- `remote-protocol/`: `AGENT_SEND_NOW`, `Welcome::send_now`, transcripts, fuzz cases.
- `remote-agent/`: `acp/forms.rs`, `acp/dialect.rs`, `acp/v1/`, `acp/rpc.rs`, `acp/reduce/send_now.rs`, the checkpoint, `server/core/agents.rs`, and `brindle-fake-acp-agent`.
- `ui/`: ghost text in `PromptInput`; a `Send now` action in its queue row.
- `src/agent/`: `model/suggestion.rs`, `model/queue.rs`, `view.rs`, `model/dump.rs`; `src/actions.rs`; `src/server/client`.
- Docs: `docs/code-map.md`, `docs/reference/debug-hooks.md`, `docs/reference/e2e.md`, `docs/manual-checks/README.md`, README.
