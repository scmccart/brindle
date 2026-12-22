## Why

Continue Agent Conversation… for a profile that asks for its directory lists the conversations of whatever directory a split would get, usually the wrong one, with no way to choose another. And "Continue This Conversation" sits in every agent zone's command palette, does nothing while the agent runs, and doesn't say that what it does is restart a stopped agent.

## What Changes

- Continue Agent Conversation… for a profile that asks for its directory in a new tab opens the directory palette first, then lists that directory's conversations. A profile with a `cwd`, or `ask_cwd = false`, lists at once as today.
- An agent zone's own Agent Conversations… doesn't ask: it lists the zone's directory.
- A conversation listed for another directory never replaces the zone the list was opened from: Brindle asks where to open it.
- **BREAKING** (a command's name): "Continue This Conversation" becomes "Restart Agent and Continue", and the command palette lists it only in a zone whose stopped agent can continue. The action stays `agent_continue`, so key bindings keep working.
- `agent_continue` pressed as a key with nothing to continue says why in the notice line instead of doing nothing.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones` (`openspec/specs/agent-zones/spec.md`): the conversations palette, the directory a list is for, where a chosen conversation opens, and continuing a conversation; new requirements for asking first, a chosen directory that is gone, and a continue with nothing to continue.
- `command-palette` (`openspec/specs/command-palette/spec.md`): the command's new name and when it is listed.

## Impact

- `src/workspace/conversations.rs`, `src/workspace/directory.rs`, `src/workspace/launch.rs`, `src/agent/conversations.rs`, `src/zone_view/starts.rs`, `src/server/agent.rs`, `src/agent/mod.rs`, `src/actions.rs`, and `src/workspace.rs`.
- It stacks on `agents-remote-home-paths` (archived, PR #330): a directory chosen for a list is kept as picked or typed, `~` included, and compared in full.
- `README.md`, `docs/code-map.md`, and `docs/manual-checks/README.md` where they name the command.
- No wire, config, or state-file change, no new dependency, and no new key.
