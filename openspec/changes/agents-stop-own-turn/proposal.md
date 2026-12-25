# Proposal

## Why

An agent can run a turn of its own, with no prompt of Brindle's out: Claude does so to answer the notice that a background task ended, also right after a conversation is continued. Escape and the stop button send `session/cancel` for it, and the row reads `Stopping…` until the agent says that it is idle.

If the agent never says so, nothing ends the state. Every later escape and press of the stop button does nothing, a prompt waits in the queue for ever, and `Send now` waits with it.

`claude-agent-acp` 0.119.2 does this in three cases, seen by running it over a stand-in for the Claude CLI: the CLI takes the interrupt and reports nothing more, the CLI doesn't answer the interrupt, and the CLI ends the turn normally with a result that names no origin. The adapter forces an end after 30 seconds only for a prompt's turn, not for its own.

## What Changes

- **A second stop ends the agent's own turn.** While the row reads `Stopping…`, escape, the stop button, and `agent_cancel` send `session/cancel` once more, and the zone is idle at once, without the agent's word.
- **The first stop is unchanged.**
- What the agent says later counts as ever: a late idle changes nothing, and a new turn of its own shows as working.

Out of scope: a stop of a prompt's turn that the agent never answers, a stop while the agent is still starting, and a way to start a hung agent again from its zone.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: a cancel while the agent's own turn is stopping ends it.
- `agent-zones`: a second stop is sent, and ends the agent's own turn.

## Impact

- **Helper:** `acp/reduce/turn.rs` (`stop`). No message, checkpoint, or config key changes.
- **Brindle:** `src/agent/model/queue.rs` (`ChatModel::cancel`). No look or wording changes. An older core ignores the second stop, as before.
- **Docs:** `docs/code-map.md`.
