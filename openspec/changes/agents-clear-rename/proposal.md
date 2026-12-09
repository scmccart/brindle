# Proposal

**Depends on:** `agents-exit-command` (zone commands, `ZoneCommand`), `agents-session-info` (`session/set_title` through the server), `agents-session-list` (the conversations palette, `Phase::Choosing`'s `session/new` on a running agent), `agents-option-defaults` and `agents-option-restore` (`Phase::Applying`), all archived.
**Coordinates with:** `agents-air-session-management` (proposal stage). Nothing moves out of it: its rename is AIR's `_session/rename` of a *listed* conversation from the conversations palette; this change renames the conversation the zone *shows*. That proposal says so. `agents-acp-v2` maps v2's session creation and close onto the same clear.
**Next:** nothing depends on it.

**Status: designed; the user's answers and follow-ups recorded (2026-12-08).** From the user's dogfooding notes: "We need /clear and /rename commands in brindle."

## Why

Starting over in an agent zone today means closing it and opening the profile again (choosing the directory again when the profile asks, and waiting for the agent to start), and naming a conversation means the tab's rename prompt, which few would look for from inside the chat. Both are things people type out of habit in Claude Code and Codex. Typed into Brindle now, `/clear` reaches Claude Code itself, which starts a new conversation behind the ACP session's back (claude-agent-acp hides `/clear` from its list for that reason, #705, and says a client should open a new session instead), and `/rename` runs whichever agent's own command, which renames the agent's record but not the tab.

## What Changes

- **`/clear`** (also `/brindle:clear`), a zone command: the terminal server asks the **running** agent for a new ACP session (`session/new`, in the conversation's directory), sets the old session's current option values on it (mode, model and the rest), and switches the agent session to it. The zone's entries, plans, queue and usage are cut from the log, which then holds only the new conversation; the Brindle session, its zone and its holder stay the same, so reattach and restore need nothing new. The old ACP session is closed with `session/close` when the agent advertises it, else left to the agent; it stays in the agent's store and is listed under Agent Conversations… by agents that list. A working or blocked agent asks first; confirming cancels the turn, then clears. If the agent refuses a second session, Brindle falls back to restarting the agent's process (same profile, host and directory, the options carried), with a notice saying why; if that restart fails, the old conversation stays in the zone, ready to continue.
- **Client protocol:** a new client request `AGENT_CLEAR` and a new transcript event `cleared`, negotiated by a `clear` flag in `WELCOME` (protocol 4, amended in place before it ships, as the agent series does; design decision 2). Transcript tests and fuzzing cover both.
- **`/rename TITLE`** (also `/brindle:rename`), a zone command offered only where it can rename the agent's conversation:
  - an agent that takes a title: the server sends `session/set_title`, as Rename Tab does, with no turn;
  - else an agent that offers its own `rename` command (Copilot): Brindle sends `/rename TITLE` to the agent as a prompt, which costs a turn and shows as a user message and the agent's reply; while a turn runs it is queued as any prompt;
  - else `/rename` isn't offered in that zone, and Rename Tab stays the way to name the tab. There is no Brindle-only fallback.
  - Either way the tab takes `TITLE` as its title. `/rename` alone opens a "Rename conversation" prompt holding the conversation's title.
- **Zone commands may take text after their name.** `/exit` and `/clear` still refuse text after them; `/rename` takes the rest of its line.
- **Precedence:** as for `/exit`, Brindle's `/clear` and `/rename` win over an agent command of the same name, whose row is hidden. Claude, Codex and Copilot offer `rename`; no captured agent offers `clear`.
- `/clear` clears the tab's manual title, since it named the conversation that was cleared.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: zone commands gain `/clear` and `/rename` and may take text; when `/rename` is offered; clearing and renaming from the zone.
- `agent-sessions`: a client clears an agent session's conversation (a new ACP session on the running agent, the old one closed or left, the log cut, the options carried, a restart when the agent refuses a second session), its refusals, its survival of core restarts, and the new event's form.

## Impact

- **Terminal server** (`remote-agent/`): `acp/reduce` (a clear from `Ready`, through a cancelled turn, `Creating` and `Applying` with the old session's values, the log cut, `session/close`), `acp/v1/{encode, decode}.rs` (`session/close`, `sessionCapabilities.close`), the checkpoint (the pending clear, the cut), the core's client handler for `AGENT_CLEAR`.
- **Shared crates:** `brindle-remote-protocol` (`MSG_AGENT_CLEAR`, `WELCOME`'s `clear`), `brindle-transcript` (`Event::Cleared`, its fold, replay and page, `fuzz.rs`), transcript fixtures.
- **Client** (`src/`): `src/agent/commands.rs` (`ZoneCommand::{Clear, Rename}`, the argument rule, availability), the chat model, `Requests::clear`, `AgentLink`/`Session`, `src/zone_view.rs` and `src/workspace.rs` (the confirmation, the tab title, the rename prompt), the dump.
- No config key or state-file change. `docs/code-map.md`, README's agent zone commands, e2e cases with the fake ACP agent (which gains a second `session/new`, `session/close` and a `rename` command without the title capability), capture requests for Claude, Codex, Copilot and Antigravity.
