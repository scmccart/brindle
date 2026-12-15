# Proposal

**Depends on:** `agents-option-restore` (a continued conversation's kept option values, set back by the terminal server before the agent is ready), and `agents-option-memory` (the state file `agent-options.toml`, to which this change adds a table).
**Next:** nothing depends on it. Of the three option changes, this one lands last.

`agents-option-restore` left this change out (its design decision 6): there, only a continue of the session's own conversation sets values back, since only that session's log holds them.

## Why

A conversation continued into a new session starts with nothing kept: `brindle agent -c` or `-r`, a conversation chosen in the conversations palette, and a continue in a new session after the terminal server lost the session (a reboot, a server stopped). So Claude's and Codex's continued conversations run on the agent's default model, and Codex's on its default mode, whatever the conversation had, which is what `agents-option-restore` fixes for a continue in the same session.

## What Changes

- Brindle keeps the option values each conversation it shows last had while its agent was ready, per host and conversation, in `agent-options.toml` (the 128 most recently changed).
- A continue into a new session brings them: `SPAWN_AGENT`'s `conversation` and `AGENT_CHOOSE` gain an optional `kept` list (protocol 4, amended in place), by option id and exact value.
- The server seeds the session's kept values from it and sets back each the agent didn't keep, through `agents-option-restore`'s restore, each with a notice saying it is the value Brindle last had.
- A conversation this Brindle never showed brings nothing.

The proposal's open questions are answered in design.md: where the values come from (decision 1), the wire (decision 2), which conversations (decision 3), staleness (decision 5).

## Capabilities

### Modified Capabilities
- `agent-sessions`: a client brings a conversation's values to a new session; the requirement that such a continue sets nothing back is removed.
- `agent-zones`: what a zone keeps and when it brings it.
- `session-restore`: conversations' values in the agent options file.

## Impact

- `remote-protocol/src/client.rs` (`KeptOption`, `AgentConversation::kept`, `AgentChoose::kept`), its fixtures and fuzzing.
- `remote-agent/src/acp/reduce/{restore, lifecycle, mod}.rs`, `acp/checkpoint/state.rs` (`brought`), `server/core/{agents, policy}.rs`.
- `src/agent/model/options.rs`, `src/agent_options.rs`, `src/agent/spawn.rs`, `src/agent/mod.rs`, `src/workspace.rs`.
- `docs/code-map.md`, README.md.
