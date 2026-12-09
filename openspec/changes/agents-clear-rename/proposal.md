# Proposal

**Depends on:** `agents-exit-command` (zone commands, `ZoneCommand`), `agents-session-info` (`session/set_title` through the server) and `agents-session-list` (`ZoneTreeView::replace_agent`, the conversations palette), all archived.
**Coordinates with:** `agents-air-session-management` (proposal stage). Nothing moves out of it: its rename is AIR's `_session/rename` of a *listed* conversation from the conversations palette; this change renames the conversation the zone *shows*, through ACP's `session/set_title`, which already exists. That proposal gains a line saying so.
**Next:** nothing depends on it.

**Status: designed (2026-12-08).** From the user's dogfooding notes: "We need /clear and /rename commands in brindle."

## Why

Starting over in an agent zone today means closing it and opening the profile again (choosing the directory again when the profile asks), and naming a conversation means the tab's rename prompt, which few would look for from inside the chat. Both are things people type out of habit in Claude Code and Codex. Typed into Brindle now, `/clear` reaches Claude Code itself, which starts a new conversation behind the ACP session's back (claude-agent-acp hides `/clear` from its list for that reason, #705, and says a client should open a new session instead), and `/rename` runs whichever agent's own command, which renames the agent's record but not the tab, and takes a turn.

## What Changes

- **`/clear`** (also `/brindle:clear`), a zone command: the zone starts a new conversation with the same profile, on the same host and in the same directory, carrying the session's current option values (mode, model, …) as its starting values. The old session is closed as Close Zone closes it; the old conversation stays in the agent's own store, so an agent that lists conversations offers it again under Agent Conversations…. A working or blocked agent asks first, with the close confirmation's wording for clearing. The draft and any queued prompt go with the old session.
- **`/rename TITLE`** (also `/brindle:rename`), a zone command that takes text: it does exactly what renaming the zone's tab to `TITLE` does today. The tab takes `TITLE` as its manual title, and when the agent is ready and takes a title the server sends `session/set_title`, so the agent's own list shows it too. An agent that can't take a title gets the tab's name alone (Brindle-local). `/rename` alone opens the tab's rename prompt.
- **Zone commands may take text after their name.** `/exit` and `/clear` still refuse text after them; `/rename` takes the rest of its line.
- **Precedence:** as for `/exit`, Brindle's `/clear` and `/rename` win over an agent command of the same name, whose row is hidden. Claude (claude-agent-acp 0.112+), Codex (codex-acp 2.12.1+) and Copilot (1.0.117+) all offer their own `rename`; no captured agent offers `clear`.
- `/clear` clears the tab's manual title, since it named the conversation that was cleared.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: zone commands gain `/clear` and `/rename` and may take text; new requirements for clearing a conversation and renaming it with `/rename`.

## Impact

- `src/agent/commands.rs` (`ZoneCommand::{Clear, Rename}`, the argument rule, `Local::Zone`), `src/agent/model/{prompt, options}.rs` (`Submit::Zone`, `KeyOutcome::Zone` carrying the command's text), `src/agent/mod.rs` (`AgentAsk::{Clear, Rename}`), `src/zone_view.rs` (clearing: a new agent through `replace_agent`; the confirmation), `src/workspace.rs` (renaming a zone's tab with a given title or opening its prompt), the close confirmation's target, the dump.
- No wire message, transcript event, checkpoint field, config key or state-file form changes; the server sees an ordinary `CLOSE`, `SPAWN_AGENT` and `session/set_title`.
- `docs/code-map.md` (agent zone commands), README's agent zone commands, e2e cases with the fake ACP agent.
