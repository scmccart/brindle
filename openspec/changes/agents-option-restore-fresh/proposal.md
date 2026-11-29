# Proposal

**Depends on:** `agents-option-restore` (a continued conversation's kept option values, set back by the terminal server before the agent is ready).
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `agents-option-restore` left it out (its design decision 6): there, only a continue of the session's own conversation sets values back, since only that session's log holds them.

## Why

A conversation continued into a new session starts with nothing kept: `brindle agent -c` or `-r`, a conversation chosen in the conversations palette, and a continue in a new session after the terminal server lost the session (a reboot, a server stopped). So Claude's and Codex's continued conversations run on the agent's default model, and Codex's on its default mode, whatever the conversation had, which is what `agents-option-restore` fixes for a continue in the same session.

## What Changes

- A conversation continued into a new session gets the option values it last had set back, as a continue in the same session does.

Open questions, to answer before a design:
1. **Where the values come from:** Brindle's zone (it knows the last options it showed, while it runs), Brindle's state file (across a reboot, per restored tab), or the terminal server (kept per conversation id beyond its session, surviving the session's close).
2. **The wire:** an additive field on `SPAWN_AGENT` naming the kept values for its `conversation` (by id and exact value, unlike the profile's starting values), or the server's own store.
3. **Which conversations:** only one Brindle has shown (a restored tab, a respawn), or any listed in the palette, which needs a store keyed by conversation.
4. **Staleness:** a conversation continued elsewhere since (another machine, the agent's own CLI) may have newer values than the ones kept.

## Capabilities

### Modified Capabilities
- `agent-sessions`, and `session-restore` if Brindle's state keeps the values.

## Impact

- `src/agent/spawn.rs`, the state file or the server's store, and the spawn's kept values.
